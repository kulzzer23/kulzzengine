use super::snapshot_effects::{declarative_effect_lines, modifier_effects_list_plain};
use core_sim::{MechanicId, MechanicKindRule};
use vfs_parser::MechanicArchetype;

pub(super) struct UiMechanicsSnapshot {
    pub(super) gauges: Vec<game_ui::UiGauge>,
    pub(super) pools: Vec<game_ui::UiPool>,
    pub(super) councils: Vec<game_ui::UiCouncil>,
    pub(super) situations: Vec<game_ui::UiSituation>,
    pub(super) decrees: Vec<game_ui::UiDecree>,
    pub(super) active_modifiers: Vec<game_ui::UiModifier>,
}

impl super::EngineSession {
    pub(super) fn build_ui_mechanics(
        &self,
        cid_u16: u16,
        cid: usize,
        treasury_raw: i64,
        stability_drift_raw: i64,
    ) -> UiMechanicsSnapshot {
        let build_decree = |m_idx: usize,
                            mech_id: MechanicId,
                            a_idx: usize,
                            a_def: &vfs_parser::MechanicActionDef,
                            a_rule: &core_sim::MechanicActionRule|
         -> game_ui::UiDecree {
            let cd = self
                .world
                .mechanics
                .cooldown_remaining(cid_u16, mech_id, a_idx as u16);
            let mut can_trigger = cd == 0 && treasury_raw >= a_rule.treasury_cost.raw();
            let mut cost_parts = Vec::new();
            if a_rule.treasury_cost.raw() > 0 {
                let ok = treasury_raw >= a_rule.treasury_cost.raw();
                cost_parts.push((
                    format!(
                        "казна {}",
                        game_ui::format_clean(a_rule.treasury_cost.raw())
                    ),
                    ok,
                ));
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
                let have = gi_opt
                    .map(|gi| self.world.mechanics.good_amount(cid, gi).raw())
                    .unwrap_or(0);
                let ok = gi_opt.is_some() && have >= g_cost.raw();
                if !ok {
                    can_trigger = false;
                }
                let gn = gi_opt
                    .and_then(|gi| self.catalog.goods.get(gi))
                    .map(|g| g.name_ru.as_str())
                    .unwrap_or("товар");
                cost_parts.push((
                    format!("{} {}", gn, game_ui::format_clean(g_cost.raw())),
                    ok,
                ));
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
                            let gs = self.world.mechanics.gauges[g_idx];
                            let ati = gs.active_threshold.map(|i| i as usize);
                            let threshold_name = ati
                                .and_then(|ti| thresholds.get(ti))
                                .map(|t| t.name_ru.clone());
                            let t_mod_id = ati
                                .and_then(|ti| thresholds.get(ti))
                                .and_then(|t| t.modifier.as_ref());
                            let threshold_modifier_name = t_mod_id
                                .and_then(|mid| {
                                    self.catalog.modifiers.iter().find(|m| m.id == *mid)
                                })
                                .map(|m| m.name_ru.clone());
                            if let Some(mid) = t_mod_id
                                && let Some(m_def) =
                                    self.catalog.modifiers.iter().find(|m| m.id == *mid)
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
                                    modifier_name: t
                                        .modifier
                                        .as_ref()
                                        .and_then(|mid| {
                                            self.catalog.modifiers.iter().find(|m| m.id == *mid)
                                        })
                                        .map(|m| m.name_ru.clone()),
                                    is_active: ati == Some(ti),
                                })
                                .collect();
                            let act_snaps = actions
                                .iter()
                                .enumerate()
                                .filter_map(|(ai, ad)| {
                                    Some(build_decree(
                                        m_idx,
                                        mech_id,
                                        ai,
                                        ad,
                                        mech_rule.actions().get(ai)?,
                                    ))
                                })
                                .collect();
                            gauges.push(game_ui::UiGauge {
                                mechanic_id: m_idx as u16,
                                name_ru: mech_def.name_ru.clone(),
                                value_raw: gs.value.raw(),
                                min_raw: min.raw(),
                                max_raw: max.raw(),
                                base_drift_raw: monthly_drift.raw(),
                                total_drift_raw: monthly_drift
                                    .raw()
                                    .saturating_add(stability_drift_raw),
                                threshold_name,
                                threshold_modifier_name,
                                thresholds: t_snaps,
                                actions: act_snaps,
                            });
                        }
                    }
                    (
                        MechanicArchetype::ButtonSet { actions },
                        MechanicKindRule::ButtonSet { .. },
                    ) => {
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
                                .filter_map(|(ai, ad)| {
                                    Some(build_decree(
                                        m_idx,
                                        mech_id,
                                        ai,
                                        ad,
                                        mech_rule.actions().get(ai)?,
                                    ))
                                })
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
                            let Some(state_idx) = self.world.mechanics.council_seat_index(
                                cid_u16,
                                mech_id,
                                seat_idx as u16,
                            ) else {
                                continue;
                            };
                            let seat_state = self.world.mechanics.council_seats[state_idx];
                            // Пассивный модификатор места выбирается по тем же порогам, что и в симуляции.
                            let active_mod_id = if seat_state.loyalty.raw()
                                >= seat_def.high_loyalty_threshold.raw()
                            {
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
                            .filter_map(|(ai, ad)| {
                                Some(build_decree(
                                    m_idx,
                                    mech_id,
                                    ai,
                                    ad,
                                    mech_rule.actions().get(ai)?,
                                ))
                            })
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
                        if let Some(s_idx) = self.world.mechanics.situation_index(cid_u16, mech_id)
                        {
                            let ss = self.world.mechanics.situations[s_idx];
                            let api = ss.active_phase_idx.map(|i| i as usize);
                            let phase_name =
                                api.and_then(|i| phases.get(i)).map(|p| p.name_ru.clone());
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
                                .filter_map(|(ai, ad)| {
                                    Some(build_decree(
                                        m_idx,
                                        mech_id,
                                        ai,
                                        ad,
                                        mech_rule.actions().get(ai)?,
                                    ))
                                })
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
                        let pn = self
                            .catalog
                            .pop_types
                            .get(pt_idx)
                            .map(|p| p.name_ru.as_str())
                            .unwrap_or("Попы");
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

        UiMechanicsSnapshot {
            gauges,
            pools,
            councils,
            situations,
            decrees,
            active_modifiers,
        }
    }
}
