use core_sim::WorldState;
use std::path::Path;
use std::time::{Duration, Instant};
use vfs_parser::{DiagnosticReport, VfsChecksums, VfsRoot};

#[cfg(feature = "editor")]
use editor_ui::{InspectorActions, InspectorSnapshot, ProvinceSnapshot};

/// Инкапсулирует все ресурсы активного проекта, VFS и симуляции.
pub struct EngineSession {
    pub project_name: String,
    pub vfs: VfsRoot,
    pub checksums: VfsChecksums,
    pub diagnostics: DiagnosticReport,
    pub world: WorldState,
    pub paused: bool,
    pub speed: u8,
    pub hovered_province: Option<u32>,
    pub selected_province: Option<u32>,
    pub province_dirty: bool,
    last_tick: Instant,
    accumulator: Duration,
}

impl EngineSession {
    /// Загружает `project.toml`, монтирует `VfsRoot` и создаёт тестовый мир 100×100.
    pub fn load_from_project_dir(project_dir: &Path) -> Result<Self, DiagnosticReport> {
        let mut diagnostics = DiagnosticReport::new();
        let Some(vfs) = VfsRoot::from_project_dir(project_dir, &[], &mut diagnostics) else {
            return Err(diagnostics);
        };
        let checksums = vfs.checksums(&mut diagnostics);
        if diagnostics.has_errors() {
            return Err(diagnostics);
        }

        let project_name = vfs.manifest.project.name.clone();
        let world = WorldState::new_grid(100, 100, 42);

        Ok(Self {
            project_name,
            vfs,
            checksums,
            diagnostics,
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

    /// Переключает владельца выбранной провинции для проверки живой перекраски `ProvinceDataBuffer`.
    pub fn cycle_selected_owner(&mut self) {
        if let Some(id) = self.selected_province
            && (id as usize) < self.world.owners.len()
        {
            let idx = id as usize;
            let count = self.world.country_treasuries.len().max(1) as u16;
            self.world.owners[idx] = (self.world.owners[idx] + 1) % count;
            self.province_dirty = true;
        }
    }

    #[cfg(feature = "editor")]
    pub fn snapshot(&self) -> InspectorSnapshot {
        InspectorSnapshot {
            project_name: self.project_name.clone(),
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
    fn province_snapshot(&self, id: Option<u32>) -> Option<ProvinceSnapshot> {
        let id = id?;
        let idx = id as usize;
        if idx >= self.world.owners.len() {
            return None;
        }
        let owner = self.world.owners[idx];
        let tax_raw = self.world.tax_income[idx].raw();
        let country_treasury_raw = self
            .world
            .country_treasuries
            .get(owner as usize)
            .map(|t| t.raw())
            .unwrap_or(0);

        Some(ProvinceSnapshot {
            id,
            owner,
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
    fn engine_session_loads_workspace_project() {
        let root = workspace_root();
        let session = EngineSession::load_from_project_dir(&root)
            .expect("workspace project.toml should load cleanly");

        assert!(!session.diagnostics.has_errors());
        assert!(!session.project_name.is_empty());
        assert_eq!(session.world.graph.province_count(), 10_000);
        assert_ne!(session.checksums.simulation, 0);
        assert!(session.paused);
        assert_eq!(session.speed, 1);
    }

    #[test]
    fn engine_session_controls_and_owner_cycle() {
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

        session.province_dirty = false;
        session.selected_province = Some(42);
        let before = session.world.owners[42];
        let count = session.world.country_treasuries.len() as u16;
        session.cycle_selected_owner();
        assert_eq!(session.world.owners[42], (before + 1) % count);
        assert!(session.province_dirty);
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