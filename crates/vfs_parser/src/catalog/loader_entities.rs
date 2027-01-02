use super::defs::*;
use super::loader::ResolvedEntry;
use crate::diagnostics::DiagnosticReport;
use crate::dsl::{DslDecl, DslValue};
use crate::schema::value_as_fixed;
use core_sim::Fixed64;
use std::collections::BTreeSet;
use std::path::Path;

use super::loader::{
    find_field, get_bool, get_color_rgb, get_fixed, get_fixed_map, get_int, get_string,
    get_string_list,
};
use super::loader_effects::parse_effect_container;

pub(super) fn parse_dynamic_var_decl(
    decl: &DslDecl,
    layer: &str,
    rel_path: &str,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Vec<DynamicVarDef> {
    let path_buf = path.map(Path::to_path_buf);
    let mut out = Vec::new();

    if decl.kind == "dynamic_var" {
        let Some(id) = decl.id.as_ref().filter(|s| !s.trim().is_empty()) else {
            report.push_error_at(
                "DSL_MISSING_ID",
                "Для dynamic_var требуется непустой строковый id",
                path_buf,
                Some(decl.span.line),
                Some(decl.span.column),
                Some("Используйте формат dynamic_var \"scrap\" { ... }.".to_string()),
            );
            return out;
        };
        let scope = get_string(&decl.fields, "scope").unwrap_or_else(|| "country".to_string());
        if scope != "country" && scope != "province" {
            report.push_error_at(
                "DSL_VALUE_OUT_OF_RANGE",
                format!(
                    "dynamic_var '{}': scope='{}' вне допустимых значений (country|province)",
                    id, scope
                ),
                path_buf,
                Some(decl.span.line),
                Some(decl.span.column),
                Some("Используйте scope = \"country\" или scope = \"province\".".to_string()),
            );
            return out;
        }
        let default_value = get_fixed(&decl.fields, "default_value")
            .or_else(|| get_fixed(&decl.fields, "default"))
            .or_else(|| get_fixed(&decl.fields, "initial"))
            .unwrap_or(Fixed64::ZERO);
        out.push(DynamicVarDef {
            id: id.clone(),
            name_ru: get_string(&decl.fields, "name_ru").unwrap_or_else(|| id.clone()),
            scope,
            default_value,
            source_layer: layer.to_string(),
            source_path: rel_path.to_string(),
            span: decl.span,
        });
        return out;
    }

    for field in &decl.fields {
        if field.key.trim().is_empty() {
            continue;
        }
        let (scope, default_value) = match &field.value {
            DslValue::Block(entries) => {
                let scope = get_string(entries, "scope").unwrap_or_else(|| "country".to_string());
                let default_value = get_fixed(entries, "default_value")
                    .or_else(|| get_fixed(entries, "default"))
                    .or_else(|| get_fixed(entries, "initial"))
                    .unwrap_or(Fixed64::ZERO);
                (scope, default_value)
            }
            DslValue::Fixed(v) => ("country".to_string(), *v),
            DslValue::Int(_) => match value_as_fixed(&field.value) {
                Ok(v) => ("country".to_string(), v),
                Err(reason) => {
                    report.push_error_at(
                        "DSL_TYPE_MISMATCH",
                        format!(
                            "dynamic_vars '{}': {} (получено: {})",
                            field.key,
                            reason,
                            field.value.type_name_ru()
                        ),
                        path_buf.clone(),
                        Some(field.span.line),
                        Some(field.span.column),
                        Some("Используйте { scope = \"country\", default = 0.0 }.".to_string()),
                    );
                    continue;
                }
            },
            _ => {
                report.push_error_at(
                    "DSL_TYPE_MISMATCH",
                    format!(
                        "dynamic_vars '{}': ожидалось число или блок {{ scope, default }}",
                        field.key
                    ),
                    path_buf.clone(),
                    Some(field.span.line),
                    Some(field.span.column),
                    Some("Используйте scrap = { scope = \"country\", default = 0.0 }.".to_string()),
                );
                continue;
            }
        };
        if scope != "country" && scope != "province" {
            report.push_error_at(
                "DSL_VALUE_OUT_OF_RANGE",
                format!(
                    "dynamic_vars '{}': scope='{}' вне допустимых значений (country|province)",
                    field.key, scope
                ),
                path_buf.clone(),
                Some(field.span.line),
                Some(field.span.column),
                Some("Используйте scope = \"country\" или scope = \"province\".".to_string()),
            );
            continue;
        }
        out.push(DynamicVarDef {
            id: field.key.clone(),
            name_ru: match &field.value {
                DslValue::Block(entries) => {
                    get_string(entries, "name_ru").unwrap_or_else(|| field.key.clone())
                }
                _ => field.key.clone(),
            },
            scope,
            default_value,
            source_layer: layer.to_string(),
            source_path: rel_path.to_string(),
            span: field.span,
        });
    }
    out
}

pub(super) fn build_event(
    decl: &DslDecl,
    layer: &str,
    rel_path: &str,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Option<EventDef> {
    let path_buf = path.map(Path::to_path_buf);
    let Some(id) = decl.id.as_ref().filter(|s| !s.trim().is_empty()) else {
        report.push_error_at(
            "DSL_MISSING_ID",
            "Для event требуется непустой строковый id",
            path_buf,
            Some(decl.span.line),
            Some(decl.span.column),
            Some("Используйте формат event \"my_event\" { ... }.".to_string()),
        );
        return None;
    };
    let title_ru = match get_string(&decl.fields, "title_ru") {
        Some(v) => v,
        None => {
            report.push_error_at(
                "DSL_MISSING_REQUIRED",
                format!("Событие '{}' требует строковое поле title_ru", id),
                path_buf.clone(),
                Some(decl.span.line),
                Some(decl.span.column),
                Some("Добавьте title_ru = \"Заголовок\".".to_string()),
            );
            return None;
        }
    };
    let desc_ru = match get_string(&decl.fields, "desc_ru") {
        Some(v) => v,
        None => {
            report.push_error_at(
                "DSL_MISSING_REQUIRED",
                format!("Событие '{}' требует строковое поле desc_ru", id),
                path_buf.clone(),
                Some(decl.span.line),
                Some(decl.span.column),
                Some("Добавьте desc_ru = \"Описание\".".to_string()),
            );
            return None;
        }
    };

    let mut options = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for field in &decl.fields {
        if field.key != "option" && field.key != "options" {
            continue;
        }
        let DslValue::NamedBlock {
            id: opt_id,
            fields: opt_fields,
        } = &field.value
        else {
            report.push_error_at(
                "DSL_TYPE_MISMATCH",
                format!(
                    "Событие '{}': option должен быть именованным блоком option \"<id>\" {{ ... }}",
                    id
                ),
                path_buf.clone(),
                Some(field.span.line),
                Some(field.span.column),
                Some(
                    "Используйте option \"accept\" { label_ru = \"...\" effect = { ... } }."
                        .to_string(),
                ),
            );
            continue;
        };
        if opt_id.trim().is_empty() || !seen.insert(opt_id.clone()) {
            report.push_error_at(
                "DSL_DUPLICATE_ID",
                format!(
                    "Событие '{}': пустой или дублирующийся id варианта '{}'",
                    id, opt_id
                ),
                path_buf.clone(),
                Some(field.span.line),
                Some(field.span.column),
                Some("Задайте уникальный id варианта события.".to_string()),
            );
            continue;
        }
        let label_ru = match get_string(opt_fields, "label_ru") {
            Some(v) => v,
            None => {
                report.push_error_at(
                    "DSL_MISSING_REQUIRED",
                    format!(
                        "Вариант '{}' события '{}' требует строковое поле label_ru",
                        opt_id, id
                    ),
                    path_buf.clone(),
                    Some(field.span.line),
                    Some(field.span.column),
                    Some("Добавьте label_ru = \"Принять\".".to_string()),
                );
                continue;
            }
        };
        let mut effects = Vec::new();
        for key in ["effect", "effects"] {
            if let Some(ef) = find_field(opt_fields, key) {
                parse_effect_container(
                    &ef.value,
                    ef.span,
                    &mut effects,
                    id,
                    opt_id,
                    &path_buf,
                    report,
                );
            }
        }
        options.push(EventOptionDef {
            id: opt_id.clone(),
            label_ru,
            effects,
        });
    }

    Some(EventDef {
        id: id.clone(),
        source_layer: layer.to_string(),
        source_path: rel_path.to_string(),
        span: decl.span,
        title_ru,
        desc_ru,
        options,
    })
}

pub(super) fn build_defines(
    item: &ResolvedEntry,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Option<DefinesDef> {
    let f = &item.decl.fields;
    let days_per_month = get_int(f, "days_per_month")?;
    let default_tax_rate = get_fixed(f, "default_tax_rate")?;
    let max_tax_rate = get_fixed(f, "max_tax_rate")?;
    let starting_treasury = get_fixed(f, "starting_treasury")?;

    if default_tax_rate.raw() > max_tax_rate.raw() {
        report.push_error_at(
            "DSL_VALUE_OUT_OF_RANGE",
            "defines.default_tax_rate не может превышать max_tax_rate",
            path.map(Path::to_path_buf),
            Some(item.decl.span.line),
            Some(item.decl.span.column),
            Some("Уменьшите default_tax_rate или увеличьте max_tax_rate.".to_string()),
        );
    }

    Some(DefinesDef {
        id: "defines".to_string(),
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        days_per_month,
        default_tax_rate,
        max_tax_rate,
        starting_treasury,
    })
}

pub(super) fn build_country(
    id: String,
    item: &ResolvedEntry,
    _path: Option<&Path>,
    _report: &mut DiagnosticReport,
) -> Option<CountryDef> {
    let f = &item.decl.fields;
    let map_owner_id_i64 = get_int(f, "map_owner_id")?;
    let map_owner_id = u16::try_from(map_owner_id_i64).ok()?;
    let name_ru = get_string(f, "name_ru")?;
    let color = get_color_rgb(f, "color")?;
    let starting_treasury = get_fixed(f, "starting_treasury")?;
    let tax_rate = get_fixed(f, "tax_rate")?;

    Some(CountryDef {
        id,
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        map_owner_id,
        name_ru,
        color,
        starting_treasury,
        tax_rate,
    })
}

pub(super) fn build_good(
    id: String,
    item: &ResolvedEntry,
    _path: Option<&Path>,
    _report: &mut DiagnosticReport,
) -> Option<GoodDef> {
    let f = &item.decl.fields;
    Some(GoodDef {
        id,
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        name_ru: get_string(f, "name_ru")?,
        category: get_string(f, "category")?,
        base_price: get_fixed(f, "base_price")?,
        depletable: get_bool(f, "depletable").unwrap_or(false),
    })
}

pub(super) fn build_pop_type(
    id: String,
    item: &ResolvedEntry,
    _path: Option<&Path>,
    _report: &mut DiagnosticReport,
) -> Option<PopTypeDef> {
    let f = &item.decl.fields;
    Some(PopTypeDef {
        id,
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        name_ru: get_string(f, "name_ru")?,
        strata: get_string(f, "strata")?,
        color: get_color_rgb(f, "color")?,
        political_weight: get_fixed(f, "political_weight")?,
        literacy_base: get_fixed(f, "literacy_base")?,
        tax_efficiency: get_fixed(f, "tax_efficiency")?,
        needs: get_fixed_map(f, "needs"),
        can_promote_to: get_string_list(f, "can_promote_to"),
        modifier_when_happy: get_string(f, "modifier_when_happy"),
    })
}

pub(super) fn build_modifier(
    id: String,
    item: &ResolvedEntry,
    _path: Option<&Path>,
    _report: &mut DiagnosticReport,
) -> Option<ModifierDef> {
    let f = &item.decl.fields;
    Some(ModifierDef {
        id,
        source_layer: item.layer.clone(),
        source_path: item.rel_path.clone(),
        span: item.decl.span,
        name_ru: get_string(f, "name_ru")?,
        effects: get_fixed_map(f, "effects"),
    })
}
pub(super) fn build_building(
    id: String,
    entry: &ResolvedEntry,
    path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Option<BuildingDef> {
    let fields = &entry.decl.fields;
    let path_buf = path.map(Path::to_path_buf);
    let name_ru = get_string(fields, "name_ru").unwrap_or_else(|| id.clone());
    let category = get_string(fields, "category").unwrap_or_else(|| "extraction".to_string());
    let build_cost_treasury =
        get_fixed(fields, "build_cost_treasury").unwrap_or(Fixed64::from_int(20));
    let build_cost_goods = get_fixed_map(fields, "build_cost_goods");
    let inputs = get_fixed_map(fields, "inputs");
    let outputs = get_fixed_map(fields, "outputs");
    let upkeep_treasury = get_fixed(fields, "upkeep_treasury").unwrap_or(Fixed64::ZERO);
    let max_level = get_int(fields, "max_level").unwrap_or(5);

    if build_cost_treasury.raw() < 0 {
        report.push_error_at(
            "DSL_VALUE_RANGE",
            format!(
                "building '{}': build_cost_treasury не может быть отрицательным",
                id
            ),
            path_buf.clone(),
            Some(entry.decl.span.line),
            Some(entry.decl.span.column),
            None,
        );
    }
    if upkeep_treasury.raw() < 0 {
        report.push_error_at(
            "DSL_VALUE_RANGE",
            format!(
                "building '{}': upkeep_treasury не может быть отрицательным",
                id
            ),
            path_buf.clone(),
            Some(entry.decl.span.line),
            Some(entry.decl.span.column),
            None,
        );
    }
    if !(1..=50).contains(&max_level) {
        report.push_error_at(
            "DSL_VALUE_RANGE",
            format!(
                "building '{}': max_level={} вне диапазона 1..=50",
                id, max_level
            ),
            path_buf,
            Some(entry.decl.span.line),
            Some(entry.decl.span.column),
            None,
        );
    }

    Some(BuildingDef {
        id,
        source_layer: entry.layer.clone(),
        source_path: entry.rel_path.clone(),
        span: entry.decl.span,
        name_ru,
        category,
        build_cost_treasury: Fixed64::from_raw(build_cost_treasury.raw().max(0)),
        build_cost_goods,
        inputs,
        outputs,
        upkeep_treasury: Fixed64::from_raw(upkeep_treasury.raw().max(0)),
        max_level: max_level.clamp(1, 50),
    })
}
