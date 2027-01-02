use crate::editor_state::DirtyEntry;
use core_sim::{Command, CommandOutcome, Fixed64};
use editor_ui::EntityPatchRequest;
use std::path::{Path, PathBuf};
use vfs_parser::{
    DiagnosticReport, EntityKind, VfsRoot, atomic_write_text, clear_all_autosaves,
    compile_catalog_from_vfs, compile_catalog_from_vfs_with_overlay, content_hash,
    create_entity_document, default_fields_for_entity, entity_default_rel_path,
    format_dsl_document, parse_dsl_document, patch_definitions_toml, patch_dsl_entity,
};

impl super::EngineSession {
    #[cfg(feature = "editor")]
    pub(super) fn set_province_owner(
        &mut self,
        raster_id: u16,
        new_owner: u16,
        stage_to_disk: bool,
    ) {
        let Some(idx) = self.map.index_of_id(raster_id) else {
            return;
        };
        if self.map.definitions.get(idx).is_some_and(|d| d.is_sea) {
            return;
        }
        let cmd = Command::SetProvinceOwner {
            province_id: idx as u32,
            new_owner,
        };
        match self.world.apply_command(&cmd) {
            Ok(CommandOutcome::Applied) => {
                self.province_dirty = true;
                self.borders_dirty = true;
                if stage_to_disk {
                    self.pending_def_owner_updates.insert(raster_id, new_owner);
                    self.stage_definitions_toml();
                }
            }
            Ok(CommandOutcome::NoOp) => {}
            Err(err) => {
                self.status_banner = Some(format!("Ошибка смены владельца: {err}"));
            }
        }
    }

    #[cfg(feature = "editor")]
    pub(super) fn set_province_tax(
        &mut self,
        raster_id: u16,
        new_tax_raw: i64,
        stage_to_disk: bool,
    ) {
        let Some(idx) = self.map.index_of_id(raster_id) else {
            return;
        };
        if self.map.definitions.get(idx).is_some_and(|d| d.is_sea) {
            return;
        }
        let cmd = Command::SetProvinceTaxBase {
            province_id: idx as u32,
            new_tax_base: Fixed64::from_raw(new_tax_raw),
        };
        match self.world.apply_command(&cmd) {
            Ok(CommandOutcome::Applied) => {
                self.province_dirty = true;
                if stage_to_disk {
                    self.pending_def_tax_updates.insert(raster_id, new_tax_raw);
                    self.stage_definitions_toml();
                }
            }
            Ok(CommandOutcome::NoOp) => {}
            Err(err) => {
                self.status_banner = Some(format!("Ошибка изменения налога: {err}"));
            }
        }
    }

    #[cfg(feature = "editor")]
    fn stage_definitions_toml(&mut self) {
        let rel_path = format!(
            "{}/definitions.toml",
            self.vfs.manifest.simulation.entry_map
        );
        let base_text = match self.vfs.read_string(&rel_path) {
            Ok(t) => t,
            Err(err) => {
                self.status_banner = Some(format!("Не удалось прочитать {rel_path}: {err}"));
                return;
            }
        };
        match patch_definitions_toml(
            &base_text,
            &self.pending_def_owner_updates,
            &self.pending_def_tax_updates,
        ) {
            Ok(patched) => {
                let target_layer = self.vfs.layer_of(&rel_path).unwrap_or("base").to_string();
                self.dirty_queue.stage(DirtyEntry {
                    rel_path,
                    target_layer,
                    disk_base_hash: Some(content_hash(&base_text)),
                    pending_content: patched,
                    entity_kind: None,
                    entity_id: None,
                    is_new: false,
                    is_delete: false,
                    conflict_on_disk: false,
                });
                self.status_banner =
                    Some("Изменения провинции добавлены в черновик definitions.toml".to_string());
            }
            Err(err) => {
                self.status_banner = Some(err);
            }
        }
    }

    #[cfg(feature = "editor")]
    pub fn stage_entity_patch(&mut self, req: EntityPatchRequest) {
        let (source_text, base_hash, target_layer) =
            if let Some(existing) = self.dirty_queue.get(&req.rel_path) {
                (
                    existing.pending_content.clone(),
                    existing.disk_base_hash,
                    existing.target_layer.clone(),
                )
            } else {
                match self.vfs.read_string(&req.rel_path) {
                    Ok(t) => {
                        let h = content_hash(&t);
                        let layer = self
                            .vfs
                            .layer_of(&req.rel_path)
                            .unwrap_or("base")
                            .to_string();
                        (t, Some(h), layer)
                    }
                    Err(err) => {
                        self.status_banner =
                            Some(format!("Не удалось прочитать '{}': {err}", req.rel_path));
                        return;
                    }
                }
            };

        let mut diag = DiagnosticReport::new();
        let doc = parse_dsl_document(&source_text, Some(Path::new(&req.rel_path)), &mut diag);
        if diag.has_errors() {
            self.diagnostics = diag;
            self.status_banner = Some(format!(
                "Ошибка разбора '{}' — черновик не изменён",
                req.rel_path
            ));
            return;
        }

        let patched_doc =
            match patch_dsl_entity(&doc, req.kind, &req.id, &req.updates, &req.remove_keys) {
                Ok(d) => d,
                Err(err) => {
                    self.status_banner = Some(err);
                    return;
                }
            };
        let formatted = format_dsl_document(&patched_doc);
        let is_new = req.is_new
            || self
                .dirty_queue
                .get(&req.rel_path)
                .is_some_and(|e| e.is_new);

        self.dirty_queue.stage(DirtyEntry {
            rel_path: req.rel_path.clone(),
            target_layer,
            disk_base_hash: base_hash,
            pending_content: formatted,
            entity_kind: Some(req.kind),
            entity_id: Some(req.id.clone()),
            is_new,
            is_delete: false,
            conflict_on_disk: false,
        });
        self.status_banner = Some(format!(
            "В черновике: {} ({}) — нажмите Ctrl+S для сохранения",
            req.id, req.rel_path
        ));
    }

    #[cfg(feature = "editor")]
    pub fn stage_entity_create(&mut self, kind: EntityKind, id: &str) {
        let rel_path = match entity_default_rel_path(kind, id) {
            Ok(p) => p,
            Err(err) => {
                self.status_banner = Some(err);
                return;
            }
        };
        if self.vfs.resolve(&rel_path).is_some() || self.dirty_queue.contains(&rel_path) {
            self.status_banner = Some(format!("Файл '{}' уже существует", rel_path));
            return;
        }
        let next_owner = self.catalog.next_free_map_owner_id(Some(&self.map));
        let fields = default_fields_for_entity(kind, id, next_owner);
        let doc = create_entity_document(kind, id, &fields);
        let formatted = format_dsl_document(&doc);

        self.dirty_queue.stage(DirtyEntry {
            rel_path: rel_path.clone(),
            target_layer: "base".to_string(),
            disk_base_hash: None,
            pending_content: formatted,
            entity_kind: Some(kind),
            entity_id: Some(id.to_string()),
            is_new: true,
            is_delete: false,
            conflict_on_disk: false,
        });
        self.status_banner = Some(format!(
            "Создан черновик '{}' ({}) — нажмите Ctrl+S для записи на диск",
            id, rel_path
        ));
    }

    #[cfg(feature = "editor")]
    pub fn stage_entity_delete(&mut self, kind: EntityKind, id: &str, rel_path: &str) {
        if kind.is_singleton() {
            self.status_banner = Some("Нельзя удалить синглтон defines".to_string());
            return;
        }
        let target_layer = self.vfs.layer_of(rel_path).unwrap_or("base").to_string();
        self.dirty_queue.stage(DirtyEntry {
            rel_path: rel_path.to_string(),
            target_layer,
            disk_base_hash: None,
            pending_content: String::new(),
            entity_kind: Some(kind),
            entity_id: Some(id.to_string()),
            is_new: false,
            is_delete: true,
            conflict_on_disk: false,
        });
        self.status_banner = Some(format!(
            "Помечено на удаление: {} ({}) — нажмите Ctrl+S для подтверждения",
            id, rel_path
        ));
    }

    #[cfg(feature = "editor")]
    pub fn reset_mod_override(&mut self, kind: EntityKind, id: &str, rel_path: &str) {
        let Some(layer) = self.vfs.layer_of(rel_path) else {
            return;
        };
        if layer == "base" || layer == "builtin" {
            self.status_banner = Some("Эта сущность уже из базового слоя".to_string());
            return;
        }
        let layer_name = layer.to_string();
        self.dirty_queue.stage(DirtyEntry {
            rel_path: rel_path.to_string(),
            target_layer: layer_name,
            disk_base_hash: None,
            pending_content: String::new(),
            entity_kind: Some(kind),
            entity_id: Some(id.to_string()),
            is_new: false,
            is_delete: true,
            conflict_on_disk: false,
        });
        self.status_banner = Some(format!(
            "Переопределение '{}' будет сброшено при сохранении (Ctrl+S)",
            id
        ));
    }

    #[cfg(feature = "editor")]
    fn resolve_target_physical_path(&self, entry: &DirtyEntry) -> PathBuf {
        if entry.target_layer == "base" || entry.target_layer == "builtin" {
            self.project_dir
                .join(&self.vfs.manifest.paths.base_game)
                .join(&entry.rel_path)
        } else {
            self.project_dir
                .join(&self.vfs.manifest.paths.mods_dir)
                .join(&entry.target_layer)
                .join(&entry.rel_path)
        }
    }

    /// Атомарно валидирует и сохраняет всю `DirtyQueue` и мазки карты на диск, чистит `.autosave/`
    /// и перезагружает каталог/хэши.
    #[cfg(feature = "editor")]
    pub fn save_all(&mut self) -> bool {
        if self.dirty_queue.is_empty() && !self.map_dirty {
            return true;
        }

        // 0. Если есть несохранённые мазки карты — сохраняем карту атомарно до/вместе с DSL.
        let mut saved_map = false;
        if self.map_dirty {
            if !self.save_map_changes() {
                return false;
            }
            saved_map = true;
        }

        if self.dirty_queue.is_empty() {
            let mut diag = DiagnosticReport::new();
            if let Some(new_vfs) =
                VfsRoot::from_project_dir(&self.project_dir, &self.active_mods, &mut diag)
            {
                let new_checksums = new_vfs.checksums(&mut diag);
                let new_catalog = compile_catalog_from_vfs(&new_vfs, Some(&self.map), &mut diag);
                if !diag.has_errors() {
                    self.vfs = new_vfs;
                    self.checksums = new_checksums;
                    self.catalog = new_catalog;
                    self.diagnostics = diag;
                    self.province_dirty = true;
                }
            }
            if saved_map {
                self.status_banner = Some(format!(
                    "Карта сохранена • SimHash {:#018x} • CatRev {:#018x}",
                    self.checksums.simulation, self.catalog.revision.0
                ));
            }
            return true;
        }

        // 1. Валидируем все правки DSL в памяти до записи на диск.
        let overlay = self.dirty_queue.to_vfs_overlay();
        let mut check_diag = DiagnosticReport::new();
        let _ = compile_catalog_from_vfs_with_overlay(
            &self.vfs,
            Some(&self.map),
            &overlay,
            &mut check_diag,
        );
        if check_diag.has_errors() {
            self.diagnostics = check_diag;
            self.status_banner =
                Some("Сохранение отменено: исправьте ошибки в консоли диагностики".to_string());
            return false;
        }

        // 2. Атомарно записываем/удаляем каждый файл и регистрируем хэш в self-trigger ignore-списке `notify`.
        let entries: Vec<DirtyEntry> = self.dirty_queue.entries().values().cloned().collect();
        for entry in &entries {
            let target = self.resolve_target_physical_path(entry);
            if entry.is_delete {
                if target.is_file()
                    && let Err(err) = std::fs::remove_file(&target)
                {
                    self.status_banner =
                        Some(format!("Ошибка удаления '{}': {err}", entry.rel_path));
                    return false;
                }
                if let Some(w) = self.hot_reload.as_mut() {
                    w.record_self_write(&entry.rel_path, 0);
                }
            } else {
                if let Err(err) = atomic_write_text(&target, &entry.pending_content) {
                    self.status_banner = Some(format!("Ошибка записи '{}': {err}", entry.rel_path));
                    return false;
                }
                if let Some(w) = self.hot_reload.as_mut() {
                    w.record_self_write(&entry.rel_path, content_hash(&entry.pending_content));
                }
            }
        }

        // 3. Очищаем очередь, `.autosave/` и выполняем безопасный Hot-Reload.
        self.dirty_queue.clear();
        self.pending_def_owner_updates.clear();
        self.pending_def_tax_updates.clear();
        let _ = clear_all_autosaves(&self.project_dir);
        self.pending_autosaves.clear();
        let saved_count = entries.len();
        let ok = self.reload_catalog_from_disk();
        if ok {
            let suffix = if saved_map { " + карта" } else { "" };
            self.status_banner = Some(format!(
                "Сохранено файлов: {saved_count}{suffix} • CatalogRev {:#018x}",
                self.catalog.revision.0
            ));
        }
        ok
    }
}
