use super::compute_province_centers;
use crate::hot_reload::HotReloadWatcher;
use crate::map_painter::DirtyRect;
use core_sim::{CsrGraph, Fixed64, WorldState};
use vfs_parser::{
    DiagnosticReport, VfsRoot, build_sim_rules, compile_catalog_from_vfs,
    configure_world_from_catalog, load_map_from_vfs, parse_map_biomes_filename,
    parse_map_filenames, write_autosave,
};

#[cfg(feature = "editor")]
pub(super) fn read_map_filenames(vfs: &VfsRoot, entry_map: &str) -> (String, String, String) {
    let rel = format!("{}/definitions.toml", entry_map.trim_end_matches('/'));
    if let Ok(text) = vfs.read_string(&rel)
        && let Some((prov, hm)) = parse_map_filenames(&text)
    {
        let biomes = parse_map_biomes_filename(&text).unwrap_or_else(|| "biomes.png".to_string());
        return (prov, hm, biomes);
    }
    (
        "provinces.png".to_string(),
        "heightmap.png".to_string(),
        "biomes.png".to_string(),
    )
}

impl super::EngineSession {
    /// Неблокирующе проверяет события `notify` (с debounce ~200 мс) и таймер `.autosave/` (~30 с).
    #[cfg(feature = "editor")]
    pub fn poll_editor_background(&mut self) {
        let changed = self
            .hot_reload
            .as_mut()
            .map(HotReloadWatcher::poll_debounced)
            .unwrap_or_default();

        if !changed.is_empty() {
            let map_prefix = format!(
                "{}/",
                self.vfs.manifest.simulation.entry_map.trim_end_matches('/')
            );
            let mut need_reload = false;
            for rel in changed {
                if rel.starts_with("gui/") {
                    self.gui_dirty = true;
                } else if rel.starts_with("gfx/ui/") {
                    self.ui_textures_dirty = true;
                } else if rel.starts_with(&map_prefix) && self.map_dirty {
                    self.map_conflict_on_disk = true;
                    self.status_banner = Some(format!(
                        "Конфликт: файл карты '{}' изменён снаружи при несохранённых мазках",
                        rel
                    ));
                } else if self.dirty_queue.mark_conflict(&rel) {
                    self.status_banner = Some(format!(
                        "Конфликт: файл '{}' изменён снаружи при несохранённом черновике",
                        rel
                    ));
                } else {
                    need_reload = true;
                }
            }
            if need_reload {
                self.reload_catalog_from_disk();
            }
        }

        if self.dirty_queue.should_autosave() {
            let mut ok = true;
            for entry in self.dirty_queue.entries().values() {
                if entry.is_delete {
                    continue;
                }
                if let Err(err) =
                    write_autosave(&self.project_dir, &entry.rel_path, &entry.pending_content)
                {
                    tracing::warn!("Autosave failed for {}: {err}", entry.rel_path);
                    ok = false;
                }
            }
            self.dirty_queue.mark_autosaved();
            if ok {
                self.status_banner = Some("Черновики сохранены в .autosave/".to_string());
            }
        }
    }

    /// Безопасно перезагружает каталог с диска: при любой ошибке оставляет прежние рабочие
    /// `WorldState` и `CompiledCatalog` без изменений.
    #[cfg(feature = "editor")]
    pub fn reload_catalog_from_disk(&mut self) -> bool {
        let mut new_diag = DiagnosticReport::new();
        let Some(new_vfs) =
            VfsRoot::from_project_dir(&self.project_dir, &self.active_mods, &mut new_diag)
        else {
            self.diagnostics = new_diag;
            self.status_banner =
                Some("Hot-Reload отклонён: не удалось открыть project.toml".to_string());
            return false;
        };
        let entry_map = new_vfs.manifest.simulation.entry_map.clone();
        let Some(new_map) = load_map_from_vfs(&new_vfs, &entry_map, &mut new_diag) else {
            self.diagnostics = new_diag;
            self.status_banner = Some(
                "Hot-Reload отклонён: ошибка карты (работает последняя валидная версия)"
                    .to_string(),
            );
            return false;
        };
        let new_checksums = new_vfs.checksums(&mut new_diag);
        let new_catalog = compile_catalog_from_vfs(&new_vfs, Some(&new_map), &mut new_diag);
        if new_diag.has_errors() {
            self.diagnostics = new_diag;
            self.status_banner = Some(
                "Hot-Reload отклонён: есть ошибки (работает последняя валидная версия)".to_string(),
            );
            return false;
        }

        let rules = build_sim_rules(&new_catalog, &mut new_diag);
        if new_diag.has_errors() {
            self.diagnostics = new_diag;
            self.status_banner =
                Some("Hot-Reload отклонён: ошибка компиляции SimRules".to_string());
            return false;
        }

        // Безопасно пересобираем WorldState (сохраняя выбранную провинцию, паузу и скорость).
        let edges: Vec<(u32, u32, Fixed64, u32)> = new_map
            .adjacency_edges
            .iter()
            .map(|e| (e.a, e.b, Fixed64::from_raw(e.cost_raw), e.flags))
            .collect();
        let province_count = new_map.definitions.len();
        let graph = CsrGraph::from_edges(province_count, &edges);
        let mut owners = Vec::with_capacity(province_count);
        let mut taxes = Vec::with_capacity(province_count);
        let mut max_owner: u16 = 5;
        for def in &new_map.definitions {
            owners.push(def.owner_id);
            taxes.push(Fixed64::from_raw(def.base_tax));
            if def.owner_id > max_owner {
                max_owner = def.owner_id;
            }
        }
        for c in &new_catalog.countries {
            if c.map_owner_id > max_owner {
                max_owner = c.map_owner_id;
            }
        }
        let country_count = (max_owner as usize) + 1;
        let mut new_world =
            WorldState::from_map_data(province_count, country_count, owners, taxes, graph, 42);
        if let Err(err) =
            configure_world_from_catalog(&mut new_world, &new_map, &new_catalog, rules)
        {
            new_diag.push_error(
                "SIM_INIT_FAILED",
                format!("configure_world_from_catalog failed: {}", err),
                None,
            );
            self.diagnostics = new_diag;
            self.status_banner = Some("Hot-Reload отклонён: ошибка инициализации мира".to_string());
            return false;
        }

        let prev_sel = self
            .selected_province
            .filter(|&id| new_map.index_of_id(id).is_some());
        self.province_centers = compute_province_centers(&new_map);
        self.saved_map_filenames = read_map_filenames(&new_vfs, &entry_map);
        let full_rect = DirtyRect {
            x0: 0,
            y0: 0,
            x1: new_map.width,
            y1: new_map.height,
        };
        if self.map.heights != new_map.heights {
            self.height_dirty_rect = Some(full_rect);
            self.props_dirty = true;
        }
        if self.map.province_ids != new_map.province_ids {
            self.province_pixels_dirty_rect = Some(full_rect);
            self.props_dirty = true;
        }
        if self.map.biomes != new_map.biomes {
            self.biomes_dirty_rect = Some(full_rect);
            self.props_dirty = true;
        }
        if self.map.definitions.len() != new_map.definitions.len() {
            self.definitions_dirty = true;
        }
        self.vfs = new_vfs;
        self.map = new_map;
        self.checksums = new_checksums;
        self.catalog = new_catalog;
        self.world = new_world;
        self.diagnostics = new_diag;
        self.selected_province = prev_sel;
        self.selected_army = None;
        self.province_dirty = true;
        self.borders_dirty = true;
        self.map_dirty = false;
        self.map_conflict_on_disk = false;
        self.refresh_map_pixel_and_choice_caches();
        self.status_banner = Some(format!(
            "Каталог перезагружен (CatalogRev {:#018x})",
            self.catalog.revision.0
        ));
        true
    }
}
