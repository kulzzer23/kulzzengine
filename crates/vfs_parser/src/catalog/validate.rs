use super::defs::*;
use crate::diagnostics::DiagnosticReport;
use crate::dsl::Span;
use crate::map_data::LoadedMap;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub(super) fn validate_map_owner_links(
    catalog: &mut CompiledCatalog,
    map_opt: Option<&LoadedMap>,
    report: &mut DiagnosticReport,
) {
    let mut owner_to_idx: BTreeMap<u16, u16> = BTreeMap::new();
    for (idx, country) in catalog.countries.iter().enumerate() {
        if let Some(&prev_idx) = owner_to_idx.get(&country.map_owner_id) {
            let prev_id = catalog
                .countries
                .get(prev_idx as usize)
                .map(|c| c.id.as_str())
                .unwrap_or("?");
            report.push_error_at(
                "MAP_COUNTRY_LINK_MISMATCH",
                format!(
                    "Коллизия map_owner_id = {} между странами '{}' и '{}'",
                    country.map_owner_id, prev_id, country.id
                ),
                Some(PathBuf::from(&country.source_path)),
                Some(country.span.line),
                Some(country.span.column),
                Some("У каждой державы должен быть уникальный map_owner_id.".to_string()),
            );
        } else {
            owner_to_idx.insert(country.map_owner_id, idx as u16);
        }
    }
    catalog.country_by_map_owner = owner_to_idx;

    let Some(loaded_map) = map_opt else {
        return;
    };

    let mut map_owners: BTreeSet<u16> = BTreeSet::new();
    for p in &loaded_map.definitions {
        if !p.is_sea && p.owner_id != 0 {
            map_owners.insert(p.owner_id);
        }
    }

    for owner_id in &map_owners {
        if !catalog.country_by_map_owner.contains_key(owner_id) {
            report.push_error_at(
                "MAP_COUNTRY_LINK_MISMATCH",
                format!(
                    "На карте используется owner_id = {}, но ни одна country не объявляет map_owner_id = {}",
                    owner_id, owner_id
                ),
                None,
                None,
                None,
                Some("Добавьте country \"...\" с этим map_owner_id в common/countries/."
                    .to_string()),
            );
        }
    }

    // Страны без единой провинции допустимы (выделяемые, будущие теги или созданные до покраса).
    for country in &catalog.countries {
        if !map_owners.contains(&country.map_owner_id) {
            report.push_info_at(
                "MAP_COUNTRY_ZERO_PROVINCES",
                format!(
                    "Держава '{}' (map_owner_id = {}) пока не владеет ни одной провинцией",
                    country.id, country.map_owner_id
                ),
                Some(PathBuf::from(&country.source_path)),
                Some(country.span.line),
                Some(country.span.column),
                Some("Выдайте провинции через кисть Map Painter или оставьте как выделяемую державу."
                    .to_string()),
            );
        }
    }
}

pub(super) fn validate_cross_references(catalog: &CompiledCatalog, report: &mut DiagnosticReport) {
    for pop in &catalog.pop_types {
        let path = Some(PathBuf::from(&pop.source_path));
        for good_id in pop.needs.keys() {
            if !catalog.good_index.contains_key(good_id) {
                report.push_error_at(
                    "DSL_BROKEN_REF",
                    format!(
                        "pop_type '{}': потребность ссылается на неизвестный товар '{}'",
                        pop.id, good_id
                    ),
                    path.clone(),
                    Some(pop.span.line),
                    Some(pop.span.column),
                    Some("Проверьте ID товара в common/goods/.".to_string()),
                );
            }
        }
        for target_pop in &pop.can_promote_to {
            if target_pop == &pop.id {
                report.push_warning_at(
                    "DSL_SELF_PROMOTION",
                    format!(
                        "pop_type '{}' ссылается сам на себя в can_promote_to",
                        pop.id
                    ),
                    path.clone(),
                    Some(pop.span.line),
                    Some(pop.span.column),
                    Some("Уберите циклический переход на самого себя.".to_string()),
                );
            } else if !catalog.pop_type_index.contains_key(target_pop) {
                report.push_error_at(
                    "DSL_BROKEN_REF",
                    format!(
                        "pop_type '{}': can_promote_to ссылается на неизвестный pop_type '{}'",
                        pop.id, target_pop
                    ),
                    path.clone(),
                    Some(pop.span.line),
                    Some(pop.span.column),
                    Some("Проверьте ID типа населения в common/pop_types/.".to_string()),
                );
            }
        }
        if let Some(mod_id) = &pop.modifier_when_happy
            && !catalog.modifier_index.contains_key(mod_id)
        {
            report.push_error_at(
                "DSL_BROKEN_REF",
                format!(
                    "pop_type '{}': modifier_when_happy ссылается на неизвестный модификатор '{}'",
                    pop.id, mod_id
                ),
                path.clone(),
                Some(pop.span.line),
                Some(pop.span.column),
                Some("Проверьте ID модификатора в common/modifiers/.".to_string()),
            );
        }
    }

    for mech in &catalog.mechanics {
        let path = Some(PathBuf::from(&mech.source_path));
        if let EnabledFor::Countries(tags) = &mech.enabled_for {
            for tag in tags {
                if !catalog.country_index.contains_key(tag) {
                    report.push_error_at(
                        "DSL_BROKEN_REF",
                        format!(
                            "mechanic '{}': enabled_for ссылается на неизвестную страну '{}'",
                            mech.id, tag
                        ),
                        path.clone(),
                        Some(mech.span.line),
                        Some(mech.span.column),
                        Some("Используйте \"all\" или существующие теги стран из common/countries/."
                            .to_string()),
                    );
                }
            }
        }

        match &mech.archetype {
            MechanicArchetype::Gauge {
                thresholds,
                actions,
                ..
            } => {
                for thr in thresholds {
                    validate_optional_modifier(
                        catalog,
                        &thr.modifier,
                        &mech.id,
                        &format!("threshold '{}'", thr.id),
                        &path,
                        mech.span,
                        report,
                    );
                    validate_optional_event(
                        catalog,
                        &thr.on_enter_event,
                        &mech.id,
                        &format!("threshold '{}'", thr.id),
                        &path,
                        mech.span,
                        report,
                    );
                }
                for act in actions {
                    validate_action_refs(catalog, &mech.id, act, &path, mech.span, report);
                }
            }
            MechanicArchetype::Pool { actions, .. }
            | MechanicArchetype::ButtonSet { actions } => {
                for act in actions {
                    validate_action_refs(catalog, &mech.id, act, &path, mech.span, report);
                }
            }
            MechanicArchetype::Council { seats, actions, .. } => {
                for seat in seats {
                    validate_optional_modifier(
                        catalog,
                        &seat.high_loyalty_modifier,
                        &mech.id,
                        &format!("seat '{}' high_loyalty", seat.id),
                        &path,
                        mech.span,
                        report,
                    );
                    validate_optional_modifier(
                        catalog,
                        &seat.low_loyalty_modifier,
                        &mech.id,
                        &format!("seat '{}' low_loyalty", seat.id),
                        &path,
                        mech.span,
                        report,
                    );
                    for act in &seat.actions {
                        validate_action_refs(catalog, &mech.id, act, &path, mech.span, report);
                    }
                }
                for act in actions {
                    validate_action_refs(catalog, &mech.id, act, &path, mech.span, report);
                }
            }
            MechanicArchetype::Situation {
                phases, actions, ..
            } => {
                for (idx, phase) in phases.iter().enumerate() {
                    validate_optional_modifier(
                        catalog,
                        &phase.modifier,
                        &mech.id,
                        &format!("phase #{}", idx),
                        &path,
                        mech.span,
                        report,
                    );
                    validate_optional_event(
                        catalog,
                        &phase.on_enter_event,
                        &mech.id,
                        &format!("phase #{}", idx),
                        &path,
                        mech.span,
                        report,
                    );
                }
                for act in actions {
                    validate_action_refs(catalog, &mech.id, act, &path, mech.span, report);
                }
            }
        }
    }

    for event in &catalog.events {
        let path = Some(PathBuf::from(&event.source_path));
        for opt in &event.options {
            for eff in &opt.effects {
                validate_effect_refs(
                    catalog,
                    &format!("event '{}.{}'", event.id, opt.id),
                    eff,
                    &path,
                    event.span,
                    report,
                );
            }
        }
    }

    for bld in &catalog.buildings {
        let path = Some(PathBuf::from(&bld.source_path));
        for (field_name, map) in [
            ("build_cost_goods", &bld.build_cost_goods),
            ("inputs", &bld.inputs),
            ("outputs", &bld.outputs),
        ] {
            for good_key in map.keys() {
                if !catalog.good_index.contains_key(good_key) {
                    report.push_error_at(
                        "DSL_BROKEN_REF",
                        format!(
                            "building '{}': {} ссылается на неизвестный товар '{}'",
                            bld.id, field_name, good_key
                        ),
                        path.clone(),
                        Some(bld.span.line),
                        Some(bld.span.column),
                        Some("Проверьте ID товара в common/goods/.".to_string()),
                    );
                }
            }
        }
    }
}

pub(super) fn validate_optional_modifier(
    catalog: &CompiledCatalog,
    modifier: &Option<String>,
    mech_id: &str,
    what: &str,
    path: &Option<PathBuf>,
    span: Span,
    report: &mut DiagnosticReport,
) {
    if let Some(mod_id) = modifier
        && !catalog.modifier_index.contains_key(mod_id)
    {
        report.push_error_at(
            "DSL_BROKEN_REF",
            format!(
                "mechanic '{}', {}: неизвестный модификатор '{}'",
                mech_id, what, mod_id
            ),
            path.clone(),
            Some(span.line),
            Some(span.column),
            Some("Проверьте ID модификатора в common/modifiers/.".to_string()),
        );
    }
}

pub(super) fn validate_optional_event(
    catalog: &CompiledCatalog,
    event: &Option<String>,
    mech_id: &str,
    what: &str,
    path: &Option<PathBuf>,
    span: Span,
    report: &mut DiagnosticReport,
) {
    if let Some(ev_id) = event
        && !catalog.event_index.contains_key(ev_id)
    {
        report.push_error_at(
            "DSL_BROKEN_REF",
            format!(
                "mechanic '{}', {}: неизвестное событие '{}'",
                mech_id, what, ev_id
            ),
            path.clone(),
            Some(span.line),
            Some(span.column),
            Some("Проверьте ID события в events/*.dsl.".to_string()),
        );
    }
}

pub(super) fn validate_action_refs(
    catalog: &CompiledCatalog,
    mech_id: &str,
    act: &MechanicActionDef,
    path: &Option<PathBuf>,
    span: Span,
    report: &mut DiagnosticReport,
) {
    for cost_key in act.cost.keys() {
        if cost_key != "treasury"
            && cost_key != "pool"
            && !catalog.good_index.contains_key(cost_key)
        {
            report.push_error_at(
                "DSL_BROKEN_REF",
                format!(
                    "mechanic '{}.{}': cost ссылается на неизвестный ресурс '{}'",
                    mech_id, act.id, cost_key
                ),
                path.clone(),
                Some(span.line),
                Some(span.column),
                Some(
                    "Допустимы builtin 'treasury'/'pool' или существующий товар из common/goods/."
                        .to_string(),
                ),
            );
        }
    }
    let label = format!("mechanic '{}.{}'", mech_id, act.id);
    for eff in &act.effects {
        validate_effect_refs(catalog, &label, eff, path, span, report);
    }
}

pub(super) fn validate_effect_refs(
    catalog: &CompiledCatalog,
    context: &str,
    effect: &DeclarativeEffect,
    path: &Option<PathBuf>,
    span: Span,
    report: &mut DiagnosticReport,
) {
    let push_error = |report: &mut DiagnosticReport, message: String, hint: &str| {
        report.push_error_at(
            "DSL_BROKEN_REF",
            message,
            path.clone(),
            Some(span.line),
            Some(span.column),
            Some(hint.to_string()),
        );
    };
    match effect {
        DeclarativeEffect::AddTreasury { .. } => {}
        DeclarativeEffect::AddMechanicValue { target, .. } => {
            match catalog
                .mechanic_index
                .get(target)
                .and_then(|&idx| catalog.mechanics.get(idx as usize))
            {
                Some(target_mech) => {
                    if !matches!(
                        target_mech.archetype,
                        MechanicArchetype::Gauge { .. }
                            | MechanicArchetype::Pool { .. }
                            | MechanicArchetype::Situation { .. }
                    ) {
                        push_error(
                            report,
                            format!(
                                "{}: add_mechanic_value требует gauge/pool/situation, а '{}' не поддерживается",
                                context, target
                            ),
                            "Укажите механику с archetype gauge, pool или situation.",
                        );
                    }
                }
                None => push_error(
                    report,
                    format!(
                        "{}: add_mechanic_value ссылается на неизвестную механику '{}'",
                        context, target
                    ),
                    "Проверьте ID механики в common/mechanics/.",
                ),
            }
        }
        DeclarativeEffect::AddModifier { modifier, .. } => {
            if !catalog.modifier_index.contains_key(modifier) {
                push_error(
                    report,
                    format!(
                        "{}: add_modifier ссылается на неизвестный модификатор '{}'",
                        context, modifier
                    ),
                    "Проверьте ID модификатора в common/modifiers/.",
                );
            }
        }
        DeclarativeEffect::AddVar { var, .. } | DeclarativeEffect::SetVar { var, .. } => {
            if !catalog.dynamic_var_index.contains_key(var) {
                push_error(
                    report,
                    format!(
                        "{}: эффект переменной ссылается на неизвестную dynamic_var '{}'",
                        context, var
                    ),
                    "Объявите переменную в dynamic_vars { ... } или dynamic_var \"id\" { ... }.",
                );
            }
        }
        DeclarativeEffect::AddPool { target, .. } => {
            match catalog
                .mechanic_index
                .get(target)
                .and_then(|&idx| catalog.mechanics.get(idx as usize))
            {
                Some(target_mech)
                    if matches!(target_mech.archetype, MechanicArchetype::Pool { .. }) => {}
                Some(_) => push_error(
                    report,
                    format!(
                        "{}: add_pool требует механику archetype = \"pool\", но '{}' ею не является",
                        context, target
                    ),
                    "Укажите ID механики с archetype = \"pool\".",
                ),
                None => push_error(
                    report,
                    format!(
                        "{}: add_pool ссылается на неизвестную механику '{}'",
                        context, target
                    ),
                    "Проверьте ID механики в common/mechanics/.",
                ),
            }
        }
        DeclarativeEffect::AddSituation { target, .. } => {
            match catalog
                .mechanic_index
                .get(target)
                .and_then(|&idx| catalog.mechanics.get(idx as usize))
            {
                Some(target_mech)
                    if matches!(
                        target_mech.archetype,
                        MechanicArchetype::Situation { .. }
                    ) => {}
                Some(_) => push_error(
                    report,
                    format!(
                        "{}: add_situation требует механику archetype = \"situation\", но '{}' ею не является",
                        context, target
                    ),
                    "Укажите ID механики с archetype = \"situation\".",
                ),
                None => push_error(
                    report,
                    format!(
                        "{}: add_situation ссылается на неизвестную механику '{}'",
                        context, target
                    ),
                    "Проверьте ID механики в common/mechanics/.",
                ),
            }
        }
        DeclarativeEffect::AddCouncil { target, seat, .. } => {
            match catalog
                .mechanic_index
                .get(target)
                .and_then(|&idx| catalog.mechanics.get(idx as usize))
            {
                Some(target_mech) => {
                    if let MechanicArchetype::Council { seats, .. } = &target_mech.archetype {
                        if let Some(seat_id) = seat
                            && !seats.iter().any(|s| &s.id == seat_id)
                        {
                            push_error(
                                report,
                                format!(
                                    "{}: add_council ссылается на неизвестное место '{}' в совете '{}'",
                                    context, seat_id, target
                                ),
                                "Проверьте id места в seats[] совета.",
                            );
                        }
                    } else {
                        push_error(
                            report,
                            format!(
                                "{}: add_council требует механику archetype = \"council\", но '{}' ею не является",
                                context, target
                            ),
                            "Укажите ID механики с archetype = \"council\".",
                        );
                    }
                }
                None => push_error(
                    report,
                    format!(
                        "{}: add_council ссылается на неизвестную механику '{}'",
                        context, target
                    ),
                    "Проверьте ID механики в common/mechanics/.",
                ),
            }
        }
    }
}
pub(super) fn validate_map_rgo_links(
    catalog: &CompiledCatalog,
    map_opt: Option<&LoadedMap>,
    report: &mut DiagnosticReport,
) {
    let Some(map) = map_opt else {
        return;
    };
    for prov in &map.definitions {
        let Some(rgo_good) = prov.rgo_good.as_deref() else {
            continue;
        };
        if prov.is_sea {
            report.push_warning(
                "MAP_SEA_RGO",
                format!(
                    "Морская провинция #{} ('{}') имеет rgo_good='{}'",
                    prov.id, prov.name, rgo_good
                ),
                None,
            );
            continue;
        }
        if !catalog.good_index.contains_key(rgo_good) {
            report.push_error(
                "MAP_BROKEN_RGO_REF",
                format!(
                    "Провинция #{} ('{}') ссылается на несуществующий товар rgo_good='{}'",
                    prov.id, prov.name, rgo_good
                ),
                None,
            );
        }
    }
}
