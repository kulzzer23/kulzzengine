use crate::terrain_textures::RenderStyleParams;
use core_sim::{Command, CommandOutcome, CsrGraph, Fixed64, WorldState};
#[cfg(feature = "editor")]
use core_sim::{MechanicId, MechanicKindRule};
use std::path::Path;
use std::time::{Duration, Instant};
use vfs_parser::{
    CompiledCatalog, DiagnosticReport, LoadedMap, VfsChecksums, VfsRoot, build_sim_rules,
    compile_catalog_from_vfs, configure_world_from_catalog, load_map_from_vfs,
};
#[cfg(feature = "editor")]
use vfs_parser::MechanicArchetype;

#[cfg(feature = "editor")]
use editor_ui::{
    GaugeSnapshot, GoodStockSnapshot, InspectorActions, InspectorSnapshot, MechanicActionSnapshot,
    ModifierSummarySnapshot, PopRowSnapshot, ProvinceSnapshot,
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
    pub province_dirty: bool,
    pub borders_dirty: bool,
    pub style: RenderStyleParams,
    pub style_dirty: bool,
    pub show_forests: bool,
    pub show_rocks: bool,
    pub show_markers: bool,
    pub day_night_enabled: bool,
    pub time_of_day_hours: f32,
    pub last_action_status: Option<String>,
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

        let catalog = compile_catalog_from_vfs(&vfs, Some(&map), &mut diagnostics);
        if diagnostics.has_errors() {
            for item in &diagnostics.items {
                eprintln!("[catalog] {}", item);
            }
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
            province_dirty: true,
            borders_dirty: false,
            style: RenderStyleParams::default(),
            style_dirty: true,
            show_forests: true,
            show_rocks: true,
            show_markers: true,
            day_night_enabled: true,
            time_of_day_hours: 10.5,
            last_action_status: None,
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

        // Плавный визуальный цикл дня и ночи, масштабируемый от скорости симуляции
        // (с мягким потолком на x5, чтобы не было стробоскопа).
        if self.day_night_enabled {
            let hrs_per_sec = match self.speed {
                1 => 0.70,
                2 => 1.35,
                3 => 2.50,
                4 => 4.20,
                _ => 6.40,
            };
            self.time_of_day_hours = (self.time_of_day_hours + dt.as_secs_f32() * hrs_per_sec).rem_euclid(24.0);
            self.style.apply_time_of_day(self.time_of_day_hours);
            self.style_dirty = true;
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
                goods.push(GoodStockSnapshot {
                    name_ru: g_def.name_ru.clone(),
                    amount_raw,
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

                let action_defs = match &mech_def.archetype {
                    MechanicArchetype::Gauge { actions, .. } => actions,
                    MechanicArchetype::ButtonSet { actions } => actions,
                };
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
                        .and_then(|m| match &m.archetype {
                            MechanicArchetype::Gauge { actions, .. } => actions.get(action_idx as usize),
                            MechanicArchetype::ButtonSet { actions } => actions.get(action_idx as usize),
                        })
                        .map(|a| a.name_ru.as_str())
                        .unwrap_or("действие");
                    self.last_action_status = Some(format!("Применено: {}", label));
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
            self.time_of_day_hours = 10.5;
            self.style.apply_time_of_day(self.time_of_day_hours);
            self.style_dirty = true;
        } else if let Some(ld) = actions.update_look_dev {
            let time_changed = (ld.time_of_day_hours - self.time_of_day_hours).abs() > 1e-3;
            self.style.apply_look_dev(ld);
            self.show_forests = ld.show_forests;
            self.show_rocks = ld.show_rocks;
            self.show_markers = ld.show_markers;
            self.day_night_enabled = ld.day_night_enabled;
            self.time_of_day_hours = ld.time_of_day_hours.rem_euclid(24.0);
            if time_changed {
                self.style.apply_time_of_day(self.time_of_day_hours);
            }
            self.style_dirty = true;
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
}
