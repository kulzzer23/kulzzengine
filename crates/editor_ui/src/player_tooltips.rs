//! Богатые тултипы в стиле Paradox с разделителями, семантикой +/- и расшифровкой источников.

use crate::player_state::{
    format_compact_pop, format_fixed_2, format_signed_2, format_signed_percent,
};
use crate::player_theme::{
    PlayerThemeTextures, display_font, draw_divider_diamond, palette, ui_font,
};
use crate::types::{
    PlayerAlertSnapshot, PlayerCountrySnapshot, PlayerGaugeSnapshot, PlayerGoodSnapshot,
};
use egui::{Color32, CornerRadius, Response, RichText, Stroke, Ui};

fn paradox_tooltip_frame(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    body: impl FnOnce(&mut Ui),
) {
    egui::Frame::new()
        .fill(palette::SLATE_DEEP)
        .stroke(Stroke::new(1.0, palette::BRASS_MID))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(220.0);
            ui.set_max_width(320.0);
            ui.label(
                RichText::new(title)
                    .font(display_font(14.5))
                    .color(palette::IVORY),
            );
            if let Some(sub) = subtitle {
                ui.label(
                    RichText::new(sub)
                        .font(ui_font(11.5))
                        .color(palette::BRONZE_TEXT),
                );
            }
            let (div_rect, _) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 10.0), egui::Sense::hover());
            draw_divider_diamond(
                ui.painter(),
                div_rect.left(),
                div_rect.right(),
                div_rect.center().y,
            );
            body(ui);
        });
}

fn kv_row(ui: &mut Ui, label: &str, val: &str, val_color: Color32) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(ui_font(12.0))
                .color(palette::BRONZE_TEXT),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(val).font(ui_font(12.0)).color(val_color));
        });
    });
}

pub fn attach_treasury_tooltip(
    response: Response,
    country: &PlayerCountrySnapshot,
    _textures: &PlayerThemeTextures,
) -> Response {
    response.on_hover_ui(|ui| {
        paradox_tooltip_frame(
            ui,
            "Казна державы",
            Some(&country.name_ru),
            |ui| {
                kv_row(
                    ui,
                    "Текущий запас",
                    &format_fixed_2(country.treasury_raw),
                    palette::BRASS_BRIGHT,
                );
                kv_row(
                    ui,
                    "Налоги (прогноз/мес)",
                    &format_signed_2(country.monthly_tax_income_raw),
                    palette::EMERALD,
                );
                kv_row(
                    ui,
                    "Содержание зданий/мес",
                    &format_signed_2(-country.monthly_upkeep_raw),
                    if country.monthly_upkeep_raw > 0 {
                        palette::RUBY
                    } else {
                        palette::BRONZE_TEXT
                    },
                );
                ui.add_space(3.0);
                let net_c = if country.net_treasury_delta_raw > 0 {
                    palette::EMERALD
                } else if country.net_treasury_delta_raw < 0 {
                    palette::RUBY
                } else {
                    palette::IVORY
                };
                kv_row(
                    ui,
                    "Чистый баланс/мес",
                    &format_signed_2(country.net_treasury_delta_raw),
                    net_c,
                );
                kv_row(
                    ui,
                    "Ставка налога",
                    &format!("{}%", (country.tax_rate_raw * 100) / 10_000),
                    palette::IVORY,
                );
            },
        );
    })
}

pub fn attach_pop_tooltip(response: Response, country: &PlayerCountrySnapshot) -> Response {
    response.on_hover_ui(|ui| {
        paradox_tooltip_frame(
            ui,
            "Население державы",
            Some(&format!("Провинций: {}", country.province_count)),
            |ui| {
                kv_row(
                    ui,
                    "Всего жителей",
                    &format!("{}", country.total_population),
                    palette::IVORY,
                );
                kv_row(
                    ui,
                    "Кратко",
                    &format_compact_pop(country.total_population),
                    palette::BRONZE_TEXT,
                );
                kv_row(
                    ui,
                    "Модификатор роста",
                    &format_signed_percent(country.modifiers.pop_growth_mult_raw),
                    if country.modifiers.pop_growth_mult_raw >= 0 {
                        palette::EMERALD
                    } else {
                        palette::RUBY
                    },
                );
            },
        );
    })
}

pub fn attach_good_tooltip(response: Response, g: &PlayerGoodSnapshot) -> Response {
    response.on_hover_ui(|ui| {
        paradox_tooltip_frame(
            ui,
            &g.name_ru,
            Some(&format!(
                "Категория: {} • Баз. цена: {}",
                g.category,
                format_fixed_2(g.base_price_raw)
            )),
            |ui| {
                kv_row(
                    ui,
                    "На складе",
                    &format_fixed_2(g.amount_raw),
                    palette::BRASS_BRIGHT,
                );
                ui.add_space(3.0);
                kv_row(
                    ui,
                    "+ Добыча (RGO)",
                    &format_signed_2(g.from_rgo_raw),
                    palette::EMERALD,
                );
                kv_row(
                    ui,
                    "+ Производство зданий",
                    &format_signed_2(g.from_buildings_raw),
                    palette::EMERALD,
                );
                kv_row(
                    ui,
                    "− Расход зданий",
                    &format_signed_2(-g.to_buildings_raw),
                    if g.to_buildings_raw > 0 {
                        palette::RUBY
                    } else {
                        palette::BRONZE_TEXT
                    },
                );
                kv_row(
                    ui,
                    "− Потребление Попов",
                    &format_signed_2(-g.to_pops_raw),
                    if g.to_pops_raw > 0 {
                        palette::RUBY
                    } else {
                        palette::BRONZE_TEXT
                    },
                );
                ui.add_space(3.0);
                let net_c = if g.net_delta_raw > 0 {
                    palette::EMERALD
                } else if g.net_delta_raw < 0 {
                    palette::RUBY
                } else {
                    palette::IVORY
                };
                kv_row(
                    ui,
                    "Итого баланс/мес",
                    &format_signed_2(g.net_delta_raw),
                    net_c,
                );
            },
        );
    })
}

pub fn attach_gauge_tooltip(response: Response, g: &PlayerGaugeSnapshot) -> Response {
    response.on_hover_ui(|ui| {
        paradox_tooltip_frame(ui, &g.name_ru, g.threshold_name.as_deref(), |ui| {
            kv_row(
                ui,
                "Значение",
                &format!(
                    "{} / {}",
                    format_fixed_2(g.value_raw),
                    format_fixed_2(g.max_raw)
                ),
                palette::IVORY,
            );
            kv_row(
                ui,
                "Базовый дрейф/мес",
                &format_signed_2(g.base_drift_raw),
                palette::BRONZE_TEXT,
            );
            let drift_c = if g.total_drift_raw > 0 {
                palette::EMERALD
            } else if g.total_drift_raw < 0 {
                palette::RUBY
            } else {
                palette::IVORY
            };
            kv_row(
                ui,
                "Итоговый дрейф/мес",
                &format_signed_2(g.total_drift_raw),
                drift_c,
            );
            if let Some(m) = &g.threshold_modifier_name {
                kv_row(ui, "Эффект порога", m, palette::AMBER);
            }
            if !g.thresholds.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Пороги шкалы:")
                        .font(ui_font(11.5))
                        .color(palette::BRASS_MID),
                );
                for t in &g.thresholds {
                    let c = if t.is_active {
                        palette::BRASS_BRIGHT
                    } else {
                        palette::BRONZE_TEXT
                    };
                    let prefix = if t.is_active { "▶ " } else { "  " };
                    let range = format!(
                        "{}..{}",
                        format_fixed_2(t.min_raw),
                        format_fixed_2(t.max_raw)
                    );
                    kv_row(ui, &format!("{prefix}{}", t.name_ru), &range, c);
                }
            }
        });
    })
}

pub fn attach_alert_tooltip(response: Response, alert: &PlayerAlertSnapshot) -> Response {
    response.on_hover_ui(|ui| {
        paradox_tooltip_frame(ui, &alert.title_ru, None, |ui| {
            ui.label(
                RichText::new(&alert.detail_ru)
                    .font(ui_font(12.0))
                    .color(palette::IVORY),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Кликните для перехода")
                    .font(ui_font(11.0))
                    .color(palette::BRASS_MID),
            );
        });
    })
}
