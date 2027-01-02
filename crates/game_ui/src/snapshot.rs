//! Чистые данные снимка симуляции для `game_ui` с кэшированием по ревизиям.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UiDrawerTab {
    #[default]
    Country,
    Mechanics,
    Economy,
    Population,
    Journal,
    Modules,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAlertSeverity {
    Critical,
    Warning,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAlertKind {
    GaugeThreshold,
    ReadyDecree,
    StalledBuildings,
    GoodDeficit,
    ZeroProvinces,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiAlert {
    pub kind: UiAlertKind,
    pub severity: UiAlertSeverity,
    pub title: String,
    pub detail: String,
    pub count: usize,
    pub icon_path: String,
    pub target_tab: Option<UiDrawerTab>,
    pub focus_province: Option<(u16, f32, f32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiGood {
    pub id: String,
    pub name_ru: String,
    pub category: String,
    pub icon_path: String,
    pub base_price_raw: i64,
    pub amount_raw: i64,
    pub from_rgo_raw: i64,
    pub from_buildings_raw: i64,
    pub to_buildings_raw: i64,
    pub to_pops_raw: i64,
    pub net_delta_raw: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiThreshold {
    pub name_ru: String,
    pub min_raw: i64,
    pub max_raw: i64,
    pub modifier_name: Option<String>,
    pub is_active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiEffectLine {
    pub text_ru: String,
    pub positive: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiDecree {
    pub mechanic_id: u16,
    pub action_idx: u16,
    pub label_ru: String,
    pub cost_parts: Vec<(String, bool)>,
    pub effects: Vec<UiEffectLine>,
    pub cooldown_days: i32,
    pub max_cooldown_days: i32,
    pub can_trigger: bool,
    pub disabled_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiGauge {
    pub mechanic_id: u16,
    pub name_ru: String,
    pub value_raw: i64,
    pub min_raw: i64,
    pub max_raw: i64,
    pub base_drift_raw: i64,
    pub total_drift_raw: i64,
    pub threshold_name: Option<String>,
    pub threshold_modifier_name: Option<String>,
    pub thresholds: Vec<UiThreshold>,
    pub actions: Vec<UiDecree>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiModifier {
    pub name_ru: String,
    pub source_ru: String,
    pub days_remaining: Option<i32>,
    pub effects: Vec<(String, i64)>,
}

/// Накопленный спецресурс `Pool`: значение, границы и месячное начисление.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiPool {
    pub mechanic_id: u16,
    pub name_ru: String,
    pub value_raw: i64,
    pub min_raw: i64,
    pub max_raw: i64,
    pub monthly_income_raw: i64,
    pub actions: Vec<UiDecree>,
}

/// Место (фракция) совета `Council` с влиянием и лояльностью.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiCouncilSeat {
    pub name_ru: String,
    pub influence_raw: i64,
    pub loyalty_raw: i64,
    /// Имя активного пассивного модификатора места (высокая/низкая лояльность).
    pub active_modifier_name: Option<String>,
    pub actions: Vec<UiDecree>,
}

/// Совет фракций `Council`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiCouncil {
    pub mechanic_id: u16,
    pub name_ru: String,
    pub seats: Vec<UiCouncilSeat>,
    pub actions: Vec<UiDecree>,
}

/// Фаза многофазного кризиса `Situation`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiSituationPhase {
    pub name_ru: String,
    pub min_raw: i64,
    pub max_raw: i64,
    pub is_active: bool,
    pub modifier_name: Option<String>,
}

/// Многофазный кризис `Situation`: прогресс, текущая фаза и её модификатор.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiSituation {
    pub mechanic_id: u16,
    pub name_ru: String,
    pub value_raw: i64,
    pub min_raw: i64,
    pub max_raw: i64,
    pub drift_raw: i64,
    pub active: bool,
    pub phase_name: Option<String>,
    pub modifier_name: Option<String>,
    pub phases: Vec<UiSituationPhase>,
    pub actions: Vec<UiDecree>,
}

/// Вариант ответа ожидающего события с готовыми к показу эффектами.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiPendingOption {
    pub label_ru: String,
    pub effects: Vec<UiEffectLine>,
}

/// Первое неразрешённое событие державы из `pending_events`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiPendingEvent {
    pub event_id: u16,
    pub title_ru: String,
    pub desc_ru: String,
    pub options: Vec<UiPendingOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiPopStratum {
    pub name_ru: String,
    pub strata: String,
    pub color: [u8; 3],
    pub total_size: i64,
    pub avg_happiness_raw: i64,
    pub avg_literacy_raw: i64,
    pub political_weight_raw: i64,
    pub is_happy_modifier_active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiBuilding {
    pub building_id: u16,
    pub name_ru: String,
    pub icon_path: String,
    pub level: u16,
    pub max_level: u16,
    pub active_last_month: bool,
    pub stall_label: Option<String>,
    pub cost_summary: String,
    pub can_build: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiUnitType {
    pub id: u16,
    pub name_ru: String,
    pub category: String,
    pub cost_raw: i64,
    pub monthly_upkeep_raw: i64,
    pub max_manpower: i64,
    pub attack_raw: i64,
    pub defense_raw: i64,
    pub max_morale_raw: i64,
    pub speed_raw: i64,
    pub siege_power_raw: i64,
    pub valid: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiArmy {
    pub id: u32,
    pub owner: u16,
    pub owner_name: String,
    pub owner_color: [u8; 3],
    pub province_id: u32,
    pub province_name: String,
    pub total_manpower_raw: i64,
    pub avg_morale_pct: u8,
    pub supply_days_raw: i64,
    pub monthly_upkeep_raw: i64,
    pub regiment_count: usize,
    pub is_moving: bool,
    pub in_combat: bool,
    pub retreating: bool,
    pub is_sieging: bool,
    pub move_progress_raw: i64,
    pub path_provinces: Vec<u32>,
    pub screen_pos: Option<[f32; 2]>,
    pub world_pos: [f32; 2],
    pub member_ids: Vec<u32>,
    pub stack_count: usize,
}

pub fn format_army_manpower(raw: i64) -> String {
    if raw >= 1_000_000 {
        format!("{:.1}М", raw as f64 / 1_000_000.0)
    } else if raw >= 1_000 {
        format!("{:.1}к", raw as f64 / 1_000.0)
    } else {
        raw.to_string()
    }
}

pub fn group_armies_for_overlay(mut armies: Vec<UiArmy>) -> Vec<UiArmy> {
    armies.sort_by_key(|army| (army.province_id, army.owner, army.id));
    let mut groups: std::collections::BTreeMap<(u32, u16, u32, bool), Vec<UiArmy>> =
        std::collections::BTreeMap::new();
    for army in armies {
        let edge = if army.is_moving {
            army.path_provinces.first().copied().unwrap_or(u32::MAX)
        } else {
            0
        };
        groups
            .entry((army.province_id, army.owner, edge, army.is_moving))
            .or_default()
            .push(army);
    }

    let mut out = Vec::new();
    for (_, members) in groups {
        let mut first = members[0].clone();
        let mut total: i128 = 0;
        let mut morale_weight: i128 = 0;
        let mut supply_weight: i128 = 0;
        let mut upkeep: i128 = 0;
        let mut member_ids = Vec::new();
        for member in &members {
            let men = i128::from(member.total_manpower_raw.max(0));
            total += men;
            morale_weight += men * i128::from(member.avg_morale_pct);
            supply_weight += men * i128::from(member.supply_days_raw.max(0));
            upkeep += i128::from(member.monthly_upkeep_raw.max(0));
            for &id in &member.member_ids {
                if !member_ids.contains(&id) {
                    member_ids.push(id);
                }
            }
        }
        member_ids.sort();
        first.member_ids = member_ids.clone();
        first.stack_count = member_ids.len();
        first.total_manpower_raw = total.clamp(0, i64::MAX as i128) as i64;
        first.avg_morale_pct = if total > 0 {
            (morale_weight / total).clamp(0, 100) as u8
        } else {
            0
        };
        first.supply_days_raw = if total > 0 {
            (supply_weight / total).clamp(0, i64::MAX as i128) as i64
        } else {
            0
        };
        first.monthly_upkeep_raw = upkeep.clamp(0, i64::MAX as i128) as i64;
        first.regiment_count = members.iter().map(|army| army.regiment_count).sum();
        first.in_combat = members.iter().any(|army| army.in_combat);
        first.retreating = members.iter().any(|army| army.retreating);
        first.is_sieging = members.iter().any(|army| army.is_sieging);
        out.push(first);
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiCombat {
    pub id: u32,
    pub province_id: u32,
    pub province_name: String,
    pub phase_ru: String,
    pub attacker_name: String,
    pub attacker_color: [u8; 3],
    pub attacker_men_raw: i64,
    pub attacker_tactic: Option<String>,
    pub defender_name: String,
    pub defender_color: [u8; 3],
    pub defender_men_raw: i64,
    pub defender_tactic: Option<String>,
    pub screen_pos: Option<[f32; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiProvinceFort {
    pub fort_level: u16,
    pub wall_integrity_raw: i64,
    pub fort_supply_raw: i64,
    pub garrison_raw: i64,
    pub occupier_id: Option<u16>,
    pub occupier_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiProvince {
    pub id: u16,
    pub name: String,
    pub terrain: String,
    pub terrain_ru: String,
    pub is_sea: bool,
    pub owner: u16,
    pub owner_name: String,
    pub owner_color: [u8; 3],
    pub tax_raw: i64,
    pub population: i64,
    pub rgo_label: Option<String>,
    pub rgo_icon: Option<String>,
    pub pops: Vec<(String, i64, [u8; 3])>,
    pub buildings: Vec<UiBuilding>,
    pub has_stalled: bool,
    pub fort: Option<UiProvinceFort>,
    pub center_x: f32,
    pub center_z: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiCountryChoice {
    pub owner_id: u16,
    pub name_ru: String,
    pub color: [u8; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiJournalEntry {
    pub day: u64,
    pub message: String,
}

/// Полный снимок состояния для `game_ui` (обновляется только при смене ревизии).
#[derive(Clone, Debug, Default)]
pub struct UiSnapshot {
    pub revision: u64,
    pub day: u64,
    pub paused: bool,
    pub speed: u8,
    pub map_mode: u8,
    pub paper_mode: bool,
    pub sim_minute: u16,
    pub time_of_day_hours: f32,
    pub lighting_preset: u8,

    pub country_id: u16,
    pub country_name: String,
    pub country_color: [u8; 3],
    pub province_count: usize,
    pub treasury_raw: i64,
    pub monthly_tax_income_raw: i64,
    pub monthly_upkeep_raw: i64,
    pub net_treasury_delta_raw: i64,
    pub tax_rate_raw: i64,
    pub max_tax_rate_raw: i64,
    pub total_population: i64,

    pub tax_income_mult_raw: i64,
    pub pop_growth_mult_raw: i64,
    pub stability_drift_raw: i64,

    pub goods: Vec<UiGood>,
    pub max_pinned_goods: usize,
    pub gauges: Vec<UiGauge>,
    pub pools: Vec<UiPool>,
    pub councils: Vec<UiCouncil>,
    pub situations: Vec<UiSituation>,
    pub decrees: Vec<UiDecree>,
    pub active_modifiers: Vec<UiModifier>,
    /// Первое неразрешённое событие державы (модальное окно поверх карты).
    pub pending_event: Option<UiPendingEvent>,
    pub pop_strata: Vec<UiPopStratum>,
    pub provinces: Vec<UiProvince>,
    pub countries: Vec<UiCountryChoice>,
    pub journal: Vec<UiJournalEntry>,
    pub alerts: Vec<UiAlert>,
    pub selected_province: Option<UiProvince>,
    pub capital_pos: Option<(u16, f32, f32)>,
    pub unit_types: Vec<UiUnitType>,
    pub active_wars: Vec<u16>,
    /// Индивидуальные армии для меню; `armies` остаётся сгруппированным для маркеров карты.
    pub all_armies: Vec<UiArmy>,
    pub armies: Vec<UiArmy>,
    pub combats: Vec<UiCombat>,
    pub selected_army_id: Option<u32>,
    pub selected_army_path_screen: Vec<[f32; 2]>,
    pub module_panels: Vec<core_sim::sdk::UiModulePanel>,
}

impl UiSnapshot {
    pub fn pinned_goods(&self) -> &[UiGood] {
        let cap = self.max_pinned_goods.max(1).min(self.goods.len());
        &self.goods[..cap]
    }

    pub fn overflow_goods_count(&self) -> usize {
        self.goods
            .len()
            .saturating_sub(self.max_pinned_goods.max(1))
    }
}

/// Действия пользователя, возвращаемые из `game_ui` в `render_client`.
#[derive(Clone, Debug, PartialEq)]
pub enum UiAction {
    TogglePause,
    SetPaused(bool),
    SetSpeed(u8),
    SwitchToEditor,
    SelectPlayerCountry(u16),
    SetCountryTaxRate {
        country_id: u16,
        rate_raw: i64,
    },
    TriggerDecree {
        country_id: u16,
        mechanic_id: u16,
        action_idx: u16,
    },
    ResolveEvent {
        country_id: u16,
        event_id: u16,
        option_idx: u16,
    },
    BuildBuilding {
        country_id: u16,
        province_id: u32,
        building_id: u16,
    },
    DemolishBuilding {
        country_id: u16,
        province_id: u32,
        building_id: u16,
    },
    FocusProvince {
        id: u16,
        x: f32,
        z: f32,
    },
    ClearSelectedProvince,
    SetMapMode(u8),
    TogglePaperMode,
    SetTimePreset(u8),
    DeclareWar(u16),
    MakePeace(u16),
    RecruitArmy {
        province_id: u32,
        unit_type_id: u16,
        count: u16,
    },
    FocusArmy {
        army_id: u32,
        x: f32,
        z: f32,
    },
    SelectArmy(Option<u32>),
    StopArmy(u32),
    CycleArmy(Vec<u32>),
    ModuleCmd(core_sim::sdk::ModuleCmd),
}

/// Форматирует `Fixed64` чисто без `.0000` (`120`, `1.8`, `0.25`).
pub fn format_clean(raw: i64) -> String {
    let sign = if raw < 0 { "-" } else { "" };
    let abs = (raw as i128).abs();
    let rounded_100 = (abs + 50) / 100;
    let whole = rounded_100 / 100;
    let frac = rounded_100 % 100;
    if frac == 0 {
        format!("{sign}{whole}")
    } else if frac % 10 == 0 {
        format!("{sign}{whole}.{}", frac / 10)
    } else if whole >= 1 {
        let rounded_10 = (abs + 500) / 1_000;
        let w10 = rounded_10 / 10;
        let f10 = rounded_10 % 10;
        if f10 == 0 {
            format!("{sign}{w10}")
        } else {
            format!("{sign}{w10}.{f10}")
        }
    } else {
        format!("{sign}{whole}.{frac:02}")
    }
}

pub fn format_signed_clean(raw: i64) -> String {
    if raw == 0 {
        return "0".to_string();
    }
    let body = format_clean(raw.abs());
    if raw > 0 {
        format!("+{body}")
    } else {
        format!("-{body}")
    }
}

pub fn format_signed_percent(raw: i64) -> String {
    let sign = if raw > 0 {
        "+"
    } else if raw < 0 {
        "-"
    } else {
        ""
    };
    let abs = (raw as i128).abs();
    let pct_x10 = (abs * 1000 + 5_000) / 10_000;
    if pct_x10 % 10 == 0 {
        format!("{}{}%", sign, pct_x10 / 10)
    } else {
        format!("{}{}.{}%", sign, pct_x10 / 10, pct_x10 % 10)
    }
}

pub fn format_compact_pop(pop: i64) -> String {
    let abs = pop.abs();
    if abs >= 1_000_000 {
        format!("{:.2} млн", pop as f64 / 1_000_000.0)
    } else if abs >= 1_000 {
        format!("{:.1} тыс.", pop as f64 / 1_000.0)
    } else {
        format!("{pop}")
    }
}

pub fn format_game_date(day: u64) -> String {
    let year = 1 + day / 360;
    let month = 1 + (day % 360) / 30;
    let d = 1 + (day % 30);
    format!("Год {year} · Мес {month:02} · Д {d:02}")
}
