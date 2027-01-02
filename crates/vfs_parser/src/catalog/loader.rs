use super::defs::*;
use crate::diagnostics::DiagnosticReport;
use crate::dsl::{DslDecl, DslField, DslValue, parse_dsl_document};
use crate::map_data::LoadedMap;
use crate::schema::{EntityKind, SchemaRegistry, value_as_fixed};
use crate::vfs::VfsRoot;
use core_sim::Fixed64;
use std::collections::BTreeMap;
use std::path::PathBuf;

use super::checksums::{compute_catalog_revision, compute_category_checksums};
use super::loader_entities::{
    build_building, build_country, build_defines, build_event, build_good, build_modifier,
    build_pop_type, parse_dynamic_var_decl,
};
use super::loader_mechanics::build_mechanic;
use super::military::{
    insert_layered_military_def, parse_fort_decl, parse_tactic_decl, parse_unit_decl,
};
use super::validate::{
    validate_cross_references, validate_map_owner_links, validate_map_rgo_links,
};

pub(super) struct ResolvedEntry {
    pub(super) decl: DslDecl,
    pub(super) layer: String,
    pub(super) layer_rank: usize,
    pub(super) rel_path: String,
    pub(super) physical_path: PathBuf,
}

/// Загружает, парсит, валидирует и компилирует все `.dsl`-файлы из `common/` внутри `VfsRoot`.
pub fn compile_catalog_from_vfs(
    vfs: &VfsRoot,
    map_opt: Option<&LoadedMap>,
    report: &mut DiagnosticReport,
) -> CompiledCatalog {
    compile_catalog_from_vfs_with_overlay(vfs, map_opt, &BTreeMap::new(), report)
}

/// Вариант [`compile_catalog_from_vfs`] с наложенным in-memory оверлеем
/// (`rel_path -> Some(text)` для правки/создания файла, `None` для удаления).
pub fn compile_catalog_from_vfs_with_overlay(
    vfs: &VfsRoot,
    map_opt: Option<&LoadedMap>,
    overlay: &BTreeMap<String, Option<String>>,
    report: &mut DiagnosticReport,
) -> CompiledCatalog {
    let schema = SchemaRegistry::builtin();
    let base_entries = vfs.list_dir("common");
    let mut resolved_files: BTreeMap<String, (String, PathBuf, String, Option<String>)> =
        BTreeMap::new();
    let mut event_files: BTreeMap<String, (String, PathBuf, String, Option<String>)> =
        BTreeMap::new();

    for entry in base_entries {
        if !entry.rel_path.ends_with(".dsl") {
            continue;
        }
        if entry.rel_path.starts_with("common/modules/") {
            continue;
        }
        resolved_files.insert(
            entry.rel_path.clone(),
            (
                entry.rel_path.clone(),
                entry.physical_path.clone(),
                entry.layer.clone(),
                None,
            ),
        );
    }

    for entry in vfs.list_dir("events") {
        if !entry.rel_path.ends_with(".dsl") {
            continue;
        }
        event_files.insert(
            entry.rel_path.clone(),
            (
                entry.rel_path.clone(),
                entry.physical_path.clone(),
                entry.layer.clone(),
                None,
            ),
        );
    }

    for (raw_rel, change) in overlay {
        let Some(norm_rel) = crate::vfs::normalize_rel_path(raw_rel) else {
            continue;
        };
        let is_common = norm_rel.starts_with("common/") && norm_rel.ends_with(".dsl");
        let is_event = norm_rel.starts_with("events/") && norm_rel.ends_with(".dsl");
        let is_module = norm_rel.starts_with("common/modules/") && norm_rel.ends_with(".dsl");
        if is_module {
            continue;
        }
        if !is_common && !is_event {
            continue;
        }
        let target_map = if is_event {
            &mut event_files
        } else {
            &mut resolved_files
        };
        match change {
            None => {
                target_map.remove(&norm_rel);
            }
            Some(content) => {
                let (phys, layer) = match target_map.get(&norm_rel) {
                    Some((_, p, l, _)) => (p.clone(), l.clone()),
                    None => (
                        vfs.project_root
                            .join(&vfs.manifest.paths.base_game)
                            .join(&norm_rel),
                        "base".to_string(),
                    ),
                };
                target_map.insert(
                    norm_rel.clone(),
                    (norm_rel, phys, layer, Some(content.clone())),
                );
            }
        }
    }

    let mut resolved: BTreeMap<(EntityKind, String), ResolvedEntry> = BTreeMap::new();
    let mut dynamic_vars_map: BTreeMap<String, (DynamicVarDef, usize)> = BTreeMap::new();
    let mut units_map: BTreeMap<String, (UnitDef, usize)> = BTreeMap::new();
    let mut tactics_map: BTreeMap<String, (TacticDef, usize)> = BTreeMap::new();
    let mut forts_map: BTreeMap<String, (FortDef, usize)> = BTreeMap::new();

    for (rel_path, physical_path, layer, override_text) in resolved_files.into_values() {
        let text = match override_text {
            Some(t) => t,
            None => match vfs.read_string(&rel_path) {
                Ok(s) => s,
                Err(err) => {
                    report.push_error(
                        "VFS_READ_FAILED",
                        format!("Не удалось прочитать '{}': {}", rel_path, err),
                        Some(physical_path.clone()),
                    );
                    continue;
                }
            },
        };

        let doc = parse_dsl_document(&text, Some(&physical_path), report);
        let layer_rank = vfs.layer_rank(&layer).unwrap_or(0);

        for decl in doc.decls {
            if decl.kind == "dynamic_var" || decl.kind == "dynamic_vars" {
                let defs =
                    parse_dynamic_var_decl(&decl, &layer, &rel_path, Some(&physical_path), report);
                for def in defs {
                    if let Some((_, prev_rank)) = dynamic_vars_map.get(&def.id) {
                        if layer_rank > *prev_rank {
                            dynamic_vars_map.insert(def.id.clone(), (def, layer_rank));
                        } else if layer_rank == *prev_rank {
                            report.push_error_at(
                                "DSL_DUPLICATE_ID",
                                format!(
                                    "Дублирующийся ID '{}' для dynamic_var внутри слоя '{}' ({})",
                                    def.id, layer, rel_path
                                ),
                                Some(physical_path.clone()),
                                Some(decl.span.line),
                                Some(decl.span.column),
                                Some("Переименуйте переменную или удалите дубликат.".to_string()),
                            );
                        }
                    } else {
                        dynamic_vars_map.insert(def.id.clone(), (def, layer_rank));
                    }
                }
                continue;
            }
            if decl.kind == "unit" {
                if let Some(def) =
                    parse_unit_decl(&decl, &layer, &rel_path, Some(&physical_path), report)
                {
                    insert_layered_military_def(
                        &mut units_map,
                        def.id.clone(),
                        def,
                        layer_rank,
                        &layer,
                        &rel_path,
                        &physical_path,
                        decl.span,
                        "unit",
                        report,
                    );
                }
                continue;
            }
            if decl.kind == "tactic" {
                if let Some(def) =
                    parse_tactic_decl(&decl, &layer, &rel_path, Some(&physical_path), report)
                {
                    insert_layered_military_def(
                        &mut tactics_map,
                        def.id.clone(),
                        def,
                        layer_rank,
                        &layer,
                        &rel_path,
                        &physical_path,
                        decl.span,
                        "tactic",
                        report,
                    );
                }
                continue;
            }
            if decl.kind == "fort" {
                if let Some(def) =
                    parse_fort_decl(&decl, &layer, &rel_path, Some(&physical_path), report)
                {
                    insert_layered_military_def(
                        &mut forts_map,
                        def.id.clone(),
                        def,
                        layer_rank,
                        &layer,
                        &rel_path,
                        &physical_path,
                        decl.span,
                        "fort",
                        report,
                    );
                }
                continue;
            }
            let Some(kind) = schema.validate_decl(&decl, Some(&physical_path), report) else {
                continue;
            };
            let id = if kind.is_singleton() {
                "defines".to_string()
            } else {
                match &decl.id {
                    Some(s) if !s.trim().is_empty() => s.clone(),
                    _ => continue,
                }
            };

            let key = (kind, id.clone());
            if let Some(prev) = resolved.get(&key) {
                if layer_rank > prev.layer_rank {
                    report.push_info_at(
                        "DSL_ID_OVERRIDDEN",
                        format!(
                            "Сущность {} '{}' из слоя '{}' ({}) переопределена слоем '{}' ({})",
                            kind.as_str(),
                            id,
                            prev.layer,
                            prev.rel_path,
                            layer,
                            rel_path
                        ),
                        Some(physical_path.clone()),
                        Some(decl.span.line),
                        Some(decl.span.column),
                        None,
                    );
                    resolved.insert(
                        key,
                        ResolvedEntry {
                            decl,
                            layer: layer.clone(),
                            layer_rank,
                            rel_path: rel_path.clone(),
                            physical_path: physical_path.clone(),
                        },
                    );
                } else if layer_rank == prev.layer_rank {
                    report.push_error_at(
                        "DSL_DUPLICATE_ID",
                        format!(
                            "Дублирующийся ID '{}' для {} внутри слоя '{}' ({} и {})",
                            id,
                            kind.as_str(),
                            layer,
                            prev.rel_path,
                            rel_path
                        ),
                        Some(physical_path.clone()),
                        Some(decl.span.line),
                        Some(decl.span.column),
                        Some("Переименуйте сущность или удалите дубликат.".to_string()),
                    );
                }
            } else {
                resolved.insert(
                    key,
                    ResolvedEntry {
                        decl,
                        layer: layer.clone(),
                        layer_rank,
                        rel_path: rel_path.clone(),
                        physical_path: physical_path.clone(),
                    },
                );
            }
        }
    }

    let mut events_map: BTreeMap<String, (EventDef, usize)> = BTreeMap::new();
    for (rel_path, physical_path, layer, override_text) in event_files.into_values() {
        let text = match override_text {
            Some(t) => t,
            None => match vfs.read_string(&rel_path) {
                Ok(s) => s,
                Err(err) => {
                    report.push_error(
                        "VFS_READ_FAILED",
                        format!("Не удалось прочитать '{}': {}", rel_path, err),
                        Some(physical_path.clone()),
                    );
                    continue;
                }
            },
        };
        let doc = parse_dsl_document(&text, Some(&physical_path), report);
        let layer_rank = vfs.layer_rank(&layer).unwrap_or(0);
        for decl in doc.decls {
            if decl.kind != "event" {
                report.push_error_at(
                    "DSL_UNKNOWN_KIND",
                    format!(
                        "В events/ допустимы только объявления event, получено '{}'",
                        decl.kind
                    ),
                    Some(physical_path.clone()),
                    Some(decl.span.line),
                    Some(decl.span.column),
                    Some("Используйте формат event \"my_event\" { ... }.".to_string()),
                );
                continue;
            }
            let Some(event) = build_event(&decl, &layer, &rel_path, Some(&physical_path), report)
            else {
                continue;
            };
            if let Some((_, prev_rank)) = events_map.get(&event.id) {
                if layer_rank > *prev_rank {
                    events_map.insert(event.id.clone(), (event, layer_rank));
                } else if layer_rank == *prev_rank {
                    report.push_error_at(
                        "DSL_DUPLICATE_ID",
                        format!(
                            "Дублирующийся ID события '{}' внутри слоя '{}' ({})",
                            event.id, layer, rel_path
                        ),
                        Some(physical_path.clone()),
                        Some(decl.span.line),
                        Some(decl.span.column),
                        Some("Переименуйте событие или удалите дубликат.".to_string()),
                    );
                }
            } else {
                events_map.insert(event.id.clone(), (event, layer_rank));
            }
        }
    }

    let mut catalog = CompiledCatalog {
        dynamic_vars: dynamic_vars_map.into_values().map(|(def, _)| def).collect(),
        events: events_map.into_values().map(|(def, _)| def).collect(),
        module_configs: super::modules::compile_module_configs(vfs, overlay, report),
        ..CompiledCatalog::default()
    };

    for ((kind, id), item) in resolved {
        let p = Some(item.physical_path.as_path());
        match kind {
            EntityKind::Defines => {
                if let Some(def) = build_defines(&item, p, report) {
                    catalog.defines = def;
                }
            }
            EntityKind::Country => {
                if let Some(def) = build_country(id, &item, p, report) {
                    catalog.countries.push(def);
                }
            }
            EntityKind::Good => {
                if let Some(def) = build_good(id, &item, p, report) {
                    catalog.goods.push(def);
                }
            }
            EntityKind::PopType => {
                if let Some(def) = build_pop_type(id, &item, p, report) {
                    catalog.pop_types.push(def);
                }
            }
            EntityKind::Modifier => {
                if let Some(def) = build_modifier(id, &item, p, report) {
                    catalog.modifiers.push(def);
                }
            }
            EntityKind::Mechanic => {
                if let Some(def) = build_mechanic(id, &item, p, report) {
                    catalog.mechanics.push(def);
                }
            }
            EntityKind::Building => {
                if let Some(def) = build_building(id, &item, p, report) {
                    catalog.buildings.push(def);
                }
            }
        }
    }

    // Стабильная сортировка и построение детерминированных u16-индексов.
    catalog.countries.sort_by(|a, b| a.id.cmp(&b.id));
    catalog.goods.sort_by(|a, b| a.id.cmp(&b.id));
    catalog.pop_types.sort_by(|a, b| a.id.cmp(&b.id));
    catalog.modifiers.sort_by(|a, b| a.id.cmp(&b.id));
    catalog.mechanics.sort_by(|a, b| a.id.cmp(&b.id));
    catalog.buildings.sort_by(|a, b| a.id.cmp(&b.id));
    catalog.dynamic_vars.sort_by(|a, b| a.id.cmp(&b.id));
    catalog.events.sort_by(|a, b| a.id.cmp(&b.id));
    catalog.units = units_map.into_values().map(|(d, _)| d).collect();
    catalog.tactics = tactics_map.into_values().map(|(d, _)| d).collect();
    catalog.forts = forts_map.into_values().map(|(d, _)| d).collect();
    catalog.units.sort_by(|a, b| a.id.cmp(&b.id));
    catalog.tactics.sort_by(|a, b| a.id.cmp(&b.id));
    catalog.forts.sort_by(|a, b| a.id.cmp(&b.id));

    for (i, c) in catalog.countries.iter().enumerate() {
        catalog.country_index.insert(c.id.clone(), i as u16);
    }
    for (i, g) in catalog.goods.iter().enumerate() {
        catalog.good_index.insert(g.id.clone(), i as u16);
    }
    for (i, p) in catalog.pop_types.iter().enumerate() {
        catalog.pop_type_index.insert(p.id.clone(), i as u16);
    }
    for (i, m) in catalog.modifiers.iter().enumerate() {
        catalog.modifier_index.insert(m.id.clone(), i as u16);
    }
    for (i, m) in catalog.mechanics.iter().enumerate() {
        catalog.mechanic_index.insert(m.id.clone(), i as u16);
    }
    for (i, b) in catalog.buildings.iter().enumerate() {
        catalog.building_index.insert(b.id.clone(), i as u16);
    }
    for (i, v) in catalog.dynamic_vars.iter().enumerate() {
        catalog.dynamic_var_index.insert(v.id.clone(), i as u32);
    }
    for (i, e) in catalog.events.iter().enumerate() {
        catalog.event_index.insert(e.id.clone(), i as u16);
    }
    for (i, u) in catalog.units.iter().enumerate() {
        catalog.unit_index.insert(u.id.clone(), i as u16);
    }
    for (i, t) in catalog.tactics.iter().enumerate() {
        catalog.tactic_index.insert(t.id.clone(), i as u16);
    }

    validate_map_owner_links(&mut catalog, map_opt, report);
    validate_map_rgo_links(&catalog, map_opt, report);
    validate_cross_references(&catalog, report);

    catalog.category_checksums = compute_category_checksums(&catalog);
    catalog.revision = compute_catalog_revision(&catalog.category_checksums);
    catalog
}

pub(super) fn find_field<'a>(fields: &'a [DslField], key: &str) -> Option<&'a DslField> {
    fields.iter().find(|f| f.key == key)
}

pub(super) fn get_string(fields: &[DslField], key: &str) -> Option<String> {
    match &find_field(fields, key)?.value {
        DslValue::String(s) => Some(s.clone()),
        _ => None,
    }
}

pub(super) fn get_bool(fields: &[DslField], key: &str) -> Option<bool> {
    match find_field(fields, key)?.value {
        DslValue::Bool(b) => Some(b),
        _ => None,
    }
}

pub(super) fn get_int(fields: &[DslField], key: &str) -> Option<i64> {
    match find_field(fields, key)?.value {
        DslValue::Int(i) => Some(i),
        _ => None,
    }
}

pub(super) fn get_fixed(fields: &[DslField], key: &str) -> Option<Fixed64> {
    value_as_fixed(&find_field(fields, key)?.value).ok()
}

pub(super) fn get_color_rgb(fields: &[DslField], key: &str) -> Option<[u8; 3]> {
    let DslValue::List(items) = &find_field(fields, key)?.value else {
        return None;
    };
    if items.len() != 3 {
        return None;
    }
    let mut rgb = [0u8; 3];
    for (slot, item) in rgb.iter_mut().zip(items.iter()) {
        let DslValue::Int(v) = *item else {
            return None;
        };
        if !(0..=255).contains(&v) {
            return None;
        }
        *slot = v as u8;
    }
    Some(rgb)
}

pub(super) fn get_string_list(fields: &[DslField], key: &str) -> Vec<String> {
    let Some(DslValue::List(items)) = find_field(fields, key).map(|f| &f.value) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|v| match v {
            DslValue::String(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

pub(super) fn get_fixed_map(fields: &[DslField], key: &str) -> BTreeMap<String, Fixed64> {
    let mut map = BTreeMap::new();
    let Some(DslValue::Block(entries)) = find_field(fields, key).map(|f| &f.value) else {
        return map;
    };
    for e in entries {
        if let Ok(val) = value_as_fixed(&e.value) {
            map.insert(e.key.clone(), val);
        }
    }
    map
}
