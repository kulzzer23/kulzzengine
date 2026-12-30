use core_sim::{CsrGraph, Fixed64, WorldState};
use std::path::Path;
use std::time::{Duration, Instant};
use vfs_parser::{DiagnosticReport, LoadedMap, VfsChecksums, VfsRoot, load_map_from_vfs};

#[cfg(feature = "editor")]
use editor_ui::{InspectorActions, InspectorSnapshot, ProvinceSnapshot};

/// Возвращает человекочитаемое имя стартовой державы «Железных руин».
pub fn country_name(owner_id: u16) -> &'static str {
    match owner_id {
        0 => "Нейтраль / Море",
        1 => "Архонат Стеклянного Вала",
        2 => "Союз Семи Мостов",
        3 => "Аббатство Ржавого Кодекса",
        4 => "Каганат Пыльных Колей",
        5 => "Республика Нижнего Котла",
        _ => "Неизвестная держава",
    }
}

/// Инкапсулирует все ресурсы активного проекта, VFS, растровой карты и симуляции.
pub struct EngineSession {
    pub project_name: String,
    pub vfs: VfsRoot,
    pub checksums: VfsChecksums,
    pub diagnostics: DiagnosticReport,
    pub map: LoadedMap,
    pub world: WorldState,
    pub paused: bool,
    pub speed: u8,
    /// Растровый ID провинции из `R16Uint` (`1..=65534`).
    pub hovered_province: Option<u16>,
    /// Растровый ID провинции из `R16Uint` (`1..=65534`).
    pub selected_province: Option<u16>,
    pub province_dirty: bool,
    last_tick: Instant,
    accumulator: Duration,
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
        let country_count = (max_owner as usize) + 1;
        let world = WorldState::from_map_data(
            province_count,
            country_count,
            owners,
            taxes,
            graph,
            42,
        );
        let project_name = vfs.manifest.project.name.clone();

        Ok(Self {
            project_name,
            vfs,
            checksums,
            diagnostics,
            map,
            world,
            paused: true,
            speed: 1,
            hovered_province: None,
            selected_province: None,
            province_dirty: true,
            last_tick: Instant::now(),
            accumulator: Duration::ZERO,
        })
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        self.last_tick = Instant::now();
    }

    pub fn set_speed(&mut self, speed: u8) {
        self.speed = speed.clamp(1, 5);
    }

    pub fn step_one_day(&mut self) {
        self.world.step_day();
        self.province_dirty = true;
    }

    /// Продвигает симуляцию по фиксированному шагу времени в зависимости от скорости.
    pub fn update_simulation(&mut self) {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last_tick);
        self.last_tick = now;

        if self.paused {
            return;
        }

        self.accumulator += dt;
        let step_ms = match self.speed {
            1 => 500,
            2 => 250,
            3 => 100,
            4 => 40,
            _ => 16,
        };
        let step = Duration::from_millis(step_ms);
        let mut steps = 0;
        while self.accumulator >= step && steps < 4 {
            self.accumulator -= step;
            self.world.step_day();
            self.province_dirty = true;
            steps += 1;
        }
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
        self.world.owners[idx] = next;
        self.province_dirty = true;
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

        Some(ProvinceSnapshot {
            id,
            name: def.name.clone(),
            terrain: def.terrain.clone(),
            is_sea: def.is_sea,
            owner,
            owner_name: country_name(owner).to_string(),
            tax_raw,
            country_treasury_raw,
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
    }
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
        assert!(!session.project_name.is_empty());
        assert_eq!(session.map.width, 512);
        assert_eq!(session.map.height, 256);
        assert!(session.map.definitions.len() >= 80);
        assert_eq!(
            session.world.graph.province_count(),
            session.map.definitions.len()
        );
        assert!(session.map.sea_province_count() > 0);
        assert!(session.map.land_province_count() > 0);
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
        session.selected_province = Some(land_id);
        let before = session.world.owners[land_idx];
        session.cycle_selected_owner();
        let after = session.world.owners[land_idx];
        assert_ne!(before, after);
        assert!((1..=5).contains(&after));
        assert!(session.province_dirty);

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
        session.selected_province = Some(sea_id);
        session.cycle_selected_owner();
        assert_eq!(session.world.owners[sea_idx], 0);
        assert!(!session.province_dirty);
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
}
