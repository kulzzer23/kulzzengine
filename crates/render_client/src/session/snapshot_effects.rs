use core_sim::Fixed64;
use vfs_parser::{CompiledCatalog, MechanicArchetype};

pub(super) fn terrain_label_ru(t: &str) -> &str {
    match t {
        "sea" => "море",
        "plains" => "равнины",
        "hills" => "холмы",
        "mountains" => "горы",
        "swamp" => "болота",
        other => other,
    }
}

pub(super) fn good_icon_path(id: &str, category: &str) -> String {
    let low_id = id.to_ascii_lowercase();
    let low_cat = category.to_ascii_lowercase();
    if low_id.contains("food")
        || low_id.contains("grain")
        || low_id.contains("wheat")
        || low_cat.contains("food")
    {
        "gfx/ui/icons/good_food.png"
    } else if low_id.contains("material")
        || low_id.contains("wood")
        || low_id.contains("log")
        || low_cat.contains("raw")
    {
        "gfx/ui/icons/good_materials.png"
    } else if low_id.contains("ore") || low_id.contains("iron") || low_id.contains("coal") {
        "gfx/ui/icons/good_ore.png"
    } else if low_id.contains("tool") || low_cat.contains("ind") || low_cat.contains("manuf") {
        "gfx/ui/icons/good_tools.png"
    } else if low_id.contains("cloth") {
        "gfx/ui/icons/good_cloth.png"
    } else if low_id.contains("mil") || low_id.contains("weapon") {
        "gfx/ui/icons/good_military.png"
    } else {
        "gfx/ui/icons/good_anvil.png"
    }
    .to_string()
}

/// Формирует строки эффектов уже скомпилированного правила (`EffectRule`).
///
/// Используется для вариантов событий, где доступны только числовые правила симуляции.
pub(super) fn effect_rule_lines(
    catalog: &CompiledCatalog,
    _rules: &core_sim::SimRules,
    effects: &[core_sim::EffectRule],
) -> Vec<game_ui::UiEffectLine> {
    let mut out = Vec::with_capacity(effects.len());
    for eff in effects {
        // Один эффект может дать несколько строк (совет меняет и влияние, и лояльность),
        // поэтому сначала собираем строки, потом дописываем их в результат.
        let mut lines: Vec<(String, Option<bool>)> = Vec::new();
        match *eff {
            core_sim::EffectRule::AddTreasury { amount } => {
                let r = amount.raw();
                lines.push((
                    format!("Казна: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            core_sim::EffectRule::AddMechanicValue { target, delta } => {
                let label = catalog
                    .mechanics
                    .get(target.0 as usize)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or("механика");
                let r = delta.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            core_sim::EffectRule::AddModifier {
                modifier,
                duration_days,
            } => {
                let mr = catalog
                    .modifiers
                    .get(modifier.0 as usize)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or("модификатор");
                lines.push((
                    format!("Модификатор «{mr}» на {} дн.", duration_days.abs()),
                    Some(true),
                ));
            }
            core_sim::EffectRule::AddVar { var_id, delta } => {
                let label = catalog
                    .dynamic_vars
                    .get(var_id.0 as usize)
                    .map(|v| v.name_ru.as_str())
                    .unwrap_or("переменная");
                let r = delta.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            core_sim::EffectRule::SetVar { var_id, value } => {
                let label = catalog
                    .dynamic_vars
                    .get(var_id.0 as usize)
                    .map(|v| v.name_ru.as_str())
                    .unwrap_or("переменная");
                lines.push((
                    format!("{label} = {}", game_ui::format_clean(value.raw())),
                    Some(true),
                ));
            }
            core_sim::EffectRule::AddPool { target, delta } => {
                let label = catalog
                    .mechanics
                    .get(target.0 as usize)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or("резерв");
                let r = delta.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            core_sim::EffectRule::AddSituation { target, delta } => {
                let label = catalog
                    .mechanics
                    .get(target.0 as usize)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or("кризис");
                let r = delta.raw();
                // Рост кризиса — ухудшение, снижение — улучшение.
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r <= 0),
                ));
            }
            core_sim::EffectRule::AddCouncil {
                target,
                seat_idx,
                influence_delta,
                loyalty_delta,
            } => {
                let label = catalog
                    .mechanics
                    .get(target.0 as usize)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or("совет");
                let seat_txt = if seat_idx == core_sim::ALL_COUNCIL_SEATS {
                    "все места".to_string()
                } else {
                    catalog
                        .mechanics
                        .get(target.0 as usize)
                        .and_then(|m| match &m.archetype {
                            MechanicArchetype::Council { seats, .. } => {
                                seats.get(seat_idx as usize).map(|s| s.name_ru.clone())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| format!("место #{}", seat_idx))
                };
                if influence_delta.raw() != 0 {
                    // Влияние — нейтральный сдвиг: янтарный, без оценки «хорошо/плохо».
                    lines.push((
                        format!(
                            "{label} · {seat_txt}: влияние {}",
                            game_ui::format_signed_clean(influence_delta.raw())
                        ),
                        None,
                    ));
                }
                if loyalty_delta.raw() != 0 {
                    let r = loyalty_delta.raw();
                    lines.push((
                        format!(
                            "{label} · {seat_txt}: лояльность {}",
                            game_ui::format_signed_clean(r)
                        ),
                        Some(r >= 0),
                    ));
                }
                if lines.is_empty() {
                    lines.push((format!("{label} · {seat_txt}: без изменений"), None));
                }
            }
        }
        for (text_ru, positive) in lines {
            out.push(game_ui::UiEffectLine { text_ru, positive });
        }
    }
    out
}

/// Локализованное имя механики по её id (`name_ru` из каталога, иначе сам id).
pub(super) fn mechanic_label_ru(catalog: &CompiledCatalog, id: &str) -> String {
    catalog
        .mechanics
        .iter()
        .find(|m| m.id == id)
        .map(|m| m.name_ru.clone())
        .unwrap_or_else(|| id.to_string())
}

/// Локализованное имя динамической переменной (`name_ru`, иначе id).
pub(super) fn dynamic_var_label_ru(catalog: &CompiledCatalog, id: &str) -> String {
    catalog
        .dynamic_vars
        .iter()
        .find(|v| v.id == id)
        .map(|v| v.name_ru.clone())
        .unwrap_or_else(|| id.to_string())
}

/// Локализованное имя места совета внутри указанного совета (`name_ru`, иначе id).
pub(super) fn council_seat_label_ru(
    catalog: &CompiledCatalog,
    council_id: &str,
    seat_id: &str,
) -> String {
    catalog
        .mechanics
        .iter()
        .find(|m| m.id == council_id)
        .and_then(|m| match &m.archetype {
            MechanicArchetype::Council { seats, .. } => seats
                .iter()
                .find(|s| s.id == seat_id)
                .map(|s| s.name_ru.clone()),
            _ => None,
        })
        .unwrap_or_else(|| seat_id.to_string())
}

/// Формирует строки эффектов действия/события с локализованными именами.
///
/// Правила окраски: положительные изменения — зелёные, отрицательные — красные;
/// для `Situation` рост кризиса считается плохим (красный), снижение — хорошим (зелёный).
pub(super) fn declarative_effect_lines(
    catalog: &CompiledCatalog,
    effects: &[vfs_parser::DeclarativeEffect],
) -> Vec<game_ui::UiEffectLine> {
    let mut out = Vec::with_capacity(effects.len());
    for eff in effects {
        // Один эффект может дать несколько строк (совет меняет и влияние, и лояльность).
        let mut lines: Vec<(String, Option<bool>)> = Vec::new();
        match eff {
            vfs_parser::DeclarativeEffect::AddTreasury { amount } => {
                let r = amount.raw();
                lines.push((
                    format!("Казна: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            vfs_parser::DeclarativeEffect::AddMechanicValue { target, amount } => {
                let label = mechanic_label_ru(catalog, target);
                let r = amount.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            vfs_parser::DeclarativeEffect::AddModifier { modifier, days } => {
                let mr = catalog
                    .modifiers
                    .iter()
                    .find(|m| m.id == *modifier)
                    .map(|m| m.name_ru.as_str())
                    .unwrap_or(modifier.as_str());
                lines.push((
                    format!("Модификатор «{mr}» на {} дн.", days.abs()),
                    Some(true),
                ));
            }
            vfs_parser::DeclarativeEffect::AddVar { var, amount } => {
                let label = dynamic_var_label_ru(catalog, var);
                let r = amount.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            vfs_parser::DeclarativeEffect::SetVar { var, value } => {
                let label = dynamic_var_label_ru(catalog, var);
                lines.push((
                    format!("{label} = {}", game_ui::format_clean(value.raw())),
                    Some(true),
                ));
            }
            vfs_parser::DeclarativeEffect::AddPool { target, amount } => {
                let label = mechanic_label_ru(catalog, target);
                let r = amount.raw();
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r >= 0),
                ));
            }
            vfs_parser::DeclarativeEffect::AddSituation { target, amount } => {
                let label = mechanic_label_ru(catalog, target);
                let r = amount.raw();
                // Для кризиса рост значения — ухудшение, снижение — улучшение.
                lines.push((
                    format!("{label}: {}", game_ui::format_signed_clean(r)),
                    Some(r <= 0),
                ));
            }
            vfs_parser::DeclarativeEffect::AddCouncil {
                target,
                seat,
                influence,
                loyalty,
            } => {
                let label = mechanic_label_ru(catalog, target);
                let seat_txt = seat
                    .as_deref()
                    .map(|s| council_seat_label_ru(catalog, target, s))
                    .unwrap_or_else(|| "все места".to_string());
                if influence.raw() != 0 {
                    // Влияние — нейтральный сдвиг: янтарный, без оценки «хорошо/плохо».
                    lines.push((
                        format!(
                            "{label} · {seat_txt}: влияние {}",
                            game_ui::format_signed_clean(influence.raw())
                        ),
                        None,
                    ));
                }
                if loyalty.raw() != 0 {
                    let r = loyalty.raw();
                    lines.push((
                        format!(
                            "{label} · {seat_txt}: лояльность {}",
                            game_ui::format_signed_clean(r)
                        ),
                        Some(r >= 0),
                    ));
                }
                if lines.is_empty() {
                    lines.push((format!("{label} · {seat_txt}: без изменений"), None));
                }
            }
        }
        for (text_ru, positive) in lines {
            out.push(game_ui::UiEffectLine { text_ru, positive });
        }
    }
    out
}

pub(super) fn modifier_effects_list_plain(
    effects: &std::collections::BTreeMap<String, Fixed64>,
) -> Vec<(String, i64)> {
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
