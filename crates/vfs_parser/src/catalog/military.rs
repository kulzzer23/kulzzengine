use super::defs::*;
use super::loader::{get_fixed, get_int, get_string};
use crate::diagnostics::DiagnosticReport;
use crate::dsl::{DslDecl, Span};
use core_sim::Fixed64;
use std::collections::BTreeMap;
use std::path::Path;

#[allow(clippy::too_many_arguments)]
pub(super) fn insert_layered_military_def<T>(
    map: &mut BTreeMap<String, (T, usize)>,
    id: String,
    def: T,
    layer_rank: usize,
    layer: &str,
    rel_path: &str,
    physical_path: &Path,
    span: Span,
    kind_label: &str,
    report: &mut DiagnosticReport,
) {
    if let Some((_, prev_rank)) = map.get(&id) {
        if layer_rank > *prev_rank {
            map.insert(id, (def, layer_rank));
        } else if layer_rank == *prev_rank {
            report.push_error_at(
                "DSL_DUPLICATE_ID",
                format!(
                    "Дублирующийся ID '{}' для {} внутри слоя '{}' ({})",
                    id, kind_label, layer, rel_path
                ),
                Some(physical_path.to_path_buf()),
                Some(span.line),
                Some(span.column),
                Some("Переименуйте сущность или удалите дубликат.".to_string()),
            );
        }
    } else {
        map.insert(id, (def, layer_rank));
    }
}

pub(super) fn parse_unit_decl(
    decl: &DslDecl,
    layer: &str,
    rel_path: &str,
    physical_path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Option<UnitDef> {
    let Some(id) = decl
        .id
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        report.push_error_at(
            "DSL_MISSING_ID",
            format!("unit без идентификатора ({})", rel_path),
            physical_path.map(|p| p.to_path_buf()),
            Some(decl.span.line),
            Some(decl.span.column),
            None,
        );
        return None;
    };
    let name_ru = get_string(&decl.fields, "name_ru").unwrap_or_else(|| id.clone());
    let category = get_string(&decl.fields, "category").unwrap_or_else(|| "frontline".to_string());
    if !matches!(category.as_str(), "frontline" | "flank" | "support") {
        report.push_error_at(
            "DSL_INVALID_VALUE",
            format!(
                "unit '{}': неизвестная category '{}' (ожидается frontline|flank|support)",
                id, category
            ),
            physical_path.map(|p| p.to_path_buf()),
            Some(decl.span.line),
            Some(decl.span.column),
            None,
        );
        return None;
    }
    let cost_treasury = get_fixed(&decl.fields, "cost_treasury").unwrap_or(Fixed64::from_int(10));
    let monthly_upkeep = get_fixed(&decl.fields, "monthly_upkeep").unwrap_or(Fixed64::ONE);
    let max_manpower = get_fixed(&decl.fields, "max_manpower").unwrap_or(Fixed64::from_int(1000));
    let attack = get_fixed(&decl.fields, "attack").unwrap_or(Fixed64::from_int(10));
    let defense = get_fixed(&decl.fields, "defense").unwrap_or(Fixed64::from_int(5));
    let morale_damage = get_fixed(&decl.fields, "morale_damage").unwrap_or(Fixed64::from_int(2));
    let max_morale = get_fixed(&decl.fields, "max_morale").unwrap_or(Fixed64::from_int(10));
    let speed = get_fixed(&decl.fields, "speed").unwrap_or(Fixed64::ONE);
    let supply_weight = get_fixed(&decl.fields, "supply_weight").unwrap_or(Fixed64::from_int(2));
    let siege_power = get_fixed(&decl.fields, "siege_power").unwrap_or(Fixed64::ONE);
    if max_manpower <= Fixed64::ZERO || max_morale <= Fixed64::ZERO || speed <= Fixed64::ZERO {
        report.push_error_at(
            "DSL_INVALID_VALUE",
            format!(
                "unit '{}': max_manpower, max_morale и speed должны быть > 0",
                id
            ),
            physical_path.map(|p| p.to_path_buf()),
            Some(decl.span.line),
            Some(decl.span.column),
            None,
        );
        return None;
    }
    Some(UnitDef {
        id,
        source_layer: layer.to_string(),
        source_path: rel_path.to_string(),
        span: decl.span,
        name_ru,
        category,
        cost_treasury,
        monthly_upkeep,
        max_manpower,
        attack,
        defense,
        morale_damage,
        max_morale,
        speed,
        supply_weight,
        siege_power,
    })
}

pub(super) fn parse_tactic_decl(
    decl: &DslDecl,
    layer: &str,
    rel_path: &str,
    physical_path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Option<TacticDef> {
    let Some(id) = decl
        .id
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        report.push_error_at(
            "DSL_MISSING_ID",
            format!("tactic без идентификатора ({})", rel_path),
            physical_path.map(|p| p.to_path_buf()),
            Some(decl.span.line),
            Some(decl.span.column),
            None,
        );
        return None;
    };
    let name_ru = get_string(&decl.fields, "name_ru").unwrap_or_else(|| id.clone());
    let phase = get_string(&decl.fields, "phase").unwrap_or_else(|| "skirmish".to_string());
    if !matches!(phase.as_str(), "skirmish" | "shock" | "pursuit") {
        report.push_error_at(
            "DSL_INVALID_VALUE",
            format!(
                "tactic '{}': неизвестная phase '{}' (ожидается skirmish|shock|pursuit)",
                id, phase
            ),
            physical_path.map(|p| p.to_path_buf()),
            Some(decl.span.line),
            Some(decl.span.column),
            None,
        );
        return None;
    }
    let attack_mult = get_fixed(&decl.fields, "attack_mult").unwrap_or(Fixed64::ONE);
    let defense_mult = get_fixed(&decl.fields, "defense_mult").unwrap_or(Fixed64::ONE);
    let morale_mult = get_fixed(&decl.fields, "morale_mult").unwrap_or(Fixed64::ONE);
    Some(TacticDef {
        id,
        source_layer: layer.to_string(),
        source_path: rel_path.to_string(),
        span: decl.span,
        name_ru,
        phase,
        attack_mult,
        defense_mult,
        morale_mult,
    })
}

pub(super) fn parse_fort_decl(
    decl: &DslDecl,
    layer: &str,
    rel_path: &str,
    physical_path: Option<&Path>,
    report: &mut DiagnosticReport,
) -> Option<FortDef> {
    let Some(id) = decl
        .id
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        report.push_error_at(
            "DSL_MISSING_ID",
            format!("fort без идентификатора ({})", rel_path),
            physical_path.map(|p| p.to_path_buf()),
            Some(decl.span.line),
            Some(decl.span.column),
            None,
        );
        return None;
    };
    let owner_tag = get_string(&decl.fields, "owner");
    let province_id = get_int(&decl.fields, "province_id").and_then(|v| u16::try_from(v).ok());
    let fort_level = get_int(&decl.fields, "fort_level")
        .unwrap_or(1)
        .clamp(1, 10) as u16;
    if owner_tag.is_none() && province_id.is_none() {
        report.push_error_at(
            "DSL_MISSING_FIELD",
            format!("fort '{}': требуется поле owner или province_id", id),
            physical_path.map(|p| p.to_path_buf()),
            Some(decl.span.line),
            Some(decl.span.column),
            None,
        );
        return None;
    }
    Some(FortDef {
        id,
        source_layer: layer.to_string(),
        source_path: rel_path.to_string(),
        span: decl.span,
        owner_tag,
        province_id,
        fort_level,
    })
}
