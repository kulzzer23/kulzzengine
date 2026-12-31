//! Мост компиляции `CompiledCatalog -> core_sim::SimRules` и стартовой инициализации мира.
//!
//! Строго детерминирован и Zero-Panic (без `HashMap`/`HashSet`, `f32`/`f64`, `.unwrap()`).

use crate::catalog::{
    CompiledCatalog, DeclarativeEffect, EnabledFor, GaugeThresholdDef, MechanicActionDef,
    MechanicArchetype,
};
use crate::diagnostics::DiagnosticReport;
use crate::dsl::parse_fixed64;
use crate::map_data::LoadedMap;
use core_sim::{
    BuildingId, BuildingRule, DEFAULT_MODIFIER_DURATION_DAYS, EconError, EconLedger, EffectRule,
    Fixed64, GaugeThresholdRule, GoodId, GoodRule, MechanicActionRule, MechanicId,
    MechanicKindRule, MechanicRule, ModifierBundle, ModifierId, ModifierRule, PopCohortInit,
    PopStore, PopTypeId, PopTypeRule, SimDefines, SimRules, WorldState,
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
            MechanicArchetype::ButtonSet { actions } => MechanicKindRule::ButtonSet {
                actions: map_actions(actions, catalog, &mech.id, report),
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

    SimRules {
        catalog_rev: catalog.revision.0,
        defines,
        goods,
        pop_types,
        modifiers,
        mechanics,
        buildings,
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
        let modifier = match &t.modifier {
            Some(mod_key) => match catalog.modifier_index.get(mod_key) {
                Some(&mid) => Some(ModifierId(mid)),
                None => {
                    report.push_warning(
                        "SIM_UNKNOWN_REF",
                        format!(
                            "mechanic '{}' порог '{}': неизвестный модификатор '{}'",
                            mech_id, t.id, mod_key
                        ),
                        None,
                    );
                    None
                }
            },
            None => None,
        };
        out.push(GaugeThresholdRule {
            min: t.min,
            max: t.max,
            modifier,
        });
    }
    out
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
        let mut good_costs = Vec::new();

        for (cost_key, &amount) in &a.cost {
            if cost_key == "treasury" {
                treasury_cost = Fixed64::from_raw(
                    (treasury_cost.raw() as i128 + amount.raw() as i128)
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

        let mut effects = Vec::with_capacity(a.effects.len());
        for eff in &a.effects {
            match eff {
                DeclarativeEffect::AddTreasury { amount } => {
                    effects.push(EffectRule::AddTreasury { amount: *amount });
                }
                DeclarativeEffect::AddMechanicValue { target, amount } => {
                    if let Some(&target_id) = catalog.mechanic_index.get(target) {
                        effects.push(EffectRule::AddMechanicValue {
                            target: MechanicId(target_id),
                            delta: *amount,
                        });
                    } else {
                        report.push_warning(
                            "SIM_UNKNOWN_REF",
                            format!(
                                "mechanic '{}' действие '{}': неизвестная цель '{}'",
                                mech_id, a.id, target
                            ),
                            None,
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
                        effects.push(EffectRule::AddModifier {
                            modifier: ModifierId(mod_id),
                            duration_days,
                        });
                    } else {
                        report.push_warning(
                            "SIM_UNKNOWN_REF",
                            format!(
                                "mechanic '{}' действие '{}': неизвестный модификатор '{}'",
                                mech_id, a.id, modifier
                            ),
                            None,
                        );
                    }
                }
            }
        }

        out.push(MechanicActionRule {
            cooldown_days,
            treasury_cost,
            good_costs,
            effects,
        });
    }
    out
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
    Ok(())
}
