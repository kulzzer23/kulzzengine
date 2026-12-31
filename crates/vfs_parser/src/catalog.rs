//! Типизированный каталог контента `CompiledCatalog`, `CatalogRevision` и перекрёстная валидация.
//!
//! Строго детерминирован (`BTreeMap`/`BTreeSet`, отсортированные `Vec`) и Zero-Panic.

use crate::diagnostics::DiagnosticReport;
use crate::dsl::{DslDecl, DslField, DslValue, Span, parse_dsl_document};
use crate::map_data::LoadedMap;
use crate::schema::{EntityKind, SchemaRegistry, value_as_fixed};
use crate::vfs::VfsRoot;
use core_sim::Fixed64;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use xxhash_rust::xxh3::Xxh3;

/// Битовая маска изменённых категорий каталога для будущего Канала B.
pub struct CatalogChanged;

impl CatalogChanged {
    pub const NONE: u32 = 0;
    pub const DEFINES: u32 = 1 << 0;
    pub const COUNTRIES: u32 = 1 << 1;
    pub const GOODS: u32 = 1 << 2;
    pub const POP_TYPES: u32 = 1 << 3;
    pub const MODIFIERS: u32 = 1 << 4;
    pub const MECHANICS: u32 = 1 << 5;
    pub const BUILDINGS: u32 = 1 << 6;

    pub fn diff(prev: &CategoryChecksums, next: &CategoryChecksums) -> u32 {
        let mut mask = Self::NONE;
        if prev.defines != next.defines {
            mask |= Self::DEFINES;
        }
        if prev.countries != next.countries {
            mask |= Self::COUNTRIES;
        }
        if prev.goods != next.goods {
            mask |= Self::GOODS;
        }
        if prev.pop_types != next.pop_types {
            mask |= Self::POP_TYPES;
        }
        if prev.modifiers != next.modifiers {
            mask |= Self::MODIFIERS;
        }
        if prev.mechanics != next.mechanics {
            mask |= Self::MECHANICS;
        }
        if prev.buildings != next.buildings {
            mask |= Self::BUILDINGS;
        }
        mask
    }
}

/// XXH3-чексуммы по каждой категории справочников.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CategoryChecksums {
    pub defines: u64,
    pub countries: u64,
    pub goods: u64,
    pub pop_types: u64,
    pub modifiers: u64,
    pub mechanics: u64,
    pub buildings: u64,
}

/// Итоговая ревизия скомпилированного каталога (Канал B).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CatalogRevision(pub u64);

/// Глобальные параметры симуляции (`defines { ... }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DefinesDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub days_per_month: i64,
    pub default_tax_rate: Fixed64,
    pub max_tax_rate: Fixed64,
    pub starting_treasury: Fixed64,
}

impl Default for DefinesDef {
    fn default() -> Self {
        Self {
            id: "defines".to_string(),
            source_layer: "builtin".to_string(),
            source_path: String::new(),
            span: Span::default(),
            days_per_month: 30,
            default_tax_rate: Fixed64::from_raw(2_500),
            max_tax_rate: Fixed64::ONE,
            starting_treasury: Fixed64::from_int(100),
        }
    }
}

/// Описание державы (`country "<tag>" { ... }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CountryDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub map_owner_id: u16,
    pub name_ru: String,
    pub color: [u8; 3],
    pub starting_treasury: Fixed64,
    pub tax_rate: Fixed64,
}

/// Описание товара (`good "<id>" { ... }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GoodDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub name_ru: String,
    pub category: String,
    pub base_price: Fixed64,
    pub depletable: bool,
}

/// Описание типа населения (`pop_type "<id>" { ... }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PopTypeDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub name_ru: String,
    pub strata: String,
    pub color: [u8; 3],
    pub political_weight: Fixed64,
    pub literacy_base: Fixed64,
    pub tax_efficiency: Fixed64,
    pub needs: BTreeMap<String, Fixed64>,
    pub can_promote_to: Vec<String>,
    pub modifier_when_happy: Option<String>,
}

/// Описание модификатора (`modifier "<id>" { ... }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModifierDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub name_ru: String,
    pub effects: BTreeMap<String, Fixed64>,
}

/// Фильтр применимости механики.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum EnabledFor {
    All,
    Countries(Vec<String>),
}

/// Порог шкалы `Gauge`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GaugeThresholdDef {
    pub id: String,
    pub name_ru: String,
    pub min: Fixed64,
    pub max: Fixed64,
    pub modifier: Option<String>,
}

/// Декларативный эффект действия механики.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum DeclarativeEffect {
    AddTreasury { amount: Fixed64 },
    AddMechanicValue { target: String, amount: Fixed64 },
    AddModifier { modifier: String, days: i64 },
}

/// Действие/указ внутри механики `ButtonSet` или `Gauge`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MechanicActionDef {
    pub id: String,
    pub name_ru: String,
    pub cooldown_days: i64,
    pub cost: BTreeMap<String, Fixed64>,
    pub effects: Vec<DeclarativeEffect>,
}

/// Архетип шаблонной механики.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum MechanicArchetype {
    Gauge {
        min: Fixed64,
        max: Fixed64,
        initial: Fixed64,
        monthly_drift: Fixed64,
        thresholds: Vec<GaugeThresholdDef>,
        actions: Vec<MechanicActionDef>,
    },
    ButtonSet {
        actions: Vec<MechanicActionDef>,
    },
}

/// Описание шаблонной механики (`mechanic "<id>" { ... }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MechanicDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub name_ru: String,
    pub enabled_for: EnabledFor,
    pub ui_slot: String,
    pub archetype: MechanicArchetype,
}

/// Описание здания (`building "<id>" { ... }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BuildingDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub name_ru: String,
    pub category: String,
    pub build_cost_treasury: Fixed64,
    pub build_cost_goods: BTreeMap<String, Fixed64>,
    pub inputs: BTreeMap<String, Fixed64>,
    pub outputs: BTreeMap<String, Fixed64>,
    pub upkeep_treasury: Fixed64,
    pub max_level: i64,
}

/// Подготовленные стартовые массивы стран, индексированные по `owner_id` (`0` = нейтраль/море).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogCountryInit {
    pub country_count: usize,
    pub names_ru: Vec<String>,
    pub colors: Vec<[u8; 3]>,
    pub starting_treasuries: Vec<Fixed64>,
    pub tax_rates: Vec<Fixed64>,
}

/// Полный скомпилированный каталог контента с детерминированными индексами и ревизией.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CompiledCatalog {
    pub defines: DefinesDef,
    pub countries: Vec<CountryDef>,
    pub goods: Vec<GoodDef>,
    pub pop_types: Vec<PopTypeDef>,
    pub modifiers: Vec<ModifierDef>,
    pub mechanics: Vec<MechanicDef>,
    pub buildings: Vec<BuildingDef>,
    pub country_index: BTreeMap<String, u16>,
    pub good_index: BTreeMap<String, u16>,
    pub pop_type_index: BTreeMap<String, u16>,
    pub modifier_index: BTreeMap<String, u16>,
    pub mechanic_index: BTreeMap<String, u16>,
    pub building_index: BTreeMap<String, u16>,
    pub country_by_map_owner: BTreeMap<u16, u16>,
    pub category_checksums: CategoryChecksums,
    pub revision: CatalogRevision,
}

impl CompiledCatalog {
    /// Возвращает определение державы по `map_owner_id` из `definitions.toml`.
    pub fn country_by_owner_id(&self, map_owner_id: u16) -> Option<&CountryDef> {
        let &idx = self.country_by_map_owner.get(&map_owner_id)?;
        self.countries.get(idx as usize)
    }

    /// Возвращает количество сущностей во всех категориях (кроме синглтона `defines`).
    pub fn total_entities(&self) -> usize {
        self.countries.len()
            + self.goods.len()
            + self.pop_types.len()
            + self.modifiers.len()
            + self.mechanics.len()
            + self.buildings.len()
    }

    /// Возвращает минимальный неиспользованный `map_owner_id >= 1`
    /// с учётом всех стран каталога и (опционально) провинций карты.
    pub fn next_free_map_owner_id(&self, loaded_map: Option<&LoadedMap>) -> u16 {
        let mut used: BTreeSet<u16> = BTreeSet::new();
        for c in &self.countries {
            if c.map_owner_id >= 1 {
                used.insert(c.map_owner_id);
            }
        }
        if let Some(map) = loaded_map {
            for p in &map.definitions {
                if p.owner_id >= 1 {
                    used.insert(p.owner_id);
                }
            }
        }
        let mut candidate: u16 = 1;
        while used.contains(&candidate) {
            if candidate == u16::MAX {
                break;
            }
            candidate += 1;
        }
        candidate
    }

    /// Строит плотные стартовые массивы держав (`0..=max_owner`) для `render_client`/`sim_observer`.
    pub fn to_country_init_arrays(&self, loaded_map: &LoadedMap) -> CatalogCountryInit {
        let mut max_owner: u16 = 0;
        for p in &loaded_map.definitions {
            if p.owner_id > max_owner {
                max_owner = p.owner_id;
            }
        }
        for c in &self.countries {
            if c.map_owner_id > max_owner {
                max_owner = c.map_owner_id;
            }
        }
        let country_count = (max_owner as usize) + 1;
        let mut names_ru = vec!["Нейтраль / Море".to_string(); country_count];
        let mut colors = vec![[115, 115, 115]; country_count];
        let mut starting_treasuries = vec![Fixed64::ZERO; country_count];
        let mut tax_rates = vec![self.defines.default_tax_rate; country_count];

        for c in &self.countries {
            let idx = c.map_owner_id as usize;
            if idx < country_count {
                names_ru[idx] = c.name_ru.clone();
                colors[idx] = c.color;
                starting_treasuries[idx] = c.starting_treasury;
                tax_rates[idx] = c.tax_rate;
            }
        }

        CatalogCountryInit {
            country_count,
            names_ru,
            colors,
            starting_treasuries,
            tax_rates,
        }
    }
}

struct ResolvedEntry {
    decl: DslDecl,
    layer: String,
    layer_rank: usize,
    rel_path: String,
    physical_path: PathBuf,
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

    for entry in base_entries {
        if !entry.rel_path.ends_with(".dsl") {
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

    for (raw_rel, change) in overlay {
        let Some(norm_rel) = crate::vfs::normalize_rel_path(raw_rel) else {
            continue;
        };
        if !norm_rel.starts_with("common/") || !norm_rel.ends_with(".dsl") {
            continue;
        }
        match change {
            None => {
                resolved_files.remove(&norm_rel);
            }
            Some(content) => {
                let (phys, layer) = match resolved_files.get(&norm_rel) {
                    Some((_, p, l, _)) => (p.clone(), l.clone()),
                    None => (
                        vfs.project_root
                            .join(&vfs.manifest.paths.base_game)
                            .join(&norm_rel),
                        "base".to_string(),
                    ),
                };
                resolved_files.insert(norm_rel.clone(), (norm_rel, phys, layer, Some(content.clone())));
            }
        }
    }

    let mut resolved: BTreeMap<(EntityKind, String), ResolvedEntry> = BTreeMap::new();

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

    let mut catalog = CompiledCatalog::default();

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

    validate_map_owner_links(&mut catalog, map_opt, report);
    validate_map_rgo_links(&catalog, map_opt, report);
    validate_cross_references(&catalog, report);

    catalog.category_checksums = compute_category_checksums(&catalog);
    catalog.revision = compute_catalog_revision(&catalog.category_checksums);
    catalog
}

fn find_field<'a>(fields: &'a [DslField], key: &str) -> Option<&'a DslField> {
    fields.iter().find(|f| f.key == key)
}

fn get_string(fields: &[DslField], key: &str) -> Option<String> {
    match &find_field(fields, key)?.value {
        DslValue::String(s) => Some(s.clone()),
        _ => None,
    }
}

fn get_bool(fields: &[DslField], key: &str) -> Option<bool> {
    match find_field(fields, key)?.value {
        DslValue::Bool(b) => Some(b),
        _ => None,
    }
}

fn get_int(fields: &[DslField], key: &str) -> Option<i64> {
    match find_field(fields, key)?.value {
        DslValue::Int(i) => Some(i),
        _ => None,
    }
}

fn get_fixed(fields: &[DslField], key: &str) -> Option<Fixed64> {
    value_as_fixed(&find_field(fields, key)?.value).ok()
}

fn get_color_rgb(fields: &[DslField], key: &str) -> Option<[u8; 3]> {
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

fn get_string_list(fields: &[DslField], key: &str) -> Vec<String> {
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

fn get_fixed_map(fields: &[DslField], key: &str) -> BTreeMap<String, Fixed64> {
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

fn build_defines(
    item: &ResolvedEntry,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Option<DefinesDef> {
    let f = &item.decl.fields;
    let days_per_month = get_int(f, "days_per_month")?;
    let default_tax_rate = get_fixed(f, "default_tax_rate")?;
    let max_tax_rate = get_fixed(f, "max_tax_rate")?;
    let starting_treasury = get_fixed(f, "starting_treasury")?;

    if default_tax_rate.raw() > max_tax_rate.raw() {
        report.push_error_at(
            "DSL_VALUE_OUT_OF_RANGE",
            "defines.default_tax_rate не может превышать max_tax_rate",
            path.map(Path::to_path_buf),
            Some(item.decl.span.line),
            Some(item.decl.span.column),
            Some("Уменьшите default_tax_rate или увеличьте max_tax_rate.".to_string()),
        );
    }

    Some(DefinesDef {
        id: "defines".to_string(),
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        days_per_month,
        default_tax_rate,
        max_tax_rate,
        starting_treasury,
    })
}

fn build_country(
    id: String,
    item: &ResolvedEntry,
    _path: Option<&Path>,
    _report: &mut DiagnosticReport,
) -> Option<CountryDef> {
    let f = &item.decl.fields;
    let map_owner_id_i64 = get_int(f, "map_owner_id")?;
    let map_owner_id = u16::try_from(map_owner_id_i64).ok()?;
    let name_ru = get_string(f, "name_ru")?;
    let color = get_color_rgb(f, "color")?;
    let starting_treasury = get_fixed(f, "starting_treasury")?;
    let tax_rate = get_fixed(f, "tax_rate")?;

    Some(CountryDef {
        id,
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        map_owner_id,
        name_ru,
        color,
        starting_treasury,
        tax_rate,
    })
}

fn build_good(
    id: String,
    item: &ResolvedEntry,
    _path: Option<&Path>,
    _report: &mut DiagnosticReport,
) -> Option<GoodDef> {
    let f = &item.decl.fields;
    Some(GoodDef {
        id,
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        name_ru: get_string(f, "name_ru")?,
        category: get_string(f, "category")?,
        base_price: get_fixed(f, "base_price")?,
        depletable: get_bool(f, "depletable").unwrap_or(false),
    })
}

fn build_pop_type(
    id: String,
    item: &ResolvedEntry,
    _path: Option<&Path>,
    _report: &mut DiagnosticReport,
) -> Option<PopTypeDef> {
    let f = &item.decl.fields;
    Some(PopTypeDef {
        id,
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        name_ru: get_string(f, "name_ru")?,
        strata: get_string(f, "strata")?,
        color: get_color_rgb(f, "color")?,
        political_weight: get_fixed(f, "political_weight")?,
        literacy_base: get_fixed(f, "literacy_base")?,
        tax_efficiency: get_fixed(f, "tax_efficiency")?,
        needs: get_fixed_map(f, "needs"),
        can_promote_to: get_string_list(f, "can_promote_to"),
        modifier_when_happy: get_string(f, "modifier_when_happy"),
    })
}

fn build_modifier(
    id: String,
    item: &ResolvedEntry,
    _path: Option<&Path>,
    _report: &mut DiagnosticReport,
) -> Option<ModifierDef> {
    let f = &item.decl.fields;
    Some(ModifierDef {
        id,
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        name_ru: get_string(f, "name_ru")?,
        effects: get_fixed_map(f, "effects"),
    })
}

fn build_mechanic(
    id: String,
    item: &ResolvedEntry,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Option<MechanicDef> {
    let f = &item.decl.fields;
    let archetype_str = get_string(f, "archetype")?;
    let name_ru = get_string(f, "name_ru")?;
    let ui_slot = get_string(f, "ui_slot")?;
    let path_buf = path.map(Path::to_path_buf);

    let enabled_for = match find_field(f, "enabled_for").map(|fld| &fld.value) {
        Some(DslValue::String(s)) if s == "all" => EnabledFor::All,
        Some(DslValue::List(_)) => EnabledFor::Countries(get_string_list(f, "enabled_for")),
        _ => return None,
    };

    let actions = parse_actions(f, &id, path, report);

    let archetype = match archetype_str.as_str() {
        "gauge" => {
            let min = get_fixed(f, "min");
            let max = get_fixed(f, "max");
            let initial = get_fixed(f, "initial");
            let monthly_drift = get_fixed(f, "monthly_drift").unwrap_or(Fixed64::ZERO);

            let (Some(min), Some(max), Some(initial)) = (min, max, initial) else {
                report.push_error_at(
                    "DSL_MISSING_REQUIRED",
                    format!(
                        "Механика gauge '{}' требует поля min, max и initial",
                        id
                    ),
                    path_buf,
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    Some("Задайте min = 0.0, max = 100.0, initial = 50.0.".to_string()),
                );
                return None;
            };

            if min.raw() >= max.raw() {
                report.push_error_at(
                    "DSL_VALUE_OUT_OF_RANGE",
                    format!("В gauge '{}' должно выполняться min < max", id),
                    path_buf.clone(),
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    Some("Сделайте значение max строго больше min.".to_string()),
                );
            }
            if initial.raw() < min.raw() || initial.raw() > max.raw() {
                report.push_error_at(
                    "DSL_VALUE_OUT_OF_RANGE",
                    format!("В gauge '{}' initial выходит за диапазон [min..=max]", id),
                    path_buf.clone(),
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    Some("Задайте initial внутри границ шкалы.".to_string()),
                );
            }

            let thresholds = parse_thresholds(f, &id, min, max, path, report);
            MechanicArchetype::Gauge {
                min,
                max,
                initial,
                monthly_drift,
                thresholds,
                actions,
            }
        }
        "button_set" => MechanicArchetype::ButtonSet { actions },
        _ => return None,
    };

    Some(MechanicDef {
        id,
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        name_ru,
        enabled_for,
        ui_slot,
        archetype,
    })
}

fn parse_thresholds(
    fields: &[DslField],
    mech_id: &str,
    gauge_min: Fixed64,
    gauge_max: Fixed64,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Vec<GaugeThresholdDef> {
    let mut thresholds = Vec::new();
    let Some(tf) = find_field(fields, "thresholds") else {
        return thresholds;
    };
    let blocks: Vec<(&[DslField], Span)> = match &tf.value {
        DslValue::List(items) => items
            .iter()
            .filter_map(|v| match v {
                DslValue::Block(b) => Some((b.as_slice(), tf.span)),
                _ => None,
            })
            .collect(),
        DslValue::Block(b) => vec![(b.as_slice(), tf.span)],
        _ => return thresholds,
    };

    let path_buf = path.map(Path::to_path_buf);
    for (b, span) in blocks {
        let Some(id) = get_string(b, "id") else {
            report.push_error_at(
                "DSL_MISSING_REQUIRED",
                format!("Порог в механике '{}' требует строковое поле 'id'", mech_id),
                path_buf.clone(),
                Some(span.line),
                Some(span.column),
                Some("Добавьте id = \"low\".".to_string()),
            );
            continue;
        };
        let name_ru = get_string(b, "name_ru").unwrap_or_else(|| id.clone());
        let (Some(min), Some(max)) = (get_fixed(b, "min"), get_fixed(b, "max")) else {
            report.push_error_at(
                "DSL_MISSING_REQUIRED",
                format!(
                    "Порог '{}' в механике '{}' требует поля min и max",
                    id, mech_id
                ),
                path_buf.clone(),
                Some(span.line),
                Some(span.column),
                Some("Укажите границы порога, например min = 0.0 и max = 25.0.".to_string()),
            );
            continue;
        };
        if min.raw() > max.raw() || min.raw() < gauge_min.raw() || max.raw() > gauge_max.raw() {
            report.push_error_at(
                "DSL_VALUE_OUT_OF_RANGE",
                format!(
                    "Порог '{}' в механике '{}' выходит за пределы шкалы [min..=max] или min > max",
                    id, mech_id
                ),
                path_buf.clone(),
                Some(span.line),
                Some(span.column),
                Some("Границы порога должны лежать внутри диапазона шкалы.".to_string()),
            );
        }
        thresholds.push(GaugeThresholdDef {
            id,
            name_ru,
            min,
            max,
            modifier: get_string(b, "modifier"),
        });
    }

    // Проверка пересечений диапазонов порогов (замкнутые интервалы [min, max]).
    let mut sorted_idx: Vec<usize> = (0..thresholds.len()).collect();
    sorted_idx.sort_by_key(|&i| (thresholds[i].min, thresholds[i].max, thresholds[i].id.clone()));
    for pair in sorted_idx.windows(2) {
        let a = &thresholds[pair[0]];
        let b = &thresholds[pair[1]];
        if a.max.raw() >= b.min.raw() {
            report.push_error_at(
                "DSL_THRESHOLD_OVERLAP",
                format!(
                    "Пороги '{}' и '{}' в механике '{}' пересекаются",
                    a.id, b.id, mech_id
                ),
                path_buf.clone(),
                Some(tf.span.line),
                Some(tf.span.column),
                Some("Разделите границы порогов без пересечения (например, 0..25 и 26..74)."
                    .to_string()),
            );
        }
    }

    thresholds
}

fn parse_actions(
    fields: &[DslField],
    mech_id: &str,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Vec<MechanicActionDef> {
    let mut actions = Vec::new();
    let Some(af) = find_field(fields, "actions") else {
        return actions;
    };
    let blocks: Vec<&[DslField]> = match &af.value {
        DslValue::List(items) => items
            .iter()
            .filter_map(|v| match v {
                DslValue::Block(b) => Some(b.as_slice()),
                _ => None,
            })
            .collect(),
        DslValue::Block(b) => vec![b.as_slice()],
        _ => return actions,
    };

    let path_buf = path.map(Path::to_path_buf);
    for b in blocks {
        let Some(id) = get_string(b, "id") else {
            report.push_error_at(
                "DSL_MISSING_REQUIRED",
                format!("Действие в механике '{}' требует строковое поле 'id'", mech_id),
                path_buf.clone(),
                Some(af.span.line),
                Some(af.span.column),
                Some("Добавьте id = \"decree_1\".".to_string()),
            );
            continue;
        };
        let name_ru = get_string(b, "name_ru").unwrap_or_else(|| id.clone());
        let cooldown_days = get_int(b, "cooldown_days").unwrap_or(0);
        if cooldown_days < 0 {
            report.push_error_at(
                "DSL_VALUE_OUT_OF_RANGE",
                format!(
                    "cooldown_days действия '{}' в механике '{}' должен быть >= 0",
                    id, mech_id
                ),
                path_buf.clone(),
                Some(af.span.line),
                Some(af.span.column),
                Some("Укажите неотрицательное число дней перезарядки.".to_string()),
            );
        }
        let cost = get_fixed_map(b, "cost");
        let effects = parse_effects(b, mech_id, &id, path, report);
        actions.push(MechanicActionDef {
            id,
            name_ru,
            cooldown_days,
            cost,
            effects,
        });
    }

    actions
}

fn parse_effects(
    action_fields: &[DslField],
    mech_id: &str,
    action_id: &str,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Vec<DeclarativeEffect> {
    let mut effects = Vec::new();
    let Some(ef) = find_field(action_fields, "effects") else {
        return effects;
    };
    let DslValue::List(items) = &ef.value else {
        return effects;
    };
    let path_buf = path.map(Path::to_path_buf);

    for item in items {
        let DslValue::Block(entries) = item else {
            continue;
        };
        for entry in entries {
            let DslValue::Block(params) = &entry.value else {
                report.push_error_at(
                    "DSL_TYPE_MISMATCH",
                    format!(
                        "Эффект '{}' в действии '{}.{}' должен быть блоком {{ ... }}",
                        entry.key, mech_id, action_id
                    ),
                    path_buf.clone(),
                    Some(entry.span.line),
                    Some(entry.span.column),
                    Some("Используйте формат add_treasury = { amount = 10.0 }.".to_string()),
                );
                continue;
            };
            match entry.key.as_str() {
                "add_treasury" => {
                    if let Some(amount) = get_fixed(params, "amount") {
                        effects.push(DeclarativeEffect::AddTreasury { amount });
                    } else {
                        report.push_error_at(
                            "DSL_MISSING_REQUIRED",
                            format!(
                                "Эффект add_treasury в '{}.{}' требует поле 'amount'",
                                mech_id, action_id
                            ),
                            path_buf.clone(),
                            Some(entry.span.line),
                            Some(entry.span.column),
                            Some("Добавьте amount = 25.0.".to_string()),
                        );
                    }
                }
                "add_mechanic_value" => {
                    let target = get_string(params, "target");
                    let amount = get_fixed(params, "amount");
                    if let (Some(target), Some(amount)) = (target, amount) {
                        effects.push(DeclarativeEffect::AddMechanicValue { target, amount });
                    } else {
                        report.push_error_at(
                            "DSL_MISSING_REQUIRED",
                            format!(
                                "Эффект add_mechanic_value в '{}.{}' требует 'target' и 'amount'",
                                mech_id, action_id
                            ),
                            path_buf.clone(),
                            Some(entry.span.line),
                            Some(entry.span.column),
                            Some("Добавьте target = \"stability_gauge\" и amount = 10.0."
                                .to_string()),
                        );
                    }
                }
                "add_modifier" => {
                    let modifier = get_string(params, "modifier");
                    let days = get_int(params, "days");
                    if let (Some(modifier), Some(days)) = (modifier, days) {
                        if days < 1 {
                            report.push_error_at(
                                "DSL_VALUE_OUT_OF_RANGE",
                                format!(
                                    "Эффект add_modifier в '{}.{}' требует days >= 1",
                                    mech_id, action_id
                                ),
                                path_buf.clone(),
                                Some(entry.span.line),
                                Some(entry.span.column),
                                Some("Укажите длительность >= 1 дня.".to_string()),
                            );
                        } else {
                            effects.push(DeclarativeEffect::AddModifier { modifier, days });
                        }
                    } else {
                        report.push_error_at(
                            "DSL_MISSING_REQUIRED",
                            format!(
                                "Эффект add_modifier в '{}.{}' требует 'modifier' и 'days'",
                                mech_id, action_id
                            ),
                            path_buf.clone(),
                            Some(entry.span.line),
                            Some(entry.span.column),
                            Some("Добавьте modifier = \"mod_productivity\" и days = 180."
                                .to_string()),
                        );
                    }
                }
                other => {
                    report.push_error_at(
                        "DSL_UNKNOWN_EFFECT",
                        format!(
                            "Неизвестный эффект '{}' в '{}.{}'",
                            other, mech_id, action_id
                        ),
                        path_buf.clone(),
                        Some(entry.span.line),
                        Some(entry.span.column),
                        Some("Допустимы: add_treasury, add_mechanic_value, add_modifier."
                            .to_string()),
                    );
                }
            }
        }
    }

    effects
}

fn validate_map_owner_links(
    catalog: &mut CompiledCatalog,
    map_opt: Option<&LoadedMap>,
    report: &mut DiagnosticReport,
) {
    let mut owner_to_idx: BTreeMap<u16, u16> = BTreeMap::new();
    for (idx, country) in catalog.countries.iter().enumerate() {
        if let Some(&prev_idx) = owner_to_idx.get(&country.map_owner_id) {
            let prev_id = catalog
                .countries
                .get(prev_idx as usize)
                .map(|c| c.id.as_str())
                .unwrap_or("?");
            report.push_error_at(
                "MAP_COUNTRY_LINK_MISMATCH",
                format!(
                    "Коллизия map_owner_id = {} между странами '{}' и '{}'",
                    country.map_owner_id, prev_id, country.id
                ),
                Some(PathBuf::from(&country.source_path)),
                Some(country.span.line),
                Some(country.span.column),
                Some("У каждой державы должен быть уникальный map_owner_id.".to_string()),
            );
        } else {
            owner_to_idx.insert(country.map_owner_id, idx as u16);
        }
    }
    catalog.country_by_map_owner = owner_to_idx;

    let Some(loaded_map) = map_opt else {
        return;
    };

    let mut map_owners: BTreeSet<u16> = BTreeSet::new();
    for p in &loaded_map.definitions {
        if !p.is_sea && p.owner_id != 0 {
            map_owners.insert(p.owner_id);
        }
    }

    for owner_id in &map_owners {
        if !catalog.country_by_map_owner.contains_key(owner_id) {
            report.push_error_at(
                "MAP_COUNTRY_LINK_MISMATCH",
                format!(
                    "На карте используется owner_id = {}, но ни одна country не объявляет map_owner_id = {}",
                    owner_id, owner_id
                ),
                None,
                None,
                None,
                Some("Добавьте country \"...\" с этим map_owner_id в common/countries/."
                    .to_string()),
            );
        }
    }

    // Страны без единой провинции допустимы (выделяемые, будущие теги или созданные до покраса).
    for country in &catalog.countries {
        if !map_owners.contains(&country.map_owner_id) {
            report.push_info_at(
                "MAP_COUNTRY_ZERO_PROVINCES",
                format!(
                    "Держава '{}' (map_owner_id = {}) пока не владеет ни одной провинцией",
                    country.id, country.map_owner_id
                ),
                Some(PathBuf::from(&country.source_path)),
                Some(country.span.line),
                Some(country.span.column),
                Some("Выдайте провинции через кисть Map Painter или оставьте как выделяемую державу."
                    .to_string()),
            );
        }
    }
}

fn validate_cross_references(catalog: &CompiledCatalog, report: &mut DiagnosticReport) {
    for pop in &catalog.pop_types {
        let path = Some(PathBuf::from(&pop.source_path));
        for good_id in pop.needs.keys() {
            if !catalog.good_index.contains_key(good_id) {
                report.push_error_at(
                    "DSL_BROKEN_REF",
                    format!(
                        "pop_type '{}': потребность ссылается на неизвестный товар '{}'",
                        pop.id, good_id
                    ),
                    path.clone(),
                    Some(pop.span.line),
                    Some(pop.span.column),
                    Some("Проверьте ID товара в common/goods/.".to_string()),
                );
            }
        }
        for target_pop in &pop.can_promote_to {
            if target_pop == &pop.id {
                report.push_warning_at(
                    "DSL_SELF_PROMOTION",
                    format!(
                        "pop_type '{}' ссылается сам на себя в can_promote_to",
                        pop.id
                    ),
                    path.clone(),
                    Some(pop.span.line),
                    Some(pop.span.column),
                    Some("Уберите циклический переход на самого себя.".to_string()),
                );
            } else if !catalog.pop_type_index.contains_key(target_pop) {
                report.push_error_at(
                    "DSL_BROKEN_REF",
                    format!(
                        "pop_type '{}': can_promote_to ссылается на неизвестный pop_type '{}'",
                        pop.id, target_pop
                    ),
                    path.clone(),
                    Some(pop.span.line),
                    Some(pop.span.column),
                    Some("Проверьте ID типа населения в common/pop_types/.".to_string()),
                );
            }
        }
        if let Some(mod_id) = &pop.modifier_when_happy
            && !catalog.modifier_index.contains_key(mod_id)
        {
            report.push_error_at(
                "DSL_BROKEN_REF",
                format!(
                    "pop_type '{}': modifier_when_happy ссылается на неизвестный модификатор '{}'",
                    pop.id, mod_id
                ),
                path.clone(),
                Some(pop.span.line),
                Some(pop.span.column),
                Some("Проверьте ID модификатора в common/modifiers/.".to_string()),
            );
        }
    }

    for mech in &catalog.mechanics {
        let path = Some(PathBuf::from(&mech.source_path));
        if let EnabledFor::Countries(tags) = &mech.enabled_for {
            for tag in tags {
                if !catalog.country_index.contains_key(tag) {
                    report.push_error_at(
                        "DSL_BROKEN_REF",
                        format!(
                            "mechanic '{}': enabled_for ссылается на неизвестную страну '{}'",
                            mech.id, tag
                        ),
                        path.clone(),
                        Some(mech.span.line),
                        Some(mech.span.column),
                        Some("Используйте \"all\" или существующие теги стран из common/countries/."
                            .to_string()),
                    );
                }
            }
        }

        let actions = match &mech.archetype {
            MechanicArchetype::Gauge {
                thresholds,
                actions,
                ..
            } => {
                for thr in thresholds {
                    if let Some(mod_id) = &thr.modifier
                        && !catalog.modifier_index.contains_key(mod_id)
                    {
                        report.push_error_at(
                            "DSL_BROKEN_REF",
                            format!(
                                "mechanic '{}', threshold '{}': неизвестный модификатор '{}'",
                                mech.id, thr.id, mod_id
                            ),
                            path.clone(),
                            Some(mech.span.line),
                            Some(mech.span.column),
                            Some("Проверьте ID модификатора в common/modifiers/.".to_string()),
                        );
                    }
                }
                actions
            }
            MechanicArchetype::ButtonSet { actions } => actions,
        };

        for act in actions {
            for cost_key in act.cost.keys() {
                if cost_key != "treasury" && !catalog.good_index.contains_key(cost_key) {
                    report.push_error_at(
                        "DSL_BROKEN_REF",
                        format!(
                            "mechanic '{}.{}': cost ссылается на неизвестный ресурс '{}'",
                            mech.id, act.id, cost_key
                        ),
                        path.clone(),
                        Some(mech.span.line),
                        Some(mech.span.column),
                        Some("Допустим builtin 'treasury' или существующий товар из common/goods/."
                            .to_string()),
                    );
                }
            }

            for eff in &act.effects {
                match eff {
                    DeclarativeEffect::AddTreasury { .. } => {}
                    DeclarativeEffect::AddMechanicValue { target, .. } => {
                        match catalog.mechanic_index.get(target) {
                            Some(&idx) => {
                                if let Some(target_mech) = catalog.mechanics.get(idx as usize)
                                    && !matches!(
                                        target_mech.archetype,
                                        MechanicArchetype::Gauge { .. }
                                    )
                                {
                                    report.push_error_at(
                                        "DSL_BROKEN_REF",
                                        format!(
                                            "mechanic '{}.{}': add_mechanic_value требует gauge, но '{}' не является gauge",
                                            mech.id, act.id, target
                                        ),
                                        path.clone(),
                                        Some(mech.span.line),
                                        Some(mech.span.column),
                                        Some("Укажите механику с archetype = \"gauge\"."
                                            .to_string()),
                                    );
                                }
                            }
                            None => {
                                report.push_error_at(
                                    "DSL_BROKEN_REF",
                                    format!(
                                        "mechanic '{}.{}': add_mechanic_value ссылается на неизвестную механику '{}'",
                                        mech.id, act.id, target
                                    ),
                                    path.clone(),
                                    Some(mech.span.line),
                                    Some(mech.span.column),
                                    Some("Проверьте ID механики в common/mechanics/.".to_string()),
                                );
                            }
                        }
                    }
                    DeclarativeEffect::AddModifier { modifier, .. } => {
                        if !catalog.modifier_index.contains_key(modifier) {
                            report.push_error_at(
                                "DSL_BROKEN_REF",
                                format!(
                                    "mechanic '{}.{}': add_modifier ссылается на неизвестный модификатор '{}'",
                                    mech.id, act.id, modifier
                                ),
                                path.clone(),
                                Some(mech.span.line),
                                Some(mech.span.column),
                                Some("Проверьте ID модификатора в common/modifiers/.".to_string()),
                            );
                        }
                    }
                }
            }
        }
    }

    for bld in &catalog.buildings {
        let path = Some(PathBuf::from(&bld.source_path));
        for (field_name, map) in [
            ("build_cost_goods", &bld.build_cost_goods),
            ("inputs", &bld.inputs),
            ("outputs", &bld.outputs),
        ] {
            for good_key in map.keys() {
                if !catalog.good_index.contains_key(good_key) {
                    report.push_error_at(
                        "DSL_BROKEN_REF",
                        format!(
                            "building '{}': {} ссылается на неизвестный товар '{}'",
                            bld.id, field_name, good_key
                        ),
                        path.clone(),
                        Some(bld.span.line),
                        Some(bld.span.column),
                        Some("Проверьте ID товара в common/goods/.".to_string()),
                    );
                }
            }
        }
    }
}

fn build_building(
    id: String,
    entry: &ResolvedEntry,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Option<BuildingDef> {
    let fields = &entry.decl.fields;
    let path_buf = path.map(Path::to_path_buf);
    let name_ru = get_string(fields, "name_ru").unwrap_or_else(|| id.clone());
    let category = get_string(fields, "category").unwrap_or_else(|| "extraction".to_string());
    let build_cost_treasury = get_fixed(fields, "build_cost_treasury")
        .unwrap_or(Fixed64::from_int(20));
    let build_cost_goods = get_fixed_map(fields, "build_cost_goods");
    let inputs = get_fixed_map(fields, "inputs");
    let outputs = get_fixed_map(fields, "outputs");
    let upkeep_treasury = get_fixed(fields, "upkeep_treasury").unwrap_or(Fixed64::ZERO);
    let max_level = get_int(fields, "max_level").unwrap_or(5);

    if build_cost_treasury.raw() < 0 {
        report.push_error_at(
            "DSL_VALUE_RANGE",
            format!(
                "building '{}': build_cost_treasury не может быть отрицательным",
                id
            ),
            path_buf.clone(),
            Some(entry.decl.span.line),
            Some(entry.decl.span.column),
            None,
        );
    }
    if upkeep_treasury.raw() < 0 {
        report.push_error_at(
            "DSL_VALUE_RANGE",
            format!(
                "building '{}': upkeep_treasury не может быть отрицательным",
                id
            ),
            path_buf.clone(),
            Some(entry.decl.span.line),
            Some(entry.decl.span.column),
            None,
        );
    }
    if !(1..=50).contains(&max_level) {
        report.push_error_at(
            "DSL_VALUE_RANGE",
            format!(
                "building '{}': max_level={} вне диапазона 1..=50",
                id, max_level
            ),
            path_buf,
            Some(entry.decl.span.line),
            Some(entry.decl.span.column),
            None,
        );
    }

    Some(BuildingDef {
        id,
        source_layer: entry.layer.clone(),
        source_path: entry.rel_path.clone(),
        span: entry.decl.span,
        name_ru,
        category,
        build_cost_treasury: Fixed64::from_raw(build_cost_treasury.raw().max(0)),
        build_cost_goods,
        inputs,
        outputs,
        upkeep_treasury: Fixed64::from_raw(upkeep_treasury.raw().max(0)),
        max_level: max_level.clamp(1, 50),
    })
}

fn validate_map_rgo_links(
    catalog: &CompiledCatalog,
    map_opt: Option<&LoadedMap>,
    report: &mut DiagnosticReport,
) {
    let Some(map) = map_opt else {
        return;
    };
    for prov in &map.definitions {
        let Some(rgo_good) = prov.rgo_good.as_deref() else {
            continue;
        };
        if prov.is_sea {
            report.push_warning(
                "MAP_SEA_RGO",
                format!(
                    "Морская провинция #{} ('{}') имеет rgo_good='{}'",
                    prov.id, prov.name, rgo_good
                ),
                None,
            );
            continue;
        }
        if !catalog.good_index.contains_key(rgo_good) {
            report.push_error(
                "MAP_BROKEN_RGO_REF",
                format!(
                    "Провинция #{} ('{}') ссылается на несуществующий товар rgo_good='{}'",
                    prov.id, prov.name, rgo_good
                ),
                None,
            );
        }
    }
}

fn hash_str(h: &mut Xxh3, s: &str) {
    h.update(&(s.len() as u64).to_le_bytes());
    h.update(s.as_bytes());
}

fn hash_fixed_map(h: &mut Xxh3, map: &BTreeMap<String, Fixed64>) {
    h.update(&(map.len() as u64).to_le_bytes());
    for (k, v) in map {
        hash_str(h, k);
        h.update(&v.raw().to_le_bytes());
    }
}

fn hash_actions(h: &mut Xxh3, actions: &[MechanicActionDef]) {
    h.update(&(actions.len() as u64).to_le_bytes());
    for a in actions {
        hash_str(h, &a.id);
        hash_str(h, &a.name_ru);
        h.update(&a.cooldown_days.to_le_bytes());
        hash_fixed_map(h, &a.cost);
        h.update(&(a.effects.len() as u64).to_le_bytes());
        for eff in &a.effects {
            match eff {
                DeclarativeEffect::AddTreasury { amount } => {
                    h.update(&[1]);
                    h.update(&amount.raw().to_le_bytes());
                }
                DeclarativeEffect::AddMechanicValue { target, amount } => {
                    h.update(&[2]);
                    hash_str(h, target);
                    h.update(&amount.raw().to_le_bytes());
                }
                DeclarativeEffect::AddModifier { modifier, days } => {
                    h.update(&[3]);
                    hash_str(h, modifier);
                    h.update(&days.to_le_bytes());
                }
            }
        }
    }
}

fn compute_category_checksums(catalog: &CompiledCatalog) -> CategoryChecksums {
    let mut h_def = Xxh3::new();
    h_def.update(&catalog.defines.days_per_month.to_le_bytes());
    h_def.update(&catalog.defines.default_tax_rate.raw().to_le_bytes());
    h_def.update(&catalog.defines.max_tax_rate.raw().to_le_bytes());
    h_def.update(&catalog.defines.starting_treasury.raw().to_le_bytes());

    let mut h_cnt = Xxh3::new();
    for c in &catalog.countries {
        hash_str(&mut h_cnt, &c.id);
        h_cnt.update(&c.map_owner_id.to_le_bytes());
        hash_str(&mut h_cnt, &c.name_ru);
        h_cnt.update(&c.color);
        h_cnt.update(&c.starting_treasury.raw().to_le_bytes());
        h_cnt.update(&c.tax_rate.raw().to_le_bytes());
    }

    let mut h_good = Xxh3::new();
    for g in &catalog.goods {
        hash_str(&mut h_good, &g.id);
        hash_str(&mut h_good, &g.name_ru);
        hash_str(&mut h_good, &g.category);
        h_good.update(&g.base_price.raw().to_le_bytes());
        h_good.update(&[u8::from(g.depletable)]);
    }

    let mut h_pop = Xxh3::new();
    for p in &catalog.pop_types {
        hash_str(&mut h_pop, &p.id);
        hash_str(&mut h_pop, &p.name_ru);
        hash_str(&mut h_pop, &p.strata);
        h_pop.update(&p.color);
        h_pop.update(&p.political_weight.raw().to_le_bytes());
        h_pop.update(&p.literacy_base.raw().to_le_bytes());
        h_pop.update(&p.tax_efficiency.raw().to_le_bytes());
        hash_fixed_map(&mut h_pop, &p.needs);
        h_pop.update(&(p.can_promote_to.len() as u64).to_le_bytes());
        for t in &p.can_promote_to {
            hash_str(&mut h_pop, t);
        }
        if let Some(m) = &p.modifier_when_happy {
            h_pop.update(&[1]);
            hash_str(&mut h_pop, m);
        } else {
            h_pop.update(&[0]);
        }
    }

    let mut h_mod = Xxh3::new();
    for m in &catalog.modifiers {
        hash_str(&mut h_mod, &m.id);
        hash_str(&mut h_mod, &m.name_ru);
        hash_fixed_map(&mut h_mod, &m.effects);
    }

    let mut h_mech = Xxh3::new();
    for m in &catalog.mechanics {
        hash_str(&mut h_mech, &m.id);
        hash_str(&mut h_mech, &m.name_ru);
        match &m.enabled_for {
            EnabledFor::All => h_mech.update(&[0]),
            EnabledFor::Countries(tags) => {
                h_mech.update(&[1]);
                for tag in tags {
                    hash_str(&mut h_mech, tag);
                }
            }
        }
        hash_str(&mut h_mech, &m.ui_slot);
        match &m.archetype {
            MechanicArchetype::Gauge {
                min,
                max,
                initial,
                monthly_drift,
                thresholds,
                actions,
            } => {
                h_mech.update(&[1]);
                h_mech.update(&min.raw().to_le_bytes());
                h_mech.update(&max.raw().to_le_bytes());
                h_mech.update(&initial.raw().to_le_bytes());
                h_mech.update(&monthly_drift.raw().to_le_bytes());
                h_mech.update(&(thresholds.len() as u64).to_le_bytes());
                for t in thresholds {
                    hash_str(&mut h_mech, &t.id);
                    hash_str(&mut h_mech, &t.name_ru);
                    h_mech.update(&t.min.raw().to_le_bytes());
                    h_mech.update(&t.max.raw().to_le_bytes());
                    if let Some(mod_id) = &t.modifier {
                        h_mech.update(&[1]);
                        hash_str(&mut h_mech, mod_id);
                    } else {
                        h_mech.update(&[0]);
                    }
                }
                hash_actions(&mut h_mech, actions);
            }
            MechanicArchetype::ButtonSet { actions } => {
                h_mech.update(&[2]);
                hash_actions(&mut h_mech, actions);
            }
        }
    }

    let mut h_bld = Xxh3::new();
    for b in &catalog.buildings {
        hash_str(&mut h_bld, &b.id);
        hash_str(&mut h_bld, &b.name_ru);
        hash_str(&mut h_bld, &b.category);
        h_bld.update(&b.build_cost_treasury.raw().to_le_bytes());
        hash_fixed_map(&mut h_bld, &b.build_cost_goods);
        hash_fixed_map(&mut h_bld, &b.inputs);
        hash_fixed_map(&mut h_bld, &b.outputs);
        h_bld.update(&b.upkeep_treasury.raw().to_le_bytes());
        h_bld.update(&b.max_level.to_le_bytes());
    }

    CategoryChecksums {
        defines: h_def.digest(),
        countries: h_cnt.digest(),
        goods: h_good.digest(),
        pop_types: h_pop.digest(),
        modifiers: h_mod.digest(),
        mechanics: h_mech.digest(),
        buildings: h_bld.digest(),
    }
}

fn compute_catalog_revision(c: &CategoryChecksums) -> CatalogRevision {
    let mut h = Xxh3::new();
    h.update(&c.defines.to_le_bytes());
    h.update(&c.countries.to_le_bytes());
    h.update(&c.goods.to_le_bytes());
    h.update(&c.pop_types.to_le_bytes());
    h.update(&c.modifiers.to_le_bytes());
    h.update(&c.mechanics.to_le_bytes());
    h.update(&c.buildings.to_le_bytes());
    CatalogRevision(h.digest())
}
