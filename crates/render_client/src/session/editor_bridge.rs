use super::country_name;
use crate::terrain_textures::RenderStyleParams;
use core_sim::{Command, CommandOutcome, Fixed64, MechanicId, MechanicKindRule};
use editor_ui::{
    CountryChoice, DirtySummaryRow, EditorActions, GaugeSnapshot, GoodStockSnapshot,
    InspectorActions, InspectorSnapshot, MechanicActionSnapshot, ModifierSummarySnapshot,
    PlayerCountrySnapshot, PlayerLogEntry, PopRowSnapshot, ProvinceBuildingSnapshot,
    ProvinceGridRow, ProvinceSnapshot,
};
use vfs_parser::MechanicArchetype;

impl super::EngineSession {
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
                    let mut can_trigger =
                        cd == 0 && country_treasury_raw >= a_rule.treasury_cost.raw();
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
}
