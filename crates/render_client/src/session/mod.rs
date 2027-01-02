use crate::terrain_textures::RenderStyleParams;
#[cfg(feature = "editor")]
use crate::{
    editor_state::DirtyQueue,
    hot_reload::HotReloadWatcher,
    map_painter::{DirtyRect, MAX_UNDO_STROKES, MapBrushSettings, MapUndoStack, StrokeAccumulator},
};
use core_sim::{CsrGraph, Fixed64, WorldState};
#[cfg(feature = "editor")]
use editor_ui::{CountryChoice, PlayerCountrySnapshot, PlayerLogEntry, ProvinceGridRow};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vfs_parser::{
    CompiledCatalog, DiagnosticReport, LoadedMap, VfsChecksums, VfsRoot, build_sim_rules,
    compile_catalog_from_vfs, configure_world_from_catalog, load_map_from_vfs,
};
#[cfg(feature = "editor")]
use vfs_parser::{list_autosaves, province_pixel_counts};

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
    army_render_progress: BTreeMap<core_sim::ArmyId, f32>,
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
        let time_settings_path =
            vfs_parser::client_time_settings_path(project_dir, &vfs.manifest.paths.base_game);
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
        let mut world =
            WorldState::from_map_data(province_count, country_count, owners, taxes, graph, 42);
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
            let fnames = reload_bridge::read_map_filenames(&vfs, &entry_map);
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
            army_render_progress: BTreeMap::new(),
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
            accumulator: crate::time_clock::step_duration(&client_time, 1).mul_f64(10.5 / 24.0),
            day_night_clock: crate::time_clock::DayNightClock::new(client_time.fixed_time_of_day),
        })
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        self.last_tick = Instant::now();
    }

    pub fn set_speed(&mut self, speed: u8) {
        let fraction = self.day_fraction();
        self.speed = speed.clamp(1, 5);
        self.accumulator =
            crate::time_clock::step_duration(&self.client_time, self.speed).mul_f64(fraction);
    }

    pub fn step_one_day(&mut self) {
        self.world.step_day();
        self.province_dirty = true;
    }

    /// Продвигает симуляцию по фиксированному шагу времени в зависимости от скорости.
    /// Загружает и парсит все `.gui` шаблоны из `game/gui/` через `VfsRoot`.
    pub fn load_gui_documents(&self) -> Result<game_ui::GuiDocumentSet, String> {
        let gui_dir = self
            .project_dir
            .join(&self.vfs.manifest.paths.base_game)
            .join("gui");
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
        let minute = (self.day_fraction() * 1440.0).min(1439.0) as u16;
        if self.cached_game_ui_snapshot.sim_minute != minute {
            self.cached_game_ui_snapshot.sim_minute = minute;
            self.cached_game_ui_snapshot.revision =
                self.cached_game_ui_snapshot.revision.wrapping_add(1);
        }
        &self.cached_game_ui_snapshot
    }
}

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
impl EngineSession {}
impl EngineSession {
    pub fn province_centers_read(&self) -> &[(f32, f32)] {
        &self.province_centers
    }
    pub fn army_render_progress_read(&self) -> &BTreeMap<core_sim::ArmyId, f32> {
        &self.army_render_progress
    }
}

mod commands;
#[cfg(feature = "editor")]
mod editor_bridge;
#[cfg(feature = "editor")]
mod editor_content;
#[cfg(feature = "editor")]
mod editor_map;
#[cfg(feature = "editor")]
mod editor_snapshots;
mod overlays;
#[cfg(feature = "editor")]
mod reload_bridge;
mod sim_loop;
mod snapshot_core;
mod snapshot_effects;
mod snapshot_mechanics;
mod snapshot_military;
#[cfg(test)]
mod tests;
