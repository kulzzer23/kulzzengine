use crate::dsl::Span;
use crate::map_data::LoadedMap;
use core_sim::Fixed64;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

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
    pub const EVENTS: u32 = 1 << 7;
    pub const DYNAMIC_VARS: u32 = 1 << 8;
    pub const UNITS: u32 = 1 << 9;
    pub const TACTICS: u32 = 1 << 10;
    pub const FORTS: u32 = 1 << 11;
    pub const MODULES: u32 = 1 << 12;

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
        if prev.events != next.events {
            mask |= Self::EVENTS;
        }
        if prev.dynamic_vars != next.dynamic_vars {
            mask |= Self::DYNAMIC_VARS;
        }
        if prev.units != next.units {
            mask |= Self::UNITS;
        }
        if prev.tactics != next.tactics {
            mask |= Self::TACTICS;
        }
        if prev.forts != next.forts {
            mask |= Self::FORTS;
        }
        if prev.modules != next.modules {
            mask |= Self::MODULES;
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
    pub events: u64,
    pub dynamic_vars: u64,
    pub units: u64,
    pub tactics: u64,
    pub forts: u64,
    pub modules: u64,
}

/// Итоговая ревизия скомпилированного каталога (Канал B).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CatalogRevision(pub u64);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModuleConfigDef {
    pub slug: String,
    pub source_path: String,
    pub values: Vec<core_sim::sdk::ConfigValue>,
}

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
    pub on_enter_event: Option<String>,
}

/// Место совета `Council`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CouncilSeatDef {
    pub id: String,
    pub name_ru: String,
    pub initial_influence: Fixed64,
    pub initial_loyalty: Fixed64,
    pub high_loyalty_modifier: Option<String>,
    pub low_loyalty_modifier: Option<String>,
    pub high_loyalty_threshold: Fixed64,
    pub low_loyalty_threshold: Fixed64,
    pub actions: Vec<MechanicActionDef>,
}

/// Фаза многофазного кризиса `Situation`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SituationPhaseDef {
    pub range: [Fixed64; 2],
    pub name_ru: String,
    pub modifier: Option<String>,
    pub on_enter_event: Option<String>,
}

/// Динамическая переменная `dynamic_vars`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DynamicVarDef {
    pub id: String,
    /// Локализованное имя для UI; если не задано в `.dsl`, совпадает с `id`.
    pub name_ru: String,
    pub scope: String,
    pub default_value: Fixed64,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
}

/// Вариант события `events/*.dsl`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EventOptionDef {
    pub id: String,
    pub label_ru: String,
    pub effects: Vec<DeclarativeEffect>,
}

/// Событие `events/*.dsl`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EventDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub title_ru: String,
    pub desc_ru: String,
    pub options: Vec<EventOptionDef>,
}

/// Декларативный эффект действия механики.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum DeclarativeEffect {
    AddTreasury {
        amount: Fixed64,
    },
    AddMechanicValue {
        target: String,
        amount: Fixed64,
    },
    AddModifier {
        modifier: String,
        days: i64,
    },
    AddVar {
        var: String,
        amount: Fixed64,
    },
    SetVar {
        var: String,
        value: Fixed64,
    },
    AddPool {
        target: String,
        amount: Fixed64,
    },
    AddSituation {
        target: String,
        amount: Fixed64,
    },
    AddCouncil {
        target: String,
        seat: Option<String>,
        influence: Fixed64,
        loyalty: Fixed64,
    },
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
    Pool {
        min: Fixed64,
        max: Fixed64,
        initial: Fixed64,
        monthly_income: Fixed64,
        actions: Vec<MechanicActionDef>,
    },
    Council {
        seats: Vec<CouncilSeatDef>,
        initial_influence: Fixed64,
        initial_loyalty: Fixed64,
        actions: Vec<MechanicActionDef>,
    },
    Situation {
        min: Fixed64,
        max: Fixed64,
        initial: Fixed64,
        monthly_drift: Fixed64,
        phases: Vec<SituationPhaseDef>,
        actions: Vec<MechanicActionDef>,
        auto_complete: bool,
        auto_complete_at: Option<Fixed64>,
    },
}

impl MechanicArchetype {
    /// Возвращает срез действий архетипа (пустой, если архетип их не объявляет).
    pub fn actions(&self) -> &[MechanicActionDef] {
        match self {
            Self::Gauge { actions, .. }
            | Self::Pool { actions, .. }
            | Self::ButtonSet { actions }
            | Self::Council { actions, .. }
            | Self::Situation { actions, .. } => actions,
        }
    }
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

/// Описание типа юнита (`unit "<id>" { ... }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UnitDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub name_ru: String,
    pub category: String,
    pub cost_treasury: Fixed64,
    pub monthly_upkeep: Fixed64,
    pub max_manpower: Fixed64,
    pub attack: Fixed64,
    pub defense: Fixed64,
    pub morale_damage: Fixed64,
    pub max_morale: Fixed64,
    pub speed: Fixed64,
    pub supply_weight: Fixed64,
    pub siege_power: Fixed64,
}

/// Описание боевой тактики (`tactic "<id>" { ... }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TacticDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub name_ru: String,
    pub phase: String,
    pub attack_mult: Fixed64,
    pub defense_mult: Fixed64,
    pub morale_mult: Fixed64,
}

/// Описание стартового форта (`fort "<id>" { ... }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FortDef {
    pub id: String,
    pub source_layer: String,
    pub source_path: String,
    pub span: Span,
    pub owner_tag: Option<String>,
    pub province_id: Option<u16>,
    pub fort_level: u16,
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
    pub dynamic_vars: Vec<DynamicVarDef>,
    pub events: Vec<EventDef>,
    pub units: Vec<UnitDef>,
    pub tactics: Vec<TacticDef>,
    pub forts: Vec<FortDef>,
    pub module_configs: Vec<ModuleConfigDef>,
    pub country_index: BTreeMap<String, u16>,
    pub good_index: BTreeMap<String, u16>,
    pub pop_type_index: BTreeMap<String, u16>,
    pub modifier_index: BTreeMap<String, u16>,
    pub mechanic_index: BTreeMap<String, u16>,
    pub building_index: BTreeMap<String, u16>,
    pub dynamic_var_index: BTreeMap<String, u32>,
    pub event_index: BTreeMap<String, u16>,
    pub unit_index: BTreeMap<String, u16>,
    pub tactic_index: BTreeMap<String, u16>,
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
            + self.dynamic_vars.len()
            + self.events.len()
            + self.units.len()
            + self.tactics.len()
            + self.forts.len()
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
