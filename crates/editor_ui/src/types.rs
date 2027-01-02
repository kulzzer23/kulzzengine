//! Чистые структуры снимков и команд между `render_client` и `editor_ui`
//! (без зависимостей от `wgpu`, `winit`, `notify`).

use std::collections::{BTreeMap, BTreeSet};
use vfs_parser::{CompiledCatalog, DiagnosticReport, DslValue, EntityKind};

/// Параметры визуала и освещения для секции Look-Dev в инспекторе.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookDevParams {
    pub sun_azimuth_deg: f32,
    pub sun_elevation_deg: f32,
    pub sun_intensity: f32,
    pub political_opacity: f32,
    pub relief_contrast: f32,
    pub ao_strength: f32,
    /// Нормализованная дымка (`0.00..=1.00`).
    pub fog_strength: f32,
    /// `-1.0` = авто по зуму, `0.0` = принудительно 3D-рельеф, `1.0` = бумажная карта.
    pub paper_mode_override: f32,
    /// `0` = Ландшафт, `1` = Смешанный (пограничная политика), `2` = Политика.
    pub map_mode: u8,
    pub show_forests: bool,
    pub show_rocks: bool,
    pub show_markers: bool,
    pub day_night_enabled: bool,
    pub time_of_day_hours: f32,
    pub water_wave_strength: f32,
    pub water_ripple_scale: f32,
    pub water_foam_strength: f32,
    pub water_shallow_alpha: f32,
    pub water_specular_strength: f32,
    pub water_caustics_sss: f32,
}

impl Default for LookDevParams {
    fn default() -> Self {
        Self {
            sun_azimuth_deg: 54.0,
            sun_elevation_deg: 22.0,
            sun_intensity: 1.65,
            political_opacity: 0.52,
            relief_contrast: 1.35,
            ao_strength: 0.68,
            fog_strength: 0.22,
            paper_mode_override: -1.0,
            map_mode: 1,
            show_forests: true,
            show_rocks: true,
            show_markers: true,
            day_night_enabled: true,
            time_of_day_hours: 10.5,
            water_wave_strength: 0.10,
            water_ripple_scale: 1.40,
            water_foam_strength: 0.90,
            water_shallow_alpha: 0.56,
            water_specular_strength: 0.85,
            water_caustics_sss: 0.30,
        }
    }
}

/// Строка разбивки населения провинции по типу Попа.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopRowSnapshot {
    pub name_ru: String,
    pub size: i64,
}

/// Запас товара на складе державы и разбивка месячных потоков.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoodStockSnapshot {
    pub name_ru: String,
    pub amount_raw: i64,
    pub from_rgo_raw: i64,
    pub from_buildings_raw: i64,
    pub to_buildings_raw: i64,
    pub to_pops_raw: i64,
    pub net_delta_raw: i64,
}

/// Строка здания в выбранной провинции.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvinceBuildingSnapshot {
    pub building_id: u16,
    pub name_ru: String,
    pub level: u16,
    pub max_level: u16,
    pub active_last_month: bool,
    pub stall_label: Option<String>,
    pub cost_summary: String,
    pub can_build: bool,
}

/// Состояние шкалы `Gauge` державы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GaugeSnapshot {
    pub name_ru: String,
    pub value_raw: i64,
    pub min_raw: i64,
    pub max_raw: i64,
    pub threshold_name: Option<String>,
}

/// Кнопка действия механики (`ButtonSet` / `Gauge`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MechanicActionSnapshot {
    pub mechanic_id: u16,
    pub action_idx: u16,
    pub label_ru: String,
    pub cost_summary: String,
    pub cooldown_days: i32,
    pub can_trigger: bool,
}

/// Суммарные бонусы `ModifierBundle` державы.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModifierSummarySnapshot {
    pub tax_income_mult_raw: i64,
    pub pop_growth_mult_raw: i64,
    pub stability_drift_raw: i64,
}

/// Снимок данных выбранной или наведённой провинции для инспектора.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvinceSnapshot {
    pub id: u16,
    pub name: String,
    pub terrain: String,
    pub is_sea: bool,
    pub owner: u16,
    pub owner_name: String,
    pub tax_raw: i64,
    pub country_treasury_raw: i64,
    pub country_tax_rate_raw: i64,
    pub total_population: i64,
    pub rgo_label: Option<String>,
    pub buildings: Vec<ProvinceBuildingSnapshot>,
    pub pops: Vec<PopRowSnapshot>,
    pub goods: Vec<GoodStockSnapshot>,
    pub gauges: Vec<GaugeSnapshot>,
    pub actions: Vec<MechanicActionSnapshot>,
    pub modifiers: ModifierSummarySnapshot,
}

/// Компактная строка для таблицы провинций (`Data Grid`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProvinceGridRow {
    pub id: u16,
    pub name: String,
    pub terrain: String,
    pub is_sea: bool,
    pub owner: u16,
    pub owner_name: String,
    pub base_tax_raw: i64,
    pub population: i64,
    pub center_x: f32,
    pub center_z: f32,
}

/// Пункт выбора державы для `ComboBox`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountryChoice {
    pub owner_id: u16,
    pub id: String,
    pub name_ru: String,
    pub color: [u8; 3],
}

/// Краткая запись о несохранённом черновике в `DirtyQueue`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirtySummaryRow {
    pub rel_path: String,
    pub entity_kind: Option<EntityKind>,
    pub entity_id: Option<String>,
    pub is_new: bool,
    pub is_delete: bool,
    pub conflict_on_disk: bool,
}

/// Запрос на постановку правки сущности в `DirtyQueue`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityPatchRequest {
    pub kind: EntityKind,
    pub id: String,
    pub rel_path: String,
    pub updates: BTreeMap<String, DslValue>,
    pub remove_keys: BTreeSet<String>,
    pub is_new: bool,
}

/// Чистые данные состояния симуляции и Look-Dev.
#[derive(Clone, Debug)]
pub struct InspectorSnapshot {
    pub project_name: String,
    pub map_size: (u32, u32),
    pub day: u64,
    pub paused: bool,
    pub speed: u8,
    pub simulation_checksum: u64,
    pub client_assets_checksum: u64,
    pub province_count: usize,
    pub hovered: Option<ProvinceSnapshot>,
    pub selected: Option<ProvinceSnapshot>,
    pub last_action_status: Option<String>,
    pub look_dev: LookDevParams,
    /// Клиентские настройки темпа симуляции и цикла дня/ночи.
    pub client_time: vfs_parser::ClientTimeSettings,
    /// Статус последнего сохранения/сброса настроек времени.
    pub time_settings_status: Option<String>,
}

/// Инструмент кисти Map Painter (чистый UI-тип без зависимостей от `render_client`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MapPaintToolKind {
    #[default]
    Select,
    Owner,
    Terrain,
    Height,
    ProvincePixels,
}

impl MapPaintToolKind {
    pub const ALL: [Self; 5] = [
        Self::Select,
        Self::Owner,
        Self::Terrain,
        Self::Height,
        Self::ProvincePixels,
    ];

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::Select => "Выбор",
            Self::Owner => "Владелец",
            Self::Terrain => "Биом",
            Self::Height => "Рельеф",
            Self::ProvincePixels => "Границы",
        }
    }
}

/// Режим кисти рельефа `heightmap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MapHeightModeKind {
    #[default]
    Raise,
    Lower,
    Smooth,
    Flatten,
}

impl MapHeightModeKind {
    pub const ALL: [Self; 4] = [Self::Raise, Self::Lower, Self::Smooth, Self::Flatten];

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::Raise => "Поднять",
            Self::Lower => "Опустить",
            Self::Smooth => "Сгладить",
            Self::Flatten => "Выровнять",
        }
    }
}

/// Форма кисти Map Painter (чистый UI-тип без зависимостей от `render_client`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MapBrushShapeKind {
    #[default]
    SoftNoise,
    Circle,
    Square,
    Scatter,
}

impl MapBrushShapeKind {
    pub const ALL: [Self; 4] = [Self::Circle, Self::SoftNoise, Self::Square, Self::Scatter];

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::Circle => "Круг",
            Self::SoftNoise => "Шум",
            Self::Square => "Квадрат",
            Self::Scatter => "Брызги",
        }
    }
}

/// Редактируемые настройки кисти Map Painter.
#[derive(Clone, Debug, PartialEq)]
pub struct MapPainterParams {
    pub tool: MapPaintToolKind,
    pub shape: MapBrushShapeKind,
    pub radius_px: f32,
    pub strength: f32,
    /// Жёсткость края кисти (`0.05..=1.0`).
    pub hardness: f32,
    pub active_owner_id: u16,
    pub active_terrain: String,
    pub active_province_id: u16,
    pub height_mode: MapHeightModeKind,
    pub lock_sea_land: bool,
    pub auto_update_province_terrain: bool,
}

impl Default for MapPainterParams {
    fn default() -> Self {
        Self {
            tool: MapPaintToolKind::Select,
            shape: MapBrushShapeKind::SoftNoise,
            radius_px: 14.0,
            strength: 0.35,
            hardness: 0.45,
            active_owner_id: 1,
            active_terrain: "plains".to_string(),
            active_province_id: 1,
            height_mode: MapHeightModeKind::Raise,
            lock_sea_land: true,
            auto_update_province_terrain: true,
        }
    }
}

/// Снимок состояния Map Painter для UI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapPainterSnapshot {
    pub params: MapPainterParams,
    pub active_province_pixels: u32,
    pub undo_len: usize,
    pub redo_len: usize,
    pub map_dirty: bool,
    pub map_conflict_on_disk: bool,
    pub province_choices: Vec<(u16, String, bool)>,
}

/// Заимствованный пакет данных для одного кадра отрисовки рабочей среды `editor_ui`.
pub struct EditorFrameData<'a> {
    pub inspector: &'a InspectorSnapshot,
    pub catalog: &'a CompiledCatalog,
    pub diagnostics: &'a DiagnosticReport,
    pub catalog_revision: u64,
    pub provinces: &'a [ProvinceGridRow],
    pub countries: &'a [CountryChoice],
    pub dirty_entries: &'a [DirtySummaryRow],
    pub pending_autosaves: &'a [String],
    pub status_banner: Option<&'a str>,
    pub map_painter: &'a MapPainterSnapshot,
    pub player_country: &'a PlayerCountrySnapshot,
}

/// Режим интерфейса: редактор или игровой HUD (`F10`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiMode {
    #[default]
    Editor,
    Player,
}

/// Вкладка выезжающего фолианта державы в режиме игрока.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlayerDrawerTab {
    Country,
    Mechanics,
    Economy,
    Population,
    Journal,
}

/// Сводка по типу населения (Попам) для вкладки «Население».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerPopStrataSnapshot {
    pub name_ru: String,
    pub strata: String,
    pub color: [u8; 3],
    pub total_size: i64,
    pub avg_happiness_raw: i64,
    pub avg_literacy_raw: i64,
    pub political_weight_raw: i64,
    pub is_happy_modifier_active: bool,
}

/// Запись журнала событий державы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerLogEntry {
    pub day: u64,
    pub message: String,
}

/// Товар в экономике игрока (запас и месячный баланс).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerGoodSnapshot {
    pub id: String,
    pub name_ru: String,
    pub category: String,
    pub base_price_raw: i64,
    pub depletable: bool,
    pub amount_raw: i64,
    pub from_rgo_raw: i64,
    pub from_buildings_raw: i64,
    pub to_buildings_raw: i64,
    pub to_pops_raw: i64,
    pub net_delta_raw: i64,
}

/// Порог шкалы `Gauge` для визуализации рисок и активной зоны.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerThresholdSnapshot {
    pub name_ru: String,
    pub min_raw: i64,
    pub max_raw: i64,
    pub modifier_name: Option<String>,
    pub is_active: bool,
}

/// Читаемая строка эффекта указа/действия.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerEffectLine {
    pub text_ru: String,
    pub positive: Option<bool>,
}

/// Действие/указ механики для карточек режима игрока.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerActionSnapshot {
    pub mechanic_id: u16,
    pub action_idx: u16,
    pub label_ru: String,
    pub cost_summary: String,
    pub cost_parts: Vec<(String, bool)>,
    pub effects: Vec<PlayerEffectLine>,
    pub cooldown_days: i32,
    pub max_cooldown_days: i32,
    pub can_trigger: bool,
    pub disabled_reason: Option<String>,
}

/// Расширенный снимок шкалы `Gauge` державы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerGaugeSnapshot {
    pub mechanic_id: u16,
    pub name_ru: String,
    pub value_raw: i64,
    pub min_raw: i64,
    pub max_raw: i64,
    pub base_drift_raw: i64,
    pub total_drift_raw: i64,
    pub threshold_name: Option<String>,
    pub threshold_modifier_name: Option<String>,
    pub thresholds: Vec<PlayerThresholdSnapshot>,
    pub actions: Vec<PlayerActionSnapshot>,
}

/// Набор указов/кнопок (`ButtonSet`) державы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerButtonSetSnapshot {
    pub mechanic_id: u16,
    pub name_ru: String,
    pub actions: Vec<PlayerActionSnapshot>,
}

/// Активный модификатор державы с источником и оставшимся сроком.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerActiveModifierSnapshot {
    pub name_ru: String,
    pub source_ru: String,
    pub days_remaining: Option<i32>,
    pub effects: Vec<(String, i64)>,
}

/// Здание державы в конкретной провинции.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerCountryBuildingRow {
    pub province_id: u16,
    pub province_name: String,
    pub center_x: f32,
    pub center_z: f32,
    pub building_id: u16,
    pub name_ru: String,
    pub level: u16,
    pub max_level: u16,
    pub active_last_month: bool,
    pub stall_label: Option<String>,
}

/// Строка провинции державы для фолианта и планировщика.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerProvinceRow {
    pub id: u16,
    pub name: String,
    pub terrain: String,
    pub tax_raw: i64,
    pub population: i64,
    pub rgo_label: Option<String>,
    pub building_count: u16,
    pub has_stalled: bool,
    pub center_x: f32,
    pub center_z: f32,
}

/// Тип алерта в верхней плашке игрока.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerAlertKind {
    GaugeThreshold,
    ReadyDecree,
    StalledBuildings,
    GoodDeficit,
    ZeroProvinces,
}

/// Важность алерта.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerAlertSeverity {
    Critical,
    Warning,
    Info,
}

/// Алерт для плашки уведомлений.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerAlertSnapshot {
    pub kind: PlayerAlertKind,
    pub severity: PlayerAlertSeverity,
    pub title_ru: String,
    pub detail_ru: String,
    pub count: usize,
    pub target_tab: Option<PlayerDrawerTab>,
    pub focus_province: Option<(u16, f32, f32)>,
}

/// Полный кэшированный снимок активной державы игрока.
#[derive(Clone, Debug, Default)]
pub struct PlayerCountrySnapshot {
    pub country_id: u16,
    pub id_str: String,
    pub name_ru: String,
    pub color: [u8; 3],
    pub treasury_raw: i64,
    pub monthly_tax_income_raw: i64,
    pub monthly_upkeep_raw: i64,
    pub net_treasury_delta_raw: i64,
    pub tax_rate_raw: i64,
    pub max_tax_rate_raw: i64,
    pub total_population: i64,
    pub province_count: usize,
    pub modifiers: ModifierSummarySnapshot,
    pub active_modifiers: Vec<PlayerActiveModifierSnapshot>,
    pub goods: Vec<PlayerGoodSnapshot>,
    pub gauges: Vec<PlayerGaugeSnapshot>,
    pub button_sets: Vec<PlayerButtonSetSnapshot>,
    pub buildings: Vec<PlayerCountryBuildingRow>,
    pub provinces: Vec<PlayerProvinceRow>,
    pub pop_strata: Vec<PlayerPopStrataSnapshot>,
    pub journal_log: Vec<PlayerLogEntry>,
    pub alerts: Vec<PlayerAlertSnapshot>,
}

/// Команды пользователя из панели инспектора.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InspectorActions {
    pub toggle_pause: bool,
    pub set_speed: Option<u8>,
    pub step_one_day: bool,
    pub cycle_selected_owner: bool,
    pub set_selected_is_sea: Option<bool>,
    pub trigger_action: Option<(u16, u16, u16)>,
    pub build_building: Option<(u16, u32, u16)>,
    pub demolish_building: Option<(u16, u32, u16)>,
    pub update_look_dev: Option<LookDevParams>,
    pub reset_look_dev: bool,
    /// Живое применение настроек темпа/цикла (до нажатия «Сохранить»).
    pub update_client_time: Option<vfs_parser::ClientTimeSettings>,
    /// Атомарная запись настроек в `game/config/time_settings.toml`.
    pub save_client_time: bool,
    /// Сброс настроек времени к значениям по умолчанию.
    pub reset_client_time: bool,
}

/// Полный набор команд пользователя за один кадр работы редактора.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorActions {
    pub inspector: InspectorActions,
    pub save_all: bool,
    pub discard_all: bool,
    pub reload_catalog: bool,
    pub restore_autosaves: bool,
    pub clear_autosaves: bool,
    pub resolve_conflict_accept_disk: Option<String>,
    pub resolve_conflict_keep_mine: Option<String>,
    pub resolve_map_conflict_accept_disk: bool,
    pub resolve_map_conflict_keep_mine: bool,
    pub stage_entity_patch: Option<EntityPatchRequest>,
    pub stage_entity_create: Option<(EntityKind, String)>,
    pub stage_entity_delete: Option<(EntityKind, String, String)>,
    pub reset_mod_override: Option<(EntityKind, String, String)>,
    pub set_province_owner: Option<(u16, u16, bool)>,
    pub set_province_tax: Option<(u16, i64, bool)>,
    pub focus_province: Option<(u16, f32, f32)>,
    pub update_map_painter: Option<MapPainterParams>,
    pub undo_map_stroke: bool,
    pub redo_map_stroke: bool,
    pub create_province: Option<bool>,
    pub set_province_is_sea: Option<(u16, bool)>,
    pub set_player_country: Option<u16>,
    pub set_country_tax_rate: Option<(u16, i64)>,
    pub select_province: Option<u16>,
}

/// Результат кадра отрисовки `EditorWorkspace`.
#[derive(Clone, Debug, Default)]
pub struct EditorOutput {
    pub actions: EditorActions,
    /// Свободный прямоугольник вкладки `Карта` в логических точках `egui` (`None`, если вкладка скрыта).
    pub viewport_rect: Option<egui::Rect>,
}

pub fn format_fixed(raw: i64) -> String {
    let sign = if raw < 0 { "-" } else { "" };
    let abs = (raw as i128).abs();
    format!("{}{}.{:04}", sign, abs / 10_000, abs % 10_000)
}

pub(crate) fn format_signed_fixed(raw: i64) -> String {
    let sign = if raw > 0 {
        "+"
    } else if raw < 0 {
        "-"
    } else {
        ""
    };
    let abs = (raw as i128).abs();
    format!("{}{}.{:04}", sign, abs / 10_000, abs % 10_000)
}

pub(crate) fn terrain_ru(t: &str) -> &str {
    match t {
        "sea" => "море",
        "plains" => "равнины",
        "hills" => "холмы",
        "mountains" => "горы",
        "swamp" => "болота",
        other => other,
    }
}
