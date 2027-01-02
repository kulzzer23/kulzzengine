//! Мост компиляции `CompiledCatalog -> core_sim::SimRules` и стартовой инициализации мира.
//!
//! Строго детерминирован и Zero-Panic (без `HashMap`/`HashSet`, `f32`/`f64`, `.unwrap()`).

use crate::catalog::{
    CompiledCatalog, DeclarativeEffect, EnabledFor, GaugeThresholdDef, MechanicActionDef,
    MechanicArchetype, SituationPhaseDef,
};
use crate::diagnostics::DiagnosticReport;
use crate::dsl::parse_fixed64;
use crate::map_data::LoadedMap;
use core_sim::{
    ALL_COUNCIL_SEATS, BuildingId, BuildingRule, CombatPhase, CouncilSeatRule,
    DEFAULT_MODIFIER_DURATION_DAYS, DynamicVarRule, EconError, EconLedger, EffectRule, EventId,
    EventOptionRule, EventRule, Fixed64, Fort, GaugeThresholdRule, GoodId, GoodRule,
    MechanicActionRule, MechanicId, MechanicKindRule, MechanicRule, ModifierBundle, ModifierId,
    ModifierRule, PopCohortInit, PopStore, PopTypeId, PopTypeRule, SimDefines, SimRules,
    SituationPhaseRule, TacticId, TacticRule, UnitCategory, UnitTypeId, UnitTypeRule, VarKeyId,
    WorldState,
};

/// Стартовый запас каждого товара для активной державы (`6.0000`).
pub const INITIAL_GOOD_STOCKPILE: Fixed64 = Fixed64::from_raw(60_000);

/// Компилирует строковый `CompiledCatalog` в плоские числовые правила `core_sim::SimRules`.
pub fn build_sim_rules(catalog: &CompiledCatalog, report: &mut DiagnosticReport) -> SimRules {
    let days_per_month = if catalog.defines.days_per_month < 1 {
        report.push_warning(
            "SIM_INVALID_DAYS_PER_MONTH",
            format!(
                "defines.days_per_month={} некорректен, используется 30",
                catalog.defines.days_per_month
            ),
            None,
        );
        30u16
    } else if catalog.defines.days_per_month > u16::MAX as i64 {
        report.push_warning(
            "SIM_INVALID_DAYS_PER_MONTH",
            format!(
                "defines.days_per_month={} превышает {}, ограничено до {}",
                catalog.defines.days_per_month,
                u16::MAX,
                u16::MAX
            ),
            None,
        );
        u16::MAX
    } else {
        catalog.defines.days_per_month as u16
    };

    let defines = SimDefines {
        days_per_month,
        default_tax_rate: Fixed64::from_raw(
            catalog
                .defines
                .default_tax_rate
                .raw()
                .clamp(0, Fixed64::SCALE),
        ),
        max_tax_rate: Fixed64::from_raw(
            catalog.defines.max_tax_rate.raw().clamp(0, Fixed64::SCALE),
        ),
        starting_treasury: Fixed64::from_raw(catalog.defines.starting_treasury.raw().max(0)),
    };

    let mut goods = Vec::with_capacity(catalog.goods.len());
    for (idx, g) in catalog.goods.iter().enumerate() {
        goods.push(GoodRule {
            id: GoodId(idx as u16),
            base_price: g.base_price,
            depletable: g.depletable,
        });
    }

    let mut modifiers = Vec::with_capacity(catalog.modifiers.len());
    for (idx, m) in catalog.modifiers.iter().enumerate() {
        let mut bundle = ModifierBundle::default();
        for (key, &val) in &m.effects {
            match key.as_str() {
                "tax_income_mult" => {
                    bundle.tax_income_mult = Fixed64::from_raw(
                        (bundle.tax_income_mult.raw() as i128 + val.raw() as i128)
                            .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    );
                }
                "pop_growth_mult" => {
                    bundle.pop_growth_mult = Fixed64::from_raw(
                        (bundle.pop_growth_mult.raw() as i128 + val.raw() as i128)
                            .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    );
                }
                "stability_drift" => {
                    bundle.stability_drift = Fixed64::from_raw(
                        (bundle.stability_drift.raw() as i128 + val.raw() as i128)
                            .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    );
                }
                other => {
                    report.push_warning(
                        "SIM_UNKNOWN_MODIFIER_KEY",
                        format!(
                            "Модификатор '{}' содержит неподдерживаемый ключ '{}' — пропущен в SimRules",
                            m.id, other
                        ),
                        Some(m.source_path.clone().into()),
                    );
                }
            }
        }
        modifiers.push(ModifierRule {
            id: ModifierId(idx as u16),
            bundle,
        });
    }

    let mut pop_types = Vec::with_capacity(catalog.pop_types.len());
    for (idx, p) in catalog.pop_types.iter().enumerate() {
        let modifier_when_happy = match &p.modifier_when_happy {
            Some(mod_key) => match catalog.modifier_index.get(mod_key) {
                Some(&mid) => Some(ModifierId(mid)),
                None => {
                    report.push_warning(
                        "SIM_UNKNOWN_REF",
                        format!(
                            "pop_type '{}': неизвестный modifier_when_happy '{}'",
                            p.id, mod_key
                        ),
                        Some(p.source_path.clone().into()),
                    );
                    None
                }
            },
            None => None,
        };
        let mut needs = Vec::with_capacity(p.needs.len());
        for (good_key, &rate) in &p.needs {
            if let Some(&gid) = catalog.good_index.get(good_key)
                && rate.raw() > 0
            {
                needs.push((GoodId(gid), rate));
            }
        }
        needs.sort_by_key(|(gid, _)| *gid);
        pop_types.push(PopTypeRule {
            id: PopTypeId(idx as u16),
            political_weight: p.political_weight,
            literacy_base: p.literacy_base,
            tax_efficiency: p.tax_efficiency,
            modifier_when_happy,
            needs,
        });
    }

    let mut mechanics = Vec::with_capacity(catalog.mechanics.len());
    for (idx, mech) in catalog.mechanics.iter().enumerate() {
        let (enabled_for_all, mut enabled_countries) = match &mech.enabled_for {
            EnabledFor::All => (true, Vec::new()),
            EnabledFor::Countries(tags) => {
                let mut ids = Vec::with_capacity(tags.len());
                for tag in tags {
                    if let Some(&c_idx) = catalog.country_index.get(tag)
                        && let Some(c_def) = catalog.countries.get(c_idx as usize)
                    {
                        ids.push(c_def.map_owner_id);
                    } else {
                        report.push_warning(
                            "SIM_UNKNOWN_REF",
                            format!(
                                "mechanic '{}': неизвестный тег страны '{}' в enabled_for",
                                mech.id, tag
                            ),
                            Some(mech.source_path.clone().into()),
                        );
                    }
                }
                (false, ids)
            }
        };
        enabled_countries.sort_unstable();
        enabled_countries.dedup();

        let kind = match &mech.archetype {
            MechanicArchetype::Gauge {
                min,
                max,
                initial,
                monthly_drift,
                thresholds,
                actions,
            } => {
                let mapped_thresholds = map_thresholds(thresholds, catalog, &mech.id, report);
                let mapped_actions = map_actions(actions, catalog, &mech.id, report);
                MechanicKindRule::Gauge {
                    min: *min,
                    max: *max,
                    initial: *initial,
                    monthly_drift: *monthly_drift,
                    thresholds: mapped_thresholds,
                    actions: mapped_actions,
                }
            }
            MechanicArchetype::Pool {
                min,
                max,
                initial,
                monthly_income,
                actions,
            } => MechanicKindRule::Pool {
                min: *min,
                max: *max,
                initial: *initial,
                monthly_income: *monthly_income,
                actions: map_actions(actions, catalog, &mech.id, report),
            },
            MechanicArchetype::ButtonSet { actions } => MechanicKindRule::ButtonSet {
                actions: map_actions(actions, catalog, &mech.id, report),
            },
            MechanicArchetype::Council {
                seats,
                initial_influence,
                initial_loyalty,
                actions,
            } => {
                let mut all_actions = map_actions(actions, catalog, &mech.id, report);
                let mut sorted_seats: Vec<&crate::catalog::CouncilSeatDef> =
                    seats.iter().collect();
                sorted_seats.sort_by(|a, b| a.id.cmp(&b.id));
                let mut mapped_seats = Vec::with_capacity(sorted_seats.len());
                for seat in sorted_seats {
                    let high_loyalty_modifier = map_optional_modifier(
                        &seat.high_loyalty_modifier,
                        catalog,
                        &format!("{}.{}.high_loyalty_modifier", mech.id, seat.id),
                        report,
                    );
                    let low_loyalty_modifier = map_optional_modifier(
                        &seat.low_loyalty_modifier,
                        catalog,
                        &format!("{}.{}.low_loyalty_modifier", mech.id, seat.id),
                        report,
                    );
                    all_actions.extend(map_actions(
                        &seat.actions,
                        catalog,
                        &format!("{}.{}", mech.id, seat.id),
                        report,
                    ));
                    mapped_seats.push(CouncilSeatRule {
                        id: seat.id.clone(),
                        name_ru: seat.name_ru.clone(),
                        initial_influence: seat.initial_influence,
                        initial_loyalty: seat.initial_loyalty,
                        high_loyalty_modifier,
                        low_loyalty_modifier,
                        high_loyalty_threshold: seat.high_loyalty_threshold,
                        low_loyalty_threshold: seat.low_loyalty_threshold,
                    });
                }
                MechanicKindRule::Council {
                    seats: mapped_seats,
                    initial_influence: *initial_influence,
                    initial_loyalty: *initial_loyalty,
                    actions: all_actions,
                }
            }
            MechanicArchetype::Situation {
                min,
                max,
                initial,
                monthly_drift,
                phases,
                actions,
                auto_complete,
                auto_complete_at,
            } => MechanicKindRule::Situation {
                min: *min,
                max: *max,
                initial: *initial,
                monthly_drift: *monthly_drift,
                phases: map_situation_phases(phases, catalog, &mech.id, report),
                actions: map_actions(actions, catalog, &mech.id, report),
                auto_complete: *auto_complete,
                auto_complete_at: *auto_complete_at,
            },
        };

        mechanics.push(MechanicRule {
            id: MechanicId(idx as u16),
            enabled_for_all,
            enabled_countries,
            kind,
        });
    }

    let mut buildings = Vec::with_capacity(catalog.buildings.len());
    for (idx, b) in catalog.buildings.iter().enumerate() {
        let mut build_cost_goods = Vec::with_capacity(b.build_cost_goods.len());
        for (good_key, &amt) in &b.build_cost_goods {
            if let Some(&gid) = catalog.good_index.get(good_key)
                && amt.raw() > 0
            {
                build_cost_goods.push((GoodId(gid), amt));
            }
        }
        build_cost_goods.sort_by_key(|(gid, _)| *gid);

        let mut inputs = Vec::with_capacity(b.inputs.len());
        for (good_key, &amt) in &b.inputs {
            if let Some(&gid) = catalog.good_index.get(good_key)
                && amt.raw() > 0
            {
                inputs.push((GoodId(gid), amt));
            }
        }
        inputs.sort_by_key(|(gid, _)| *gid);

        let mut outputs = Vec::with_capacity(b.outputs.len());
        for (good_key, &amt) in &b.outputs {
            if let Some(&gid) = catalog.good_index.get(good_key)
                && amt.raw() > 0
            {
                outputs.push((GoodId(gid), amt));
            }
        }
        outputs.sort_by_key(|(gid, _)| *gid);

        buildings.push(BuildingRule {
            id: BuildingId(idx as u16),
            build_cost_treasury: Fixed64::from_raw(b.build_cost_treasury.raw().max(0)),
            build_cost_goods,
            inputs,
            outputs,
            upkeep_treasury: Fixed64::from_raw(b.upkeep_treasury.raw().max(0)),
            max_level: b.max_level.clamp(1, 50) as u16,
        });
    }

    let mut dynamic_vars = Vec::with_capacity(catalog.dynamic_vars.len());
    for (idx, var) in catalog.dynamic_vars.iter().enumerate() {
        let scope = match var.scope.as_str() {
            "province" => 1u8,
            _ => 0u8,
        };
        dynamic_vars.push(DynamicVarRule {
            id: VarKeyId(idx as u32),
            scope,
            default_value: var.default_value,
        });
    }

    let mut events = Vec::with_capacity(catalog.events.len());
    for (idx, event) in catalog.events.iter().enumerate() {
        let mut options = Vec::with_capacity(event.options.len());
        for opt in &event.options {
            let effects = map_declarative_effects(
                &opt.effects,
                catalog,
                &format!("event '{}.{}'", event.id, opt.id),
                report,
            );
            options.push(EventOptionRule {
                label: opt.label_ru.clone(),
                effects,
            });
        }
        events.push(EventRule {
            id: EventId(idx as u16),
            title: event.title_ru.clone(),
            desc: event.desc_ru.clone(),
            options,
        });
    }

    let mut unit_types = Vec::with_capacity(catalog.units.len());
    for (idx, u) in catalog.units.iter().enumerate() {
        let category = match u.category.as_str() {
            "flank" => UnitCategory::Flank,
            "support" => UnitCategory::Support,
            _ => UnitCategory::Frontline,
        };
        unit_types.push(UnitTypeRule {
            id: UnitTypeId(idx as u16),
            category,
            cost_treasury: u.cost_treasury,
            monthly_upkeep: u.monthly_upkeep,
            max_manpower: u.max_manpower,
            attack: u.attack,
            defense: u.defense,
            morale_damage: u.morale_damage,
            max_morale: u.max_morale,
            speed: u.speed,
            supply_weight: u.supply_weight,
            siege_power: u.siege_power,
        });
    }

    let mut tactics = Vec::with_capacity(catalog.tactics.len());
    for (idx, t) in catalog.tactics.iter().enumerate() {
        let phase = match t.phase.as_str() {
            "shock" => CombatPhase::Shock,
            "pursuit" => CombatPhase::Pursuit,
            _ => CombatPhase::Skirmish,
        };
        tactics.push(TacticRule {
            id: TacticId(idx as u16),
            phase,
            damage: t.attack_mult,
            defense: t.defense_mult,
            morale: t.morale_mult,
        });
    }

    SimRules {
        catalog_rev: catalog.revision.0,
        defines,
        goods,
        pop_types,
        modifiers,
        mechanics,
        buildings,
        dynamic_vars,
        events,
        unit_types,
        tactics,
    }
}

fn map_thresholds(
    thresholds: &[GaugeThresholdDef],
    catalog: &CompiledCatalog,
    mech_id: &str,
    report: &mut DiagnosticReport,
) -> Vec<GaugeThresholdRule> {
    let mut out = Vec::with_capacity(thresholds.len());
    for t in thresholds {
        let modifier = map_optional_modifier(
            &t.modifier,
            catalog,
            &format!("{}.threshold.{}", mech_id, t.id),
            report,
        );
        let on_enter_event = map_optional_event(
            &t.on_enter_event,
            catalog,
            &format!("{}.threshold.{}", mech_id, t.id),
            report,
        );
        out.push(GaugeThresholdRule {
            min: t.min,
            max: t.max,
            modifier,
            on_enter_event,
        });
    }
    out
}

fn map_situation_phases(
    phases: &[SituationPhaseDef],
    catalog: &CompiledCatalog,
    mech_id: &str,
    report: &mut DiagnosticReport,
) -> Vec<SituationPhaseRule> {
    let mut out = Vec::with_capacity(phases.len());
    for (idx, phase) in phases.iter().enumerate() {
        out.push(SituationPhaseRule {
            range: phase.range,
            name_ru: phase.name_ru.clone(),
            modifier: map_optional_modifier(
                &phase.modifier,
                catalog,
                &format!("{}.phase.{}", mech_id, idx),
                report,
            ),
            on_enter_event: map_optional_event(
                &phase.on_enter_event,
                catalog,
                &format!("{}.phase.{}", mech_id, idx),
                report,
            ),
        });
    }
    out
}

fn map_optional_modifier(
    key: &Option<String>,
    catalog: &CompiledCatalog,
    context: &str,
    report: &mut DiagnosticReport,
) -> Option<ModifierId> {
    let mod_key = key.as_deref()?;
    match catalog.modifier_index.get(mod_key) {
        Some(&mid) => Some(ModifierId(mid)),
        None => {
            report.push_warning(
                "SIM_UNKNOWN_REF",
                format!("{}: неизвестный модификатор '{}'", context, mod_key),
                None,
            );
            None
        }
    }
}

fn map_optional_event(
    key: &Option<String>,
    catalog: &CompiledCatalog,
    context: &str,
    report: &mut DiagnosticReport,
) -> Option<EventId> {
    let ev_key = key.as_deref()?;
    match catalog.event_index.get(ev_key) {
        Some(&eid) => Some(EventId(eid)),
        None => {
            report.push_warning(
                "SIM_UNKNOWN_REF",
                format!("{}: неизвестное событие '{}'", context, ev_key),
                None,
            );
            None
        }
    }
}

fn map_actions(
    actions: &[MechanicActionDef],
    catalog: &CompiledCatalog,
    mech_id: &str,
    report: &mut DiagnosticReport,
) -> Vec<MechanicActionRule> {
    let mut out = Vec::with_capacity(actions.len());
    for a in actions {
        let cooldown_days = a.cooldown_days.clamp(0, i32::MAX as i64) as i32;
        let mut treasury_cost = Fixed64::ZERO;
        let mut pool_cost = Fixed64::ZERO;
        let mut good_costs = Vec::new();

        for (cost_key, &amount) in &a.cost {
            if cost_key == "treasury" {
                treasury_cost = Fixed64::from_raw(
                    (treasury_cost.raw() as i128 + amount.raw() as i128)
                        .clamp(0, i64::MAX as i128) as i64,
                );
            } else if cost_key == "pool" {
                pool_cost = Fixed64::from_raw(
                    (pool_cost.raw() as i128 + amount.raw() as i128)
                        .clamp(0, i64::MAX as i128) as i64,
                );
            } else if let Some(&gid) = catalog.good_index.get(cost_key) {
                good_costs.push((GoodId(gid), Fixed64::from_raw(amount.raw().max(0))));
            } else {
                report.push_warning(
                    "SIM_UNKNOWN_COST_KEY",
                    format!(
                        "mechanic '{}' действие '{}': неизвестный ключ стоимости '{}'",
                        mech_id, a.id, cost_key
                    ),
                    None,
                );
            }
        }
        good_costs.sort_by_key(|&(gid, _)| gid);

        let effects = map_declarative_effects(
            &a.effects,
            catalog,
            &format!("mechanic '{}' action '{}'", mech_id, a.id),
            report,
        );

        out.push(MechanicActionRule {
            cooldown_days,
            treasury_cost,
            pool_cost,
            good_costs,
            effects,
        });
    }
    out
}

fn map_declarative_effects(
    effects: &[DeclarativeEffect],
    catalog: &CompiledCatalog,
    context: &str,
    report: &mut DiagnosticReport,
) -> Vec<EffectRule> {
    let mut out = Vec::with_capacity(effects.len());
    for eff in effects {
        match eff {
            DeclarativeEffect::AddTreasury { amount } => {
                out.push(EffectRule::AddTreasury { amount: *amount });
            }
            DeclarativeEffect::AddMechanicValue { target, amount } => {
                if let Some(&target_id) = catalog.mechanic_index.get(target) {
                    out.push(EffectRule::AddMechanicValue {
                        target: MechanicId(target_id),
                        delta: *amount,
                    });
                } else {
                    push_sim_warning(
                        report,
                        format!("{}: неизвестная цель '{}'", context, target),
                    );
                }
            }
            DeclarativeEffect::AddModifier { modifier, days } => {
                if let Some(&mod_id) = catalog.modifier_index.get(modifier) {
                    let duration_days = if *days > 0 {
                        (*days).min(i32::MAX as i64) as i32
                    } else {
                        DEFAULT_MODIFIER_DURATION_DAYS
                    };
                    out.push(EffectRule::AddModifier {
                        modifier: ModifierId(mod_id),
                        duration_days,
                    });
                } else {
                    push_sim_warning(
                        report,
                        format!("{}: неизвестный модификатор '{}'", context, modifier),
                    );
                }
            }
            DeclarativeEffect::AddVar { var, amount } => {
                if let Some(&var_id) = catalog.dynamic_var_index.get(var) {
                    out.push(EffectRule::AddVar {
                        var_id: VarKeyId(var_id),
                        delta: *amount,
                    });
                } else {
                    push_sim_warning(
                        report,
                        format!("{}: неизвестная dynamic_var '{}'", context, var),
                    );
                }
            }
            DeclarativeEffect::SetVar { var, value } => {
                if let Some(&var_id) = catalog.dynamic_var_index.get(var) {
                    out.push(EffectRule::SetVar {
                        var_id: VarKeyId(var_id),
                        value: *value,
                    });
                } else {
                    push_sim_warning(
                        report,
                        format!("{}: неизвестная dynamic_var '{}'", context, var),
                    );
                }
            }
            DeclarativeEffect::AddPool { target, amount } => {
                if let Some(&target_id) = catalog.mechanic_index.get(target) {
                    out.push(EffectRule::AddPool {
                        target: MechanicId(target_id),
                        delta: *amount,
                    });
                } else {
                    push_sim_warning(
                        report,
                        format!("{}: неизвестный Pool '{}'", context, target),
                    );
                }
            }
            DeclarativeEffect::AddSituation { target, amount } => {
                if let Some(&target_id) = catalog.mechanic_index.get(target) {
                    out.push(EffectRule::AddSituation {
                        target: MechanicId(target_id),
                        delta: *amount,
                    });
                } else {
                    push_sim_warning(
                        report,
                        format!("{}: неизвестная Situation '{}'", context, target),
                    );
                }
            }
            DeclarativeEffect::AddCouncil {
                target,
                seat,
                influence,
                loyalty,
            } => {
                let Some(&target_id) = catalog.mechanic_index.get(target) else {
                    push_sim_warning(
                        report,
                        format!("{}: неизвестный Council '{}'", context, target),
                    );
                    continue;
                };
                let Some(target_def) = catalog.mechanics.get(target_id as usize) else {
                    push_sim_warning(
                        report,
                        format!("{}: неизвестный Council '{}'", context, target),
                    );
                    continue;
                };
                let MechanicArchetype::Council { seats, .. } = &target_def.archetype else {
                    push_sim_warning(
                        report,
                        format!("{}: механика '{}' не является Council", context, target),
                    );
                    continue;
                };
                let mut ordered_seats: Vec<&crate::catalog::CouncilSeatDef> =
                    seats.iter().collect();
                ordered_seats.sort_by(|a, b| a.id.cmp(&b.id));
                let seat_idx = match seat {
                    Some(seat_id) => match ordered_seats
                        .iter()
                        .position(|s| &s.id == seat_id)
                    {
                        Some(idx) => idx as u16,
                        None => {
                            push_sim_warning(
                                report,
                                format!(
                                    "{}: неизвестное место '{}' в Council '{}'",
                                    context, seat_id, target
                                ),
                            );
                            continue;
                        }
                    },
                    None => ALL_COUNCIL_SEATS,
                };
                out.push(EffectRule::AddCouncil {
                    target: MechanicId(target_id),
                    seat_idx,
                    influence_delta: *influence,
                    loyalty_delta: *loyalty,
                });
            }
        }
    }
    out
}

fn push_sim_warning(report: &mut DiagnosticReport, message: String) {
    report.push_warning("SIM_UNKNOWN_REF", message, None);
}

/// Детерминированно генерирует стартовые когорты Попов из `LoadedMap` и `CompiledCatalog`.
pub fn build_initial_pops(
    map: &LoadedMap,
    catalog: &CompiledCatalog,
) -> Result<PopStore, EconError> {
    let province_count = map.definitions.len();
    if catalog.pop_types.is_empty() {
        return PopStore::from_cohorts_grouped(province_count, Vec::new());
    }

    let mut cohorts = Vec::new();
    let pt_count = catalog.pop_types.len();

    for (p_idx, def) in map.definitions.iter().enumerate() {
        if def.is_sea || def.owner_id == 0 {
            continue;
        }
        let tax_int = (def.base_tax.max(0) / Fixed64::SCALE).min(100);
        let base_pop: i64 = match def.terrain.as_str() {
            "plains" => 3_000 + tax_int * 200,
            "hills" => 2_200 + tax_int * 180,
            "swamp" => 1_600 + tax_int * 120,
            "mountains" => 1_100 + tax_int * 100,
            _ => 1_800 + tax_int * 150,
        };

        let mut remaining = base_pop;
        for (pt_idx, pt) in catalog.pop_types.iter().enumerate() {
            let share = if pt_idx + 1 == pt_count {
                remaining
            } else {
                let pct: i64 = match pt.strata.as_str() {
                    "lower" => 65,
                    "middle" => 25,
                    "upper" => 10,
                    _ => (100 / pt_count as i64).max(1),
                };
                let calc = (base_pop.saturating_mul(pct) / 100).min(remaining);
                remaining = remaining.saturating_sub(calc);
                calc
            };
            if share <= 0 {
                continue;
            }
            let happiness = match pt.strata.as_str() {
                "upper" => Fixed64::from_raw(7_400),
                "middle" => Fixed64::from_raw(6_600),
                _ => Fixed64::from_raw(6_200),
            };
            // Небольшой стартовый запас богатства: 0.0100 на жителя.
            let wealth = Fixed64::from_raw(share.saturating_mul(100));
            cohorts.push(PopCohortInit {
                province_id: p_idx as u32,
                type_id: PopTypeId(pt_idx as u16),
                size: share,
                wealth,
                happiness,
                literacy: pt.literacy_base,
            });
        }
    }

    PopStore::from_cohorts_grouped(province_count, cohorts)
}

/// Мапит `ProvinceDef.rgo_good` и `ProvinceDef.rgo_output` в плотные массивы для `WorldState`.
pub fn build_province_rgos(
    map: &LoadedMap,
    catalog: &CompiledCatalog,
) -> (Vec<Option<GoodId>>, Vec<Fixed64>) {
    let n = map.definitions.len();
    let mut rgo_good = Vec::with_capacity(n);
    let mut rgo_output = Vec::with_capacity(n);
    for prov in &map.definitions {
        if prov.is_sea {
            rgo_good.push(None);
            rgo_output.push(Fixed64::ZERO);
            continue;
        }
        match prov.rgo_good.as_deref() {
            Some(key) => {
                if let Some(&gid) = catalog.good_index.get(key) {
                    let out = prov
                        .rgo_output
                        .as_deref()
                        .and_then(|s| parse_fixed64(s).ok())
                        .unwrap_or(Fixed64::ONE);
                    rgo_good.push(Some(GoodId(gid)));
                    rgo_output.push(Fixed64::from_raw(out.raw().max(0)));
                } else {
                    rgo_good.push(None);
                    rgo_output.push(Fixed64::ZERO);
                }
            }
            None => {
                rgo_good.push(None);
                rgo_output.push(Fixed64::ZERO);
            }
        }
    }
    (rgo_good, rgo_output)
}

/// Полная инициализация `WorldState` из `LoadedMap`, `CompiledCatalog` и `SimRules`.
///
/// Выставляет стартовые казначейства и налоговые ставки держав из `CountryDef`,
/// инициализирует `PopStore`, `ActiveMechanics`, стартовые RGO провинций и запасы товаров.
pub fn configure_world_from_catalog(
    world: &mut WorldState,
    map: &LoadedMap,
    catalog: &CompiledCatalog,
    rules: SimRules,
) -> Result<(), EconError> {
    let init = catalog.to_country_init_arrays(map);
    let country_count = world.country_treasuries.len();
    for cid in 0..country_count {
        if let Some(&tr) = init.starting_treasuries.get(cid) {
            world.country_treasuries[cid] = tr;
        }
        if let Some(&rate) = init.tax_rates.get(cid) {
            world.country_tax_rates[cid] = Fixed64::from_raw(rate.raw().clamp(0, Fixed64::SCALE));
        }
    }
    world.ledger = EconLedger::from_treasuries(&world.country_treasuries);

    let pops = build_initial_pops(map, catalog)?;
    world.configure_simulation(rules, pops);
    for module_config in &catalog.module_configs {
        let _ = world.modules.apply_module_config(
            &module_config.slug,
            &module_config.values,
        );
    }

    let (rgo_good, rgo_output) = build_province_rgos(map, catalog);
    world.set_province_rgos(rgo_good, rgo_output);

    let good_count = world.mechanics.good_count;
    for cid in 1..country_count {
        for g_idx in 0..good_count {
            if let Some(slot) = world.mechanics.good_slot_mut(cid, g_idx) {
                *slot = INITIAL_GOOD_STOCKPILE;
            }
        }
    }

    world.military.sea.clear();
    for (idx, def) in map.definitions.iter().enumerate() {
        if def.is_sea {
            world.military.sea.insert(idx as u32);
        }
    }
    world.military.forts.clear();
    for f in &catalog.forts {
        let dense_opt = if let Some(pid) = f.province_id {
            map.definitions.iter().position(|d| d.id == pid)
        } else if let Some(tag) = &f.owner_tag {
            catalog
                .country_index
                .get(tag)
                .and_then(|&c_idx| catalog.countries.get(c_idx as usize))
                .and_then(|c| {
                    map.definitions
                        .iter()
                        .position(|d| !d.is_sea && d.owner_id == c.map_owner_id)
                })
        } else {
            None
        };
        if let Some(dense_idx) = dense_opt {
            let lvl = f.fort_level.max(1);
            world.military.set_fort(
                dense_idx as u32,
                Fort {
                    fort_level: lvl,
                    wall_integrity: Fixed64::from_int(i64::from(lvl) * 10),
                    fort_supply: Fixed64::from_int(i64::from(lvl) * 10),
                    garrison: Fixed64::from_int(i64::from(lvl) * 500),
                    occupier: None,
                },
            );
        }
    }
    Ok(())
}
