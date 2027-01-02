use crate::terrain_textures::RenderStyleParams;
use core_sim::{Command, CommandOutcome, CsrGraph, Fixed64, MechanicId, MechanicKindRule, WorldState};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vfs_parser::{
    CompiledCatalog, DiagnosticReport, LoadedMap, MechanicArchetype, VfsChecksums, VfsRoot,
    build_sim_rules, compile_catalog_from_vfs, configure_world_from_catalog, load_map_from_vfs,
};
#[cfg(feature = "editor")]
use {
    crate::editor_state::{DirtyEntry, DirtyQueue},
    crate::hot_reload::HotReloadWatcher,
    crate::map_painter::{
        BrushShape, DirtyRect, HeightBrushMode, MAX_UNDO_STROKES, MapBrushSettings, MapUndoStack,
        PaintTool, StrokeAccumulator, apply_height_brush, apply_owner_brush,
        apply_province_pixels_brush, apply_stroke_delta, apply_terrain_brush,
        smooth_heights_in_rect,
    },
    editor_ui::{
        CountryChoice, DirtySummaryRow, EditorActions, EntityPatchRequest, GaugeSnapshot,
        GoodStockSnapshot, InspectorActions, InspectorSnapshot, MapBrushShapeKind,
        MapHeightModeKind, MapPaintToolKind, MapPainterParams, MapPainterSnapshot,
        MechanicActionSnapshot, ModifierSummarySnapshot, PlayerActionSnapshot,
        PlayerActiveModifierSnapshot, PlayerAlertKind, PlayerAlertSeverity, PlayerAlertSnapshot,
        PlayerButtonSetSnapshot, PlayerCountryBuildingRow, PlayerCountrySnapshot, PlayerDrawerTab,
        PlayerEffectLine, PlayerGaugeSnapshot, PlayerGoodSnapshot, PlayerLogEntry,
        PlayerPopStrataSnapshot, PlayerProvinceRow, PlayerThresholdSnapshot, PopRowSnapshot,
        ProvinceBuildingSnapshot, ProvinceGridRow, ProvinceSnapshot,
    },
    std::collections::BTreeMap,
    vfs_parser::{
        EntityKind, ProvinceDef, atomic_write_bytes, atomic_write_text,
        biome_code_to_terrain_name, bytes_hash, clear_all_autosaves,
        compile_catalog_from_vfs_with_overlay, content_hash, create_entity_document,
        default_fields_for_entity, dominant_terrain_for_province, encode_biomes_png,
        encode_heightmap_png, encode_provinces_png, entity_default_rel_path, format_dsl_document,
        list_autosaves, next_free_province_id, next_free_unique_rgb, parse_dsl_document,
        parse_map_biomes_filename, parse_map_filenames, patch_definitions_toml, patch_dsl_entity,
        province_pixel_counts, rebuild_adjacency_edges, serialize_definitions_toml_with_biomes,
        validate_map_before_save, write_autosave,
    },
};

/// Возвращает нейтральное имя тестовой державы.
pub fn country_name(owner_id: u16) -> &'static str {
    match owner_id {
        0 => "Нейтраль / Море",
        1 => "Держава 1",
        2 => "Держава 2",
        3 => "Держава 3",
        4 => "Держава 4",
        5 => "Держава 5",
        _ => "Неизвестная держава",
    }
}

fn terrain_label_ru(t: &str) -> &str {
    match t {
        "sea" => "море",
        "plains" => "равнины",
        "hills" => "холмы",
        "mountains" => "горы",
        "swamp" => "болота",
        other => other,
    }
}

fn good_icon_path(id: &str, category: &str) -> String {
    let low_id = id.to_ascii_lowercase();
    let low_cat = category.to_ascii_lowercase();
    if low_id.contains("food") || low_id.contains("grain") || low_id.contains("wheat") || low_cat.contains("food") {
        "gfx/ui/icons/good_food.png"
    } else if low_id.contains("material") || low_id.contains("wood") || low_id.contains("log") || low_cat.contains("raw") {
        "gfx/ui/icons/good_materials.png"
    } else if low_id.contains("ore") || low_id.contains("iron") || low_id.contains("coal") {
        "gfx/ui/icons/good_ore.png"
    } else if low_id.contains("tool") || low_cat.contains("ind") || low_cat.contains("manuf") {
        "gfx/ui/icons/good_tools.png"
    } else if low_id.contains("cloth") {
        "gfx/ui/icons/good_cloth.png"
    } else if low_id.contains("mil") || low_id.contains("weapon") {
        "gfx/ui/icons/good_military.png"
    } else {
        "gfx/ui/icons/good_anvil.png"
    }
    .to_string()
}

/// Формирует строки эффектов уже скомпилированного правила (`EffectRule`).
///
/// Используется для вариантов событий, где доступны только числовые правила симуляции.
fn effect_rule_lines(
    catalog: &CompiledCatalog,
    _rules: &core_sim::SimRules,
    effects: &[core_sim::EffectRule],
) -> Vec<game_ui::UiEffectLine> {
    let mut out = Vec::with_capacity(effects.len());
    for eff in effects {
        // Один эффект может дать несколько строк (совет меняет и влияние, и лояльность),
        // поэтому сначала собираем строки, потом дописываем их в результат.
        let mut lines: Vec<(String, Option<bool>)> = Vec::new();
        match *eff {
            core_sim::EffectRule::AddTreasury { amount } => {
                let r = amount.raw();
                lines.push((
                    format!("Казна: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            core_sim::EffectRule::AddMechanicValue { target, delta } => {
                let label = catalog
                    .mechanics
                    .get(target.0 as usize)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or("механика");
                let r = delta.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            core_sim::EffectRule::AddModifier {
                modifier,
                duration_days,
            } => {
                let mr = catalog
                    .modifiers
                    .get(modifier.0 as usize)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or("модификатор");
                lines.push((
                    format!("Модификатор «{mr}» на {} дн.", duration_days.abs()),
                    Some(true),
                ));
            }
            core_sim::EffectRule::AddVar { var_id, delta } => {
                let label = catalog
                    .dynamic_vars
                    .get(var_id.0 as usize)
                    .map(|v| v.name_ru.as_str())
                    .unwrap_or("переменная");
                let r = delta.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            core_sim::EffectRule::SetVar { var_id, value } => {
                let label = catalog
                    .dynamic_vars
                    .get(var_id.0 as usize)
                    .map(|v| v.name_ru.as_str())
                    .unwrap_or("переменная");
                lines.push((
                    format!("{label} = {}", game_ui::format_clean(value.raw())),
                    Some(true),
                ));
            }
            core_sim::EffectRule::AddPool { target, delta } => {
                let label = catalog
                    .mechanics
                    .get(target.0 as usize)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or("резерв");
                let r = delta.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            core_sim::EffectRule::AddSituation { target, delta } => {
                let label = catalog
                    .mechanics
                    .get(target.0 as usize)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or("кризис");
                let r = delta.raw();
                // Рост кризиса — ухудшение, снижение — улучшение.
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r <= 0),
                ));
            }
            core_sim::EffectRule::AddCouncil {
                target,
                seat_idx,
                influence_delta,
                loyalty_delta,
            } => {
                let label = catalog
                    .mechanics
                    .get(target.0 as usize)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or("совет");
                let seat_txt = if seat_idx == core_sim::ALL_COUNCIL_SEATS {
                    "все места".to_string()
                } else {
                    catalog
                        .mechanics
                        .get(target.0 as usize)
                        .and_then(|m| match &m.archetype {
                            MechanicArchetype::Council { seats, .. } => {
                                seats.get(seat_idx as usize).map(|s| s.name_ru.clone())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| format!("место #{}", seat_idx))
                };
                if influence_delta.raw() != 0 {
                    // Влияние — нейтральный сдвиг: янтарный, без оценки «хорошо/плохо».
                    lines.push((
                        format!(
                            "{label} · {seat_txt}: влияние {}",
                            game_ui::format_signed_clean(influence_delta.raw())
                        ),
                        None,
                    ));
                }
                if loyalty_delta.raw() != 0 {
                    let r = loyalty_delta.raw();
                    lines.push((
                        format!(
                            "{label} · {seat_txt}: лояльность {}",
                            game_ui::format_signed_clean(r)
                        ),
                        Some(r >= 0),
                    ));
                }
                if lines.is_empty() {
                    lines.push((format!("{label} · {seat_txt}: без изменений"), None));
                }
            }
        }
        for (text_ru, positive) in lines {
            out.push(game_ui::UiEffectLine { text_ru, positive });
        }
    }
    out
}

/// Локализованное имя механики по её id (`name_ru` из каталога, иначе сам id).
fn mechanic_label_ru(catalog: &CompiledCatalog, id: &str) -> String {
    catalog
        .mechanics
        .iter()
        .find(|m| m.id == id)
        .map(|m| m.name_ru.clone())
        .unwrap_or_else(|| id.to_string())
}

/// Локализованное имя динамической переменной (`name_ru`, иначе id).
fn dynamic_var_label_ru(catalog: &CompiledCatalog, id: &str) -> String {
    catalog
        .dynamic_vars
        .iter()
        .find(|v| v.id == id)
        .map(|v| v.name_ru.clone())
        .unwrap_or_else(|| id.to_string())
}

/// Локализованное имя места совета внутри указанного совета (`name_ru`, иначе id).
fn council_seat_label_ru(catalog: &CompiledCatalog, council_id: &str, seat_id: &str) -> String {
    catalog
        .mechanics
        .iter()
        .find(|m| m.id == council_id)
        .and_then(|m| match &m.archetype {
            MechanicArchetype::Council { seats, .. } => {
                seats.iter().find(|s| s.id == seat_id).map(|s| s.name_ru.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| seat_id.to_string())
}

/// Формирует строки эффектов действия/события с локализованными именами.
///
/// Правила окраски: положительные изменения — зелёные, отрицательные — красные;
/// для `Situation` рост кризиса считается плохим (красный), снижение — хорошим (зелёный).
fn declarative_effect_lines(
    catalog: &CompiledCatalog,
    effects: &[vfs_parser::DeclarativeEffect],
) -> Vec<game_ui::UiEffectLine> {
    let mut out = Vec::with_capacity(effects.len());
    for eff in effects {
        // Один эффект может дать несколько строк (совет меняет и влияние, и лояльность).
        let mut lines: Vec<(String, Option<bool>)> = Vec::new();
        match eff {
            vfs_parser::DeclarativeEffect::AddTreasury { amount } => {
                let r = amount.raw();
                lines.push((
                    format!("Казна: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            vfs_parser::DeclarativeEffect::AddMechanicValue { target, amount } => {
                let label = mechanic_label_ru(catalog, target);
                let r = amount.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            vfs_parser::DeclarativeEffect::AddModifier { modifier, days } => {
                let mr = catalog
                    .modifiers
                    .iter()
                    .find(|m| m.id == *modifier)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or(modifier.as_str());
                lines.push((
                    format!("Модификатор «{mr}» на {} дн.", days.abs()),
                    Some(true),
                ));
            }
            vfs_parser::DeclarativeEffect::AddVar { var, amount } => {
                let label = dynamic_var_label_ru(catalog, var);
                let r = amount.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            vfs_parser::DeclarativeEffect::SetVar { var, value } => {
                let label = dynamic_var_label_ru(catalog, var);
                lines.push((
                    format!("{label} = {}", game_ui::format_clean(value.raw())),
                    Some(true),
                ));
            }
            vfs_parser::DeclarativeEffect::AddPool { target, amount } => {
                let label = mechanic_label_ru(catalog, target);
                let r = amount.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            vfs_parser::DeclarativeEffect::AddSituation { target, amount } => {
                let label = mechanic_label_ru(catalog, target);
                let r = amount.raw();
                // Для кризиса рост значения — ухудшение, снижение — улучшение.
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r <= 0),
                ));
            }
            vfs_parser::DeclarativeEffect::AddCouncil {
                target,
                seat,
                influence,
                loyalty,
            } => {
                let label = mechanic_label_ru(catalog, target);
                let seat_txt = seat
                    .as_deref()
                    .map(|s| council_seat_label_ru(catalog, target, s))
                    .unwrap_or_else(|| "все места".to_string());
                if influence.raw() != 0 {
                    // Влияние — нейтральный сдвиг: янтарный, без оценки «хорошо/плохо».
                    lines.push((
                        format!(
                            "{label} · {seat_txt}: влияние {}",
                            game_ui::format_signed_clean(influence.raw())
                        ),
                        None,
                    ));
                }
                if loyalty.raw() != 0 {
                    let r = loyalty.raw();
                    lines.push((
                        format!(
                            "{label} · {seat_txt}: лояльность {}",
                            game_ui::format_signed_clean(r)
                        ),
                        Some(r >= 0),
                    ));
                }
                if lines.is_empty() {
                    lines.push((format!("{label} · {seat_txt}: без изменений"), None));
                }
            }
        }
        for (text_ru, positive) in lines {
            out.push(game_ui::UiEffectLine { text_ru, positive });
        }
    }
    out
}

fn modifier_effects_list_plain(effects: &std::collections::BTreeMap<String, Fixed64>) -> Vec<(String, i64)> {
    effects
        .iter()
        .map(|(k, v)| {
            let label = match k.as_str() {
                "tax_income_mult" => "Налоговый сбор".to_string(),
                "pop_growth_mult" => "Прирост Попов".to_string(),
                "stability_drift" => "Дрейф шкал".to_string(),
                other => other.to_string(),
            };
            (label, v.raw())
        })
        .collect()
}

#[cfg(feature = "editor")]
fn modifier_effects_list(effects: &BTreeMap<String, Fixed64>) -> Vec<(String, i64)> {
    effects
        .iter()
        .map(|(k, v)| {
            let label = match k.as_str() {
                "tax_income_mult" => "Налоговый сбор".to_string(),
                "pop_growth_mult" => "Прирост Попов".to_string(),
                "stability_drift" => "Дрейф шкал".to_string(),
                other => other.to_string(),
            };
            (label, v.raw())
        })
        .collect()
}

#[cfg(feature = "editor")]
fn format_clean_raw(raw: i64) -> String {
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

#[derive(Clone, Copy, PartialEq, Eq)]
struct GameUiCacheKey {
    catalog_rev: u64,
    day: u64,
    command_seq: u64,
    player_country_id: u16,
    selected_province: Option<u16>,
    selected_army: Option<u32>,
    map_mode: u8,
    paper_mode: bool,
    lighting_preset: u8,
    paused: bool,
    speed: u8,
}

impl Default for GameUiCacheKey {
    fn default() -> Self {
        Self {
            catalog_rev: u64::MAX,
            day: u64::MAX,
            command_seq: u64::MAX,
            player_country_id: u16::MAX,
            selected_province: None,
            selected_army: None,
            map_mode: 0,
            paper_mode: false,
            lighting_preset: 0,
            paused: false,
            speed: 0,
        }
    }
}

/// Инкапсулирует все ресурсы активного проекта, VFS, растровой карты и симуляции.
pub struct EngineSession {
    pub project_name: String,
    pub vfs: VfsRoot,
    pub checksums: VfsChecksums,
    pub diagnostics: DiagnosticReport,
    pub catalog: CompiledCatalog,
    pub map: LoadedMap,
    pub world: WorldState,
    pub paused: bool,
    pub speed: u8,
    /// Растровый ID провинции из `R16Uint` (`1..=65534`).
    pub hovered_province: Option<u16>,
    /// Растровый ID провинции из `R16Uint` (`1..=65534`).
    pub selected_province: Option<u16>,
    pub selected_army: Option<u32>,
    pub province_dirty: bool,
    pub borders_dirty: bool,
    pub style: RenderStyleParams,
    pub style_dirty: bool,
    pub show_forests: bool,
    pub show_rocks: bool,
    pub show_markers: bool,
    pub day_night_enabled: bool,
    pub time_of_day_hours: f32,
    /// Клиентские настройки темпа симуляции и цикла дня/ночи
    /// (`game/config/time_settings.toml`). Не влияют на `simulation_checksum`.
    pub client_time: vfs_parser::ClientTimeSettings,
    /// Результат последней загрузки/сохранения настроек времени (для статус-строки).
    pub time_settings_status: Option<String>,
    pub last_action_status: Option<String>,
    pub project_dir: PathBuf,
    pub player_country_id: u16,
    pub gui_dirty: bool,
    pub ui_textures_dirty: bool,
    province_centers: Vec<(f32, f32)>,
    game_ui_journal: Vec<game_ui::UiJournalEntry>,
    cached_game_ui_snapshot: game_ui::UiSnapshot,
    cached_game_ui_key: GameUiCacheKey,
    #[cfg(feature = "editor")]
    pub active_mods: Vec<String>,
    #[cfg(feature = "editor")]
    pub dirty_queue: DirtyQueue,
    #[cfg(feature = "editor")]
    pub hot_reload: Option<HotReloadWatcher>,
    #[cfg(feature = "editor")]
    pub pending_autosaves: Vec<String>,
    #[cfg(feature = "editor")]
    pub status_banner: Option<String>,
    #[cfg(feature = "editor")]
    pub brush: MapBrushSettings,
    #[cfg(feature = "editor")]
    pub undo_stack: MapUndoStack,
    #[cfg(feature = "editor")]
    pub active_stroke: Option<StrokeAccumulator>,
    #[cfg(feature = "editor")]
    pub flatten_target_height: u16,
    #[cfg(feature = "editor")]
    pub map_dirty: bool,
    #[cfg(feature = "editor")]
    pub map_conflict_on_disk: bool,
    #[cfg(feature = "editor")]
    pub height_dirty_rect: Option<DirtyRect>,
    #[cfg(feature = "editor")]
    pub province_pixels_dirty_rect: Option<DirtyRect>,
    #[cfg(feature = "editor")]
    pub biomes_dirty_rect: Option<DirtyRect>,
    #[cfg(feature = "editor")]
    pub props_dirty: bool,
    #[cfg(feature = "editor")]
    pub definitions_dirty: bool,
    #[cfg(feature = "editor")]
    pub brush_world_pos: Option<(f32, f32)>,
    #[cfg(feature = "editor")]
    saved_map_filenames: (String, String, String),
    #[cfg(feature = "editor")]
    cached_province_pixel_counts: Vec<u32>,
    #[cfg(feature = "editor")]
    cached_province_choices: Vec<(u16, String, bool)>,
    #[cfg(feature = "editor")]
    cached_province_grid_rows: Vec<ProvinceGridRow>,
    #[cfg(feature = "editor")]
    cached_country_choices: Vec<CountryChoice>,
    #[cfg(feature = "editor")]
    cached_ui_key: (u64, u64, u64, usize),
    #[cfg(feature = "editor")]
    cached_player_country: PlayerCountrySnapshot,
    #[cfg(feature = "editor")]
    cached_player_key: (u64, u64, u64, u16, Option<u16>),
    #[cfg(feature = "editor")]
    player_journal: Vec<PlayerLogEntry>,
    #[cfg(feature = "editor")]
    pending_def_owner_updates: BTreeMap<u16, u16>,
    #[cfg(feature = "editor")]
    pending_def_tax_updates: BTreeMap<u16, i64>,
    last_tick: Instant,
    accumulator: Duration,
    day_night_clock: crate::time_clock::DayNightClock,
}

impl EngineSession {
    /// Загружает `project.toml`, монтирует `VfsRoot`, читает растровую карту `entry_map`
    /// и строит `WorldState` из реальных `LoadedMap` (`owners`, `taxes`, `CsrGraph`).
    pub fn load_from_project_dir(project_dir: &Path) -> Result<Self, DiagnosticReport> {
        let mut diagnostics = DiagnosticReport::new();
        let Some(vfs) = VfsRoot::from_project_dir(project_dir, &[], &mut diagnostics) else {
            return Err(diagnostics);
        };
        let entry_map = vfs.manifest.simulation.entry_map.clone();
        let Some(map) = load_map_from_vfs(&vfs, &entry_map, &mut diagnostics) else {
            return Err(diagnostics);
        };
        let checksums = vfs.checksums(&mut diagnostics);
        if diagnostics.has_errors() {
            return Err(diagnostics);
        }

        let catalog = compile_catalog_from_vfs(&vfs, Some(&map), &mut diagnostics);
        if diagnostics.has_errors() {
            for item in &diagnostics.items {
                eprintln!("[catalog] {}", item);
            }
        }

        // Клиентские настройки времени: читаются всегда (в том числе в режиме
        // игрока без фичи `editor`), с безопасным откатом на дефолты.
        let time_settings_path = vfs_parser::client_time_settings_path(
            project_dir,
            &vfs.manifest.paths.base_game,
        );
        let (client_time, time_settings_status) =
            vfs_parser::ClientTimeSettings::load_or_default(&time_settings_path);
        let client_time = client_time.sanitized();

        let edges: Vec<(u32, u32, Fixed64, u32)> = map
            .adjacency_edges
            .iter()
            .map(|e| (e.a, e.b, Fixed64::from_raw(e.cost_raw), e.flags))
            .collect();
        let province_count = map.definitions.len();
        let graph = CsrGraph::from_edges(province_count, &edges);

        let mut owners = Vec::with_capacity(province_count);
        let mut taxes = Vec::with_capacity(province_count);
        let mut max_owner: u16 = 5;
        for def in &map.definitions {
            owners.push(def.owner_id);
            taxes.push(Fixed64::from_raw(def.base_tax));
            if def.owner_id > max_owner {
                max_owner = def.owner_id;
            }
        }
        for c in &catalog.countries {
            if c.map_owner_id > max_owner {
                max_owner = c.map_owner_id;
            }
        }
        let country_count = (max_owner as usize) + 1;
        let mut world = WorldState::from_map_data(
            province_count,
            country_count,
            owners,
            taxes,
            graph,
            42,
        );
        let rules = build_sim_rules(&catalog, &mut diagnostics);
        if let Err(err) = configure_world_from_catalog(&mut world, &map, &catalog, rules) {
            diagnostics.push_error(
                "SIM_INIT_FAILED",
                format!("configure_world_from_catalog failed: {}", err),
                None,
            );
        }
        let project_name = vfs.manifest.project.name.clone();

        let province_centers = compute_province_centers(&map);
        let default_player_country = catalog
            .countries
            .iter()
            .find(|c| {
                world.owners.iter().enumerate().any(|(idx, &o)| {
                    o == c.map_owner_id && map.definitions.get(idx).is_some_and(|d| !d.is_sea)
                })
            })
            .or_else(|| catalog.countries.first())
            .map(|c| c.map_owner_id)
            .unwrap_or(1);

        #[cfg(feature = "editor")]
        let (
            hot_reload,
            pending_autosaves,
            saved_map_filenames,
            cached_province_pixel_counts,
            cached_province_choices,
        ) = {
            let watcher = match HotReloadWatcher::start(
                project_dir,
                &vfs.manifest.paths.base_game,
                &entry_map,
                &vfs.manifest.paths.mods_dir,
                &[],
            ) {
                Ok(w) => Some(w),
                Err(err) => {
                    tracing::warn!("Hot-Reload watcher unavailable: {err}");
                    None
                }
            };
            let autosaves = list_autosaves(project_dir)
                .unwrap_or_default()
                .into_iter()
                .map(|e| e.rel_path)
                .collect();
            let fnames = read_map_filenames(&vfs, &entry_map);
            let px_counts = province_pixel_counts(&map);
            let choices = map
                .definitions
                .iter()
                .map(|d| (d.id, d.name.clone(), d.is_sea))
                .collect();
            (watcher, autosaves, fnames, px_counts, choices)
        };

        #[cfg(feature = "editor")]
        let default_active_prov = map.definitions.first().map(|d| d.id).unwrap_or(1);

        Ok(Self {
            project_name,
            vfs,
            checksums,
            diagnostics,
            catalog,
            map,
            world,
            paused: true,
            speed: 1,
            hovered_province: None,
            selected_province: None,
            selected_army: None,
            province_dirty: true,
            borders_dirty: false,
            style: RenderStyleParams::default(),
            style_dirty: true,
            show_forests: true,
            show_rocks: true,
            show_markers: true,
            day_night_enabled: true,
            time_of_day_hours: 10.5,
            client_time,
            time_settings_status,
            last_action_status: None,
            project_dir: project_dir.to_path_buf(),
            player_country_id: default_player_country,
            gui_dirty: false,
            ui_textures_dirty: false,
            province_centers,
            game_ui_journal: vec![game_ui::UiJournalEntry {
                day: 0,
                message: "Хроника державы открыта.".to_string(),
            }],
            cached_game_ui_snapshot: game_ui::UiSnapshot::default(),
            cached_game_ui_key: GameUiCacheKey::default(),
            #[cfg(feature = "editor")]
            active_mods: Vec::new(),
            #[cfg(feature = "editor")]
            dirty_queue: DirtyQueue::new(),
            #[cfg(feature = "editor")]
            hot_reload,
            #[cfg(feature = "editor")]
            pending_autosaves,
            #[cfg(feature = "editor")]
            status_banner: None,
            #[cfg(feature = "editor")]
            brush: MapBrushSettings {
                active_province_id: default_active_prov,
                ..Default::default()
            },
            #[cfg(feature = "editor")]
            undo_stack: MapUndoStack::new(MAX_UNDO_STROKES),
            #[cfg(feature = "editor")]
            active_stroke: None,
            #[cfg(feature = "editor")]
            flatten_target_height: 20_000,
            #[cfg(feature = "editor")]
            map_dirty: false,
            #[cfg(feature = "editor")]
            map_conflict_on_disk: false,
            #[cfg(feature = "editor")]
            height_dirty_rect: None,
            #[cfg(feature = "editor")]
            province_pixels_dirty_rect: None,
            #[cfg(feature = "editor")]
            biomes_dirty_rect: None,
            #[cfg(feature = "editor")]
            props_dirty: false,
            #[cfg(feature = "editor")]
            definitions_dirty: false,
            #[cfg(feature = "editor")]
            brush_world_pos: None,
            #[cfg(feature = "editor")]
            saved_map_filenames,
            #[cfg(feature = "editor")]
            cached_province_pixel_counts,
            #[cfg(feature = "editor")]
            cached_province_choices,
            #[cfg(feature = "editor")]
            cached_province_grid_rows: Vec::new(),
            #[cfg(feature = "editor")]
            cached_country_choices: Vec::new(),
            #[cfg(feature = "editor")]
            cached_ui_key: (u64::MAX, u64::MAX, u64::MAX, 0),
            #[cfg(feature = "editor")]
            cached_player_country: PlayerCountrySnapshot::default(),
            #[cfg(feature = "editor")]
            cached_player_key: (u64::MAX, u64::MAX, u64::MAX, u16::MAX, None),
            #[cfg(feature = "editor")]
            player_journal: vec![PlayerLogEntry {
                day: 0,
                message: "Хроника державы открыта.".to_string(),
            }],
            #[cfg(feature = "editor")]
            pending_def_owner_updates: BTreeMap::new(),
            #[cfg(feature = "editor")]
            pending_def_tax_updates: BTreeMap::new(),
            last_tick: Instant::now(),
            accumulator: crate::time_clock::step_duration(&client_time, 1).mul_f64(10.5/24.0),
            day_night_clock: crate::time_clock::DayNightClock::new(
                client_time.fixed_time_of_day,
            ),
        })
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        self.last_tick = Instant::now();
    }

    fn day_fraction(&self) -> f64 {
        let step = crate::time_clock::step_duration(&self.client_time, self.speed);
        (self.accumulator.as_secs_f64() / step.as_secs_f64()).clamp(0.0, 1.0)
    }

    pub fn set_speed(&mut self, speed: u8) {
        let fraction = self.day_fraction();
        self.speed = speed.clamp(1, 5);
        self.accumulator = crate::time_clock::step_duration(&self.client_time, self.speed).mul_f64(fraction);
    }

    pub fn step_one_day(&mut self) {
        self.world.step_day();
        self.province_dirty = true;
    }

    /// Продвигает симуляцию по фиксированному шагу времени в зависимости от скорости.
    /// Загружает и парсит все `.gui` шаблоны из `game/gui/` через `VfsRoot`.
    pub fn load_gui_documents(&self) -> Result<game_ui::GuiDocumentSet, String> {
        let gui_dir = self.project_dir.join(&self.vfs.manifest.paths.base_game).join("gui");
        if !gui_dir.is_dir() {
            return Ok(game_ui::GuiDocumentSet::default());
        }
        let entries = std::fs::read_dir(&gui_dir)
            .map_err(|e| format!("read_dir {} failed: {e}", gui_dir.display()))?;
        let mut files = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("gui") {
                let rel = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unknown.gui")
                    .to_string();
                let txt = std::fs::read_to_string(&p)
                    .map_err(|e| format!("read {} failed: {e}", p.display()))?;
                files.push((rel, txt));
            }
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        game_ui::GuiDocumentSet::parse_all(&files).map_err(|e| e.to_string())
    }

    fn current_lighting_preset(&self) -> u8 {
        let h = self.time_of_day_hours.rem_euclid(24.0);
        if (5.0..9.5).contains(&h) {
            0
        } else if (9.5..16.5).contains(&h) {
            1
        } else if (16.5..21.0).contains(&h) {
            2
        } else {
            3
        }
    }

    /// Возвращает кэшированный `game_ui::UiSnapshot`, пересобирая только при смене ревизии.
    pub fn game_ui_snapshot(&mut self) -> &game_ui::UiSnapshot {
        let paper_mode = self.style.paper_map_blend_override > 0.5;
        let preset = self.current_lighting_preset();
        let map_mode_u8 = self.style.map_mode.round().clamp(0.0, 2.0) as u8;
        let key = GameUiCacheKey {
            catalog_rev: self.catalog.revision.0,
            day: self.world.day,
            command_seq: self.world.command_seq,
            player_country_id: self.player_country_id,
            selected_province: self.selected_province,
            selected_army: self.selected_army,
            map_mode: map_mode_u8,
            paper_mode,
            lighting_preset: preset,
            paused: self.paused,
            speed: self.speed,
        };
        if self.cached_game_ui_key != key {
            self.cached_game_ui_key = key;
            let rev = self.cached_game_ui_snapshot.revision.wrapping_add(1).max(1);
            self.cached_game_ui_snapshot = self.build_game_ui_snapshot(rev, paper_mode, preset);
        }
        let minute = (self.day_fraction()*1440.0).min(1439.0) as u16;
        if self.cached_game_ui_snapshot.sim_minute != minute {
            self.cached_game_ui_snapshot.sim_minute = minute;
            self.cached_game_ui_snapshot.revision = self.cached_game_ui_snapshot.revision.wrapping_add(1);
        }
        &self.cached_game_ui_snapshot
    }

    fn build_game_ui_snapshot(
        &self,
        revision: u64,
        paper_mode: bool,
        lighting_preset: u8,
    ) -> game_ui::UiSnapshot {
        let cid_u16 = self.player_country_id;
        let cid = cid_u16 as usize;
        let c_def = self.catalog.country_by_owner_id(cid_u16);
        let country_name = c_def
            .map(|c| c.name_ru.clone())
            .unwrap_or_else(|| country_name(cid_u16).to_string());
        let country_color = c_def.map(|c| c.color).unwrap_or([130, 145, 165]);

        let treasury_raw = self.world.country_treasuries.get(cid).map(|t| t.raw()).unwrap_or(0);
        let tax_rate_raw = self.world.country_tax_rates.get(cid).map(|r| r.raw()).unwrap_or(0);
        let max_tax_rate_raw = self.world.rules.defines.max_tax_rate.raw();
        let bundle = self.world.mechanics.country_modifiers.get(cid).copied().unwrap_or_default();

        let mut total_population = 0i64;
        let mut monthly_tax_income_raw = 0i128;
        let mut monthly_upkeep_raw = 0i128;
        let mut provinces = Vec::new();
        let tax_mult = bundle.tax_multiplier().raw() as i128;
        let scale = 10_000i128;

        for (idx, def) in self.map.definitions.iter().enumerate() {
            if def.is_sea {
                continue;
            }
            let owner = self.world.owners.get(idx).copied().unwrap_or(def.owner_id);
            if owner != cid_u16 {
                continue;
            }
            let pop = self.world.pops.total_population_for_province(idx);
            total_population = total_population.saturating_add(pop);
            let tax_raw = self.world.tax_income.get(idx).map(|t| t.raw()).unwrap_or(0);
            if pop > 0 && tax_raw > 0 {
                let step1 = (tax_raw as i128 * tax_rate_raw as i128) / scale;
                monthly_tax_income_raw += (step1 * tax_mult) / scale;
            }
            let prov_buildings = self.world.buildings.province_buildings(idx as u32);
            let mut has_stalled = false;
            for pb in prov_buildings {
                if let Some(b_rule) = self.world.rules.building_rule(pb.building_id) {
                    monthly_upkeep_raw += (b_rule.upkeep_treasury.raw() as i128) * (pb.level as i128);
                }
                if !matches!(pb.stall_reason, core_sim::BuildingStallReason::None) {
                    has_stalled = true;
                }
            }
            let (cx, cz) = self
                .province_centers
                .get(idx)
                .copied()
                .unwrap_or((self.map.width as f32 * 0.5, self.map.height as f32 * 0.5));
            provinces.push(game_ui::UiProvince {
                id: def.id,
                name: def.name.clone(),
                terrain: def.terrain.clone(),
                terrain_ru: terrain_label_ru(&def.terrain).to_string(),
                is_sea: false,
                owner,
                owner_name: country_name.clone(),
                owner_color: country_color,
                tax_raw,
                population: pop,
                rgo_label: None,
                rgo_icon: None,
                pops: Vec::new(),
                buildings: Vec::new(),
                has_stalled,
                fort: None,
                center_x: cx,
                center_z: cz,
            });
        }
        provinces.sort_by(|a, b| b.population.cmp(&a.population).then_with(|| a.id.cmp(&b.id)));
        let capital_pos = provinces.first().map(|p| (p.id, p.center_x, p.center_z));

        let monthly_tax_i64 = monthly_tax_income_raw.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let monthly_upkeep_i64 = monthly_upkeep_raw.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let net_treasury_delta_raw = monthly_tax_i64.saturating_sub(monthly_upkeep_i64);

        let mut goods = Vec::with_capacity(self.catalog.goods.len());
        if cid < self.world.country_treasuries.len() {
            for (g_idx, g_def) in self.catalog.goods.iter().enumerate() {
                let flow = self.world.good_flows.get(cid, g_idx);
                goods.push(game_ui::UiGood {
                    id: g_def.id.clone(),
                    name_ru: g_def.name_ru.clone(),
                    category: g_def.category.clone(),
                    icon_path: good_icon_path(&g_def.id, &g_def.category),
                    base_price_raw: g_def.base_price.raw(),
                    amount_raw: self.world.mechanics.good_amount(cid, g_idx).raw(),
                    from_rgo_raw: flow.from_rgo.raw(),
                    from_buildings_raw: flow.from_buildings.raw(),
                    to_buildings_raw: flow.to_buildings.raw(),
                    to_pops_raw: flow.to_pops.raw(),
                    net_delta_raw: flow.net_delta.raw(),
                });
            }
        }

        let build_decree = |m_idx: usize,
                            mech_id: MechanicId,
                            a_idx: usize,
                            a_def: &vfs_parser::MechanicActionDef,
                            a_rule: &core_sim::MechanicActionRule|
         -> game_ui::UiDecree {
            let cd = self.world.mechanics.cooldown_remaining(cid_u16, mech_id, a_idx as u16);
            let mut can_trigger = cd == 0 && treasury_raw >= a_rule.treasury_cost.raw();
            let mut cost_parts = Vec::new();
            if a_rule.treasury_cost.raw() > 0 {
                let ok = treasury_raw >= a_rule.treasury_cost.raw();
                cost_parts.push((format!("казна {}", game_ui::format_clean(a_rule.treasury_cost.raw())), ok));
            }
            if a_rule.pool_cost.raw() > 0 {
                let avail = self
                    .world
                    .mechanics
                    .pool_value(cid_u16, mech_id)
                    .map(|v| v.raw())
                    .unwrap_or(0);
                let ok = avail >= a_rule.pool_cost.raw();
                if !ok {
                    can_trigger = false;
                }
                cost_parts.push((
                    format!("резерв {}", game_ui::format_clean(a_rule.pool_cost.raw())),
                    ok,
                ));
            }
            for &(gid, g_cost) in &a_rule.good_costs {
                let gi_opt = self.world.rules.good_index(gid);
                let have = gi_opt.map(|gi| self.world.mechanics.good_amount(cid, gi).raw()).unwrap_or(0);
                let ok = gi_opt.is_some() && have >= g_cost.raw();
                if !ok {
                    can_trigger = false;
                }
                let gn = gi_opt.and_then(|gi| self.catalog.goods.get(gi)).map(|g| g.name_ru.as_str()).unwrap_or("товар");
                cost_parts.push((format!("{} {}", gn, game_ui::format_clean(g_cost.raw())), ok));
            }
            let disabled_reason = if cd > 0 {
                Some(format!("Перезарядка ({cd} дн.)"))
            } else if !can_trigger {
                Some("Недостаточно ресурсов".to_string())
            } else {
                None
            };
            let effects = declarative_effect_lines(&self.catalog, &a_def.effects);
            game_ui::UiDecree {
                mechanic_id: m_idx as u16,
                action_idx: a_idx as u16,
                label_ru: a_def.name_ru.clone(),
                cost_parts,
                effects,
                cooldown_days: cd,
                max_cooldown_days: a_def.cooldown_days.max(1) as i32,
                can_trigger,
                disabled_reason,
            }
        };

        let mut gauges = Vec::new();
        let mut pools = Vec::new();
        let mut councils = Vec::new();
        let mut situations = Vec::new();
        let mut decrees = Vec::new();
        let mut active_modifiers = Vec::new();
        if cid < self.world.country_treasuries.len() {
            for (m_idx, mech_def) in self.catalog.mechanics.iter().enumerate() {
                let mech_id = MechanicId(m_idx as u16);
                let Some(mech_rule) = self.world.rules.mechanic_rule(mech_id) else {
                    continue;
                };
                if !mech_rule.is_enabled_for(cid_u16) {
                    continue;
                }
                match (&mech_def.archetype, &mech_rule.kind) {
                    (MechanicArchetype::Gauge { thresholds, actions, .. }, MechanicKindRule::Gauge { min, max, monthly_drift, .. }) => {
                        if let Some(g_idx) = self.world.mechanics.gauge_index(cid_u16, mech_id) {
                            let gs = self.world.mechanics.gauges[g_idx];
                            let ati = gs.active_threshold.map(|i| i as usize);
                            let threshold_name = ati.and_then(|ti| thresholds.get(ti)).map(|t| t.name_ru.clone());
                            let t_mod_id = ati.and_then(|ti| thresholds.get(ti)).and_then(|t| t.modifier.as_ref());
                            let threshold_modifier_name = t_mod_id.and_then(|mid| self.catalog.modifiers.iter().find(|m| m.id == *mid)).map(|m| m.name_ru.clone());
                            if let Some(mid) = t_mod_id
                                && let Some(m_def) = self.catalog.modifiers.iter().find(|m| m.id == *mid)
                            {
                                active_modifiers.push(game_ui::UiModifier {
                                    name_ru: m_def.name_ru.clone(),
                                    source_ru: format!("Шкала «{}»", mech_def.name_ru),
                                    days_remaining: None,
                                    effects: modifier_effects_list_plain(&m_def.effects),
                                });
                            }
                            let t_snaps = thresholds
                                .iter()
                                .enumerate()
                                .map(|(ti, t)| game_ui::UiThreshold {
                                    name_ru: t.name_ru.clone(),
                                    min_raw: t.min.raw(),
                                    max_raw: t.max.raw(),
                                    modifier_name: t.modifier.as_ref().and_then(|mid| self.catalog.modifiers.iter().find(|m| m.id == *mid)).map(|m| m.name_ru.clone()),
                                    is_active: ati == Some(ti),
                                })
                                .collect();
                            let act_snaps = actions
                                .iter()
                                .enumerate()
                                .filter_map(|(ai, ad)| Some(build_decree(m_idx, mech_id, ai, ad, mech_rule.actions().get(ai)?)))
                                .collect();
                            gauges.push(game_ui::UiGauge {
                                mechanic_id: m_idx as u16,
                                name_ru: mech_def.name_ru.clone(),
                                value_raw: gs.value.raw(),
                                min_raw: min.raw(),
                                max_raw: max.raw(),
                                base_drift_raw: monthly_drift.raw(),
                                total_drift_raw: monthly_drift.raw().saturating_add(bundle.stability_drift.raw()),
                                threshold_name,
                                threshold_modifier_name,
                                thresholds: t_snaps,
                                actions: act_snaps,
                            });
                        }
                    }
                    (MechanicArchetype::ButtonSet { actions }, MechanicKindRule::ButtonSet { .. }) => {
                        for (ai, ad) in actions.iter().enumerate() {
                            if let Some(ar) = mech_rule.actions().get(ai) {
                                decrees.push(build_decree(m_idx, mech_id, ai, ad, ar));
                            }
                        }
                    }
                    (
                        MechanicArchetype::Pool {
                            min,
                            max,
                            monthly_income,
                            actions,
                            ..
                        },
                        MechanicKindRule::Pool { .. },
                    ) => {
                        if let Some(p_idx) = self.world.mechanics.pool_index(cid_u16, mech_id) {
                            let ps = self.world.mechanics.pools[p_idx];
                            let act_snaps = actions
                                .iter()
                                .enumerate()
                                .filter_map(|(ai, ad)| Some(build_decree(m_idx, mech_id, ai, ad, mech_rule.actions().get(ai)?)))
                                .collect();
                            pools.push(game_ui::UiPool {
                                mechanic_id: m_idx as u16,
                                name_ru: mech_def.name_ru.clone(),
                                value_raw: ps.value.raw(),
                                min_raw: min.raw(),
                                max_raw: max.raw(),
                                monthly_income_raw: monthly_income.raw(),
                                actions: act_snaps,
                            });
                        }
                    }
                    (
                        MechanicArchetype::Council { seats, actions, .. },
                        MechanicKindRule::Council { .. },
                    ) => {
                        let mut seat_snaps = Vec::with_capacity(seats.len());
                        for (seat_idx, seat_def) in seats.iter().enumerate() {
                            let Some(state_idx) = self
                                .world
                                .mechanics
                                .council_seat_index(cid_u16, mech_id, seat_idx as u16)
                            else {
                                continue;
                            };
                            let seat_state = self.world.mechanics.council_seats[state_idx];
                            // Пассивный модификатор места выбирается по тем же порогам, что и в симуляции.
                            let active_mod_id =
                                if seat_state.loyalty.raw() >= seat_def.high_loyalty_threshold.raw() {
                                    seat_def.high_loyalty_modifier.as_ref()
                                } else if seat_state.loyalty.raw()
                                    <= seat_def.low_loyalty_threshold.raw()
                                {
                                    seat_def.low_loyalty_modifier.as_ref()
                                } else {
                                    None
                                };
                            let active_modifier_name = active_mod_id
                                .and_then(|mid| {
                                    self.catalog.modifiers.iter().find(|m| m.id == *mid)
                                })
                                .map(|m| m.name_ru.clone());
                            if let Some(mid) = active_mod_id
                                && let Some(m_def) =
                                    self.catalog.modifiers.iter().find(|m| m.id == *mid)
                            {
                                active_modifiers.push(game_ui::UiModifier {
                                    name_ru: m_def.name_ru.clone(),
                                    source_ru: format!(
                                        "Совет «{}» · {}",
                                        mech_def.name_ru, seat_def.name_ru
                                    ),
                                    days_remaining: None,
                                    effects: modifier_effects_list_plain(&m_def.effects),
                                });
                            }
                            seat_snaps.push(game_ui::UiCouncilSeat {
                                name_ru: seat_def.name_ru.clone(),
                                influence_raw: seat_state.influence.raw(),
                                loyalty_raw: seat_state.loyalty.raw(),
                                active_modifier_name,
                                actions: Vec::new(),
                            });
                        }
                        let act_snaps = actions
                            .iter()
                            .enumerate()
                            .filter_map(|(ai, ad)| Some(build_decree(m_idx, mech_id, ai, ad, mech_rule.actions().get(ai)?)))
                            .collect();
                        councils.push(game_ui::UiCouncil {
                            mechanic_id: m_idx as u16,
                            name_ru: mech_def.name_ru.clone(),
                            seats: seat_snaps,
                            actions: act_snaps,
                        });
                    }
                    (
                        MechanicArchetype::Situation {
                            min,
                            max,
                            monthly_drift,
                            phases,
                            actions,
                            ..
                        },
                        MechanicKindRule::Situation { .. },
                    ) => {
                        if let Some(s_idx) = self.world.mechanics.situation_index(cid_u16, mech_id) {
                            let ss = self.world.mechanics.situations[s_idx];
                            let api = ss.active_phase_idx.map(|i| i as usize);
                            let phase_name = api
                                .and_then(|i| phases.get(i))
                                .map(|p| p.name_ru.clone());
                            let modifier_name = api
                                .and_then(|i| phases.get(i))
                                .and_then(|p| p.modifier.as_ref())
                                .and_then(|mid| {
                                    self.catalog.modifiers.iter().find(|m| m.id == *mid)
                                })
                                .map(|m| m.name_ru.clone());
                            let phase_snaps = phases
                                .iter()
                                .enumerate()
                                .map(|(pi, p)| game_ui::UiSituationPhase {
                                    name_ru: p.name_ru.clone(),
                                    min_raw: p.range[0].raw(),
                                    max_raw: p.range[1].raw(),
                                    is_active: ss.active && api == Some(pi),
                                    modifier_name: p.modifier.as_ref().and_then(|mid| {
                                        self.catalog
                                            .modifiers
                                            .iter()
                                            .find(|m| m.id == *mid)
                                            .map(|m| m.name_ru.clone())
                                    }),
                                })
                                .collect();
                            let act_snaps = actions
                                .iter()
                                .enumerate()
                                .filter_map(|(ai, ad)| Some(build_decree(m_idx, mech_id, ai, ad, mech_rule.actions().get(ai)?)))
                                .collect();
                            situations.push(game_ui::UiSituation {
                                mechanic_id: m_idx as u16,
                                name_ru: mech_def.name_ru.clone(),
                                value_raw: ss.value.raw(),
                                min_raw: min.raw(),
                                max_raw: max.raw(),
                                drift_raw: monthly_drift.raw(),
                                active: ss.active,
                                phase_name,
                                modifier_name,
                                phases: phase_snaps,
                                actions: act_snaps,
                            });
                        }
                    }
                    _ => {}
                }
            }
            for tm in &self.world.mechanics.timed_modifiers {
                if tm.country_id == cid_u16
                    && let Some(m_def) = self.catalog.modifiers.get(tm.modifier_id.0 as usize)
                {
                    active_modifiers.push(game_ui::UiModifier {
                        name_ru: m_def.name_ru.clone(),
                        source_ru: "Временный".to_string(),
                        days_remaining: Some(tm.days_remaining),
                        effects: modifier_effects_list_plain(&m_def.effects),
                    });
                }
            }
            let happy_flags = self.world.compute_happy_pop_flags();
            let pt_count = self.world.rules.pop_types.len();
            if pt_count > 0 && happy_flags.len() >= (cid + 1) * pt_count {
                let rs = cid * pt_count;
                for (pt_idx, pt_rule) in self.world.rules.pop_types.iter().enumerate() {
                    if happy_flags[rs + pt_idx]
                        && let Some(mid) = pt_rule.modifier_when_happy
                        && let Some(m_def) = self.catalog.modifiers.get(mid.0 as usize)
                    {
                        let pn = self.catalog.pop_types.get(pt_idx).map(|p| p.name_ru.as_str()).unwrap_or("Попы");
                        active_modifiers.push(game_ui::UiModifier {
                            name_ru: m_def.name_ru.clone(),
                            source_ru: format!("Довольные «{pn}»"),
                            days_remaining: None,
                            effects: modifier_effects_list_plain(&m_def.effects),
                        });
                    }
                }
            }
        }

        // Страты Попов.
        let mut pop_totals = vec![0i64; self.catalog.pop_types.len()];
        let mut pop_happy = vec![0i128; self.catalog.pop_types.len()];
        let mut pop_lit = vec![0i128; self.catalog.pop_types.len()];
        for (idx, def) in self.map.definitions.iter().enumerate() {
            if def.is_sea || self.world.owners.get(idx).copied().unwrap_or(def.owner_id) != cid_u16 {
                continue;
            }
            for c_idx in self.world.pops.province_slice(idx) {
                let pt = self.world.pops.type_id[c_idx].0 as usize;
                if pt < pop_totals.len() {
                    let sz = self.world.pops.size[c_idx].max(0);
                    pop_totals[pt] = pop_totals[pt].saturating_add(sz);
                    pop_happy[pt] += (sz as i128) * (self.world.pops.happiness[c_idx].raw() as i128);
                    pop_lit[pt] += (sz as i128) * (self.world.pops.literacy[c_idx].raw() as i128);
                }
            }
        }
        let happy_all = self.world.compute_happy_pop_flags();
        let pt_r = self.world.rules.pop_types.len();
        let pop_strata = self
            .catalog
            .pop_types
            .iter()
            .enumerate()
            .map(|(pi, pd)| {
                let sz = pop_totals[pi];
                game_ui::UiPopStratum {
                    name_ru: pd.name_ru.clone(),
                    strata: pd.strata.clone(),
                    color: pd.color,
                    total_size: sz,
                    avg_happiness_raw: if sz > 0 { (pop_happy[pi] / sz as i128) as i64 } else { 0 },
                    avg_literacy_raw: if sz > 0 { (pop_lit[pi] / sz as i128) as i64 } else { pd.literacy_base.raw() },
                    political_weight_raw: pd.political_weight.raw(),
                    is_happy_modifier_active: pt_r > 0 && happy_all.get(cid * pt_r + pi).copied().unwrap_or(false),
                }
            })
            .collect();

        // Первое неразрешённое событие державы из `pending_events` (сортировка по дню и ID).
        let pending_event = self
            .world
            .mechanics
            .pending_events
            .iter()
            .filter(|pe| pe.country_id == cid_u16)
            .min_by_key(|pe| (pe.triggered_day, pe.event_id.0))
            .and_then(|pe| {
                let rule = self.world.rules.event_rule(pe.event_id)?;
                Some(game_ui::UiPendingEvent {
                    event_id: pe.event_id.0,
                    title_ru: rule.title.clone(),
                    desc_ru: rule.desc.clone(),
                    options: rule
                        .options
                        .iter()
                        .map(|o| game_ui::UiPendingOption {
                            label_ru: o.label.clone(),
                            effects: effect_rule_lines(&self.catalog, &self.world.rules, &o.effects),
                        })
                        .collect(),
                })
            });

        // Алерты.
        let mut alerts = Vec::new();
        if let Some(ev) = &pending_event {
            alerts.push(game_ui::UiAlert {
                kind: game_ui::UiAlertKind::GaugeThreshold,
                severity: game_ui::UiAlertSeverity::Critical,
                title: "Требуется решение".to_string(),
                detail: ev.title_ru.clone(),
                count: 1,
                icon_path: "gfx/ui/icons/seal.png".to_string(),
                target_tab: Some(game_ui::UiDrawerTab::Mechanics),
                focus_province: None,
            });
        }
        let ready_count = gauges.iter().flat_map(|g| g.actions.iter()).chain(decrees.iter()).filter(|a| a.can_trigger).count();
        if ready_count > 0 {
            alerts.push(game_ui::UiAlert {
                kind: game_ui::UiAlertKind::ReadyDecree,
                severity: game_ui::UiAlertSeverity::Info,
                title: "Доступны указы".to_string(),
                detail: format!("Готово к применению указов: {ready_count}"),
                count: ready_count,
                icon_path: "gfx/ui/icons/seal.png".to_string(),
                target_tab: Some(game_ui::UiDrawerTab::Mechanics),
                focus_province: None,
            });
        }
        let low_gauges = gauges.iter().filter(|g| (g.value_raw - g.min_raw) * 100 / (g.max_raw - g.min_raw).max(1) < 35).count();
        if low_gauges > 0 {
            alerts.push(game_ui::UiAlert {
                kind: game_ui::UiAlertKind::GaugeThreshold,
                severity: game_ui::UiAlertSeverity::Critical,
                title: "Низкая стабильность".to_string(),
                detail: "Требуется внимание к шкалам державы".to_string(),
                count: low_gauges,
                icon_path: "gfx/ui/icons/astrolabe.png".to_string(),
                target_tab: Some(game_ui::UiDrawerTab::Mechanics),
                focus_province: None,
            });
        }

        let selected_province = self.selected_province.and_then(|pid| {
            let idx = self.map.index_of_id(pid)?;
            let def = self.map.definitions.get(idx)?;
            let owner = self.world.owners.get(idx).copied().unwrap_or(def.owner_id);
            let o_def = self.catalog.country_by_owner_id(owner);
            let o_name = o_def.map(|c| c.name_ru.clone()).unwrap_or_else(|| crate::session::country_name(owner).to_string());
            let o_col = o_def.map(|c| c.color).unwrap_or([120, 120, 120]);
            let tax_raw = self.world.tax_income.get(idx).map(|t| t.raw()).unwrap_or(0);
            let pop = self.world.pops.total_population_for_province(idx);
            let (rgo_label, rgo_icon) = self
                .world
                .province_rgo_good
                .get(idx)
                .copied()
                .flatten()
                .and_then(|gid| {
                    let gd = self.catalog.goods.get(gid.0 as usize)?;
                    let out = self.world.province_rgo_output.get(idx).copied().unwrap_or(Fixed64::ZERO);
                    Some((
                        Some(format!("{} ({}/м)", gd.name_ru, game_ui::format_clean(out.raw()))),
                        Some(good_icon_path(&gd.id, &gd.category)),
                    ))
                })
                .unwrap_or((None, None));
            let mut buildings = Vec::new();
            if !def.is_sea && owner > 0 {
                let tr = self.world.country_treasuries.get(owner as usize).map(|t| t.raw()).unwrap_or(0);
                for (bi, bd) in self.catalog.buildings.iter().enumerate() {
                    let bid = core_sim::BuildingId(bi as u16);
                    let pb = self.world.buildings.get(idx as u32, bid);
                    let level = pb.map(|p| p.level).unwrap_or(0);
                    let max_level = bd.max_level.max(1) as u16;
                    let mut can_build = tr >= bd.build_cost_treasury.raw() && level < max_level;
                    let mut cost_parts = Vec::new();
                    if bd.build_cost_treasury.raw() > 0 {
                        cost_parts.push(format!("{} казны", game_ui::format_clean(bd.build_cost_treasury.raw())));
                    }
                    if let Some(br) = self.world.rules.building_rule(bid) {
                        for &(gid, gc) in &br.build_cost_goods {
                            if let Some(gi) = self.world.rules.good_index(gid) {
                                if self.world.mechanics.good_amount(owner as usize, gi).raw() < gc.raw() {
                                    can_build = false;
                                }
                                let gn = self.catalog.goods.get(gi).map(|g| g.name_ru.as_str()).unwrap_or("товар");
                                cost_parts.push(format!("{} {}", game_ui::format_clean(gc.raw()), gn));
                            }
                        }
                    }
                    let icon_path = if bd.id.contains("farm") || bd.name_ru.to_lowercase().contains("ферм") {
                        "gfx/ui/icons/good_food.png"
                    } else if bd.id.contains("quarry") || bd.name_ru.to_lowercase().contains("карьер") {
                        "gfx/ui/icons/good_ore.png"
                    } else {
                        "gfx/ui/icons/good_tools.png"
                    }
                    .to_string();
                    buildings.push(game_ui::UiBuilding {
                        building_id: bi as u16,
                        name_ru: bd.name_ru.clone(),
                        icon_path,
                        level,
                        max_level,
                        active_last_month: pb.is_some_and(|p| p.active_last_month),
                        stall_label: None,
                        cost_summary: if cost_parts.is_empty() { "бесплатно".to_string() } else { cost_parts.join(", ") },
                        can_build,
                    });
                }
            }
            let mut pop_totals = vec![0i64; self.catalog.pop_types.len()];
            for c_idx in self.world.pops.province_slice(idx) {
                let pt = self.world.pops.type_id[c_idx].0 as usize;
                if pt < pop_totals.len() {
                    pop_totals[pt] += self.world.pops.size[c_idx].max(0);
                }
            }
            const POP_PALETTE: [[u8; 3]; 5] = [
                [86, 156, 214],
                [198, 134, 66],
                [218, 178, 86],
                [92, 194, 138],
                [168, 118, 198],
            ];
            let pops = self
                .catalog
                .pop_types
                .iter()
                .enumerate()
                .filter_map(|(pi, pt)| {
                    let cnt = pop_totals.get(pi).copied().unwrap_or(0);
                    (cnt > 0).then(|| (pt.name_ru.clone(), cnt, POP_PALETTE[pi % POP_PALETTE.len()]))
                })
                .collect();
            let (cx, cz) = self.province_centers.get(idx).copied().unwrap_or((0.0, 0.0));
            Some(game_ui::UiProvince {
                id: def.id,
                name: def.name.clone(),
                terrain: def.terrain.clone(),
                terrain_ru: terrain_label_ru(&def.terrain).to_string(),
                is_sea: def.is_sea,
                owner,
                owner_name: o_name,
                owner_color: o_col,
                tax_raw,
                population: pop,
                rgo_label,
                rgo_icon,
                pops,
                buildings,
                has_stalled: false,
                fort: self.world.military.forts.get(&(idx as u32)).map(|f| {
                    let occ_id = f.occupier.map(|c| c.0);
                    let occ_name = occ_id.map(|oid| {
                        self.catalog
                            .country_by_owner_id(oid)
                            .map(|c| c.name_ru.clone())
                            .unwrap_or_else(|| format!("Держава #{oid}"))
                    });
                    game_ui::UiProvinceFort {
                        fort_level: f.fort_level,
                        wall_integrity_raw: f.wall_integrity.raw(),
                        fort_supply_raw: f.fort_supply.raw(),
                        occupier_id: occ_id,
                        occupier_name: occ_name,
                    }
                }),
                center_x: cx,
                center_z: cz,
            })
        });

        let countries = self
            .catalog
            .countries
            .iter()
            .map(|c| game_ui::UiCountryChoice {
                owner_id: c.map_owner_id,
                name_ru: c.name_ru.clone(),
                color: c.color,
            })
            .collect();

        let unit_types = self
            .catalog
            .units
            .iter()
            .enumerate()
            .map(|(i, u)| game_ui::UiUnitType {
                id: i as u16,
                name_ru: u.name_ru.clone(),
                category: u.category.clone(),
                cost_raw: u.cost_treasury.raw(),
            })
            .collect();

        let active_wars = self
            .world
            .military
            .war_pairs
            .iter()
            .filter_map(|&(a, b)| {
                if a.0 == cid_u16 {
                    Some(b.0)
                } else if b.0 == cid_u16 {
                    Some(a.0)
                } else {
                    None
                }
            })
            .collect();

        let armies = self
            .world
            .military
            .armies
            .iter()
            .filter_map(|(aid, army)| {
                let def = self.map.definitions.get(army.location as usize)?;
                let (o_name, o_col) = self
                    .catalog
                    .country_by_owner_id(army.owner.0)
                    .map(|c| (c.name_ru.clone(), c.color))
                    .unwrap_or_else(|| (format!("Держава #{}", army.owner.0), [140, 140, 140]));
                let mut total_men: i128 = 0;
                let mut morale_pct_sum: i128 = 0;
                let mut reg_cnt: i128 = 0;
                for r in &army.regiments {
                    total_men += i128::from(r.manpower.raw().max(0));
                    if let Some(rule) = self.world.rules.unit_type_rule(r.unit_type)
                        && rule.max_morale.raw() > 0
                    {
                        morale_pct_sum +=
                            i128::from(r.morale.raw().max(0)) * 100 / i128::from(rule.max_morale.raw());
                        reg_cnt += 1;
                    }
                }
                let avg_morale_pct = if reg_cnt > 0 {
                    (morale_pct_sum / reg_cnt).clamp(0, 100) as u8
                } else {
                    0
                };
                let path_provinces = army
                    .path
                    .iter()
                    .filter_map(|&p| self.map.definitions.get(p as usize).map(|d| u32::from(d.id)))
                    .collect();
                Some(game_ui::UiArmy {
                    id: aid.0,
                    owner: army.owner.0,
                    owner_name: o_name,
                    owner_color: o_col,
                    province_id: u32::from(def.id),
                    total_manpower_raw: total_men.clamp(0, i64::MAX as i128) as i64,
                    avg_morale_pct,
                    supply_days_raw: army.supply_days.raw(),
                    regiment_count: army.regiments.len(),
                    is_moving: !army.path.is_empty(),
                    in_combat: army.in_combat.is_some(),
                    retreating: army.retreating_to.is_some(),
                    path_provinces,
                    screen_pos: None,
                })
            })
            .collect();

        let combats = self
            .world
            .military
            .combats
            .iter()
            .filter_map(|(cid_combat, c)| {
                let def = self.map.definitions.get(c.province_id as usize)?;
                let a = self.world.military.armies.get(&c.attacker)?;
                let d = self.world.military.armies.get(&c.defender)?;
                let (a_name, a_col) = self
                    .catalog
                    .country_by_owner_id(a.owner.0)
                    .map(|ct| (ct.name_ru.clone(), ct.color))
                    .unwrap_or_else(|| (format!("Держава #{}", a.owner.0), [180, 120, 120]));
                let (d_name, d_col) = self
                    .catalog
                    .country_by_owner_id(d.owner.0)
                    .map(|ct| (ct.name_ru.clone(), ct.color))
                    .unwrap_or_else(|| (format!("Держава #{}", d.owner.0), [120, 120, 180]));
                let a_men: i128 = a.regiments.iter().map(|r| i128::from(r.manpower.raw().max(0))).sum();
                let d_men: i128 = d.regiments.iter().map(|r| i128::from(r.manpower.raw().max(0))).sum();
                let phase_ru = match c.phase {
                    core_sim::CombatPhase::Skirmish => "Перестрелка",
                    core_sim::CombatPhase::Shock => "Шок",
                    core_sim::CombatPhase::Pursuit => "Преследование",
                }
                .to_string();
                let a_tac = c
                    .attacker_tactic
                    .and_then(|t| self.catalog.tactics.get(t.0 as usize))
                    .map(|t| t.name_ru.clone());
                let d_tac = c
                    .defender_tactic
                    .and_then(|t| self.catalog.tactics.get(t.0 as usize))
                    .map(|t| t.name_ru.clone());
                Some(game_ui::UiCombat {
                    id: cid_combat.0,
                    province_id: u32::from(def.id),
                    province_name: def.name.clone(),
                    phase_ru,
                    attacker_name: a_name,
                    attacker_color: a_col,
                    attacker_men_raw: a_men.clamp(0, i64::MAX as i128) as i64,
                    attacker_tactic: a_tac,
                    defender_name: d_name,
                    defender_color: d_col,
                    defender_men_raw: d_men.clamp(0, i64::MAX as i128) as i64,
                    defender_tactic: d_tac,
                    screen_pos: None,
                })
            })
            .collect();

        game_ui::UiSnapshot {
            revision,
            day: self.world.day,
            paused: self.paused,
            speed: self.speed,
            map_mode: self.style.map_mode.round().clamp(0.0, 2.0) as u8,
            paper_mode,
            sim_minute: (self.day_fraction()*1440.0).min(1439.0) as u16,
            time_of_day_hours: self.time_of_day_hours,
            lighting_preset,
            country_id: cid_u16,
            country_name,
            country_color,
            province_count: provinces.len(),
            treasury_raw,
            monthly_tax_income_raw: monthly_tax_i64,
            monthly_upkeep_raw: monthly_upkeep_i64,
            net_treasury_delta_raw,
            tax_rate_raw,
            max_tax_rate_raw,
            total_population,
            tax_income_mult_raw: bundle.tax_income_mult.raw(),
            pop_growth_mult_raw: bundle.pop_growth_mult.raw(),
            stability_drift_raw: bundle.stability_drift.raw(),
            goods,
            max_pinned_goods: 6,
            gauges,
            pools,
            councils,
            situations,
            decrees,
            active_modifiers,
            pending_event,
            pop_strata,
            provinces,
            countries,
            journal: self.game_ui_journal.iter().rev().cloned().collect(),
            alerts,
            selected_province,
            capital_pos,
            unit_types,
            active_wars,
            armies,
            combats,
            selected_army_id: self.selected_army,
            selected_army_path_screen: Vec::new(),
        }
    }

    /// Проецирует мировые координаты армий, боёв и маршрута выбранной армии на экран.
    pub fn project_military_overlays(&mut self, camera: &crate::camera::StrategyCamera, width: f32, height: f32) {
        let vp = glam::Vec2::new(width, height);
        for army in &mut self.cached_game_ui_snapshot.armies {
            let pos = self
                .map
                .index_of_id(army.province_id as u16)
                .and_then(|idx| self.province_centers.get(idx).copied())
                .and_then(|(cx, cz)| camera.world_to_screen(glam::Vec3::new(cx, 1.0, cz), vp));
            army.screen_pos = pos.map(|p| [p.x, p.y]);
        }
        for combat in &mut self.cached_game_ui_snapshot.combats {
            let pos = self
                .map
                .index_of_id(combat.province_id as u16)
                .and_then(|idx| self.province_centers.get(idx).copied())
                .and_then(|(cx, cz)| camera.world_to_screen(glam::Vec3::new(cx, 1.0, cz), vp));
            combat.screen_pos = pos.map(|p| [p.x, p.y]);
        }
        self.cached_game_ui_snapshot.selected_army_path_screen.clear();
        if let Some(sel_id) = self.selected_army
            && let Some(army) = self
                .cached_game_ui_snapshot
                .armies
                .iter()
                .find(|a| a.id == sel_id)
        {
            let mut pts = Vec::new();
            if let Some(sp) = army.screen_pos {
                pts.push(sp);
            }
            for &pid in &army.path_provinces {
                if let Some(idx) = self.map.index_of_id(pid as u16)
                    && let Some(&(cx, cz)) = self.province_centers.get(idx)
                    && let Some(sp) = camera.world_to_screen(glam::Vec3::new(cx, 1.0, cz), vp)
                {
                    pts.push([sp.x, sp.y]);
                }
            }
            self.cached_game_ui_snapshot.selected_army_path_screen = pts;
        }
    }

    /// Отправляет выбранную армию на указанный растровый ID провинции (ПКМ по карте).
    pub fn move_selected_army_to(&mut self, raster_province_id: u16) {
        let Some(aid) = self.selected_army else {
            return;
        };
        let Some(dense) = self.map.index_of_id(raster_province_id) else {
            return;
        };
        let cmd = Command::MoveArmy {
            army_id: core_sim::ArmyId(aid),
            target: dense as u32,
        };
        match self.world.apply_command(&cmd) {
            Ok(CommandOutcome::Applied) => {
                self.province_dirty = true;
                self.push_game_ui_journal(format!("Марш армии #{aid} к провинции #{raster_province_id}"));
            }
            Ok(CommandOutcome::NoOp) => {}
            Err(err) => {
                self.push_game_ui_journal(format!("Марш невозможен: {err}"));
            }
        }
    }

    /// Применяет действия из `game_ui`. Возвращает `(Option<фокус_камеры>, switch_to_editor)`.
    pub fn apply_game_ui_actions(&mut self, actions: Vec<game_ui::UiAction>) -> (Option<(f32, f32)>, bool) {
        let mut focus = None;
        let mut switch_to_editor = false;
        for act in actions {
            match act {
                game_ui::UiAction::TogglePause => self.toggle_pause(),
                game_ui::UiAction::SetPaused(p) => {
                    if self.paused != p {
                        self.toggle_pause();
                    }
                }
                game_ui::UiAction::SetSpeed(s) => self.set_speed(s),
                game_ui::UiAction::SwitchToEditor => switch_to_editor = true,
                game_ui::UiAction::SelectPlayerCountry(cid) => {
                    self.player_country_id = cid;
                }
                game_ui::UiAction::SetCountryTaxRate { country_id, rate_raw } => {
                    let cmd = Command::SetCountryTaxRate {
                        country_id,
                        rate: Fixed64::from_raw(rate_raw),
                    };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                    }
                }
                game_ui::UiAction::TriggerDecree { country_id, mechanic_id, action_idx } => {
                    let cmd = Command::TriggerMechanicAction { country_id, mechanic_id, action_idx };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                        let label = self
                            .catalog
                            .mechanics
                            .get(mechanic_id as usize)
                            .and_then(|m| m.archetype.actions().get(action_idx as usize))
                            .map(|a| a.name_ru.as_str())
                            .unwrap_or("указ");
                        self.push_game_ui_journal(format!("Применено: {label}"));
                    }
                }
                game_ui::UiAction::ResolveEvent { country_id, event_id, option_idx } => {
                    let cmd = Command::ResolveEvent { country_id, event_id, option_idx };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                        let title = self
                            .world
                            .rules
                            .event_rule(core_sim::EventId(event_id))
                            .map(|e| e.title.clone())
                            .unwrap_or_else(|| format!("событие #{event_id}"));
                        let option = self
                            .world
                            .rules
                            .event_rule(core_sim::EventId(event_id))
                            .and_then(|e| e.options.get(option_idx as usize))
                            .map(|o| o.label.clone())
                            .unwrap_or_default();
                        self.push_game_ui_journal(format!("Решение «{title}»: {option}"));
                    }
                }
                game_ui::UiAction::BuildBuilding { country_id, province_id, building_id } => {
                    if let Some(dense) = self.map.index_of_id(province_id as u16) {
                        let cmd = Command::BuildOrUpgradeBuilding { country_id, province_id: dense as u32, building_id };
                        if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                            self.province_dirty = true;
                            let name = self.catalog.buildings.get(building_id as usize).map(|b| b.name_ru.as_str()).unwrap_or("здание");
                            self.push_game_ui_journal(format!("Построено: {name}"));
                        }
                    }
                }
                game_ui::UiAction::DemolishBuilding { country_id, province_id, building_id } => {
                    if let Some(dense) = self.map.index_of_id(province_id as u16) {
                        let cmd = Command::DemolishBuilding { country_id, province_id: dense as u32, building_id };
                        if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                            self.province_dirty = true;
                            let name = self.catalog.buildings.get(building_id as usize).map(|b| b.name_ru.as_str()).unwrap_or("здание");
                            self.push_game_ui_journal(format!("Снесён 1 ур.: {name}"));
                        }
                    }
                }
                game_ui::UiAction::FocusProvince { id, x, z } => {
                    self.selected_province = Some(id);
                    focus = Some((x, z));
                }
                game_ui::UiAction::ClearSelectedProvince => {
                    self.selected_province = None;
                }
                game_ui::UiAction::SetMapMode(m) => {
                    self.style.map_mode = m as f32;
                    self.style_dirty = true;
                }
                game_ui::UiAction::TogglePaperMode => {
                    self.style.paper_map_blend_override =
                        if self.style.paper_map_blend_override > 0.5 { -1.0 } else { 1.0 };
                    self.style_dirty = true;
                }
                game_ui::UiAction::SetTimePreset(p) => {
                    // Ручной пресет света = режим `Fixed`, чтобы не было двух
                    // конфликтующих источников времени суток.
                    self.set_fixed_time_of_day(match p {
                        0 => 7.0,
                        1 => 11.5,
                        2 => 19.0,
                        _ => 23.0,
                    });
                    self.style.apply_time_of_day(self.time_of_day_hours);
                    self.style_dirty = true;
                }
                game_ui::UiAction::DeclareWar(target) => {
                    let cmd = Command::DeclareWar {
                        attacker: core_sim::CountryId(self.player_country_id),
                        defender: core_sim::CountryId(target),
                    };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                        let name = self
                            .catalog
                            .country_by_owner_id(target)
                            .map(|c| c.name_ru.as_str())
                            .unwrap_or("державе");
                        self.push_game_ui_journal(format!("Объявлена война: {name}"));
                    }
                }
                game_ui::UiAction::MakePeace(target) => {
                    let cmd = Command::MakePeace {
                        a: core_sim::CountryId(self.player_country_id),
                        b: core_sim::CountryId(target),
                    };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                        let name = self
                            .catalog
                            .country_by_owner_id(target)
                            .map(|c| c.name_ru.as_str())
                            .unwrap_or("державой");
                        self.push_game_ui_journal(format!("Заключён мир с: {name}"));
                    }
                }
                game_ui::UiAction::RecruitArmy {
                    province_id,
                    unit_type_id,
                    count,
                } => {
                    if let Some(dense) = self.map.index_of_id(province_id as u16) {
                        let cmd = Command::RecruitArmy {
                            country_id: core_sim::CountryId(self.player_country_id),
                            province_id: dense as u32,
                            composition: vec![(core_sim::UnitTypeId(unit_type_id), count)],
                        };
                        match self.world.apply_command(&cmd) {
                            Ok(CommandOutcome::Applied) => {
                                self.province_dirty = true;
                                if let Some((&last_id, _)) = self.world.military.armies.iter().next_back() {
                                    self.selected_army = Some(last_id.0);
                                }
                                let u_name = self
                                    .catalog
                                    .units
                                    .get(unit_type_id as usize)
                                    .map(|u| u.name_ru.as_str())
                                    .unwrap_or("полк");
                                self.push_game_ui_journal(format!("Нанята армия: {u_name}"));
                            }
                            Ok(CommandOutcome::NoOp) => {}
                            Err(err) => {
                                self.push_game_ui_journal(format!("Найм отклонён: {err}"));
                            }
                        }
                    }
                }
                game_ui::UiAction::SelectArmy(aid) => {
                    self.selected_army = aid;
                }
                game_ui::UiAction::StopArmy(aid) => {
                    let cmd = Command::StopArmy {
                        army_id: core_sim::ArmyId(aid),
                    };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                        self.push_game_ui_journal(format!("Армия #{aid} остановлена"));
                    }
                }
            }
        }
        (focus, switch_to_editor)
    }

    fn push_game_ui_journal(&mut self, message: String) {
        self.game_ui_journal.push(game_ui::UiJournalEntry {
            day: self.world.day,
            message,
        });
        if self.game_ui_journal.len() > 40 {
            let over = self.game_ui_journal.len() - 40;
            self.game_ui_journal.drain(0..over);
        }
    }

    pub fn update_simulation(&mut self) {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last_tick);
        self.last_tick = now;

        self.advance_simulation(dt);
    }

    fn advance_simulation(&mut self, dt: Duration) {
        if self.paused {
            return;
        }

        let settings = self.client_time.sanitized();
        let plan = crate::time_clock::plan_ticks(self.accumulator, dt, &settings, self.speed);
        self.accumulator = plan.accumulator;

        for _ in 0..plan.steps {
            self.world.step_day();
            self.province_dirty = true;
        }

        // Время суток: `Fixed` держит ручное значение, остальные режимы идут от
        // игрового дня. Ручной ползунок/пресеты переключают флаг `day_night_enabled`,
        // поэтому конфликтующих источников времени не возникает.
        let mode = if self.day_night_enabled {
            settings.day_night_mode
        } else {
            vfs_parser::DayNightMode::Fixed
        };
        let new_hours = if mode == vfs_parser::DayNightMode::Fixed {
            self.time_of_day_hours.rem_euclid(crate::time_clock::HOURS_PER_DAY)
        } else {
            crate::time_clock::desired_hours_for(mode, self.world.day, plan.day_fraction, &settings)
                .unwrap_or(self.time_of_day_hours)

        };
        if (new_hours - self.time_of_day_hours).abs() > 1e-4 {
            self.time_of_day_hours = new_hours;
            self.style.apply_time_of_day(new_hours);
            self.style_dirty = true;
        }
    }

    /// Синхронизирует визуальные часы с текущим временем суток (без рывка света).
    pub fn sync_clock(&mut self, hours: f32) {
        self.day_night_clock = crate::time_clock::DayNightClock::new(hours);
    }

    /// Переключает на ручное время суток (`Fixed`) и запоминает его в настройках,
    /// чтобы ползунок и пресеты жили в одном источнике правды.
    pub fn set_fixed_time_of_day(&mut self, hours: f32) {
        let hours = hours.rem_euclid(crate::time_clock::HOURS_PER_DAY);
        self.day_night_enabled = false;
        self.time_of_day_hours = hours;
        let fraction = self.day_fraction();
        self.client_time.day_night_mode = vfs_parser::DayNightMode::Fixed;
        self.accumulator = crate::time_clock::step_duration(&self.client_time, self.speed).mul_f64(fraction);
        self.client_time.fixed_time_of_day = hours;
        self.sync_clock(hours);
    }

    /// Живое применение настроек времени: темп, предохранители и режим дня/ночи.
    /// Аккумулятор зажимается под новый шаг, чтобы смена скорости не давала рывка.
    pub fn apply_client_time_settings(&mut self, settings: vfs_parser::ClientTimeSettings) {
        let settings = settings.sanitized();
        let fraction = self.day_fraction();
        self.client_time = settings;
        self.accumulator = crate::time_clock::step_duration(&settings, self.speed).mul_f64(fraction);
        self.day_night_enabled = settings.day_night_mode.is_running();
        // В `Fixed` источник правды — само поле времени суток, иначе ползунок
        // в секции настроек не двигал бы свет.
        if !settings.day_night_mode.is_running() {
            self.time_of_day_hours =
                settings.fixed_time_of_day.rem_euclid(crate::time_clock::HOURS_PER_DAY);
        }
        self.sync_clock(self.time_of_day_hours);
        self.style.apply_time_of_day(self.time_of_day_hours);
        self.style_dirty = true;
    }

    /// Путь к файлу клиентских настроек времени.
    pub fn time_settings_path(&self) -> std::path::PathBuf {
        vfs_parser::client_time_settings_path(
            &self.project_dir,
            &self.vfs.manifest.paths.base_game,
        )
    }

    /// Атомарно сохраняет настройки времени и пишет статус для интерфейса.
    /// Никогда не паникует: ошибка ввода-вывода попадает в статус-строку.
    pub fn save_client_time_settings(&mut self) -> bool {
        let path = self.time_settings_path();
        match self.client_time.sanitized().save_to_path(&path) {
            Ok(()) => {
                self.time_settings_status =
                    Some(format!("Настройки времени сохранены: {}", path.display()));
                true
            }
            Err(err) => {
                self.time_settings_status =
                    Some(format!("Не удалось сохранить настройки времени: {err}"));
                false
            }
        }
    }

    /// Возвращает настройки времени к дефолтам (в памяти, без записи на диск).
    pub fn reset_client_time_settings(&mut self) {
        let defaults = vfs_parser::ClientTimeSettings::default();
        self.day_night_enabled = true;
        self.apply_client_time_settings(defaults);
        self.time_settings_status = Some("Настройки времени сброшены по умолчанию".to_string());
    }

    /// Переключает владельца выбранной сухопутной провинции (`1..country_count`)
    /// для проверки живой перекраски `ProvinceDataBuffer`.
    pub fn cycle_selected_owner(&mut self) {
        let Some(id) = self.selected_province else {
            return;
        };
        let Some(idx) = self.map.index_of_id(id) else {
            return;
        };
        if let Some(def) = self.map.definitions.get(idx)
            && def.is_sea
        {
            return;
        }
        let nation_count = self.world.country_treasuries.len().saturating_sub(1);
        if nation_count == 0 {
            return;
        }
        let cur = self.world.owners[idx];
        let next = if cur == 0 {
            1
        } else {
            ((cur as usize) % nation_count + 1) as u16
        };
        let cmd = Command::SetProvinceOwner {
            province_id: idx as u32,
            new_owner: next,
        };
        match self.world.apply_command(&cmd) {
            Ok(CommandOutcome::Applied) => {
                self.province_dirty = true;
                self.borders_dirty = true;
            }
            Ok(CommandOutcome::NoOp) => {}
            Err(err) => {
                self.diagnostics.push_error(
                    "COMMAND_FAILED",
                    format!("SetProvinceOwner failed: {}", err),
                    None,
                );
            }
        }
    }

    #[cfg(feature = "editor")]
    pub fn snapshot(&self) -> InspectorSnapshot {
        InspectorSnapshot {
            project_name: self.project_name.clone(),
            map_size: (self.map.width, self.map.height),
            day: self.world.day,
            paused: self.paused,
            speed: self.speed,
            simulation_checksum: self.checksums.simulation,
            client_assets_checksum: self.checksums.client_assets,
            province_count: self.world.graph.province_count(),
            hovered: self.province_snapshot(self.hovered_province),
            selected: self.province_snapshot(self.selected_province),
            last_action_status: self.last_action_status.clone(),
            client_time: self.client_time,
            time_settings_status: self.time_settings_status.clone(),
            look_dev: self.style.to_look_dev(
                self.show_forests,
                self.show_rocks,
                self.show_markers,
                self.day_night_enabled,
                self.time_of_day_hours,
            ),
        }
    }

    #[cfg(feature = "editor")]
    fn province_snapshot(&self, id: Option<u16>) -> Option<ProvinceSnapshot> {
        let id = id?;
        let idx = self.map.index_of_id(id)?;
        let def = self.map.definitions.get(idx)?;
        let owner = *self.world.owners.get(idx)?;
        let tax_raw = self.world.tax_income.get(idx).map(|t| t.raw()).unwrap_or(0);
        let country_treasury_raw = self
            .world
            .country_treasuries
            .get(owner as usize)
            .map(|t| t.raw())
            .unwrap_or(0);

        let owner_name = self
            .catalog
            .country_by_owner_id(owner)
            .map(|c| c.name_ru.clone())
            .unwrap_or_else(|| country_name(owner).to_string());
        let country_tax_rate_raw = self
            .world
            .country_tax_rates
            .get(owner as usize)
            .map(|r| r.raw())
            .unwrap_or(0);

        let total_population = self.world.pops.total_population_for_province(idx);
        let mut pops = Vec::new();
        for c_idx in self.world.pops.province_slice(idx) {
            let pt_id = self.world.pops.type_id[c_idx].0 as usize;
            let name_ru = self
                .catalog
                .pop_types
                .get(pt_id)
                .map(|p| p.name_ru.clone())
                .unwrap_or_else(|| format!("Поп #{}", pt_id));
            pops.push(PopRowSnapshot {
                name_ru,
                size: self.world.pops.size[c_idx],
            });
        }

        let mut goods = Vec::new();
        let mut gauges = Vec::new();
        let mut actions = Vec::new();
        let mut modifiers = ModifierSummarySnapshot::default();

        if !def.is_sea && (owner as usize) < self.world.country_treasuries.len() {
            let cid = owner as usize;
            for (g_idx, g_def) in self.catalog.goods.iter().enumerate() {
                let amount_raw = self.world.mechanics.good_amount(cid, g_idx).raw();
                let flow = self.world.good_flows.get(cid, g_idx);
                goods.push(GoodStockSnapshot {
                    name_ru: g_def.name_ru.clone(),
                    amount_raw,
                    from_rgo_raw: flow.from_rgo.raw(),
                    from_buildings_raw: flow.from_buildings.raw(),
                    to_buildings_raw: flow.to_buildings.raw(),
                    to_pops_raw: flow.to_pops.raw(),
                    net_delta_raw: flow.net_delta.raw(),
                });
            }

            if let Some(bundle) = self.world.mechanics.country_modifiers.get(cid) {
                modifiers = ModifierSummarySnapshot {
                    tax_income_mult_raw: bundle.tax_income_mult.raw(),
                    pop_growth_mult_raw: bundle.pop_growth_mult.raw(),
                    stability_drift_raw: bundle.stability_drift.raw(),
                };
            }

            for (m_idx, mech_def) in self.catalog.mechanics.iter().enumerate() {
                let mech_id = MechanicId(m_idx as u16);
                let Some(mech_rule) = self.world.rules.mechanic_rule(mech_id) else {
                    continue;
                };
                if !mech_rule.is_enabled_for(owner) {
                    continue;
                }

                if let (
                    MechanicArchetype::Gauge { thresholds, .. },
                    MechanicKindRule::Gauge { min, max, .. },
                ) = (&mech_def.archetype, &mech_rule.kind)
                    && let Some(g_idx) = self.world.mechanics.gauge_index(owner, mech_id)
                {
                    let g_state = self.world.mechanics.gauges[g_idx];
                    let threshold_name = g_state
                        .active_threshold
                        .and_then(|t_idx| thresholds.get(t_idx as usize))
                        .map(|t| t.name_ru.clone());
                    gauges.push(GaugeSnapshot {
                        name_ru: mech_def.name_ru.clone(),
                        value_raw: g_state.value.raw(),
                        min_raw: min.raw(),
                        max_raw: max.raw(),
                        threshold_name,
                    });
                }

                let action_defs = mech_def.archetype.actions();
                for (a_idx, a_def) in action_defs.iter().enumerate() {
                    let Some(a_rule) = mech_rule.actions().get(a_idx) else {
                        continue;
                    };
                    let cd = self
                        .world
                        .mechanics
                        .cooldown_remaining(owner, mech_id, a_idx as u16);
                    let mut can_trigger = cd == 0
                        && country_treasury_raw >= a_rule.treasury_cost.raw();
                    let mut cost_parts = Vec::new();
                    if a_rule.treasury_cost.raw() > 0 {
                        cost_parts.push(format!(
                            "казна {}.{:02}",
                            a_rule.treasury_cost.raw() / 10_000,
                            (a_rule.treasury_cost.raw() % 10_000).abs() / 100
                        ));
                    }
                    for &(gid, g_cost) in &a_rule.good_costs {
                        if let Some(g_idx) = self.world.rules.good_index(gid) {
                            let have = self.world.mechanics.good_amount(cid, g_idx).raw();
                            if have < g_cost.raw() {
                                can_trigger = false;
                            }
                            let g_name = self
                                .catalog
                                .goods
                                .get(g_idx)
                                .map(|g| g.name_ru.as_str())
                                .unwrap_or("товар");
                            cost_parts.push(format!(
                                "{} {}.{:02}",
                                g_name,
                                g_cost.raw() / 10_000,
                                (g_cost.raw() % 10_000).abs() / 100
                            ));
                        } else {
                            can_trigger = false;
                        }
                    }
                    let cost_summary = if cost_parts.is_empty() {
                        "бесплатно".to_string()
                    } else {
                        cost_parts.join(", ")
                    };
                    actions.push(MechanicActionSnapshot {
                        mechanic_id: m_idx as u16,
                        action_idx: a_idx as u16,
                        label_ru: a_def.name_ru.clone(),
                        cost_summary,
                        cooldown_days: cd,
                        can_trigger,
                    });
                }
            }
        }

        let rgo_label = self
            .world
            .province_rgo_good
            .get(idx)
            .copied()
            .flatten()
            .and_then(|gid| {
                let g_def = self.catalog.goods.get(gid.0 as usize)?;
                let out = self
                    .world
                    .province_rgo_output
                    .get(idx)
                    .copied()
                    .unwrap_or(Fixed64::ZERO);
                Some(format!(
                    "{} ({}/мес)",
                    g_def.name_ru,
                    editor_ui::format_fixed(out.raw())
                ))
            });

        let mut buildings = Vec::new();
        if !def.is_sea && owner > 0 {
            let cid = owner as usize;
            let tr_raw = self
                .world
                .country_treasuries
                .get(cid)
                .map(|t| t.raw())
                .unwrap_or(0);
            for (b_idx, b_def) in self.catalog.buildings.iter().enumerate() {
                let b_id = core_sim::BuildingId(b_idx as u16);
                let pb = self.world.buildings.get(idx as u32, b_id);
                let level = pb.map(|p| p.level).unwrap_or(0);
                let active_last_month = pb.map(|p| p.active_last_month).unwrap_or(false);
                let stall_label = pb.and_then(|p| match p.stall_reason {
                    core_sim::BuildingStallReason::None => None,
                    core_sim::BuildingStallReason::NoTreasuryUpkeep => {
                        Some("нет денег".to_string())
                    }
                    core_sim::BuildingStallReason::MissingInput { good_id } => {
                        let g_name = self
                            .catalog
                            .goods
                            .get(good_id as usize)
                            .map(|g| g.name_ru.as_str())
                            .unwrap_or("товар");
                        Some(format!("нет {}", g_name))
                    }
                });
                let mut can_build = tr_raw >= b_def.build_cost_treasury.raw();
                let mut cost_parts = vec![format!(
                    "{} казны",
                    editor_ui::format_fixed(b_def.build_cost_treasury.raw())
                )];
                for (g_key, &g_cost) in &b_def.build_cost_goods {
                    if let Some(&g_idx) = self.catalog.good_index.get(g_key) {
                        if self.world.mechanics.good_amount(cid, g_idx as usize).raw()
                            < g_cost.raw()
                        {
                            can_build = false;
                        }
                        let g_name = self
                            .catalog
                            .goods
                            .get(g_idx as usize)
                            .map(|g| g.name_ru.as_str())
                            .unwrap_or(g_key.as_str());
                        cost_parts.push(format!(
                            "{} {}",
                            editor_ui::format_fixed(g_cost.raw()),
                            g_name
                        ));
                    }
                }
                buildings.push(ProvinceBuildingSnapshot {
                    building_id: b_idx as u16,
                    name_ru: b_def.name_ru.clone(),
                    level,
                    max_level: b_def.max_level.clamp(1, 50) as u16,
                    active_last_month,
                    stall_label,
                    cost_summary: cost_parts.join(", "),
                    can_build,
                });
            }
        }

        Some(ProvinceSnapshot {
            id,
            name: def.name.clone(),
            terrain: def.terrain.clone(),
            is_sea: def.is_sea,
            owner,
            owner_name,
            tax_raw,
            country_treasury_raw,
            country_tax_rate_raw,
            total_population,
            rgo_label,
            buildings,
            pops,
            goods,
            gauges,
            actions,
            modifiers,
        })
    }

    #[cfg(feature = "editor")]
    pub fn apply_actions(&mut self, actions: InspectorActions) {
        if actions.toggle_pause {
            self.toggle_pause();
        }
        if let Some(s) = actions.set_speed {
            self.set_speed(s);
        }
        if actions.step_one_day {
            self.step_one_day();
        }
        if actions.cycle_selected_owner {
            self.cycle_selected_owner();
        }
        if let Some(to_sea) = actions.set_selected_is_sea
            && let Some(pid) = self.selected_province
        {
            self.set_province_is_sea(pid, to_sea);
        }
        if let Some((country_id, prov_id, building_id)) = actions.build_building
            && let Some(dense_idx) = self.map.index_of_id(prov_id as u16)
        {
                let cmd = Command::BuildOrUpgradeBuilding {
                    country_id,
                    province_id: dense_idx as u32,
                    building_id,
                };
                match self.world.apply_command(&cmd) {
                    Ok(CommandOutcome::Applied) => {
                        self.province_dirty = true;
                        let name = self
                            .catalog
                            .buildings
                            .get(building_id as usize)
                            .map(|b| b.name_ru.as_str())
                            .unwrap_or("здание");
                        let msg = format!("Построено: {name}");
                        self.last_action_status = Some(msg.clone());
                        self.push_journal_entry(msg);
                    }
                    Ok(CommandOutcome::NoOp) => {}
                    Err(e) => {
                        self.last_action_status = Some(format!("Ошибка стройки: {}", e));
                    }
                }
        }
        if let Some((country_id, prov_id, building_id)) = actions.demolish_building
            && let Some(dense_idx) = self.map.index_of_id(prov_id as u16)
        {
                let cmd = Command::DemolishBuilding {
                    country_id,
                    province_id: dense_idx as u32,
                    building_id,
                };
                match self.world.apply_command(&cmd) {
                    Ok(CommandOutcome::Applied) => {
                        self.province_dirty = true;
                        let name = self
                            .catalog
                            .buildings
                            .get(building_id as usize)
                            .map(|b| b.name_ru.as_str())
                            .unwrap_or("здание");
                        let msg = format!("Снесён 1 ур.: {name}");
                        self.last_action_status = Some(msg.clone());
                        self.push_journal_entry(msg);
                    }
                    Ok(CommandOutcome::NoOp) => {}
                    Err(e) => {
                        self.last_action_status = Some(format!("Ошибка сноса: {}", e));
                    }
                }
        }
        if let Some((country_id, mechanic_id, action_idx)) = actions.trigger_action {
            let cmd = Command::TriggerMechanicAction {
                country_id,
                mechanic_id,
                action_idx,
            };
            match self.world.apply_command(&cmd) {
                Ok(CommandOutcome::Applied) => {
                    self.province_dirty = true;
                    let label = self
                        .catalog
                        .mechanics
                        .get(mechanic_id as usize)
                        .and_then(|m| m.archetype.actions().get(action_idx as usize))
                        .map(|a| a.name_ru.as_str())
                        .unwrap_or("действие");
                    let msg = format!("Применено: {label}");
                    self.last_action_status = Some(msg.clone());
                    self.push_journal_entry(msg);
                }
                Ok(CommandOutcome::NoOp) => {
                    self.last_action_status = Some("Без изменений".to_string());
                }
                Err(err) => {
                    self.last_action_status = Some(format!("Отклонено: {}", err));
                }
            }
        }
        if actions.reset_look_dev {
            let is_srgb = self.style.is_srgb_surface;
            self.style = RenderStyleParams::default();
            self.style.is_srgb_surface = is_srgb;
            self.show_forests = true;
            self.show_rocks = true;
            self.show_markers = true;
            self.day_night_enabled = true;
            // Галочка цикла не должна быть мёртвой: после сброса стиля включаем
            // рабочий режим, если настройки остались в `Fixed`.
            if !self.client_time.day_night_mode.is_running() {
                self.client_time.day_night_mode = vfs_parser::DayNightMode::SimDay;
            }
            self.time_of_day_hours = vfs_parser::DEFAULT_FIXED_TIME_OF_DAY;
            self.sync_clock(self.time_of_day_hours);
            self.style.apply_time_of_day(self.time_of_day_hours);
            self.style_dirty = true;
        } else if let Some(ld) = actions.update_look_dev {
            let time_changed = (ld.time_of_day_hours - self.time_of_day_hours).abs() > 1e-3;
            self.style.apply_look_dev(ld);
            self.show_forests = ld.show_forests;
            self.show_rocks = ld.show_rocks;
            self.show_markers = ld.show_markers;
            self.day_night_enabled = ld.day_night_enabled;
            if ld.day_night_enabled {
                // Циклом управляет режим. Если он остался `Fixed` (например, после
                // пресета света), включаем рабочий режим — иначе галочка была бы мёртвой.
                if !self.client_time.day_night_mode.is_running() {
                    self.client_time.day_night_mode = vfs_parser::DayNightMode::SimDay;
                }
                self.time_of_day_hours = self
                    .time_of_day_hours
                    .rem_euclid(crate::time_clock::HOURS_PER_DAY);
            } else {
                self.set_fixed_time_of_day(ld.time_of_day_hours);
                if time_changed {
                    self.style.apply_time_of_day(self.time_of_day_hours);
                }
            }
            self.style_dirty = true;
        }
        if let Some(cfg) = actions.update_client_time {
            self.apply_client_time_settings(cfg);
        }
        if actions.save_client_time {
            self.save_client_time_settings();
        }
        if actions.reset_client_time {
            self.reset_client_time_settings();
        }
    }

    #[cfg(feature = "editor")]
    pub fn refresh_ui_caches_if_needed(&mut self) {
        let p_key = (
            self.catalog.revision.0,
            self.world.day,
            self.world.command_seq,
            self.player_country_id,
            self.selected_province,
        );
        if self.cached_player_key != p_key {
            self.cached_player_key = p_key;
            self.cached_player_country = self.build_player_country_snapshot();
        }

        let key = (
            self.catalog.revision.0,
            self.world.day,
            self.world.command_seq,
            self.map.definitions.len(),
        );
        if self.cached_ui_key == key {
            return;
        }
        self.cached_ui_key = key;
        self.cached_country_choices = self
            .catalog
            .countries
            .iter()
            .map(|c| CountryChoice {
                owner_id: c.map_owner_id,
                id: c.id.clone(),
                name_ru: c.name_ru.clone(),
                color: c.color,
            })
            .collect();
        let mut rows = Vec::with_capacity(self.map.definitions.len());
        for (idx, def) in self.map.definitions.iter().enumerate() {
            let owner = self.world.owners.get(idx).copied().unwrap_or(def.owner_id);
            let owner_name = self
                .catalog
                .country_by_owner_id(owner)
                .map(|c| c.name_ru.clone())
                .unwrap_or_else(|| country_name(owner).to_string());
            let base_tax_raw = self
                .world
                .tax_income
                .get(idx)
                .map(|t| t.raw())
                .unwrap_or(def.base_tax);
            let population = self.world.pops.total_population_for_province(idx);
            let (center_x, center_z) = self
                .province_centers
                .get(idx)
                .copied()
                .unwrap_or((self.map.width as f32 * 0.5, self.map.height as f32 * 0.5));
            rows.push(ProvinceGridRow {
                id: def.id,
                name: def.name.clone(),
                terrain: def.terrain.clone(),
                is_sea: def.is_sea,
                owner,
                owner_name,
                base_tax_raw,
                population,
                center_x,
                center_z,
            });
        }
        self.cached_province_grid_rows = rows;
    }

    #[cfg(feature = "editor")]
    pub fn cached_province_grid_rows(&self) -> &[ProvinceGridRow] {
        &self.cached_province_grid_rows
    }

    #[cfg(feature = "editor")]
    pub fn cached_country_choices(&self) -> &[CountryChoice] {
        &self.cached_country_choices
    }

    #[cfg(feature = "editor")]
    fn push_journal_entry(&mut self, message: String) {
        self.player_journal.push(PlayerLogEntry {
            day: self.world.day,
            message,
        });
        if self.player_journal.len() > 40 {
            let overflow = self.player_journal.len() - 40;
            self.player_journal.drain(0..overflow);
        }
    }

    #[cfg(feature = "editor")]
    pub fn cached_player_country(&self) -> &PlayerCountrySnapshot {
        &self.cached_player_country
    }

    #[cfg(feature = "editor")]
    fn build_player_country_snapshot(&self) -> PlayerCountrySnapshot {
        let cid_u16 = self.player_country_id;
        let cid = cid_u16 as usize;
        let c_def = self.catalog.country_by_owner_id(cid_u16);
        let id_str = c_def.map(|c| c.id.clone()).unwrap_or_else(|| format!("c{cid_u16:02}"));
        let name_ru = c_def
            .map(|c| c.name_ru.clone())
            .unwrap_or_else(|| country_name(cid_u16).to_string());
        let color = c_def.map(|c| c.color).unwrap_or([130, 145, 165]);

        let treasury_raw = self
            .world
            .country_treasuries
            .get(cid)
            .map(|t| t.raw())
            .unwrap_or(0);
        let tax_rate_raw = self
            .world
            .country_tax_rates
            .get(cid)
            .map(|r| r.raw())
            .unwrap_or(0);
        let max_tax_rate_raw = self.world.rules.defines.max_tax_rate.raw();

        let bundle = self
            .world
            .mechanics
            .country_modifiers
            .get(cid)
            .copied()
            .unwrap_or_default();
        let modifiers = ModifierSummarySnapshot {
            tax_income_mult_raw: bundle.tax_income_mult.raw(),
            pop_growth_mult_raw: bundle.pop_growth_mult.raw(),
            stability_drift_raw: bundle.stability_drift.raw(),
        };

        let mut total_population = 0i64;
        let mut monthly_tax_income_raw = 0i128;
        let mut monthly_upkeep_raw = 0i128;
        let mut provinces = Vec::new();
        let mut buildings = Vec::new();

        let tax_mult = bundle.tax_multiplier().raw() as i128;
        let scale = 10_000i128;

        for (idx, def) in self.map.definitions.iter().enumerate() {
            if def.is_sea {
                continue;
            }
            let owner = self.world.owners.get(idx).copied().unwrap_or(def.owner_id);
            if owner != cid_u16 {
                continue;
            }
            let pop = self.world.pops.total_population_for_province(idx);
            total_population = total_population.saturating_add(pop);

            let tax_raw = self.world.tax_income.get(idx).map(|t| t.raw()).unwrap_or(0);
            if pop > 0 && tax_raw > 0 {
                let step1 = (tax_raw as i128 * tax_rate_raw as i128) / scale;
                let step2 = (step1 * tax_mult) / scale;
                monthly_tax_income_raw += step2;
            }

            let rgo_label = self
                .world
                .province_rgo_good
                .get(idx)
                .copied()
                .flatten()
                .and_then(|gid| {
                    let g_def = self.catalog.goods.get(gid.0 as usize)?;
                    let out = self
                        .world
                        .province_rgo_output
                        .get(idx)
                        .copied()
                        .unwrap_or(Fixed64::ZERO);
                    Some(format!("{} ({})", g_def.name_ru, editor_ui::format_fixed(out.raw())))
                });

            let (cx, cz) = self
                .province_centers
                .get(idx)
                .copied()
                .unwrap_or((self.map.width as f32 * 0.5, self.map.height as f32 * 0.5));

            let prov_buildings = self.world.buildings.province_buildings(idx as u32);
            let mut has_stalled = false;
            for pb in prov_buildings {
                let b_idx = pb.building_id.0 as usize;
                let b_def = self.catalog.buildings.get(b_idx);
                let b_name = b_def.map(|b| b.name_ru.clone()).unwrap_or_else(|| format!("Здание #{b_idx}"));
                let max_level = b_def.map(|b| b.max_level.max(1) as u16).unwrap_or(1);
                if let Some(b_rule) = self.world.rules.building_rule(pb.building_id) {
                    monthly_upkeep_raw += (b_rule.upkeep_treasury.raw() as i128) * (pb.level as i128);
                }
                let stall_label = match pb.stall_reason {
                    core_sim::BuildingStallReason::None => None,
                    core_sim::BuildingStallReason::NoTreasuryUpkeep => Some("нет золота".to_string()),
                    core_sim::BuildingStallReason::MissingInput { good_id } => {
                        let g_name = self
                            .catalog
                            .goods
                            .get(good_id as usize)
                            .map(|g| g.name_ru.as_str())
                            .unwrap_or("сырьё");
                        Some(format!("нет: {g_name}"))
                    }
                };
                if stall_label.is_some() {
                    has_stalled = true;
                }
                buildings.push(PlayerCountryBuildingRow {
                    province_id: def.id,
                    province_name: def.name.clone(),
                    center_x: cx,
                    center_z: cz,
                    building_id: pb.building_id.0,
                    name_ru: b_name,
                    level: pb.level,
                    max_level,
                    active_last_month: pb.active_last_month,
                    stall_label,
                });
            }

            provinces.push(PlayerProvinceRow {
                id: def.id,
                name: def.name.clone(),
                terrain: def.terrain.clone(),
                tax_raw,
                population: pop,
                rgo_label,
                building_count: prov_buildings.len() as u16,
                has_stalled,
                center_x: cx,
                center_z: cz,
            });
        }
        provinces.sort_by(|a, b| b.population.cmp(&a.population).then_with(|| a.id.cmp(&b.id)));

        let monthly_tax_i64 = monthly_tax_income_raw.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let monthly_upkeep_i64 = monthly_upkeep_raw.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let net_treasury_delta_raw = monthly_tax_i64.saturating_sub(monthly_upkeep_i64);

        // Товары.
        let mut goods = Vec::with_capacity(self.catalog.goods.len());
        if cid < self.world.country_treasuries.len() {
            for (g_idx, g_def) in self.catalog.goods.iter().enumerate() {
                let amount_raw = self.world.mechanics.good_amount(cid, g_idx).raw();
                let flow = self.world.good_flows.get(cid, g_idx);
                goods.push(PlayerGoodSnapshot {
                    id: g_def.id.clone(),
                    name_ru: g_def.name_ru.clone(),
                    category: g_def.category.clone(),
                    base_price_raw: g_def.base_price.raw(),
                    depletable: g_def.depletable,
                    amount_raw,
                    from_rgo_raw: flow.from_rgo.raw(),
                    from_buildings_raw: flow.from_buildings.raw(),
                    to_buildings_raw: flow.to_buildings.raw(),
                    to_pops_raw: flow.to_pops.raw(),
                    net_delta_raw: flow.net_delta.raw(),
                });
            }
        }

        // Хелпер преобразования действия механики в PlayerActionSnapshot.
        let build_action = |m_idx: usize,
                            mech_id: MechanicId,
                            a_idx: usize,
                            a_def: &vfs_parser::MechanicActionDef,
                            a_rule: &core_sim::MechanicActionRule|
         -> PlayerActionSnapshot {
            let cd = self
                .world
                .mechanics
                .cooldown_remaining(cid_u16, mech_id, a_idx as u16);
            let mut can_trigger = cd == 0 && treasury_raw >= a_rule.treasury_cost.raw();
            let mut cost_parts_txt = Vec::new();
            let mut cost_parts = Vec::new();
            if a_rule.treasury_cost.raw() > 0 {
                let ok = treasury_raw >= a_rule.treasury_cost.raw();
                let txt = format!("казна {}", format_clean_raw(a_rule.treasury_cost.raw()));
                cost_parts_txt.push(txt.clone());
                cost_parts.push((txt, ok));
            }
            for &(gid, g_cost) in &a_rule.good_costs {
                let g_idx_opt = self.world.rules.good_index(gid);
                let have = g_idx_opt
                    .map(|gi| self.world.mechanics.good_amount(cid, gi).raw())
                    .unwrap_or(0);
                let ok = g_idx_opt.is_some() && have >= g_cost.raw();
                if !ok {
                    can_trigger = false;
                }
                let g_name = g_idx_opt
                    .and_then(|gi| self.catalog.goods.get(gi))
                    .map(|g| g.name_ru.as_str())
                    .unwrap_or("товар");
                let txt = format!("{} {}", g_name, format_clean_raw(g_cost.raw()));
                cost_parts_txt.push(txt.clone());
                cost_parts.push((txt, ok));
            }
            let cost_summary = if cost_parts_txt.is_empty() {
                "бесплатно".to_string()
            } else {
                cost_parts_txt.join(", ")
            };
            let disabled_reason = if cd > 0 {
                Some(format!("На перезарядке ({cd} дн.)"))
            } else if !can_trigger {
                Some("Недостаточно ресурсов".to_string())
            } else {
                None
            };
            let mut effects = Vec::with_capacity(a_def.effects.len());
            for eff in &a_def.effects {
                match eff {
                    vfs_parser::DeclarativeEffect::AddTreasury { amount } => {
                        let raw = amount.raw();
                        let sign = if raw >= 0 { "+" } else { "-" };
                        effects.push(PlayerEffectLine {
                            text_ru: format!("Казна: {}{}", sign, format_clean_raw(raw.abs())),
                            positive: Some(raw >= 0),
                        });
                    }
                    vfs_parser::DeclarativeEffect::AddMechanicValue { target, amount } => {
                        let target_ru = self
                            .catalog
                            .mechanics
                            .iter()
                            .find(|m| m.id == *target)
                            .map(|m| m.name_ru.as_str())
                            .unwrap_or(target.as_str());
                        let raw = amount.raw();
                        let sign = if raw >= 0 { "+" } else { "-" };
                        effects.push(PlayerEffectLine {
                            text_ru: format!("{target_ru}: {}{}", sign, format_clean_raw(raw.abs())),
                            positive: Some(raw >= 0),
                        });
                    }
                    vfs_parser::DeclarativeEffect::AddModifier { modifier, days } => {
                        let mod_ru = self
                            .catalog
                            .modifiers
                            .iter()
                            .find(|m| m.id == *modifier)
                            .map(|m| m.name_ru.as_str())
                            .unwrap_or(modifier.as_str());
                        effects.push(PlayerEffectLine {
                            text_ru: format!("Модификатор «{mod_ru}» на {} дн.", days.abs()),
                            positive: Some(true),
                        });
                    }
                    vfs_parser::DeclarativeEffect::AddVar { var, amount } => {
                        let raw = amount.raw();
                        let sign = if raw >= 0 { "+" } else { "-" };
                        effects.push(PlayerEffectLine {
                            text_ru: format!("Переменная {var}: {}{}", sign, format_clean_raw(raw.abs())),
                            positive: Some(raw >= 0),
                        });
                    }
                    vfs_parser::DeclarativeEffect::SetVar { var, value } => {
                        effects.push(PlayerEffectLine {
                            text_ru: format!("Переменная {var} = {}", format_clean_raw(value.raw())),
                            positive: Some(true),
                        });
                    }
                    vfs_parser::DeclarativeEffect::AddPool { target, amount } => {
                        let raw = amount.raw();
                        let sign = if raw >= 0 { "+" } else { "-" };
                        effects.push(PlayerEffectLine {
                            text_ru: format!("Пул {target}: {}{}", sign, format_clean_raw(raw.abs())),
                            positive: Some(raw >= 0),
                        });
                    }
                    vfs_parser::DeclarativeEffect::AddSituation { target, amount } => {
                        let raw = amount.raw();
                        let sign = if raw >= 0 { "+" } else { "-" };
                        effects.push(PlayerEffectLine {
                            text_ru: format!("Ситуация {target}: {}{}", sign, format_clean_raw(raw.abs())),
                            positive: Some(raw >= 0),
                        });
                    }
                    vfs_parser::DeclarativeEffect::AddCouncil {
                        target,
                        seat,
                        influence,
                        loyalty,
                    } => {
                        let seat_txt = seat.as_deref().unwrap_or("все места");
                        let inf = influence.raw();
                        let loy = loyalty.raw();
                        let sign_inf = if inf >= 0 { "+" } else { "-" };
                        let sign_loy = if loy >= 0 { "+" } else { "-" };
                        effects.push(PlayerEffectLine {
                            text_ru: format!(
                                "Совет {target} ({seat_txt}): влияние {}{}, лояльность {}{}",
                                sign_inf,
                                format_clean_raw(inf.abs()),
                                sign_loy,
                                format_clean_raw(loy.abs())
                            ),
                            positive: Some(inf >= 0 && loy >= 0),
                        });
                    }
                }
            }
            PlayerActionSnapshot {
                mechanic_id: m_idx as u16,
                action_idx: a_idx as u16,
                label_ru: a_def.name_ru.clone(),
                cost_summary,
                cost_parts,
                effects,
                cooldown_days: cd,
                max_cooldown_days: a_def.cooldown_days.max(1) as i32,
                can_trigger,
                disabled_reason,
            }
        };

        // Механики: Gauges и ButtonSets.
        let mut gauges = Vec::new();
        let mut button_sets = Vec::new();
        let mut active_modifiers = Vec::new();

        if cid < self.world.country_treasuries.len() {
            for (m_idx, mech_def) in self.catalog.mechanics.iter().enumerate() {
                let mech_id = MechanicId(m_idx as u16);
                let Some(mech_rule) = self.world.rules.mechanic_rule(mech_id) else {
                    continue;
                };
                if !mech_rule.is_enabled_for(cid_u16) {
                    continue;
                }
                match (&mech_def.archetype, &mech_rule.kind) {
                    (
                        MechanicArchetype::Gauge { thresholds, actions, .. },
                        MechanicKindRule::Gauge { min, max, monthly_drift, .. },
                    ) => {
                        if let Some(g_idx) = self.world.mechanics.gauge_index(cid_u16, mech_id) {
                            let g_state = self.world.mechanics.gauges[g_idx];
                            let active_t_idx = g_state.active_threshold.map(|i| i as usize);
                            let threshold_name = active_t_idx
                                .and_then(|ti| thresholds.get(ti))
                                .map(|t| t.name_ru.clone());
                            let threshold_mod_id = active_t_idx
                                .and_then(|ti| thresholds.get(ti))
                                .and_then(|t| t.modifier.as_ref());
                            let threshold_modifier_name = threshold_mod_id
                                .and_then(|mid| self.catalog.modifiers.iter().find(|m| m.id == *mid))
                                .map(|m| m.name_ru.clone());

                            if let Some(mid) = threshold_mod_id
                                && let Some(m_def) = self.catalog.modifiers.iter().find(|m| m.id == *mid)
                            {
                                active_modifiers.push(PlayerActiveModifierSnapshot {
                                    name_ru: m_def.name_ru.clone(),
                                    source_ru: format!("Шкала «{}»", mech_def.name_ru),
                                    days_remaining: None,
                                    effects: modifier_effects_list(&m_def.effects),
                                });
                            }

                            let thresh_snaps = thresholds
                                .iter()
                                .enumerate()
                                .map(|(ti, t)| PlayerThresholdSnapshot {
                                    name_ru: t.name_ru.clone(),
                                    min_raw: t.min.raw(),
                                    max_raw: t.max.raw(),
                                    modifier_name: t
                                        .modifier
                                        .as_ref()
                                        .and_then(|mid| self.catalog.modifiers.iter().find(|m| m.id == *mid))
                                        .map(|m| m.name_ru.clone()),
                                    is_active: active_t_idx == Some(ti),
                                })
                                .collect();

                            let act_snaps = actions
                                .iter()
                                .enumerate()
                                .filter_map(|(a_idx, a_def)| {
                                    let a_rule = mech_rule.actions().get(a_idx)?;
                                    Some(build_action(m_idx, mech_id, a_idx, a_def, a_rule))
                                })
                                .collect();

                            let base_drift_raw = monthly_drift.raw();
                            let total_drift_raw = base_drift_raw.saturating_add(bundle.stability_drift.raw());
                            gauges.push(PlayerGaugeSnapshot {
                                mechanic_id: m_idx as u16,
                                name_ru: mech_def.name_ru.clone(),
                                value_raw: g_state.value.raw(),
                                min_raw: min.raw(),
                                max_raw: max.raw(),
                                base_drift_raw,
                                total_drift_raw,
                                threshold_name,
                                threshold_modifier_name,
                                thresholds: thresh_snaps,
                                actions: act_snaps,
                            });
                        }
                    }
                    (MechanicArchetype::ButtonSet { actions }, MechanicKindRule::ButtonSet { .. }) => {
                        let act_snaps: Vec<PlayerActionSnapshot> = actions
                            .iter()
                            .enumerate()
                            .filter_map(|(a_idx, a_def)| {
                                let a_rule = mech_rule.actions().get(a_idx)?;
                                Some(build_action(m_idx, mech_id, a_idx, a_def, a_rule))
                            })
                            .collect();
                        button_sets.push(PlayerButtonSetSnapshot {
                            mechanic_id: m_idx as u16,
                            name_ru: mech_def.name_ru.clone(),
                            actions: act_snaps,
                        });
                    }
                    _ => {}
                }
            }

            // Временные модификаторы.
            for tm in &self.world.mechanics.timed_modifiers {
                if tm.country_id == cid_u16
                    && let Some(m_def) = self.catalog.modifiers.get(tm.modifier_id.0 as usize)
                {
                    active_modifiers.push(PlayerActiveModifierSnapshot {
                        name_ru: m_def.name_ru.clone(),
                        source_ru: "Временный".to_string(),
                        days_remaining: Some(tm.days_remaining),
                        effects: modifier_effects_list(&m_def.effects),
                    });
                }
            }

            // Модификаторы от довольных Попов + агрегированные страты для вкладки «Население».
            let happy_flags = self.world.compute_happy_pop_flags();
            let pt_count = self.world.rules.pop_types.len();
            if pt_count > 0 && happy_flags.len() >= (cid + 1) * pt_count {
                let row_start = cid * pt_count;
                for (pt_idx, pt_rule) in self.world.rules.pop_types.iter().enumerate() {
                    if happy_flags[row_start + pt_idx]
                        && let Some(mod_id) = pt_rule.modifier_when_happy
                        && let Some(m_def) = self.catalog.modifiers.get(mod_id.0 as usize)
                    {
                        let pt_name = self
                            .catalog
                            .pop_types
                            .get(pt_idx)
                            .map(|p| p.name_ru.as_str())
                            .unwrap_or("Попы");
                        active_modifiers.push(PlayerActiveModifierSnapshot {
                            name_ru: m_def.name_ru.clone(),
                            source_ru: format!("Довольные «{pt_name}»"),
                            days_remaining: None,
                            effects: modifier_effects_list(&m_def.effects),
                        });
                    }
                }
            }
        }

        // Агрегация населения по стратам для вкладки «Население».
        let mut pop_totals = vec![0i64; self.catalog.pop_types.len()];
        let mut pop_happy_sum = vec![0i128; self.catalog.pop_types.len()];
        let mut pop_lit_sum = vec![0i128; self.catalog.pop_types.len()];
        for (idx, def) in self.map.definitions.iter().enumerate() {
            if def.is_sea {
                continue;
            }
            let owner = self.world.owners.get(idx).copied().unwrap_or(def.owner_id);
            if owner != cid_u16 {
                continue;
            }
            for c_idx in self.world.pops.province_slice(idx) {
                let pt_idx = self.world.pops.type_id[c_idx].0 as usize;
                if pt_idx < pop_totals.len() {
                    let sz = self.world.pops.size[c_idx].max(0);
                    pop_totals[pt_idx] = pop_totals[pt_idx].saturating_add(sz);
                    pop_happy_sum[pt_idx] += (sz as i128) * (self.world.pops.happiness[c_idx].raw() as i128);
                    pop_lit_sum[pt_idx] += (sz as i128) * (self.world.pops.literacy[c_idx].raw() as i128);
                }
            }
        }
        let happy_flags_all = self.world.compute_happy_pop_flags();
        let pt_count_rules = self.world.rules.pop_types.len();
        let mut pop_strata = Vec::with_capacity(self.catalog.pop_types.len());
        for (pt_idx, pt_def) in self.catalog.pop_types.iter().enumerate() {
            let sz = pop_totals[pt_idx];
            let avg_happiness_raw = if sz > 0 {
                (pop_happy_sum[pt_idx] / (sz as i128)) as i64
            } else {
                0
            };
            let avg_literacy_raw = if sz > 0 {
                (pop_lit_sum[pt_idx] / (sz as i128)) as i64
            } else {
                pt_def.literacy_base.raw()
            };
            let is_happy_modifier_active = pt_count_rules > 0
                && happy_flags_all.get(cid * pt_count_rules + pt_idx).copied().unwrap_or(false);
            pop_strata.push(PlayerPopStrataSnapshot {
                name_ru: pt_def.name_ru.clone(),
                strata: pt_def.strata.clone(),
                color: pt_def.color,
                total_size: sz,
                avg_happiness_raw,
                avg_literacy_raw,
                political_weight_raw: pt_def.political_weight.raw(),
                is_happy_modifier_active,
            });
        }

        // Алерты.
        let mut alerts = Vec::new();
        if provinces.is_empty() {
            alerts.push(PlayerAlertSnapshot {
                kind: PlayerAlertKind::ZeroProvinces,
                severity: PlayerAlertSeverity::Warning,
                title_ru: "Держава без провинций".to_string(),
                detail_ru: "У выбранной державы нет подконтрольных земель.".to_string(),
                count: 1,
                target_tab: Some(PlayerDrawerTab::Country),
                focus_province: None,
            });
        }
        let low_gauges: Vec<&PlayerGaugeSnapshot> = gauges
            .iter()
            .filter(|g| {
                let span = (g.max_raw - g.min_raw).max(1);
                (g.value_raw - g.min_raw) * 100 / span < 35
            })
            .collect();
        if !low_gauges.is_empty() {
            let names: Vec<&str> = low_gauges.iter().map(|g| g.name_ru.as_str()).collect();
            alerts.push(PlayerAlertSnapshot {
                kind: PlayerAlertKind::GaugeThreshold,
                severity: PlayerAlertSeverity::Critical,
                title_ru: "Низкий уровень шкалы".to_string(),
                detail_ru: format!("Требует внимания: {}", names.join(", ")),
                count: low_gauges.len(),
                target_tab: Some(PlayerDrawerTab::Mechanics),
                focus_province: None,
            });
        }
        let ready_count: usize = gauges
            .iter()
            .flat_map(|g| g.actions.iter())
            .chain(button_sets.iter().flat_map(|b| b.actions.iter()))
            .filter(|a| a.can_trigger)
            .count();
        if ready_count > 0 {
            alerts.push(PlayerAlertSnapshot {
                kind: PlayerAlertKind::ReadyDecree,
                severity: PlayerAlertSeverity::Info,
                title_ru: "Доступны указы".to_string(),
                detail_ru: format!("Готово к применению указов: {ready_count}"),
                count: ready_count,
                target_tab: Some(PlayerDrawerTab::Mechanics),
                focus_province: None,
            });
        }
        let stalled: Vec<&PlayerCountryBuildingRow> =
            buildings.iter().filter(|b| b.stall_label.is_some()).collect();
        if !stalled.is_empty() {
            let first = stalled[0];
            alerts.push(PlayerAlertSnapshot {
                kind: PlayerAlertKind::StalledBuildings,
                severity: PlayerAlertSeverity::Warning,
                title_ru: "Простой зданий".to_string(),
                detail_ru: format!("Простаивает зданий: {} (напр. {} в {})", stalled.len(), first.name_ru, first.province_name),
                count: stalled.len(),
                target_tab: Some(PlayerDrawerTab::Journal),
                focus_province: Some((first.province_id, first.center_x, first.center_z)),
            });
        }
        let deficit_goods: Vec<&str> = goods
            .iter()
            .filter(|g| g.net_delta_raw < 0)
            .map(|g| g.name_ru.as_str())
            .collect();
        if !deficit_goods.is_empty() {
            alerts.push(PlayerAlertSnapshot {
                kind: PlayerAlertKind::GoodDeficit,
                severity: PlayerAlertSeverity::Warning,
                title_ru: "Дефицит товаров".to_string(),
                detail_ru: format!("Отрицательный баланс: {}", deficit_goods.join(", ")),
                count: deficit_goods.len(),
                target_tab: Some(PlayerDrawerTab::Economy),
                focus_province: None,
            });
        }

        PlayerCountrySnapshot {
            country_id: cid_u16,
            id_str,
            name_ru,
            color,
            treasury_raw,
            monthly_tax_income_raw: monthly_tax_i64,
            monthly_upkeep_raw: monthly_upkeep_i64,
            net_treasury_delta_raw,
            tax_rate_raw,
            max_tax_rate_raw,
            total_population,
            province_count: provinces.len(),
            modifiers,
            active_modifiers,
            goods,
            gauges,
            button_sets,
            buildings,
            provinces,
            pop_strata,
            journal_log: self.player_journal.iter().rev().cloned().collect(),
            alerts,
        }
    }

    #[cfg(feature = "editor")]
    fn refresh_map_pixel_and_choice_caches(&mut self) {
        self.cached_province_pixel_counts = province_pixel_counts(&self.map);
        self.cached_province_choices = self
            .map
            .definitions
            .iter()
            .map(|d| (d.id, d.name.clone(), d.is_sea))
            .collect();
        self.cached_ui_key = (u64::MAX, u64::MAX, u64::MAX, 0);
    }

    #[cfg(feature = "editor")]
    pub fn province_grid_rows(&self) -> Vec<ProvinceGridRow> {
        let mut rows = Vec::with_capacity(self.map.definitions.len());
        for (idx, def) in self.map.definitions.iter().enumerate() {
            let owner = self.world.owners.get(idx).copied().unwrap_or(def.owner_id);
            let owner_name = self
                .catalog
                .country_by_owner_id(owner)
                .map(|c| c.name_ru.clone())
                .unwrap_or_else(|| country_name(owner).to_string());
            let base_tax_raw = self
                .world
                .tax_income
                .get(idx)
                .map(|t| t.raw())
                .unwrap_or(def.base_tax);
            let population = self.world.pops.total_population_for_province(idx);
            let (center_x, center_z) = self
                .province_centers
                .get(idx)
                .copied()
                .unwrap_or((self.map.width as f32 * 0.5, self.map.height as f32 * 0.5));
            rows.push(ProvinceGridRow {
                id: def.id,
                name: def.name.clone(),
                terrain: def.terrain.clone(),
                is_sea: def.is_sea,
                owner,
                owner_name,
                base_tax_raw,
                population,
                center_x,
                center_z,
            });
        }
        rows
    }

    #[cfg(feature = "editor")]
    pub fn country_choices(&self) -> Vec<CountryChoice> {
        self.catalog
            .countries
            .iter()
            .map(|c| CountryChoice {
                owner_id: c.map_owner_id,
                id: c.id.clone(),
                name_ru: c.name_ru.clone(),
                color: c.color,
            })
            .collect()
    }

    #[cfg(feature = "editor")]
    pub fn dirty_summary_rows(&self) -> Vec<DirtySummaryRow> {
        self.dirty_queue
            .entries()
            .values()
            .map(|e| DirtySummaryRow {
                rel_path: e.rel_path.clone(),
                entity_kind: e.entity_kind,
                entity_id: e.entity_id.clone(),
                is_new: e.is_new,
                is_delete: e.is_delete,
                conflict_on_disk: e.conflict_on_disk,
            })
            .collect()
    }

    /// Неблокирующе проверяет события `notify` (с debounce ~200 мс) и таймер `.autosave/` (~30 с).
    #[cfg(feature = "editor")]
    pub fn poll_editor_background(&mut self) {
        let changed = self
            .hot_reload
            .as_mut()
            .map(HotReloadWatcher::poll_debounced)
            .unwrap_or_default();

        if !changed.is_empty() {
            let map_prefix = format!("{}/", self.vfs.manifest.simulation.entry_map.trim_end_matches('/'));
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

    /// Применяет все действия рабочей среды `editor_ui` и возвращает координаты фокуса камеры (если запрошены).
    #[cfg(feature = "editor")]
    pub fn apply_editor_actions(&mut self, actions: EditorActions) -> Option<(f32, f32)> {
        self.apply_actions(actions.inspector);

        if let Some(patch) = actions.stage_entity_patch {
            self.stage_entity_patch(patch);
        }
        if let Some((kind, id)) = actions.stage_entity_create {
            self.stage_entity_create(kind, &id);
        }
        if let Some((kind, id, rel_path)) = actions.stage_entity_delete {
            self.stage_entity_delete(kind, &id, &rel_path);
        }
        if let Some((kind, id, rel_path)) = actions.reset_mod_override {
            self.reset_mod_override(kind, &id, &rel_path);
        }
        if let Some((raster_id, new_owner, stage_to_disk)) = actions.set_province_owner {
            self.set_province_owner(raster_id, new_owner, stage_to_disk);
        }
        if let Some((raster_id, new_tax_raw, stage_to_disk)) = actions.set_province_tax {
            self.set_province_tax(raster_id, new_tax_raw, stage_to_disk);
        }
        if let Some(rel) = actions.resolve_conflict_accept_disk {
            self.dirty_queue.remove(&rel);
            self.reload_catalog_from_disk();
            self.status_banner = Some(format!("Принята версия с диска для '{}'", rel));
        }
        if let Some(rel) = actions.resolve_conflict_keep_mine {
            self.dirty_queue.clear_conflict(&rel);
            self.status_banner = Some(format!("Оставлен ваш черновик для '{}'", rel));
        }
        if actions.resolve_map_conflict_accept_disk {
            self.discard_map_changes();
            self.map_conflict_on_disk = false;
            self.status_banner = Some("Принята версия карты с диска".to_string());
        }
        if actions.resolve_map_conflict_keep_mine {
            self.map_conflict_on_disk = false;
            self.status_banner = Some("Оставлены ваши несохранённые мазки карты".to_string());
        }
        if let Some(params) = actions.update_map_painter {
            self.apply_map_painter_params(params);
        }
        if actions.undo_map_stroke {
            self.undo_map_stroke();
        }
        if actions.redo_map_stroke {
            self.redo_map_stroke();
        }
        if let Some(is_sea) = actions.create_province {
            self.create_new_province(is_sea);
        }
        if let Some((pid, to_sea)) = actions.set_province_is_sea {
            self.set_province_is_sea(pid, to_sea);
        }
        if let Some(cid) = actions.set_player_country {
            self.player_country_id = cid;
        }
        if let Some((cid, rate_raw)) = actions.set_country_tax_rate {
            let cmd = Command::SetCountryTaxRate {
                country_id: cid,
                rate: Fixed64::from_raw(rate_raw),
            };
            if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                self.province_dirty = true;
            }
        }
        if let Some(pid) = actions.select_province {
            self.selected_province = if pid == 0 { None } else { Some(pid) };
        }
        if actions.restore_autosaves {
            self.restore_autosaves();
        }
        if actions.clear_autosaves {
            self.clear_autosaves();
        }
        if actions.discard_all {
            let revert_owners: Vec<u16> = self.pending_def_owner_updates.keys().copied().collect();
            let revert_taxes: Vec<u16> = self.pending_def_tax_updates.keys().copied().collect();
            for raster_id in revert_owners {
                if let Some(idx) = self.map.index_of_id(raster_id)
                    && let Some(def) = self.map.definitions.get(idx)
                {
                    let _ = self.world.apply_command(&Command::SetProvinceOwner {
                        province_id: idx as u32,
                        new_owner: def.owner_id,
                    });
                    self.province_dirty = true;
                    self.borders_dirty = true;
                }
            }
            for raster_id in revert_taxes {
                if let Some(idx) = self.map.index_of_id(raster_id)
                    && let Some(def) = self.map.definitions.get(idx)
                {
                    let _ = self.world.apply_command(&Command::SetProvinceTaxBase {
                        province_id: idx as u32,
                        new_tax_base: Fixed64::from_raw(def.base_tax),
                    });
                    self.province_dirty = true;
                }
            }
            if self.map_dirty {
                self.discard_map_changes();
            }
            self.dirty_queue.clear();
            self.pending_def_owner_updates.clear();
            self.pending_def_tax_updates.clear();
            self.status_banner = Some("Все несохранённые правки отменены".to_string());
        }
        if actions.save_all {
            self.save_all();
        }
        if actions.reload_catalog {
            self.reload_catalog_from_disk();
        }

        if let Some((raster_id, cx, cz)) = actions.focus_province {
            self.selected_province = Some(raster_id);
            return Some((cx, cz));
        }
        None
    }

    #[cfg(feature = "editor")]
    fn set_province_owner(&mut self, raster_id: u16, new_owner: u16, stage_to_disk: bool) {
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
    fn set_province_tax(&mut self, raster_id: u16, new_tax_raw: i64, stage_to_disk: bool) {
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
        let rel_path = format!("{}/definitions.toml", self.vfs.manifest.simulation.entry_map);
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
                let target_layer = self
                    .vfs
                    .layer_of(&rel_path)
                    .unwrap_or("base")
                    .to_string();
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
                self.status_banner = Some("Изменения провинции добавлены в черновик definitions.toml".to_string());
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

        let patched_doc = match patch_dsl_entity(&doc, req.kind, &req.id, &req.updates, &req.remove_keys) {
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
        let next_owner = self
            .catalog
            .next_free_map_owner_id(Some(&self.map));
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
        let target_layer = self
            .vfs
            .layer_of(rel_path)
            .unwrap_or("base")
            .to_string();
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
                let new_catalog =
                    compile_catalog_from_vfs(&new_vfs, Some(&self.map), &mut diag);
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
                    self.status_banner =
                        Some(format!("Ошибка записи '{}': {err}", entry.rel_path));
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
            self.status_banner =
                Some("Hot-Reload отклонён: ошибка карты (работает последняя валидная версия)".to_string());
            return false;
        };
        let new_checksums = new_vfs.checksums(&mut new_diag);
        let new_catalog = compile_catalog_from_vfs(&new_vfs, Some(&new_map), &mut new_diag);
        if new_diag.has_errors() {
            self.diagnostics = new_diag;
            self.status_banner =
                Some("Hot-Reload отклонён: есть ошибки (работает последняя валидная версия)".to_string());
            return false;
        }

        let rules = build_sim_rules(&new_catalog, &mut new_diag);
        if new_diag.has_errors() {
            self.diagnostics = new_diag;
            self.status_banner = Some("Hot-Reload отклонён: ошибка компиляции SimRules".to_string());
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
        let mut new_world = WorldState::from_map_data(
            province_count,
            country_count,
            owners,
            taxes,
            graph,
            42,
        );
        if let Err(err) = configure_world_from_catalog(&mut new_world, &new_map, &new_catalog, rules)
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

    #[cfg(feature = "editor")]
    pub fn map_painter_snapshot(&self) -> MapPainterSnapshot {
        let active_idx = self.map.index_of_id(self.brush.active_province_id);
        let active_province_pixels = active_idx
            .and_then(|i| self.cached_province_pixel_counts.get(i).copied())
            .unwrap_or(0);
        MapPainterSnapshot {
            params: MapPainterParams {
                tool: match self.brush.tool {
                    PaintTool::Select => MapPaintToolKind::Select,
                    PaintTool::Owner => MapPaintToolKind::Owner,
                    PaintTool::Terrain => MapPaintToolKind::Terrain,
                    PaintTool::Height => MapPaintToolKind::Height,
                    PaintTool::ProvincePixels => MapPaintToolKind::ProvincePixels,
                },
                shape: match self.brush.shape {
                    BrushShape::Circle => MapBrushShapeKind::Circle,
                    BrushShape::SoftNoise => MapBrushShapeKind::SoftNoise,
                    BrushShape::Square => MapBrushShapeKind::Square,
                    BrushShape::Scatter => MapBrushShapeKind::Scatter,
                },
                radius_px: self.brush.radius_px,
                strength: self.brush.strength,
                hardness: self.brush.hardness,
                active_owner_id: self.brush.active_owner_id,
                active_terrain: self.brush.active_terrain.clone(),
                active_province_id: self.brush.active_province_id,
                height_mode: match self.brush.height_mode {
                    HeightBrushMode::Raise => MapHeightModeKind::Raise,
                    HeightBrushMode::Lower => MapHeightModeKind::Lower,
                    HeightBrushMode::Smooth => MapHeightModeKind::Smooth,
                    HeightBrushMode::Flatten => MapHeightModeKind::Flatten,
                },
                lock_sea_land: self.brush.lock_sea_land,
                auto_update_province_terrain: self.brush.auto_update_province_terrain,
            },
            active_province_pixels,
            undo_len: self.undo_stack.undo_len(),
            redo_len: self.undo_stack.redo_len(),
            map_dirty: self.map_dirty,
            map_conflict_on_disk: self.map_conflict_on_disk,
            province_choices: self.cached_province_choices.clone(),
        }
    }

    #[cfg(feature = "editor")]
    pub fn apply_map_painter_params(&mut self, p: MapPainterParams) {
        self.brush.tool = match p.tool {
            MapPaintToolKind::Select => PaintTool::Select,
            MapPaintToolKind::Owner => PaintTool::Owner,
            MapPaintToolKind::Terrain => PaintTool::Terrain,
            MapPaintToolKind::Height => PaintTool::Height,
            MapPaintToolKind::ProvincePixels => PaintTool::ProvincePixels,
        };
        self.brush.shape = match p.shape {
            MapBrushShapeKind::Circle => BrushShape::Circle,
            MapBrushShapeKind::SoftNoise => BrushShape::SoftNoise,
            MapBrushShapeKind::Square => BrushShape::Square,
            MapBrushShapeKind::Scatter => BrushShape::Scatter,
        };
        self.brush.radius_px = p.radius_px.clamp(1.0, 64.0);
        self.brush.strength = p.strength.clamp(0.01, 1.0);
        self.brush.hardness = p.hardness.clamp(0.05, 1.0);
        self.brush.active_owner_id = p.active_owner_id;
        self.brush.active_terrain = p.active_terrain;
        self.brush.active_province_id = p.active_province_id;
        self.brush.height_mode = match p.height_mode {
            MapHeightModeKind::Raise => HeightBrushMode::Raise,
            MapHeightModeKind::Lower => HeightBrushMode::Lower,
            MapHeightModeKind::Smooth => HeightBrushMode::Smooth,
            MapHeightModeKind::Flatten => HeightBrushMode::Flatten,
        };
        self.brush.lock_sea_land = p.lock_sea_land;
        self.brush.auto_update_province_terrain = p.auto_update_province_terrain;
        if !self.brush.tool.is_brush() {
            self.brush_world_pos = None;
        }
    }

    #[cfg(feature = "editor")]
    pub fn begin_brush_stroke(&mut self, wx: f32, wz: f32) {
        if !self.brush.tool.is_brush() {
            return;
        }
        let px = wx.floor().clamp(0.0, self.map.width.saturating_sub(1) as f32) as usize;
        let pz = wz.floor().clamp(0.0, self.map.height.saturating_sub(1) as f32) as usize;
        let idx = pz * (self.map.width as usize) + px;
        self.flatten_target_height = self.map.heights.get(idx).copied().unwrap_or(20_000);
        self.active_stroke = Some(StrokeAccumulator::new());
        self.continue_brush_stroke(wx, wz);
    }

    #[cfg(feature = "editor")]
    pub fn continue_brush_stroke(&mut self, wx: f32, wz: f32) {
        let Some(mut acc) = self.active_stroke.take() else {
            return;
        };
        match self.brush.tool {
            PaintTool::Select => {}
            PaintTool::Owner => {
                if apply_owner_brush(&mut self.map, &mut self.world, wx, wz, &self.brush, &mut acc)
                {
                    self.province_dirty = true;
                    self.map_dirty = true;
                }
            }
            PaintTool::Terrain => {
                let (b_rect, h_rect) =
                    apply_terrain_brush(&mut self.map, wx, wz, &self.brush, &mut acc);
                if let Some(rect) = b_rect {
                    DirtyRect::merge_into(&mut self.biomes_dirty_rect, rect);
                    self.map_dirty = true;
                }
                if let Some(rect) = h_rect {
                    DirtyRect::merge_into(&mut self.height_dirty_rect, rect);
                    self.map_dirty = true;
                }
            }
            PaintTool::Height => {
                if let Some(rect) = apply_height_brush(
                    &mut self.map,
                    wx,
                    wz,
                    &self.brush,
                    self.flatten_target_height,
                    &mut acc,
                ) {
                    DirtyRect::merge_into(&mut self.height_dirty_rect, rect);
                    self.map_dirty = true;
                }
            }
            PaintTool::ProvincePixels => {
                if let Some(rect) =
                    apply_province_pixels_brush(&mut self.map, wx, wz, &self.brush, &mut acc)
                {
                    DirtyRect::merge_into(&mut self.province_pixels_dirty_rect, rect);
                    self.map_dirty = true;
                }
            }
        }
        self.active_stroke = Some(acc);
    }

    #[cfg(feature = "editor")]
    pub fn end_brush_stroke(&mut self) {
        let Some(mut acc) = self.active_stroke.take() else {
            return;
        };
        let touched_owner = acc.touched_owner;
        let touched_biome = acc.touched_biome;
        let touched_height = acc.touched_height;
        let touched_pixels = acc.touched_pixels;

        if touched_biome && self.brush.auto_update_province_terrain {
            let pids: Vec<u16> = acc.touched_biome_provinces.iter().copied().collect();
            for pid in pids {
                if let Some(dom) = dominant_terrain_for_province(&self.map, pid)
                    && let Some(idx) = self.map.index_of_id(pid)
                    && let Some(def) = self.map.definitions.get_mut(idx)
                    && !def.is_sea
                    && def.terrain != dom
                {
                    let old_t = def.terrain.clone();
                    let owner = def.owner_id;
                    def.terrain = dom.to_string();
                    acc.record_meta(pid, owner, owner, &old_t, dom);
                }
            }
        }
        let touched_terrain = acc.touched_terrain;

        let delta = acc.finish();
        if delta.is_empty() {
            return;
        }
        self.undo_stack.push(delta);
        self.map_dirty = true;

        if touched_owner {
            self.borders_dirty = true;
            self.province_dirty = true;
        }
        if touched_biome || touched_terrain {
            self.props_dirty = true;
            if touched_terrain {
                self.province_dirty = true;
            }
        }
        if touched_height {
            self.borders_dirty = true;
            self.props_dirty = true;
        }
        if touched_pixels {
            self.map.adjacency_edges = rebuild_adjacency_edges(
                self.map.width,
                self.map.height,
                &self.map.province_ids,
                &self.map.definitions,
            );
            self.rebuild_world_from_current_map(None);
            self.refresh_map_pixel_and_choice_caches();
            self.borders_dirty = true;
            self.props_dirty = true;
            self.province_dirty = true;
        }
        if touched_owner || touched_terrain {
            self.cached_ui_key = (u64::MAX, u64::MAX, u64::MAX, 0);
        }
    }

    #[cfg(feature = "editor")]
    pub fn apply_eyedropper(&mut self, wx: f32, wz: f32) {
        let px = wx.floor().clamp(0.0, self.map.width.saturating_sub(1) as f32) as usize;
        let pz = wz.floor().clamp(0.0, self.map.height.saturating_sub(1) as f32) as usize;
        let idx = pz * (self.map.width as usize) + px;
        if let Some(&h) = self.map.heights.get(idx) {
            self.flatten_target_height = h;
        }
        let pixel_biome = self.map.biomes.get(idx).copied().map(biome_code_to_terrain_name);
        let pid = self.map.province_ids.get(idx).copied().unwrap_or(0);
        if let Some(def) = self.map.definition_of_id(pid) {
            self.brush.active_province_id = def.id;
            self.brush.active_owner_id = def.owner_id;
            self.brush.active_terrain = pixel_biome
                .unwrap_or(def.terrain.as_str())
                .to_string();
            self.selected_province = Some(def.id);
            self.status_banner = Some(format!(
                "Пипетка: #{} ({}, владелец #{}, биом {})",
                def.id, def.name, def.owner_id, self.brush.active_terrain
            ));
        }
    }

    #[cfg(feature = "editor")]
    pub fn undo_map_stroke(&mut self) {
        self.end_brush_stroke();
        let Some(delta) = self.undo_stack.pop_undo() else {
            return;
        };
        let res = apply_stroke_delta(&mut self.map, &delta, false);
        self.apply_delta_side_effects(res, "Отменён мазок карты");
    }

    #[cfg(feature = "editor")]
    pub fn redo_map_stroke(&mut self) {
        self.end_brush_stroke();
        let Some(delta) = self.undo_stack.pop_redo() else {
            return;
        };
        let res = apply_stroke_delta(&mut self.map, &delta, true);
        self.apply_delta_side_effects(res, "Повторён мазок карты");
    }

    #[cfg(feature = "editor")]
    fn apply_delta_side_effects(
        &mut self,
        res: crate::map_painter::ApplyDeltaResult,
        label: &str,
    ) {
        self.map_dirty = true;
        if let Some(hr) = res.height_dirty {
            DirtyRect::merge_into(&mut self.height_dirty_rect, hr);
            self.borders_dirty = true;
            self.props_dirty = true;
        }
        if let Some(pr) = res.pixels_dirty {
            DirtyRect::merge_into(&mut self.province_pixels_dirty_rect, pr);
            self.borders_dirty = true;
            self.props_dirty = true;
        }
        if let Some(br) = res.biomes_dirty {
            DirtyRect::merge_into(&mut self.biomes_dirty_rect, br);
            self.props_dirty = true;
        }
        if res.owner_changed || res.terrain_changed {
            self.province_dirty = true;
            if res.owner_changed {
                self.borders_dirty = true;
            }
            if res.terrain_changed {
                self.props_dirty = true;
            }
        }
        if res.defs_changed || res.pixels_dirty.is_some() {
            self.map.adjacency_edges = rebuild_adjacency_edges(
                self.map.width,
                self.map.height,
                &self.map.province_ids,
                &self.map.definitions,
            );
            self.definitions_dirty = true;
            self.rebuild_world_from_current_map(Some(label));
            self.refresh_map_pixel_and_choice_caches();
        } else {
            for (idx, def) in self.map.definitions.iter().enumerate() {
                if let Some(slot) = self.world.owners.get_mut(idx) {
                    *slot = def.owner_id;
                }
            }
            self.cached_ui_key = (u64::MAX, u64::MAX, u64::MAX, 0);
            self.status_banner = Some(label.to_string());
        }
    }

    #[cfg(feature = "editor")]
    pub fn set_province_is_sea(&mut self, prov_id: u16, to_sea: bool) {
        let Some(idx) = self.map.index_of_id(prov_id) else {
            return;
        };
        if self.map.definitions[idx].is_sea == to_sea {
            return;
        }
        let old_owner = self.map.definitions[idx].owner_id;
        let old_terrain = self.map.definitions[idx].terrain.clone();
        let old_is_sea = self.map.definitions[idx].is_sea;
        let old_tax = self.map.definitions[idx].base_tax;

        let (new_owner, new_terrain, new_tax, target_biome) = if to_sea {
            (0u16, "sea".to_string(), 0i64, vfs_parser::BIOME_SEA)
        } else {
            let terrain = if self.brush.active_terrain == "sea" {
                "plains".to_string()
            } else {
                self.brush.active_terrain.clone()
            };
            let b = vfs_parser::terrain_name_to_biome_code(&terrain);
            (self.brush.active_owner_id, terrain, 10_000i64, b)
        };

        let mut acc = StrokeAccumulator::new();
        {
            let def = &mut self.map.definitions[idx];
            def.is_sea = to_sea;
            def.owner_id = new_owner;
            def.terrain = new_terrain.clone();
            def.base_tax = new_tax;
        }
        acc.record_meta_full(
            prov_id,
            old_owner,
            new_owner,
            &old_terrain,
            &new_terrain,
            old_is_sea,
            to_sea,
            old_tax,
            new_tax,
        );

        let w = self.map.width;
        let sea_lvl = self.map.sea_level;
        let target_h = if to_sea {
            sea_lvl.saturating_sub(2_400)
        } else {
            sea_lvl.saturating_add(2_100)
        };
        let mut h_dirty: Option<DirtyRect> = None;
        let mut b_dirty: Option<DirtyRect> = None;

        for px_idx in 0..self.map.province_ids.len() {
            if self.map.province_ids[px_idx] != prov_id {
                continue;
            }
            let x = (px_idx as u32) % w;
            let y = (px_idx as u32) / w;
            let r = DirtyRect {
                x0: x,
                y0: y,
                x1: x + 1,
                y1: y + 1,
            };
            if let Some(b_slot) = self.map.biomes.get_mut(px_idx) {
                let old_b = *b_slot;
                if old_b != target_biome {
                    *b_slot = target_biome;
                    acc.record_biome(px_idx, old_b, target_biome, prov_id);
                    DirtyRect::merge_into(&mut b_dirty, r);
                }
            }
            if let Some(h_slot) = self.map.heights.get_mut(px_idx) {
                let old_h = *h_slot;
                let should_move = if to_sea {
                    old_h > target_h
                } else {
                    old_h < target_h
                };
                if should_move {
                    *h_slot = target_h;
                    acc.record_height(px_idx, old_h, target_h);
                    DirtyRect::merge_into(&mut h_dirty, r);
                }
            }
        }

        if let Some(hr) = h_dirty {
            let smoothed = smooth_heights_in_rect(&mut self.map, hr, 4, &mut acc);
            DirtyRect::merge_into(&mut h_dirty, smoothed);
        }

        self.undo_stack.push(acc.finish());
        self.map.adjacency_edges = rebuild_adjacency_edges(
            self.map.width,
            self.map.height,
            &self.map.province_ids,
            &self.map.definitions,
        );
        let msg = if to_sea {
            format!("Провинция #{} переведена в морскую (Ctrl+Z — отменить)", prov_id)
        } else {
            format!("Провинция #{} переведена в сухопутную (Ctrl+Z — отменить)", prov_id)
        };
        self.rebuild_world_from_current_map(Some(&msg));
        self.refresh_map_pixel_and_choice_caches();
        if let Some(hr) = h_dirty {
            DirtyRect::merge_into(&mut self.height_dirty_rect, hr);
        }
        if let Some(br) = b_dirty {
            DirtyRect::merge_into(&mut self.biomes_dirty_rect, br);
        }
        self.map_dirty = true;
        self.definitions_dirty = true;
        self.province_dirty = true;
        self.borders_dirty = true;
        self.props_dirty = true;
    }

    #[cfg(feature = "editor")]
    pub fn create_new_province(&mut self, is_sea: bool) {
        let id = next_free_province_id(&self.map);
        let rgb = next_free_unique_rgb(&self.map);
        let (owner_id, terrain, base_tax, name) = if is_sea {
            (0, "sea".to_string(), 0, format!("Море #{}", id))
        } else {
            let terrain = if self.brush.active_terrain == "sea" {
                "plains".to_string()
            } else {
                self.brush.active_terrain.clone()
            };
            (
                self.brush.active_owner_id,
                terrain,
                10_000,
                format!("Провинция #{}", id),
            )
        };
        let def = ProvinceDef {
            id,
            rgb,
            is_sea,
            owner_id,
            name,
            terrain,
            base_tax,
            rgo_good: None,
            rgo_output: None,
        };
        self.map.definitions.push(def.clone());
        self.map.definitions.sort_by_key(|d| d.id);

        let mut acc = StrokeAccumulator::new();
        acc.record_created_province(def);
        self.undo_stack.push(acc.finish());

        self.map.adjacency_edges = rebuild_adjacency_edges(
            self.map.width,
            self.map.height,
            &self.map.province_ids,
            &self.map.definitions,
        );
        self.rebuild_world_from_current_map(Some(&format!(
            "Создана провинция #{} — симуляция перезапущена, закрасьте область кистью «Границы»",
            id
        )));
        self.brush.active_province_id = id;
        self.brush.tool = PaintTool::ProvincePixels;
        self.selected_province = Some(id);
        self.refresh_map_pixel_and_choice_caches();
        self.map_dirty = true;
        self.definitions_dirty = true;
        self.province_dirty = true;
    }

    #[cfg(feature = "editor")]
    fn rebuild_world_from_current_map(&mut self, msg: Option<&str>) {
        let edges: Vec<(u32, u32, Fixed64, u32)> = self
            .map
            .adjacency_edges
            .iter()
            .map(|e| (e.a, e.b, Fixed64::from_raw(e.cost_raw), e.flags))
            .collect();
        let province_count = self.map.definitions.len();
        let graph = CsrGraph::from_edges(province_count, &edges);
        let mut owners = Vec::with_capacity(province_count);
        let mut taxes = Vec::with_capacity(province_count);
        let mut max_owner: u16 = 5;
        for def in &self.map.definitions {
            owners.push(def.owner_id);
            taxes.push(Fixed64::from_raw(def.base_tax));
            if def.owner_id > max_owner {
                max_owner = def.owner_id;
            }
        }
        for c in &self.catalog.countries {
            if c.map_owner_id > max_owner {
                max_owner = c.map_owner_id;
            }
        }
        let country_count = (max_owner as usize) + 1;
        let mut new_world = WorldState::from_map_data(
            province_count,
            country_count,
            owners,
            taxes,
            graph,
            42,
        );
        let mut diag = DiagnosticReport::new();
        let rules = build_sim_rules(&self.catalog, &mut diag);
        if let Err(err) =
            configure_world_from_catalog(&mut new_world, &self.map, &self.catalog, rules)
        {
            diag.push_error(
                "SIM_INIT_FAILED",
                format!("configure_world_from_catalog failed: {}", err),
                None,
            );
        }
        self.world = new_world;
        self.province_centers = compute_province_centers(&self.map);
        if let Some(m) = msg {
            self.status_banner = Some(m.to_string());
        }
    }

    #[cfg(feature = "editor")]
    pub fn save_map_changes(&mut self) -> bool {
        let mut diag = DiagnosticReport::new();
        validate_map_before_save(&self.map, &mut diag);
        if diag.has_errors() {
            self.diagnostics = diag;
            self.status_banner =
                Some("Сохранение карты отменено: ошибки валидации в консоли".to_string());
            return false;
        }
        let prov_bytes = match encode_provinces_png(&self.map) {
            Ok(b) => b,
            Err(err) => {
                self.status_banner = Some(err);
                return false;
            }
        };
        let hm_bytes = match encode_heightmap_png(&self.map) {
            Ok(b) => b,
            Err(err) => {
                self.status_banner = Some(err);
                return false;
            }
        };
        let biomes_bytes = match encode_biomes_png(&self.map) {
            Ok(b) => b,
            Err(err) => {
                self.status_banner = Some(err);
                return false;
            }
        };
        let (prov_name, hm_name, biomes_name) = self.saved_map_filenames.clone();
        let defs_toml =
            match serialize_definitions_toml_with_biomes(&self.map, &prov_name, &hm_name, &biomes_name)
            {
                Ok(s) => s,
                Err(err) => {
                    self.status_banner = Some(err);
                    return false;
                }
            };

        let entry_map = self
            .vfs
            .manifest
            .simulation
            .entry_map
            .trim_end_matches('/')
            .to_string();
        let base_dir = self
            .project_dir
            .join(&self.vfs.manifest.paths.base_game)
            .join(&entry_map);

        let prov_path = base_dir.join(&prov_name);
        let hm_path = base_dir.join(&hm_name);
        let biomes_path = base_dir.join(&biomes_name);
        let defs_path = base_dir.join("definitions.toml");

        if let Err(err) = atomic_write_bytes(&prov_path, &prov_bytes) {
            self.status_banner = Some(format!("Ошибка записи {}: {err}", prov_name));
            return false;
        }
        if let Err(err) = atomic_write_bytes(&hm_path, &hm_bytes) {
            self.status_banner = Some(format!("Ошибка записи {}: {err}", hm_name));
            return false;
        }
        if let Err(err) = atomic_write_bytes(&biomes_path, &biomes_bytes) {
            self.status_banner = Some(format!("Ошибка записи {}: {err}", biomes_name));
            return false;
        }
        if let Err(err) = atomic_write_text(&defs_path, &defs_toml) {
            self.status_banner = Some(format!("Ошибка записи definitions.toml: {err}"));
            return false;
        }

        if let Some(w) = self.hot_reload.as_mut() {
            w.record_self_write(&format!("{entry_map}/{prov_name}"), bytes_hash(&prov_bytes));
            w.record_self_write(&format!("{entry_map}/{hm_name}"), bytes_hash(&hm_bytes));
            w.record_self_write(
                &format!("{entry_map}/{biomes_name}"),
                bytes_hash(&biomes_bytes),
            );
            w.record_self_write(
                &format!("{entry_map}/definitions.toml"),
                bytes_hash(defs_toml.as_bytes()),
            );
        }

        self.diagnostics = diag;
        self.map_dirty = false;
        self.map_conflict_on_disk = false;
        true
    }

    #[cfg(feature = "editor")]
    pub fn discard_map_changes(&mut self) {
        self.active_stroke = None;
        self.undo_stack.clear();
        self.map_dirty = false;
        self.map_conflict_on_disk = false;
        self.reload_catalog_from_disk();
    }

    #[cfg(feature = "editor")]
    pub fn restore_autosaves(&mut self) {
        match list_autosaves(&self.project_dir) {
            Ok(entries) => {
                let count = entries.len();
                for entry in entries {
                    let is_new = self.vfs.resolve(&entry.rel_path).is_none();
                    let target_layer = self
                        .vfs
                        .layer_of(&entry.rel_path)
                        .unwrap_or("base")
                        .to_string();
                    self.dirty_queue.stage(DirtyEntry {
                        rel_path: entry.rel_path,
                        target_layer,
                        disk_base_hash: None,
                        pending_content: entry.content,
                        entity_kind: None,
                        entity_id: None,
                        is_new,
                        is_delete: false,
                        conflict_on_disk: false,
                    });
                }
                self.pending_autosaves.clear();
                self.status_banner = Some(format!("Восстановлено автосохранений: {count}"));
            }
            Err(err) => {
                self.status_banner = Some(format!("Ошибка чтения .autosave/: {err}"));
            }
        }
    }

    #[cfg(feature = "editor")]
    pub fn clear_autosaves(&mut self) {
        let _ = clear_all_autosaves(&self.project_dir);
        self.pending_autosaves.clear();
        self.status_banner = Some("Автосохранения удалены".to_string());
    }
}

#[cfg(feature = "editor")]
fn read_map_filenames(vfs: &VfsRoot, entry_map: &str) -> (String, String, String) {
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

fn compute_province_centers(map: &LoadedMap) -> Vec<(f32, f32)> {
    let n = map.definitions.len();
    let mut sum_x = vec![0.0f64; n];
    let mut sum_z = vec![0.0f64; n];
    let mut cnt = vec![0u64; n];
    let w = map.width as usize;
    for y in 0..map.height as usize {
        let row_off = y * w;
        for x in 0..w {
            let pid = map.province_ids[row_off + x];
            if pid == 0 {
                continue;
            }
            if let Some(idx) = map.index_of_id(pid) {
                sum_x[idx] += x as f64;
                sum_z[idx] += y as f64;
                cnt[idx] += 1;
            }
        }
    }
    let mut centers = Vec::with_capacity(n);
    for i in 0..n {
        if cnt[i] > 0 {
            centers.push((
                (sum_x[i] / cnt[i] as f64) as f32,
                (sum_z[i] / cnt[i] as f64) as f32,
            ));
        } else {
            centers.push((map.width as f32 * 0.5, map.height as f32 * 0.5));
        }
    }
    centers
}

#[cfg(not(feature = "editor"))]
impl EngineSession {
    // placeholder kept empty so impl blocks match cleanly
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn engine_session_loads_mirror_basin_map() {
        let root = workspace_root();
        let session = EngineSession::load_from_project_dir(&root)
            .expect("workspace project.toml and map/mirror_basin should load cleanly");

        assert!(!session.diagnostics.has_errors());
        assert_eq!(session.project_name, "4X Sandbox");
        assert_eq!(session.map.width, 1024);
        assert_eq!(session.map.height, 512);
        assert!(session.map.definitions.len() >= 100);
        assert_eq!(
            session.world.graph.province_count(),
            session.map.definitions.len()
        );
        assert!(session.map.sea_province_count() > 0);
        assert!(session.map.land_province_count() > 0);
        let bridges_count = session
            .map
            .definitions
            .iter()
            .filter(|d| !d.is_sea && d.owner_id == 2)
            .count();
        assert!(
            bridges_count >= 6,
            "Union of Seven Bridges (owner_id=2) should hold >= 6 provinces, got {bridges_count}"
        );
        assert_ne!(session.checksums.simulation, 0);
        assert!(session.paused);
        assert_eq!(session.speed, 1);
    }

    #[test]
    fn engine_session_controls_and_land_owner_cycle() {
        let root = workspace_root();
        let mut session = EngineSession::load_from_project_dir(&root)
            .expect("workspace project.toml should load cleanly");

        session.province_dirty = false;
        session.toggle_pause();
        assert!(!session.paused);

        session.set_speed(99);
        assert_eq!(session.speed, 5);
        session.set_speed(0);
        assert_eq!(session.speed, 1);

        session.step_one_day();
        assert_eq!(session.world.day, 1);
        assert!(session.province_dirty);

        // Find a land province and cycle its owner.
        let land_def = session
            .map
            .definitions
            .iter()
            .find(|d| !d.is_sea)
            .expect("map should have land provinces");
        let land_id = land_def.id;
        let land_idx = session.map.index_of_id(land_id).expect("valid index");

        session.province_dirty = false;
        session.borders_dirty = false;
        session.selected_province = Some(land_id);
        let before = session.world.owners[land_idx];
        session.cycle_selected_owner();
        let after = session.world.owners[land_idx];
        assert_ne!(before, after);
        assert!((1..=5).contains(&after));
        assert!(session.province_dirty);
        assert!(session.borders_dirty);

        // Sea province must remain untouched.
        let sea_def = session
            .map
            .definitions
            .iter()
            .find(|d| d.is_sea)
            .expect("map should have sea provinces");
        let sea_id = sea_def.id;
        let sea_idx = session.map.index_of_id(sea_id).expect("valid index");
        session.province_dirty = false;
        session.borders_dirty = false;
        session.selected_province = Some(sea_id);
        session.cycle_selected_owner();
        assert_eq!(session.world.owners[sea_idx], 0);
        assert!(!session.province_dirty);
        assert!(!session.borders_dirty);
    }

    #[test]
    fn engine_session_rejects_missing_project_dir() {
        let missing = workspace_root().join("nonexistent_project_dir_for_test");
        let err = match EngineSession::load_from_project_dir(&missing) {
            Ok(_) => panic!("missing project directory must fail"),
            Err(rep) => rep,
        };
        assert!(err.has_errors());
    }

    #[test]
    fn pool_council_situation_and_event_reach_game_ui_snapshot() {
        let root = workspace_root();
        let mut session = EngineSession::load_from_project_dir(&root)
            .expect("workspace project.toml should load cleanly");
        session.player_country_id = 1;

        let snap = session.game_ui_snapshot().clone();
        assert!(
            !snap.pools.is_empty(),
            "Pool «Резерв векселей» must reach UiSnapshot"
        );
        assert_eq!(snap.pools[0].name_ru, "Резерв векселей");
        assert_eq!(snap.pools[0].monthly_income_raw, 25_000);
        assert_eq!(snap.pools[0].value_raw, 180_000);
        assert!(!snap.pools[0].actions.is_empty());
        assert_eq!(snap.pools[0].actions[0].label_ru, "Учесть векселя");

        assert!(
            !snap.councils.is_empty(),
            "Council «Коллегия шлюзов» must reach UiSnapshot"
        );
        assert_eq!(snap.councils[0].name_ru, "Коллегия шлюзов");
        assert_eq!(snap.councils[0].seats.len(), 4);

        assert!(
            !snap.situations.is_empty(),
            "Situation «Огонь и сажа» must reach UiSnapshot"
        );
        let sit = &snap.situations[0];
        assert_eq!(sit.name_ru, "Огонь и сажа");
        assert!(sit.active);
        assert_eq!(sit.phases.len(), 3);
        assert_eq!(sit.drift_raw, 120_000);

        // Дрейф +12/мес приводит к входу во 2-ю фазу и постановке события soot_crisis.1.
        let soot_rule = session
            .catalog
            .mechanic_index
            .get("mech_soot_crisis")
            .copied()
            .expect("soot crisis mechanic");
        let mut months = 0;
        while session.world.mechanics.pending_events.is_empty() && months < 12 {
            for _ in 0..30 {
                session.world.step_day();
            }
            months += 1;
        }
        assert!(
            !session.world.mechanics.pending_events.is_empty(),
            "soot crisis must enqueue an event within 12 months"
        );
        assert!(session.world.mechanics.situations.iter().any(|s| {
            s.mechanic_id.0 == soot_rule && s.active_phase_idx == Some(1)
        }));

        // Событие обязано попасть в снимок как модальное окно с вариантами ответа.
        let snap = session.game_ui_snapshot().clone();
        let ev = snap
            .pending_event
            .as_ref()
            .expect("pending event must surface in UiSnapshot");
        assert_eq!(ev.title_ru, "Дым над шлюзами");
        assert_eq!(ev.options.len(), 2);
        assert_eq!(ev.options[0].label_ru, "Заплатить гильдии");

        // Эффекты варианта обязаны быть локализованы (никаких сырых id механик).
        let texts: Vec<&str> = ev.options[0]
            .effects
            .iter()
            .map(|e| e.text_ru.as_str())
            .collect();
        assert!(
            texts.iter().any(|t| t.contains("Казна")),
            "option 0 must show treasury change, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("Коллегия шлюзов")),
            "council name must be localized, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("Гильдия сажи")),
            "seat name must be localized, got {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("mech_sluice_council")),
            "raw mechanic id must not leak into UI, got {texts:?}"
        );

        // У действия «Созвать коллегию» меняется только лояльность (влияние 0) —
        // нулевая дельта обязана быть скрыта.
        let council = snap
            .councils
            .iter()
            .find(|c| c.name_ru == "Коллегия шлюзов")
            .expect("council must be in snapshot");
        let convene = council
            .actions
            .iter()
            .find(|a| a.label_ru == "Созвать коллегию")
            .expect("convene action must be present");
        let convene_texts: Vec<&str> =
            convene.effects.iter().map(|e| e.text_ru.as_str()).collect();
        assert!(
            convene_texts.iter().any(|t| t.contains("лояльность")),
            "loyalty delta must be shown, got {convene_texts:?}"
        );
        assert!(
            !convene_texts.iter().any(|t| t.contains("влияние")),
            "zero influence delta must be hidden, got {convene_texts:?}"
        );

        // Выбор варианта разрешает событие через Command::ResolveEvent и очищает очередь.
        let treasury_before = session.world.country_treasuries[1].raw();
        let event_id = ev.event_id;
        let (_, _) = session.apply_game_ui_actions(vec![game_ui::UiAction::ResolveEvent {
            country_id: 1,
            event_id,
            option_idx: 0,
        }]);
        assert!(
            session
                .world
                .mechanics
                .pending_events
                .iter()
                .all(|pe| pe.country_id != 1 || pe.event_id.0 != event_id),
            "resolved event must leave country 1's pending queue"
        );
        assert_eq!(
            session.world.country_treasuries[1].raw(),
            treasury_before - 250_000,
            "option 0 must sink 25 treasury via EconLedger"
        );
        assert_eq!(session.world.ledger.last_mismatch, None);
        let snap = session.game_ui_snapshot().clone();
        assert!(snap.pending_event.is_none(), "modal must close after choice");
    }

    /// Реальная модалка события с настоящими `.gui`-документами обязана влезать в 1280x720
    /// и рисоваться поверх карты отдельным батчем с крупным текстом.
    #[test]
    fn real_event_modal_renders_within_1280x720() {
        let root = workspace_root();
        let mut session = EngineSession::load_from_project_dir(&root)
            .expect("workspace project.toml should load cleanly");
        session.player_country_id = 1;

        // Доводим кризис до фазы, ставящей событие soot_crisis.1.
        let mut months = 0;
        while session.world.mechanics.pending_events.is_empty() && months < 12 {
            for _ in 0..30 {
                session.world.step_day();
            }
            months += 1;
        }
        assert!(
            !session.world.mechanics.pending_events.is_empty(),
            "soot crisis must enqueue an event"
        );

        let docs = session.load_gui_documents().expect("game/gui must parse");
        let snap = session.game_ui_snapshot().clone();
        let ev = snap
            .pending_event
            .as_ref()
            .expect("pending event must be present");

        let mut engine = game_ui::GameUiEngine::new(docs, &[]);
        engine.active_tab = Some(game_ui::UiDrawerTab::Mechanics);
        engine.drawer_anim_t = 1.0;

        let (w, h) = (1280u32, 720u32);
        let bounds = engine.compute_bounds(w, h, 1.0, &snap);
        let modal = bounds.event_modal.expect("event modal geometry must exist");

        // Модалка влезает в окно и достаточно широка под крупный текст.
        assert!(modal.x >= 0.0 && modal.y >= 0.0, "modal must start on-screen");
        assert!(
            modal.x + modal.w <= w as f32 + 0.5 && modal.y + modal.h <= h as f32 + 0.5,
            "modal must fit 1280x720, got {modal:?}"
        );
        assert!(modal.w >= 300.0, "modal too narrow: {}", modal.w);

        // Полный кадр: модалка обязана быть отдельным последним батчем с текстом вариантов.
        let (draw_list, actions) = engine.update_and_draw(w, h, 1.0, &snap, 0.016);
        assert!(actions.is_empty(), "no action before any click");
        assert!(!draw_list.batches.is_empty(), "draw list must not be empty");

        // Кнопки вариантов зарегистрированы и лежат внутри модалки.
        for oi in 0..ev.options.len() {
            let btn = engine
                .input
                .hit_regions
                .iter()
                .find(|r| r.id == format!("event_option_{oi}"))
                .unwrap_or_else(|| panic!("option {oi} button must be registered"));
            assert!(
                btn.rect.x >= modal.x - 1.0
                    && btn.rect.y >= modal.y - 1.0
                    && btn.rect.x + btn.rect.w <= modal.x + modal.w + 1.0,
                "option {oi} must lie inside the modal: {:?} vs {modal:?}",
                btn.rect
            );
        }

        // Карточки: каждая следующая начинается строго ниже предыдущей, без наложения.
        let cards = &bounds.event_modal_options;
        assert_eq!(
            cards.len(),
            ev.options.len(),
            "every option must get its own card geometry"
        );
        for i in 1..cards.len() {
            let prev = cards[i - 1].card;
            let cur = cards[i].card;
            assert!(
                cur.y >= prev.y + prev.h - 0.5,
                "card {i} must start below card {}: {:?} vs {:?}",
                i - 1,
                cur,
                prev
            );
        }

        // Внутри каждой карточки: подпись и все строки последствий лежат в её границах
        // с непустым отступом снизу, а эффектов ровно столько, сколько строк.
        for (i, (card, opt)) in cards.iter().zip(ev.options.iter()).enumerate() {
            assert!(
                card.card.y + card.card.h <= modal.y + modal.h + 0.5,
                "card {i} must fit inside the modal: {:?} vs {modal:?}",
                card.card
            );
            assert_eq!(
                card.effects.len(),
                opt.effects.len().max(1),
                "card {i} must have one text rect per effect line"
            );
            assert!(
                card.label.y >= card.card.y && card.label.y + card.label.h <= card.card.y + card.card.h,
                "card {i} label must lie inside the card"
            );
            let last = card
                .effects
                .last()
                .copied()
                .expect("card must have at least one effect line rect");
            let bottom_margin = card.card.y + card.card.h - (last.y + last.h);
            assert!(
                bottom_margin > 0.5,
                "card {i}: last effect line must keep a bottom margin, got {bottom_margin} (line {last:?}, card {:?})",
                card.card
            );
            for (li, line) in card.effects.iter().enumerate() {
                assert!(
                    line.y >= card.card.y && line.y + line.h <= card.card.y + card.card.h,
                    "card {i} effect line {li} must lie strictly inside the card: {line:?} vs {:?}",
                    card.card
                );
                assert!(
                    line.x >= card.card.x && line.x + line.w <= card.card.x + card.card.w + 0.5,
                    "card {i} effect line {li} must not overflow the card horizontally: {line:?}"
                );
            }
        }

        // Внизу окна не должно оставаться лишней пустоты: последняя карточка почти
        // упирается в нижнюю внутреннюю кромку (отступ не больше одного padding).
        if let Some(last) = cards.last() {
            let leftover = (modal.y + modal.h) - (last.card.y + last.card.h);
            assert!(
                leftover <= 40.0,
                "modal has too much empty space below the last card: {leftover}px"
            );
        }
    }

    #[test]
    fn border_mesh_builds_cleanly_for_mirror_basin_1024x512() {
        let root = workspace_root();
        let session = EngineSession::load_from_project_dir(&root)
            .expect("workspace project.toml and map/mirror_basin should load cleanly");
        let sea_y = crate::height::sea_level_y(session.map.sea_level);
        let opts = crate::borders::BorderMeshOptions::for_map(session.map.sea_level, sea_y);
        let mesh = crate::borders::build_border_mesh_for_map(
            &session.map,
            &session.world.owners,
            opts,
        );
        let props = crate::map_props::generate_map_props(&session.map);
        println!(
            "border_mesh stats: polylines={} raw_pts={} simp_pts={} total_seg={} (frontier={}, inner={}, coast={}) vertices={} triangles={}",
            mesh.polyline_count,
            mesh.raw_point_count,
            mesh.simplified_point_count,
            mesh.segment_count,
            mesh.frontier_segments,
            mesh.inner_segments,
            mesh.coast_segments,
            mesh.vertices.len(),
            mesh.indices.len() / 3
        );
        println!(
            "map_props stats: spruces={} pines={} deciduous={} boulders={} markers={}",
            props.spruces.len(),
            props.pines.len(),
            props.deciduous.len(),
            props.boulders.len(),
            props.markers.len()
        );
        assert!(mesh.polyline_count > 10);
        assert!(mesh.simplified_point_count < mesh.raw_point_count);
        for m in &props.markers {
            let pid = session.map.province_id_at(m.pos_scale[0].floor() as u32, m.pos_scale[2].floor() as u32);
            let def = pid.and_then(|id| session.map.definition_of_id(id)).expect("marker must sit on valid province");
            assert!(!def.is_sea, "marker must never fall into sea");
        }
        assert!(mesh.segment_count > 500);
        assert_eq!(mesh.indices.len() % 3, 0);
        assert!(mesh.vertices.iter().all(|v| {
            v.pos[0].is_finite() && v.pos[1].is_finite() && v.pos[2].is_finite()
        }));
    }

    #[test]
    fn client_time_settings_defaults_load_and_apply_live() {
        let root = workspace_root();
        let mut session = EngineSession::load_from_project_dir(&root)
            .expect("workspace project.toml should load cleanly");

        // Загрузка всегда даёт валидные значения; предупреждение допустимо только
        // при реально битом файле, а дефолты обязаны быть в безопасных диапазонах.
        assert_eq!(session.client_time, session.client_time.sanitized());
        if !session.time_settings_path().exists() {
            assert!(
                session.time_settings_status.is_none(),
                "отсутствие файла не должно давать предупреждение: {:?}",
                session.time_settings_status
            );
            assert_eq!(session.client_time, vfs_parser::ClientTimeSettings::default());
        }

        let custom = vfs_parser::ClientTimeSettings {
            days_per_second: [1.0, 2.0, 4.0, 8.0, 16.0],
            max_dt_sec: 0.2,
            max_steps_per_frame: 7,
            day_night_mode: vfs_parser::DayNightMode::SimDay,
            sim_days_per_cycle: 5.0,
            max_visual_cycles_per_sec: 3.0,
            fixed_time_of_day: 6.0,
        };
        session.apply_client_time_settings(custom);
        assert_eq!(session.client_time, custom);
        assert!(session.day_night_enabled, "живой режим включает цикл");

        // `Fixed` в настройках должен реально двигать свет ползунком времени.
        let fixed = vfs_parser::ClientTimeSettings {
            day_night_mode: vfs_parser::DayNightMode::Fixed,
            fixed_time_of_day: 21.5,
            ..custom
        };
        session.apply_client_time_settings(fixed);
        assert!(!session.day_night_enabled, "Fixed не крутит цикл");
        assert!(
            (session.time_of_day_hours - 21.5).abs() < 1e-4,
            "ручное время суток должно применяться, получено {}",
            session.time_of_day_hours
        );
    }

    #[test]
    fn hud_calendar_and_lighting_cross_midnight_together() {
        let mut session = EngineSession::load_from_project_dir(&workspace_root()).unwrap();
        session.toggle_pause();
        session.set_speed(5);
        let day = session.world.day;
        let mut previous = session.game_ui_snapshot().sim_minute;
        for _ in 0..400 {
            session.advance_simulation(Duration::from_millis(20));
            let minute = session.game_ui_snapshot().sim_minute;
            let light = session.time_of_day_hours * 60.0;
            assert!((light - minute as f32).abs() < 1.01);
            if minute < previous {
                assert_eq!(session.world.day, day+1);
                return;
            }
            assert_eq!(session.world.day, day);
            previous = minute;
        }
        panic!("calendar did not cross midnight");
    }

    #[test]
    fn speed_change_and_pause_do_not_accumulate_backlog() {
        let root = workspace_root();
        let mut session = EngineSession::load_from_project_dir(&root)
            .expect("workspace project.toml should load cleanly");

        session.toggle_pause();
        assert!(!session.paused);
        session.set_speed(5);
        assert_eq!(session.speed, 5);

        // Аккумулятор после смены скорости не превышает шаг новой скорости.
        let step = crate::time_clock::step_duration(&session.client_time, 5);
        assert!(
            session.accumulator <= step,
            "backlog {:?} must not exceed step {:?}",
            session.accumulator,
            step
        );

        session.toggle_pause();
        assert!(session.paused);
        assert!((session.day_fraction() - 10.5/24.0).abs() < 1e-5);
        // На паузе время суток стоит.
        let before = session.time_of_day_hours;
        session.update_simulation();
        assert_eq!(session.time_of_day_hours, before);
    }

    #[test]
    fn manual_time_preset_switches_to_fixed_and_shares_one_source() {
        let root = workspace_root();
        let mut session = EngineSession::load_from_project_dir(&root)
            .expect("workspace project.toml should load cleanly");

        // Пресет света = режим `Fixed`: ползунок и настройки не расходятся.
        session.set_fixed_time_of_day(19.0);
        assert!(!session.day_night_enabled);
        assert_eq!(session.client_time.day_night_mode, vfs_parser::DayNightMode::Fixed);
        assert!((session.client_time.fixed_time_of_day - 19.0).abs() < 1e-4);
        assert!((session.time_of_day_hours - 19.0).abs() < 1e-4);
        assert!((session.day_night_clock.time_of_day_hours() - 19.0).abs() < 1e-4);

        // Значение вне суток нормализуется, а не паникует.
        session.set_fixed_time_of_day(25.5);
        assert!((session.time_of_day_hours - 1.5).abs() < 1e-3);

        // Сброс возвращает дефолты и снова включает цикл.
        session.reset_client_time_settings();
        assert_eq!(session.client_time, vfs_parser::ClientTimeSettings::default());
        assert!(session.day_night_enabled);
        assert!(session.time_settings_status.is_some());
    }
}
