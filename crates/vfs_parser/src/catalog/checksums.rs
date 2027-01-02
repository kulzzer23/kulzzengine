use super::defs::*;
use core_sim::Fixed64;
use std::collections::BTreeMap;
use xxhash_rust::xxh3::Xxh3;

pub(super) fn hash_str(h: &mut Xxh3, s: &str) {
    h.update(&(s.len() as u64).to_le_bytes());
    h.update(s.as_bytes());
}

pub(super) fn hash_fixed_map(h: &mut Xxh3, map: &BTreeMap<String, Fixed64>) {
    h.update(&(map.len() as u64).to_le_bytes());
    for (k, v) in map {
        hash_str(h, k);
        h.update(&v.raw().to_le_bytes());
    }
}

pub(super) fn hash_actions(h: &mut Xxh3, actions: &[MechanicActionDef]) {
    h.update(&(actions.len() as u64).to_le_bytes());
    for a in actions {
        hash_str(h, &a.id);
        hash_str(h, &a.name_ru);
        h.update(&a.cooldown_days.to_le_bytes());
        hash_fixed_map(h, &a.cost);
        h.update(&(a.effects.len() as u64).to_le_bytes());
        for eff in &a.effects {
            hash_declarative_effect(h, eff);
        }
    }
}

pub(super) fn hash_declarative_effect(h: &mut Xxh3, eff: &DeclarativeEffect) {
    match eff {
        DeclarativeEffect::AddTreasury { amount } => {
            h.update(&[1]);
            h.update(&amount.raw().to_le_bytes());
        }
        DeclarativeEffect::AddMechanicValue { target, amount } => {
            h.update(&[2]);
            hash_str(h, target);
            h.update(&amount.raw().to_le_bytes());
        }
        DeclarativeEffect::AddModifier { modifier, days } => {
            h.update(&[3]);
            hash_str(h, modifier);
            h.update(&days.to_le_bytes());
        }
        DeclarativeEffect::AddVar { var, amount } => {
            h.update(&[4]);
            hash_str(h, var);
            h.update(&amount.raw().to_le_bytes());
        }
        DeclarativeEffect::SetVar { var, value } => {
            h.update(&[5]);
            hash_str(h, var);
            h.update(&value.raw().to_le_bytes());
        }
        DeclarativeEffect::AddPool { target, amount } => {
            h.update(&[6]);
            hash_str(h, target);
            h.update(&amount.raw().to_le_bytes());
        }
        DeclarativeEffect::AddSituation { target, amount } => {
            h.update(&[7]);
            hash_str(h, target);
            h.update(&amount.raw().to_le_bytes());
        }
        DeclarativeEffect::AddCouncil {
            target,
            seat,
            influence,
            loyalty,
        } => {
            h.update(&[8]);
            hash_str(h, target);
            if let Some(seat) = seat {
                h.update(&[1]);
                hash_str(h, seat);
            } else {
                h.update(&[0]);
            }
            h.update(&influence.raw().to_le_bytes());
            h.update(&loyalty.raw().to_le_bytes());
        }
    }
}

pub(super) fn compute_category_checksums(catalog: &CompiledCatalog) -> CategoryChecksums {
    let mut h_def = Xxh3::new();
    h_def.update(&catalog.defines.days_per_month.to_le_bytes());
    h_def.update(&catalog.defines.default_tax_rate.raw().to_le_bytes());
    h_def.update(&catalog.defines.max_tax_rate.raw().to_le_bytes());
    h_def.update(&catalog.defines.starting_treasury.raw().to_le_bytes());

    let mut h_cnt = Xxh3::new();
    for c in &catalog.countries {
        hash_str(&mut h_cnt, &c.id);
        h_cnt.update(&c.map_owner_id.to_le_bytes());
        hash_str(&mut h_cnt, &c.name_ru);
        h_cnt.update(&c.color);
        h_cnt.update(&c.starting_treasury.raw().to_le_bytes());
        h_cnt.update(&c.tax_rate.raw().to_le_bytes());
    }

    let mut h_good = Xxh3::new();
    for g in &catalog.goods {
        hash_str(&mut h_good, &g.id);
        hash_str(&mut h_good, &g.name_ru);
        hash_str(&mut h_good, &g.category);
        h_good.update(&g.base_price.raw().to_le_bytes());
        h_good.update(&[u8::from(g.depletable)]);
    }

    let mut h_pop = Xxh3::new();
    for p in &catalog.pop_types {
        hash_str(&mut h_pop, &p.id);
        hash_str(&mut h_pop, &p.name_ru);
        hash_str(&mut h_pop, &p.strata);
        h_pop.update(&p.color);
        h_pop.update(&p.political_weight.raw().to_le_bytes());
        h_pop.update(&p.literacy_base.raw().to_le_bytes());
        h_pop.update(&p.tax_efficiency.raw().to_le_bytes());
        hash_fixed_map(&mut h_pop, &p.needs);
        h_pop.update(&(p.can_promote_to.len() as u64).to_le_bytes());
        for t in &p.can_promote_to {
            hash_str(&mut h_pop, t);
        }
        if let Some(m) = &p.modifier_when_happy {
            h_pop.update(&[1]);
            hash_str(&mut h_pop, m);
        } else {
            h_pop.update(&[0]);
        }
    }

    let mut h_mod = Xxh3::new();
    for m in &catalog.modifiers {
        hash_str(&mut h_mod, &m.id);
        hash_str(&mut h_mod, &m.name_ru);
        hash_fixed_map(&mut h_mod, &m.effects);
    }

    let mut h_mech = Xxh3::new();
    for m in &catalog.mechanics {
        hash_str(&mut h_mech, &m.id);
        hash_str(&mut h_mech, &m.name_ru);
        match &m.enabled_for {
            EnabledFor::All => h_mech.update(&[0]),
            EnabledFor::Countries(tags) => {
                h_mech.update(&[1]);
                for tag in tags {
                    hash_str(&mut h_mech, tag);
                }
            }
        }
        hash_str(&mut h_mech, &m.ui_slot);
        match &m.archetype {
            MechanicArchetype::Gauge {
                min,
                max,
                initial,
                monthly_drift,
                thresholds,
                actions,
            } => {
                h_mech.update(&[1]);
                h_mech.update(&min.raw().to_le_bytes());
                h_mech.update(&max.raw().to_le_bytes());
                h_mech.update(&initial.raw().to_le_bytes());
                h_mech.update(&monthly_drift.raw().to_le_bytes());
                h_mech.update(&(thresholds.len() as u64).to_le_bytes());
                for t in thresholds {
                    hash_str(&mut h_mech, &t.id);
                    hash_str(&mut h_mech, &t.name_ru);
                    h_mech.update(&t.min.raw().to_le_bytes());
                    h_mech.update(&t.max.raw().to_le_bytes());
                    if let Some(mod_id) = &t.modifier {
                        h_mech.update(&[1]);
                        hash_str(&mut h_mech, mod_id);
                    } else {
                        h_mech.update(&[0]);
                    }
                    if let Some(ev_id) = &t.on_enter_event {
                        h_mech.update(&[1]);
                        hash_str(&mut h_mech, ev_id);
                    } else {
                        h_mech.update(&[0]);
                    }
                }
                hash_actions(&mut h_mech, actions);
            }
            MechanicArchetype::Pool {
                min,
                max,
                initial,
                monthly_income,
                actions,
            } => {
                h_mech.update(&[3]);
                for v in [min, max, initial, monthly_income] {
                    h_mech.update(&v.raw().to_le_bytes());
                }
                hash_actions(&mut h_mech, actions);
            }
            MechanicArchetype::ButtonSet { actions } => {
                h_mech.update(&[2]);
                hash_actions(&mut h_mech, actions);
            }
            MechanicArchetype::Council {
                seats,
                initial_influence,
                initial_loyalty,
                actions,
            } => {
                h_mech.update(&[4]);
                h_mech.update(&initial_influence.raw().to_le_bytes());
                h_mech.update(&initial_loyalty.raw().to_le_bytes());
                h_mech.update(&(seats.len() as u64).to_le_bytes());
                for seat in seats {
                    hash_str(&mut h_mech, &seat.id);
                    hash_str(&mut h_mech, &seat.name_ru);
                    h_mech.update(&seat.initial_influence.raw().to_le_bytes());
                    h_mech.update(&seat.initial_loyalty.raw().to_le_bytes());
                    for opt in [&seat.high_loyalty_modifier, &seat.low_loyalty_modifier] {
                        if let Some(m) = opt {
                            h_mech.update(&[1]);
                            hash_str(&mut h_mech, m);
                        } else {
                            h_mech.update(&[0]);
                        }
                    }
                    h_mech.update(&seat.high_loyalty_threshold.raw().to_le_bytes());
                    h_mech.update(&seat.low_loyalty_threshold.raw().to_le_bytes());
                    hash_actions(&mut h_mech, &seat.actions);
                }
                hash_actions(&mut h_mech, actions);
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
            } => {
                h_mech.update(&[5]);
                for v in [min, max, initial, monthly_drift] {
                    h_mech.update(&v.raw().to_le_bytes());
                }
                h_mech.update(&(phases.len() as u64).to_le_bytes());
                for phase in phases {
                    h_mech.update(&phase.range[0].raw().to_le_bytes());
                    h_mech.update(&phase.range[1].raw().to_le_bytes());
                    hash_str(&mut h_mech, &phase.name_ru);
                    if let Some(m) = &phase.modifier {
                        h_mech.update(&[1]);
                        hash_str(&mut h_mech, m);
                    } else {
                        h_mech.update(&[0]);
                    }
                    if let Some(ev) = &phase.on_enter_event {
                        h_mech.update(&[1]);
                        hash_str(&mut h_mech, ev);
                    } else {
                        h_mech.update(&[0]);
                    }
                }
                h_mech.update(&[u8::from(*auto_complete)]);
                if let Some(at) = auto_complete_at {
                    h_mech.update(&[1]);
                    h_mech.update(&at.raw().to_le_bytes());
                } else {
                    h_mech.update(&[0]);
                }
                hash_actions(&mut h_mech, actions);
            }
        }
    }

    let mut h_bld = Xxh3::new();
    for b in &catalog.buildings {
        hash_str(&mut h_bld, &b.id);
        hash_str(&mut h_bld, &b.name_ru);
        hash_str(&mut h_bld, &b.category);
        h_bld.update(&b.build_cost_treasury.raw().to_le_bytes());
        hash_fixed_map(&mut h_bld, &b.build_cost_goods);
        hash_fixed_map(&mut h_bld, &b.inputs);
        hash_fixed_map(&mut h_bld, &b.outputs);
        h_bld.update(&b.upkeep_treasury.raw().to_le_bytes());
        h_bld.update(&b.max_level.to_le_bytes());
    }

    let mut h_dv = Xxh3::new();
    for v in &catalog.dynamic_vars {
        hash_str(&mut h_dv, &v.id);
        hash_str(&mut h_dv, &v.name_ru);
        hash_str(&mut h_dv, &v.scope);
        h_dv.update(&v.default_value.raw().to_le_bytes());
    }

    let mut h_ev = Xxh3::new();
    for e in &catalog.events {
        hash_str(&mut h_ev, &e.id);
        hash_str(&mut h_ev, &e.title_ru);
        hash_str(&mut h_ev, &e.desc_ru);
        h_ev.update(&(e.options.len() as u64).to_le_bytes());
        for o in &e.options {
            hash_str(&mut h_ev, &o.id);
            hash_str(&mut h_ev, &o.label_ru);
            h_ev.update(&(o.effects.len() as u64).to_le_bytes());
            for eff in &o.effects {
                hash_declarative_effect(&mut h_ev, eff);
            }
        }
    }

    let mut h_unit = Xxh3::new();
    for u in &catalog.units {
        hash_str(&mut h_unit, &u.id);
        hash_str(&mut h_unit, &u.name_ru);
        hash_str(&mut h_unit, &u.category);
        for v in [
            u.cost_treasury,
            u.monthly_upkeep,
            u.max_manpower,
            u.attack,
            u.defense,
            u.morale_damage,
            u.max_morale,
            u.speed,
            u.supply_weight,
            u.siege_power,
        ] {
            h_unit.update(&v.raw().to_le_bytes());
        }
    }

    let mut h_tac = Xxh3::new();
    for t in &catalog.tactics {
        hash_str(&mut h_tac, &t.id);
        hash_str(&mut h_tac, &t.name_ru);
        hash_str(&mut h_tac, &t.phase);
        h_tac.update(&t.attack_mult.raw().to_le_bytes());
        h_tac.update(&t.defense_mult.raw().to_le_bytes());
        h_tac.update(&t.morale_mult.raw().to_le_bytes());
    }

    let mut h_fort = Xxh3::new();
    for f in &catalog.forts {
        hash_str(&mut h_fort, &f.id);
        if let Some(o) = &f.owner_tag {
            h_fort.update(&[1]);
            hash_str(&mut h_fort, o);
        } else {
            h_fort.update(&[0]);
        }
        if let Some(pid) = f.province_id {
            h_fort.update(&[1]);
            h_fort.update(&pid.to_le_bytes());
        } else {
            h_fort.update(&[0]);
        }
        h_fort.update(&f.fort_level.to_le_bytes());
    }

    CategoryChecksums {
        defines: h_def.digest(),
        countries: h_cnt.digest(),
        goods: h_good.digest(),
        pop_types: h_pop.digest(),
        modifiers: h_mod.digest(),
        mechanics: h_mech.digest(),
        buildings: h_bld.digest(),
        events: h_ev.digest(),
        dynamic_vars: h_dv.digest(),
        units: h_unit.digest(),
        tactics: h_tac.digest(),
        forts: h_fort.digest(),
        modules: {
            let mut h = Xxh3::new();
            for config in &catalog.module_configs {
                hash_str(&mut h, &config.slug);
                hash_str(&mut h, &config.source_path);
                h.update(&(config.values.len() as u64).to_le_bytes());
                for value in &config.values {
                    match value {
                        core_sim::sdk::ConfigValue::Bool(v) => {
                            h.update(&[1]);
                            h.update(&[u8::from(*v)]);
                        }
                        core_sim::sdk::ConfigValue::Int(v) => {
                            h.update(&[2]);
                            h.update(&v.to_le_bytes());
                        }
                        core_sim::sdk::ConfigValue::Fixed(v) => {
                            h.update(&[3]);
                            h.update(&v.raw().to_le_bytes());
                        }
                        core_sim::sdk::ConfigValue::Text(v) => {
                            h.update(&[4]);
                            hash_str(&mut h, v);
                        }
                        core_sim::sdk::ConfigValue::Enum(v) => {
                            h.update(&[5]);
                            hash_str(&mut h, v);
                        }
                    }
                }
            }
            h.digest()
        },
    }
}

pub(super) fn compute_catalog_revision(c: &CategoryChecksums) -> CatalogRevision {
    let mut h = Xxh3::new();
    h.update(&c.defines.to_le_bytes());
    h.update(&c.countries.to_le_bytes());
    h.update(&c.goods.to_le_bytes());
    h.update(&c.pop_types.to_le_bytes());
    h.update(&c.modifiers.to_le_bytes());
    h.update(&c.mechanics.to_le_bytes());
    h.update(&c.buildings.to_le_bytes());
    h.update(&c.events.to_le_bytes());
    h.update(&c.dynamic_vars.to_le_bytes());
    h.update(&c.units.to_le_bytes());
    h.update(&c.tactics.to_le_bytes());
    h.update(&c.forts.to_le_bytes());
    h.update(&c.modules.to_le_bytes());
    CatalogRevision(h.digest())
}
