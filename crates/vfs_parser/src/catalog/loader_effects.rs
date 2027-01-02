use super::defs::*;
use crate::diagnostics::DiagnosticReport;
use crate::dsl::{DslField, DslValue, Span};
use core_sim::Fixed64;
use std::path::{Path, PathBuf};

use super::loader::{find_field, get_fixed, get_int, get_string};

pub(super) fn parse_effects(
    action_fields: &[DslField],
    mech_id: &str,
    action_id: &str,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Vec<DeclarativeEffect> {
    let mut effects = Vec::new();
    let path_buf = path.map(Path::to_path_buf);
    for key in ["effects", "effect"] {
        if let Some(ef) = find_field(action_fields, key) {
            parse_effect_container(
                &ef.value,
                ef.span,
                &mut effects,
                mech_id,
                action_id,
                &path_buf,
                report,
            );
        }
    }
    effects
}

pub(super) fn parse_effect_container(
    value: &DslValue,
    span: Span,
    effects: &mut Vec<DeclarativeEffect>,
    mech_id: &str,
    action_id: &str,
    path_buf: &Option<PathBuf>,
    report: &mut DiagnosticReport,
) {
    match value {
        DslValue::List(items) => {
            for item in items {
                let DslValue::Block(entries) = item else {
                    report.push_error_at(
                        "DSL_TYPE_MISMATCH",
                        format!(
                            "Элемент эффектов действия '{}.{}' должен быть блоком {{ ... }}",
                            mech_id, action_id
                        ),
                        path_buf.clone(),
                        Some(span.line),
                        Some(span.column),
                        Some("Используйте [{ add_treasury = { amount = 10.0 } }].".to_string()),
                    );
                    continue;
                };
                parse_effect_entries(
                    entries, effects, mech_id, action_id, path_buf, report,
                );
            }
        }
        DslValue::Block(entries) => {
            parse_effect_entries(entries, effects, mech_id, action_id, path_buf, report);
        }
        _ => {
            report.push_error_at(
                "DSL_TYPE_MISMATCH",
                format!(
                    "Эффекты действия '{}.{}' должны быть блоком или списком блоков",
                    mech_id, action_id
                ),
                path_buf.clone(),
                Some(span.line),
                Some(span.column),
                Some("Используйте effect = { add_treasury = { amount = 10.0 } }.".to_string()),
            );
        }
    }
}

pub(super) fn parse_effect_entries(
    entries: &[DslField],
    effects: &mut Vec<DeclarativeEffect>,
    mech_id: &str,
    action_id: &str,
    path_buf: &Option<PathBuf>,
    report: &mut DiagnosticReport,
) {
    for entry in entries {
        let DslValue::Block(params) = &entry.value else {
            report.push_error_at(
                "DSL_TYPE_MISMATCH",
                format!(
                    "Эффект '{}' в '{}.{}' должен быть блоком {{ ... }}",
                    entry.key, mech_id, action_id
                ),
                path_buf.clone(),
                Some(entry.span.line),
                Some(entry.span.column),
                Some("Используйте формат add_treasury = { amount = 10.0 }.".to_string()),
            );
            continue;
        };
        match entry.key.as_str() {
            "add_treasury" => {
                if let Some(amount) = get_fixed(params, "amount") {
                    effects.push(DeclarativeEffect::AddTreasury { amount });
                } else {
                    report.push_error_at(
                        "DSL_MISSING_REQUIRED",
                        format!(
                            "Эффект add_treasury в '{}.{}' требует поле 'amount'",
                            mech_id, action_id
                        ),
                        path_buf.clone(),
                        Some(entry.span.line),
                        Some(entry.span.column),
                        Some("Добавьте amount = 25.0.".to_string()),
                    );
                }
            }
            "add_mechanic_value" => {
                let target = get_string(params, "target");
                let amount = get_fixed(params, "amount");
                if let (Some(target), Some(amount)) = (target, amount) {
                    effects.push(DeclarativeEffect::AddMechanicValue { target, amount });
                } else {
                    report.push_error_at(
                        "DSL_MISSING_REQUIRED",
                        format!(
                            "Эффект add_mechanic_value в '{}.{}' требует 'target' и 'amount'",
                            mech_id, action_id
                        ),
                        path_buf.clone(),
                        Some(entry.span.line),
                        Some(entry.span.column),
                        Some("Добавьте target = \"stability_gauge\" и amount = 10.0.".to_string()),
                    );
                }
            }
            "add_modifier" => {
                let modifier = get_string(params, "modifier");
                let days = get_int(params, "days");
                if let (Some(modifier), Some(days)) = (modifier, days) {
                    if days < 1 {
                        report.push_error_at(
                            "DSL_VALUE_OUT_OF_RANGE",
                            format!(
                                "Эффект add_modifier в '{}.{}' требует days >= 1",
                                mech_id, action_id
                            ),
                            path_buf.clone(),
                            Some(entry.span.line),
                            Some(entry.span.column),
                            Some("Укажите длительность >= 1 дня.".to_string()),
                        );
                    } else {
                        effects.push(DeclarativeEffect::AddModifier { modifier, days });
                    }
                } else {
                    report.push_error_at(
                        "DSL_MISSING_REQUIRED",
                        format!(
                            "Эффект add_modifier в '{}.{}' требует 'modifier' и 'days'",
                            mech_id, action_id
                        ),
                        path_buf.clone(),
                        Some(entry.span.line),
                        Some(entry.span.column),
                        Some(
                            "Добавьте modifier = \"mod_productivity\" и days = 180.".to_string(),
                        ),
                    );
                }
            }
            "add_var" => {
                let var = get_string(params, "var")
                    .or_else(|| get_string(params, "key"))
                    .or_else(|| get_string(params, "target"));
                let amount = get_fixed(params, "amount")
                    .or_else(|| get_fixed(params, "delta"));
                if let (Some(var), Some(amount)) = (var, amount) {
                    effects.push(DeclarativeEffect::AddVar { var, amount });
                } else {
                    report.push_error_at(
                        "DSL_MISSING_REQUIRED",
                        format!(
                            "Эффект add_var в '{}.{}' требует 'var' и 'amount'",
                            mech_id, action_id
                        ),
                        path_buf.clone(),
                        Some(entry.span.line),
                        Some(entry.span.column),
                        Some("Добавьте var = \"scrap\" и amount = 1.0.".to_string()),
                    );
                }
            }
            "set_var" => {
                let var = get_string(params, "var")
                    .or_else(|| get_string(params, "key"))
                    .or_else(|| get_string(params, "target"));
                let value = get_fixed(params, "value");
                if let (Some(var), Some(value)) = (var, value) {
                    effects.push(DeclarativeEffect::SetVar { var, value });
                } else {
                    report.push_error_at(
                        "DSL_MISSING_REQUIRED",
                        format!(
                            "Эффект set_var в '{}.{}' требует 'var' и 'value'",
                            mech_id, action_id
                        ),
                        path_buf.clone(),
                        Some(entry.span.line),
                        Some(entry.span.column),
                        Some("Добавьте var = \"scrap\" и value = 5.0.".to_string()),
                    );
                }
            }
            "add_pool" | "add_situation" => {
                let target = get_string(params, "target");
                let amount = get_fixed(params, "amount")
                    .or_else(|| get_fixed(params, "delta"));
                let is_pool = entry.key == "add_pool";
                if let (Some(target), Some(amount)) = (target, amount) {
                    if is_pool {
                        effects.push(DeclarativeEffect::AddPool { target, amount });
                    } else {
                        effects.push(DeclarativeEffect::AddSituation { target, amount });
                    }
                } else {
                    report.push_error_at(
                        "DSL_MISSING_REQUIRED",
                        format!(
                            "Эффект {} в '{}.{}' требует 'target' и 'amount'",
                            entry.key, mech_id, action_id
                        ),
                        path_buf.clone(),
                        Some(entry.span.line),
                        Some(entry.span.column),
                        Some("Добавьте target = \"mechanic_id\" и amount = 5.0.".to_string()),
                    );
                }
            }
            "add_council" => {
                let target = get_string(params, "target");
                let has_influence = find_field(params, "influence").is_some();
                let has_loyalty = find_field(params, "loyalty").is_some();
                let influence = get_fixed(params, "influence");
                let loyalty = get_fixed(params, "loyalty");
                let values_ok = (!has_influence || influence.is_some())
                    && (!has_loyalty || loyalty.is_some());
                if let Some(target) = target
                    && (has_influence || has_loyalty)
                    && values_ok
                {
                    effects.push(DeclarativeEffect::AddCouncil {
                        target,
                        seat: get_string(params, "seat"),
                        influence: influence.unwrap_or(Fixed64::ZERO),
                        loyalty: loyalty.unwrap_or(Fixed64::ZERO),
                    });
                } else {
                    report.push_error_at(
                        "DSL_MISSING_REQUIRED",
                        format!(
                            "Эффект add_council в '{}.{}' требует 'target' и хотя бы одно из 'influence'/'loyalty'",
                            mech_id, action_id
                        ),
                        path_buf.clone(),
                        Some(entry.span.line),
                        Some(entry.span.column),
                        Some(
                            "Добавьте target = \"council\" и influence = 1.0 (или loyalty = 1.0)."
                                .to_string(),
                        ),
                    );
                }
            }
            "add_council_influence" | "add_council_loyalty" => {
                let target = get_string(params, "target");
                let amount = get_fixed(params, "amount")
                    .or_else(|| get_fixed(params, "delta"));
                if let (Some(target), Some(amount)) = (target, amount) {
                    let influence = if entry.key == "add_council_influence" {
                        amount
                    } else {
                        Fixed64::ZERO
                    };
                    let loyalty = if entry.key == "add_council_loyalty" {
                        amount
                    } else {
                        Fixed64::ZERO
                    };
                    effects.push(DeclarativeEffect::AddCouncil {
                        target,
                        seat: get_string(params, "seat"),
                        influence,
                        loyalty,
                    });
                } else {
                    report.push_error_at(
                        "DSL_MISSING_REQUIRED",
                        format!(
                            "Эффект {} в '{}.{}' требует 'target' и 'amount'",
                            entry.key, mech_id, action_id
                        ),
                        path_buf.clone(),
                        Some(entry.span.line),
                        Some(entry.span.column),
                        Some("Добавьте target = \"council\" и amount = 1.0.".to_string()),
                    );
                }
            }
            other => {
                report.push_error_at(
                    "DSL_UNKNOWN_EFFECT",
                    format!(
                        "Неизвестный эффект '{}' в '{}.{}'",
                        other, mech_id, action_id
                    ),
                    path_buf.clone(),
                    Some(entry.span.line),
                    Some(entry.span.column),
                    Some(
                        "Допустимы: add_treasury, add_mechanic_value, add_modifier, add_var, set_var, add_pool, add_situation, add_council, add_council_influence, add_council_loyalty."
                            .to_string(),
                    ),
                );
            }
        }
    }
}
