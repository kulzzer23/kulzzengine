use super::country_name;
use super::snapshot_effects::{effect_rule_lines, good_icon_path, terrain_label_ru};
use core_sim::Fixed64;

impl super::EngineSession {
    pub(super) fn build_game_ui_snapshot(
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
                    monthly_upkeep_raw +=
                        (b_rule.upkeep_treasury.raw() as i128) * (pb.level as i128);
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
                fort: self.snapshot_fort(idx),
                center_x: cx,
                center_z: cz,
            });
        }
        provinces.sort_by(|a, b| {
            b.population
                .cmp(&a.population)
                .then_with(|| a.id.cmp(&b.id))
        });
        let capital_pos = provinces.first().map(|p| (p.id, p.center_x, p.center_z));

        let monthly_tax_i64 =
            monthly_tax_income_raw.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let monthly_upkeep_i64 =
            monthly_upkeep_raw.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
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

        let mechanics =
            self.build_ui_mechanics(cid_u16, cid, treasury_raw, bundle.stability_drift.raw());
        let gauges = mechanics.gauges;
        let pools = mechanics.pools;
        let councils = mechanics.councils;
        let situations = mechanics.situations;
        let decrees = mechanics.decrees;
        let active_modifiers = mechanics.active_modifiers;

        // Страты Попов.
        let mut pop_totals = vec![0i64; self.catalog.pop_types.len()];
        let mut pop_happy = vec![0i128; self.catalog.pop_types.len()];
        let mut pop_lit = vec![0i128; self.catalog.pop_types.len()];
        for (idx, def) in self.map.definitions.iter().enumerate() {
            if def.is_sea || self.world.owners.get(idx).copied().unwrap_or(def.owner_id) != cid_u16
            {
                continue;
            }
            for c_idx in self.world.pops.province_slice(idx) {
                let pt = self.world.pops.type_id[c_idx].0 as usize;
                if pt < pop_totals.len() {
                    let sz = self.world.pops.size[c_idx].max(0);
                    pop_totals[pt] = pop_totals[pt].saturating_add(sz);
                    pop_happy[pt] +=
                        (sz as i128) * (self.world.pops.happiness[c_idx].raw() as i128);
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
                    avg_happiness_raw: if sz > 0 {
                        (pop_happy[pi] / sz as i128) as i64
                    } else {
                        0
                    },
                    avg_literacy_raw: if sz > 0 {
                        (pop_lit[pi] / sz as i128) as i64
                    } else {
                        pd.literacy_base.raw()
                    },
                    political_weight_raw: pd.political_weight.raw(),
                    is_happy_modifier_active: pt_r > 0
                        && happy_all.get(cid * pt_r + pi).copied().unwrap_or(false),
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
                            effects: effect_rule_lines(
                                &self.catalog,
                                &self.world.rules,
                                &o.effects,
                            ),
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
        let ready_count = gauges
            .iter()
            .flat_map(|g| g.actions.iter())
            .chain(decrees.iter())
            .filter(|a| a.can_trigger)
            .count();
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
        let low_gauges = gauges
            .iter()
            .filter(|g| (g.value_raw - g.min_raw) * 100 / (g.max_raw - g.min_raw).max(1) < 35)
            .count();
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

        let selected_province = self
            .selected_province
            .and_then(|pid| self.build_selected_province(pid));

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
                monthly_upkeep_raw: self
                    .world
                    .rules
                    .unit_type_rule(core_sim::UnitTypeId(i as u16))
                    .map(|rule| rule.monthly_upkeep.raw())
                    .unwrap_or(0),
                max_manpower: self
                    .world
                    .rules
                    .unit_type_rule(core_sim::UnitTypeId(i as u16))
                    .map(|rule| rule.max_manpower.raw() / Fixed64::SCALE)
                    .unwrap_or(0),
                attack_raw: self
                    .world
                    .rules
                    .unit_type_rule(core_sim::UnitTypeId(i as u16))
                    .map(|rule| rule.attack.raw())
                    .unwrap_or(0),
                defense_raw: self
                    .world
                    .rules
                    .unit_type_rule(core_sim::UnitTypeId(i as u16))
                    .map(|rule| rule.defense.raw())
                    .unwrap_or(0),
                max_morale_raw: self
                    .world
                    .rules
                    .unit_type_rule(core_sim::UnitTypeId(i as u16))
                    .map(|rule| rule.max_morale.raw())
                    .unwrap_or(0),
                speed_raw: self
                    .world
                    .rules
                    .unit_type_rule(core_sim::UnitTypeId(i as u16))
                    .map(|rule| rule.speed.raw())
                    .unwrap_or(0),
                siege_power_raw: self
                    .world
                    .rules
                    .unit_type_rule(core_sim::UnitTypeId(i as u16))
                    .map(|rule| rule.siege_power.raw())
                    .unwrap_or(0),
                valid: self
                    .world
                    .rules
                    .unit_type_rule(core_sim::UnitTypeId(i as u16))
                    .is_some_and(|rule| {
                        rule.cost_treasury >= Fixed64::ZERO
                            && rule.monthly_upkeep >= Fixed64::ZERO
                            && rule.max_manpower > Fixed64::ZERO
                            && rule.max_morale > Fixed64::ZERO
                            && rule.speed > Fixed64::ZERO
                    }),
            })
            .collect();

        let (active_wars, all_armies, combats) = self.snapshot_military(cid_u16);
        let armies = game_ui::group_armies_for_overlay(all_armies.clone());
        let module_read = core_sim::sdk::WorldRead::from_core(&self.world.core);
        let module_panels = self
            .world
            .modules
            .export_all_panels(core_sim::CountryId(cid_u16), &module_read);

        game_ui::UiSnapshot {
            revision,
            day: self.world.day,
            paused: self.paused,
            speed: self.speed,
            map_mode: self.style.map_mode.round().clamp(0.0, 2.0) as u8,
            paper_mode,
            sim_minute: (self.day_fraction() * 1440.0).min(1439.0) as u16,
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
            all_armies,
            armies,
            combats,
            selected_army_id: self.selected_army,
            selected_army_path_screen: Vec::new(),
            module_panels,
        }
    }

    fn snapshot_fort(&self, province_id: usize) -> Option<game_ui::UiProvinceFort> {
        let fort = self.world.military.forts.get(&(province_id as u32))?;
        let occupier_id = fort.occupier.map(|country| country.0);
        let occupier_name = occupier_id.map(|id| {
            self.catalog
                .country_by_owner_id(id)
                .map(|country| country.name_ru.clone())
                .unwrap_or_else(|| format!("Держава #{id}"))
        });
        Some(game_ui::UiProvinceFort {
            fort_level: fort.fort_level,
            wall_integrity_raw: fort.wall_integrity.raw(),
            fort_supply_raw: fort.fort_supply.raw(),
            garrison_raw: fort.garrison.raw(),
            occupier_id,
            occupier_name,
        })
    }

    fn build_selected_province(&self, pid: u16) -> Option<game_ui::UiProvince> {
        let idx = self.map.index_of_id(pid)?;
        let def = self.map.definitions.get(idx)?;
        let owner = self.world.owners.get(idx).copied().unwrap_or(def.owner_id);
        let o_def = self.catalog.country_by_owner_id(owner);
        let o_name = o_def
            .map(|c| c.name_ru.clone())
            .unwrap_or_else(|| crate::session::country_name(owner).to_string());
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
                let out = self
                    .world
                    .province_rgo_output
                    .get(idx)
                    .copied()
                    .unwrap_or(Fixed64::ZERO);
                Some((
                    Some(format!(
                        "{} ({}/м)",
                        gd.name_ru,
                        game_ui::format_clean(out.raw())
                    )),
                    Some(good_icon_path(&gd.id, &gd.category)),
                ))
            })
            .unwrap_or((None, None));
        let mut buildings = Vec::new();
        if !def.is_sea && owner > 0 {
            let tr = self
                .world
                .country_treasuries
                .get(owner as usize)
                .map(|t| t.raw())
                .unwrap_or(0);
            for (bi, bd) in self.catalog.buildings.iter().enumerate() {
                let bid = core_sim::BuildingId(bi as u16);
                let pb = self.world.buildings.get(idx as u32, bid);
                let level = pb.map(|p| p.level).unwrap_or(0);
                let max_level = bd.max_level.max(1) as u16;
                let mut can_build = tr >= bd.build_cost_treasury.raw() && level < max_level;
                let mut cost_parts = Vec::new();
                if bd.build_cost_treasury.raw() > 0 {
                    cost_parts.push(format!(
                        "{} казны",
                        game_ui::format_clean(bd.build_cost_treasury.raw())
                    ));
                }
                if let Some(br) = self.world.rules.building_rule(bid) {
                    for &(gid, gc) in &br.build_cost_goods {
                        if let Some(gi) = self.world.rules.good_index(gid) {
                            if self.world.mechanics.good_amount(owner as usize, gi).raw() < gc.raw()
                            {
                                can_build = false;
                            }
                            let gn = self
                                .catalog
                                .goods
                                .get(gi)
                                .map(|g| g.name_ru.as_str())
                                .unwrap_or("товар");
                            cost_parts.push(format!("{} {}", game_ui::format_clean(gc.raw()), gn));
                        }
                    }
                }
                let icon_path = if bd.id.contains("farm")
                    || bd.name_ru.to_lowercase().contains("ферм")
                {
                    "gfx/ui/icons/good_food.png"
                } else if bd.id.contains("quarry") || bd.name_ru.to_lowercase().contains("карьер")
                {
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
                    cost_summary: if cost_parts.is_empty() {
                        "бесплатно".to_string()
                    } else {
                        cost_parts.join(", ")
                    },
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
        let (cx, cz) = self
            .province_centers
            .get(idx)
            .copied()
            .unwrap_or((0.0, 0.0));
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
            fort: self.snapshot_fort(idx),
            center_x: cx,
            center_z: cz,
        })
    }
}
