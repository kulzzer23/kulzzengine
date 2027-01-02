use super::defs::*;
use super::loader::{
    ResolvedEntry, find_field, get_bool, get_fixed, get_fixed_map, get_int, get_string,
    get_string_list,
};
use super::loader_effects::parse_effects;
use crate::diagnostics::DiagnosticReport;
use crate::dsl::{DslField, DslValue, Span};
use crate::schema::value_as_fixed;
use core_sim::Fixed64;
use std::collections::BTreeSet;
use std::path::Path;

pub(super) fn build_mechanic(
    id: String,
    item: &ResolvedEntry,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Option<MechanicDef> {
    let f = &item.decl.fields;
    let archetype_str = get_string(f, "archetype")?;
    let name_ru = get_string(f, "name_ru")?;
    let ui_slot = get_string(f, "ui_slot")?;
    let path_buf = path.map(Path::to_path_buf);

    let enabled_for = match find_field(f, "enabled_for").map(|fld| &fld.value) {
        Some(DslValue::String(s)) if s == "all" => EnabledFor::All,
        Some(DslValue::List(_)) => EnabledFor::Countries(get_string_list(f, "enabled_for")),
        _ => return None,
    };

    let actions = parse_actions(f, &id, path, report);

    let archetype = match archetype_str.as_str() {
        "gauge" => {
            let min = get_fixed(f, "min");
            let max = get_fixed(f, "max");
            let initial = get_fixed(f, "initial");
            let monthly_drift = get_fixed(f, "monthly_drift").unwrap_or(Fixed64::ZERO);

            let (Some(min), Some(max), Some(initial)) = (min, max, initial) else {
                report.push_error_at(
                    "DSL_MISSING_REQUIRED",
                    format!("Механика gauge '{}' требует поля min, max и initial", id),
                    path_buf,
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    Some("Задайте min = 0.0, max = 100.0, initial = 50.0.".to_string()),
                );
                return None;
            };

            if min.raw() >= max.raw() {
                report.push_error_at(
                    "DSL_VALUE_OUT_OF_RANGE",
                    format!("В gauge '{}' должно выполняться min < max", id),
                    path_buf.clone(),
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    Some("Сделайте значение max строго больше min.".to_string()),
                );
            }
            if initial.raw() < min.raw() || initial.raw() > max.raw() {
                report.push_error_at(
                    "DSL_VALUE_OUT_OF_RANGE",
                    format!("В gauge '{}' initial выходит за диапазон [min..=max]", id),
                    path_buf.clone(),
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    Some("Задайте initial внутри границ шкалы.".to_string()),
                );
            }

            let thresholds = parse_thresholds(f, &id, min, max, path, report);
            MechanicArchetype::Gauge {
                min,
                max,
                initial,
                monthly_drift,
                thresholds,
                actions,
            }
        }
        "pool" => {
            let min = get_fixed(f, "min").unwrap_or(Fixed64::ZERO);
            let max = get_fixed(f, "max").unwrap_or(Fixed64::from_raw(1_000_000));
            let initial = get_fixed(f, "initial").unwrap_or(min);
            if min > max || initial < min || initial > max {
                report.push_error_at(
                    "DSL_VALUE_OUT_OF_RANGE",
                    format!("Pool {id}: min <= initial <= max"),
                    path_buf,
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    None,
                );
                return None;
            }
            MechanicArchetype::Pool {
                min,
                max,
                initial,
                monthly_income: get_fixed(f, "monthly_income").unwrap_or(Fixed64::ZERO),
                actions,
            }
        }
        "button_set" => MechanicArchetype::ButtonSet { actions },
        "council" => {
            let initial_influence = get_fixed(f, "initial_influence").unwrap_or(Fixed64::ZERO);
            let initial_loyalty = get_fixed(f, "initial_loyalty").unwrap_or(Fixed64::ZERO);
            let mut seats =
                parse_council_seats(f, &id, initial_influence, initial_loyalty, path, report);
            seats.sort_by(|a, b| a.id.cmp(&b.id));
            MechanicArchetype::Council {
                seats,
                initial_influence,
                initial_loyalty,
                actions,
            }
        }
        "situation" => {
            let min = get_fixed(f, "min");
            let max = get_fixed(f, "max");
            let initial = get_fixed(f, "initial");
            let (Some(min), Some(max), Some(initial)) = (min, max, initial) else {
                report.push_error_at(
                    "DSL_MISSING_REQUIRED",
                    format!(
                        "Механика situation '{}' требует поля min, max и initial",
                        id
                    ),
                    path_buf,
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    Some("Задайте min = 0.0, max = 100.0, initial = 0.0.".to_string()),
                );
                return None;
            };
            if min.raw() >= max.raw() {
                report.push_error_at(
                    "DSL_VALUE_OUT_OF_RANGE",
                    format!("В situation '{}' должно выполняться min < max", id),
                    path_buf.clone(),
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    Some("Сделайте значение max строго больше min.".to_string()),
                );
            }
            if initial.raw() < min.raw() || initial.raw() > max.raw() {
                report.push_error_at(
                    "DSL_VALUE_OUT_OF_RANGE",
                    format!(
                        "В situation '{}' initial выходит за диапазон [min..=max]",
                        id
                    ),
                    path_buf.clone(),
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    Some("Задайте initial внутри границ шкалы.".to_string()),
                );
            }
            let monthly_drift = get_fixed(f, "monthly_drift").unwrap_or(Fixed64::ZERO);
            let phases = parse_situation_phases(f, &id, min, max, path, report);
            let auto_complete = get_bool(f, "auto_complete").unwrap_or(false);
            let auto_complete_at = get_fixed(f, "auto_complete_at");
            if let Some(at) = auto_complete_at
                && (at.raw() < min.raw() || at.raw() > max.raw())
            {
                report.push_error_at(
                    "DSL_VALUE_OUT_OF_RANGE",
                    format!(
                        "В situation '{}' auto_complete_at выходит за диапазон [min..=max]",
                        id
                    ),
                    path_buf.clone(),
                    Some(item.decl.span.line),
                    Some(item.decl.span.column),
                    Some("Задайте auto_complete_at внутри границ ситуации.".to_string()),
                );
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
            }
        }
        _ => return None,
    };

    Some(MechanicDef {
        id,
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        name_ru,
        enabled_for,
        ui_slot,
        archetype,
    })
}

pub(super) fn parse_council_seats(
    fields: &[DslField],
    mech_id: &str,
    default_influence: Fixed64,
    default_loyalty: Fixed64,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Vec<CouncilSeatDef> {
    let mut seats = Vec::new();
    let Some(sf) = find_field(fields, "seats") else {
        return seats;
    };
    let blocks: Vec<&[DslField]> = match &sf.value {
        DslValue::List(items) => items
            .iter()
            .filter_map(|v| match v {
                DslValue::Block(b) => Some(b.as_slice()),
                _ => None,
            })
            .collect(),
        DslValue::Block(b) => vec![b.as_slice()],
        _ => return seats,
    };
    let path_buf = path.map(Path::to_path_buf);
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for b in blocks {
        let Some(seat_id) = get_string(b, "id") else {
            report.push_error_at(
                "DSL_MISSING_REQUIRED",
                format!(
                    "Место совета в механике '{}' требует строковое поле 'id'",
                    mech_id
                ),
                path_buf.clone(),
                Some(sf.span.line),
                Some(sf.span.column),
                Some("Добавьте id = \"nobles\".".to_string()),
            );
            continue;
        };
        if !seen.insert(seat_id.clone()) {
            report.push_error_at(
                "DSL_DUPLICATE_ID",
                format!(
                    "Дублирующееся место совета '{}' в механике '{}'",
                    seat_id, mech_id
                ),
                path_buf.clone(),
                Some(sf.span.line),
                Some(sf.span.column),
                Some("Используйте уникальные id мест совета.".to_string()),
            );
            continue;
        }
        let name_ru = get_string(b, "name_ru").unwrap_or_else(|| seat_id.clone());
        let initial_influence = get_fixed(b, "initial_influence").unwrap_or(default_influence);
        let initial_loyalty = get_fixed(b, "initial_loyalty").unwrap_or(default_loyalty);
        let high_loyalty_threshold =
            get_fixed(b, "high_loyalty_threshold").unwrap_or(Fixed64::from_raw(7_000));
        let low_loyalty_threshold =
            get_fixed(b, "low_loyalty_threshold").unwrap_or(Fixed64::from_raw(3_000));
        if high_loyalty_threshold.raw() < low_loyalty_threshold.raw() {
            report.push_error_at(
                "DSL_VALUE_OUT_OF_RANGE",
                format!(
                    "В месте совета '{}' механике '{}' high_loyalty_threshold < low_loyalty_threshold",
                    seat_id, mech_id
                ),
                path_buf.clone(),
                Some(sf.span.line),
                Some(sf.span.column),
                Some("Задайте high_loyalty_threshold >= low_loyalty_threshold.".to_string()),
            );
        }
        let mut seat_actions = parse_actions(b, mech_id, path, report);
        for action in &mut seat_actions {
            for eff in &mut action.effects {
                if let DeclarativeEffect::AddCouncil { target, seat, .. } = eff
                    && target == mech_id
                    && seat.is_none()
                {
                    *seat = Some(seat_id.clone());
                }
            }
        }
        seats.push(CouncilSeatDef {
            id: seat_id,
            name_ru,
            initial_influence,
            initial_loyalty,
            high_loyalty_modifier: get_string(b, "high_loyalty_modifier"),
            low_loyalty_modifier: get_string(b, "low_loyalty_modifier"),
            high_loyalty_threshold,
            low_loyalty_threshold,
            actions: seat_actions,
        });
    }
    seats
}

pub(super) fn parse_situation_phases(
    fields: &[DslField],
    mech_id: &str,
    sit_min: Fixed64,
    sit_max: Fixed64,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Vec<SituationPhaseDef> {
    let mut phases = Vec::new();
    let Some(pf) = find_field(fields, "phases") else {
        return phases;
    };
    let blocks: Vec<&[DslField]> = match &pf.value {
        DslValue::List(items) => items
            .iter()
            .filter_map(|v| match v {
                DslValue::Block(b) => Some(b.as_slice()),
                _ => None,
            })
            .collect(),
        DslValue::Block(b) => vec![b.as_slice()],
        _ => return phases,
    };
    let path_buf = path.map(Path::to_path_buf);

    for b in blocks {
        let range_items = match find_field(b, "range").map(|f| &f.value) {
            Some(DslValue::List(items)) if items.len() == 2 => items,
            _ => {
                report.push_error_at(
                    "DSL_MISSING_REQUIRED",
                    format!("Фаза в механике '{}' требует range = [lo, hi]", mech_id),
                    path_buf.clone(),
                    Some(pf.span.line),
                    Some(pf.span.column),
                    Some("Добавьте range = [0.0, 25.0].".to_string()),
                );
                continue;
            }
        };
        let (lo, hi) = match (
            value_as_fixed(&range_items[0]),
            value_as_fixed(&range_items[1]),
        ) {
            (Ok(lo), Ok(hi)) => (lo, hi),
            _ => {
                report.push_error_at(
                    "DSL_TYPE_MISMATCH",
                    format!(
                        "Фаза в механике '{}': range должен содержать два числа",
                        mech_id
                    ),
                    path_buf.clone(),
                    Some(pf.span.line),
                    Some(pf.span.column),
                    Some("Используйте range = [0.0, 25.0].".to_string()),
                );
                continue;
            }
        };
        if lo.raw() > hi.raw() || lo.raw() < sit_min.raw() || hi.raw() > sit_max.raw() {
            report.push_error_at(
                "DSL_VALUE_OUT_OF_RANGE",
                format!(
                    "Фаза в механике '{}' выходит за пределы [min..=max] или lo > hi",
                    mech_id
                ),
                path_buf.clone(),
                Some(pf.span.line),
                Some(pf.span.column),
                Some("Границы фазы должны лежать внутри диапазона ситуации.".to_string()),
            );
        }
        let name_ru = get_string(b, "name_ru")
            .unwrap_or_else(|| format!("{}_phase_{}", mech_id, phases.len()));
        phases.push(SituationPhaseDef {
            range: [lo, hi],
            name_ru,
            modifier: get_string(b, "modifier"),
            on_enter_event: get_string(b, "on_enter_event")
                .or_else(|| get_string(b, "on_enter_threshold")),
        });
    }

    let mut sorted_idx: Vec<usize> = (0..phases.len()).collect();
    sorted_idx.sort_by_key(|&i| (phases[i].range[0], phases[i].range[1], i));
    for pair in sorted_idx.windows(2) {
        let a = &phases[pair[0]];
        let b = &phases[pair[1]];
        if a.range[1].raw() >= b.range[0].raw() {
            report.push_error_at(
                "DSL_PHASE_OVERLAP",
                format!("Фазы ситуации '{}' пересекаются", mech_id),
                path_buf.clone(),
                Some(pf.span.line),
                Some(pf.span.column),
                Some("Разделите диапазоны фаз без пересечения.".to_string()),
            );
        }
    }
    phases
}

pub(super) fn parse_thresholds(
    fields: &[DslField],
    mech_id: &str,
    gauge_min: Fixed64,
    gauge_max: Fixed64,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Vec<GaugeThresholdDef> {
    let mut thresholds = Vec::new();
    let Some(tf) = find_field(fields, "thresholds") else {
        return thresholds;
    };
    let blocks: Vec<(&[DslField], Span)> = match &tf.value {
        DslValue::List(items) => items
            .iter()
            .filter_map(|v| match v {
                DslValue::Block(b) => Some((b.as_slice(), tf.span)),
                _ => None,
            })
            .collect(),
        DslValue::Block(b) => vec![(b.as_slice(), tf.span)],
        _ => return thresholds,
    };

    let path_buf = path.map(Path::to_path_buf);
    for (b, span) in blocks {
        let Some(id) = get_string(b, "id") else {
            report.push_error_at(
                "DSL_MISSING_REQUIRED",
                format!("Порог в механике '{}' требует строковое поле 'id'", mech_id),
                path_buf.clone(),
                Some(span.line),
                Some(span.column),
                Some("Добавьте id = \"low\".".to_string()),
            );
            continue;
        };
        let name_ru = get_string(b, "name_ru").unwrap_or_else(|| id.clone());
        let (Some(min), Some(max)) = (get_fixed(b, "min"), get_fixed(b, "max")) else {
            report.push_error_at(
                "DSL_MISSING_REQUIRED",
                format!(
                    "Порог '{}' в механике '{}' требует поля min и max",
                    id, mech_id
                ),
                path_buf.clone(),
                Some(span.line),
                Some(span.column),
                Some("Укажите границы порога, например min = 0.0 и max = 25.0.".to_string()),
            );
            continue;
        };
        if min.raw() > max.raw() || min.raw() < gauge_min.raw() || max.raw() > gauge_max.raw() {
            report.push_error_at(
                "DSL_VALUE_OUT_OF_RANGE",
                format!(
                    "Порог '{}' в механике '{}' выходит за пределы шкалы [min..=max] или min > max",
                    id, mech_id
                ),
                path_buf.clone(),
                Some(span.line),
                Some(span.column),
                Some("Границы порога должны лежать внутри диапазона шкалы.".to_string()),
            );
        }
        thresholds.push(GaugeThresholdDef {
            id,
            name_ru,
            min,
            max,
            modifier: get_string(b, "modifier"),
            on_enter_event: get_string(b, "on_enter_event"),
        });
    }

    // Проверка пересечений диапазонов порогов (замкнутые интервалы [min, max]).
    let mut sorted_idx: Vec<usize> = (0..thresholds.len()).collect();
    sorted_idx.sort_by_key(|&i| {
        (
            thresholds[i].min,
            thresholds[i].max,
            thresholds[i].id.clone(),
        )
    });
    for pair in sorted_idx.windows(2) {
        let a = &thresholds[pair[0]];
        let b = &thresholds[pair[1]];
        if a.max.raw() >= b.min.raw() {
            report.push_error_at(
                "DSL_THRESHOLD_OVERLAP",
                format!(
                    "Пороги '{}' и '{}' в механике '{}' пересекаются",
                    a.id, b.id, mech_id
                ),
                path_buf.clone(),
                Some(tf.span.line),
                Some(tf.span.column),
                Some(
                    "Разделите границы порогов без пересечения (например, 0..25 и 26..74)."
                        .to_string(),
                ),
            );
        }
    }

    thresholds
}

pub(super) fn parse_actions(
    fields: &[DslField],
    mech_id: &str,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Vec<MechanicActionDef> {
    let mut actions = Vec::new();
    let Some(af) = find_field(fields, "actions") else {
        return actions;
    };
    let blocks: Vec<&[DslField]> = match &af.value {
        DslValue::List(items) => items
            .iter()
            .filter_map(|v| match v {
                DslValue::Block(b) => Some(b.as_slice()),
                _ => None,
            })
            .collect(),
        DslValue::Block(b) => vec![b.as_slice()],
        _ => return actions,
    };

    let path_buf = path.map(Path::to_path_buf);
    for b in blocks {
        let Some(id) = get_string(b, "id") else {
            report.push_error_at(
                "DSL_MISSING_REQUIRED",
                format!(
                    "Действие в механике '{}' требует строковое поле 'id'",
                    mech_id
                ),
                path_buf.clone(),
                Some(af.span.line),
                Some(af.span.column),
                Some("Добавьте id = \"decree_1\".".to_string()),
            );
            continue;
        };
        let name_ru = get_string(b, "name_ru").unwrap_or_else(|| id.clone());
        let cooldown_days = get_int(b, "cooldown_days").unwrap_or(0);
        if cooldown_days < 0 {
            report.push_error_at(
                "DSL_VALUE_OUT_OF_RANGE",
                format!(
                    "cooldown_days действия '{}' в механике '{}' должен быть >= 0",
                    id, mech_id
                ),
                path_buf.clone(),
                Some(af.span.line),
                Some(af.span.column),
                Some("Укажите неотрицательное число дней перезарядки.".to_string()),
            );
        }
        let cost = get_fixed_map(b, "cost");
        let effects = parse_effects(b, mech_id, &id, path, report);
        actions.push(MechanicActionDef {
            id,
            name_ru,
            cooldown_days,
            cost,
            effects,
        });
    }

    actions
}
