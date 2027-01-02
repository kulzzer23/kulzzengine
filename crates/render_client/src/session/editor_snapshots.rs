use super::country_name;
use core_sim::{Fixed64, MechanicId, MechanicKindRule};
use editor_ui::{
    ModifierSummarySnapshot, PlayerActionSnapshot, PlayerActiveModifierSnapshot, PlayerAlertKind,
    PlayerAlertSeverity, PlayerAlertSnapshot, PlayerButtonSetSnapshot, PlayerCountryBuildingRow,
    PlayerCountrySnapshot, PlayerDrawerTab, PlayerEffectLine, PlayerGaugeSnapshot,
    PlayerGoodSnapshot, PlayerPopStrataSnapshot, PlayerProvinceRow, PlayerThresholdSnapshot,
};
use std::collections::BTreeMap;
use vfs_parser::MechanicArchetype;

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

impl super::EngineSession {
    #[cfg(feature = "editor")]
    pub(super) fn build_player_country_snapshot(&self) -> PlayerCountrySnapshot {
        let cid_u16 = self.player_country_id;
        let cid = cid_u16 as usize;
        let c_def = self.catalog.country_by_owner_id(cid_u16);
        let id_str = c_def
            .map(|c| c.id.clone())
            .unwrap_or_else(|| format!("c{cid_u16:02}"));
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
                    Some(format!(
                        "{} ({})",
                        g_def.name_ru,
                        editor_ui::format_fixed(out.raw())
                    ))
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
                let b_name = b_def
                    .map(|b| b.name_ru.clone())
                    .unwrap_or_else(|| format!("Здание #{b_idx}"));
                let max_level = b_def.map(|b| b.max_level.max(1) as u16).unwrap_or(1);
                if let Some(b_rule) = self.world.rules.building_rule(pb.building_id) {
                    monthly_upkeep_raw +=
                        (b_rule.upkeep_treasury.raw() as i128) * (pb.level as i128);
                }
                let stall_label = match pb.stall_reason {
                    core_sim::BuildingStallReason::None => None,
                    core_sim::BuildingStallReason::NoTreasuryUpkeep => {
                        Some("нет золота".to_string())
                    }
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
        provinces.sort_by(|a, b| {
            b.population
                .cmp(&a.population)
                .then_with(|| a.id.cmp(&b.id))
        });

        let monthly_tax_i64 =
            monthly_tax_income_raw.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let monthly_upkeep_i64 =
            monthly_upkeep_raw.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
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
                            text_ru: format!(
                                "{target_ru}: {}{}",
                                sign,
                                format_clean_raw(raw.abs())
                            ),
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
                            text_ru: format!(
                                "Переменная {var}: {}{}",
                                sign,
                                format_clean_raw(raw.abs())
                            ),
                            positive: Some(raw >= 0),
                        });
                    }
                    vfs_parser::DeclarativeEffect::SetVar { var, value } => {
                        effects.push(PlayerEffectLine {
                            text_ru: format!(
                                "Переменная {var} = {}",
                                format_clean_raw(value.raw())
                            ),
                            positive: Some(true),
                        });
                    }
                    vfs_parser::DeclarativeEffect::AddPool { target, amount } => {
                        let raw = amount.raw();
                        let sign = if raw >= 0 { "+" } else { "-" };
                        effects.push(PlayerEffectLine {
                            text_ru: format!(
                                "Пул {target}: {}{}",
                                sign,
                                format_clean_raw(raw.abs())
                            ),
                            positive: Some(raw >= 0),
                        });
                    }
                    vfs_parser::DeclarativeEffect::AddSituation { target, amount } => {
                        let raw = amount.raw();
                        let sign = if raw >= 0 { "+" } else { "-" };
                        effects.push(PlayerEffectLine {
                            text_ru: format!(
                                "Ситуация {target}: {}{}",
                                sign,
                                format_clean_raw(raw.abs())
                            ),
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
                        MechanicArchetype::Gauge {
                            thresholds,
                            actions,
                            ..
                        },
                        MechanicKindRule::Gauge {
                            min,
                            max,
                            monthly_drift,
                            ..
                        },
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
                                .and_then(|mid| {
                                    self.catalog.modifiers.iter().find(|m| m.id == *mid)
                                })
                                .map(|m| m.name_ru.clone());

                            if let Some(mid) = threshold_mod_id
                                && let Some(m_def) =
                                    self.catalog.modifiers.iter().find(|m| m.id == *mid)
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
                                        .and_then(|mid| {
                                            self.catalog.modifiers.iter().find(|m| m.id == *mid)
                                        })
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
                            let total_drift_raw =
                                base_drift_raw.saturating_add(bundle.stability_drift.raw());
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
                    (
                        MechanicArchetype::ButtonSet { actions },
                        MechanicKindRule::ButtonSet { .. },
                    ) => {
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
                    pop_happy_sum[pt_idx] +=
                        (sz as i128) * (self.world.pops.happiness[c_idx].raw() as i128);
                    pop_lit_sum[pt_idx] +=
                        (sz as i128) * (self.world.pops.literacy[c_idx].raw() as i128);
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
                && happy_flags_all
                    .get(cid * pt_count_rules + pt_idx)
                    .copied()
                    .unwrap_or(false);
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
        let stalled: Vec<&PlayerCountryBuildingRow> = buildings
            .iter()
            .filter(|b| b.stall_label.is_some())
            .collect();
        if !stalled.is_empty() {
            let first = stalled[0];
            alerts.push(PlayerAlertSnapshot {
                kind: PlayerAlertKind::StalledBuildings,
                severity: PlayerAlertSeverity::Warning,
                title_ru: "Простой зданий".to_string(),
                detail_ru: format!(
                    "Простаивает зданий: {} (напр. {} в {})",
                    stalled.len(),
                    first.name_ru,
                    first.province_name
                ),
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
}
