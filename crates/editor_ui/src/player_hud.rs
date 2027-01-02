//! Полноценный игровой интерфейс («Режим игрока», `F10`) в стиле Grand Strategy (CK3 / EU5 / Vic3).

use crate::player_icons::{
    PlayerIconKind, draw_biome_banner, draw_close_x, draw_coat_of_arms, draw_icon,
    draw_icon_with_assets, draw_trend_arrow,
};
use crate::player_state::{
    PlayerHudState, format_compact_pop, format_fixed_2, format_game_date, format_signed_2,
    format_signed_percent,
};
use crate::player_theme::{
    PlayerThemeTextures, display_font, draw_3slice_horizontal, draw_beveled_badge,
    draw_brass_button, draw_brass_tax_slider, draw_divider_ornate, draw_gauge_bar,
    draw_ornate_header, draw_paradox_panel, draw_paradox_panel_styled, draw_text_shadowed,
    mono_font, palette, ui_font,
};
use crate::player_tooltips::{
    attach_alert_tooltip, attach_gauge_tooltip, attach_good_tooltip, attach_pop_tooltip,
    attach_treasury_tooltip,
};
use crate::types::{
    EditorActions, EditorFrameData, EditorOutput, PlayerActionSnapshot, PlayerAlertSeverity,
    PlayerDrawerTab, ProvinceSnapshot, UiMode, terrain_ru,
};
use egui::{
    Align2, Area, Color32, CornerRadius, Id, Order, Pos2, Rect, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};

/// Отрисовывает весь игровой HUD поверх 100% 3D-вьюпорта карты.
pub fn draw_player_hud(
    ctx: &egui::Context,
    state: &mut PlayerHudState,
    data: &EditorFrameData<'_>,
    ui_mode: &mut UiMode,
) -> EditorOutput {
    let mut actions = EditorActions::default();
    let screen = ctx.content_rect();
    let textures = PlayerThemeTextures::get_or_init(ctx);
    let country = data.player_country;

    // 1. Топ-бар державы и времени (высота 58px для крупных 32px иконок).
    let top_bar_h = 58.0;
    Area::new(Id::unique("player_top_bar"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_min_size(Vec2::new(screen.width(), top_bar_h));
            ui.set_max_size(Vec2::new(screen.width(), top_bar_h));
            draw_top_bar(
                ui,
                screen,
                top_bar_h,
                &textures,
                state,
                data,
                ui_mode,
                &mut actions,
            );
        });

    // 2. Крупный выступающий медальон державы (`Order::Foreground` — гарантированно поверх топ-бара и рельса!).
    let shield_rect = Rect::from_min_size(
        Pos2::new(screen.left() + 8.0, screen.top() + 3.0),
        Vec2::new(82.0, 86.0),
    );
    Area::new(Id::unique("player_shield_overlay"))
        .order(Order::Foreground)
        .fixed_pos(shield_rect.min)
        .show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(shield_rect.size(), Sense::click());
            let med_center = shield_rect.center();
            ui.painter()
                .circle_filled(med_center, 36.0, palette::SLATE_DEEP);
            let coat_r = Rect::from_center_size(med_center, Vec2::new(42.0, 48.0));
            draw_coat_of_arms(ui.painter(), coat_r, country.country_id, country.color);

            if let Some(med_tex) = &textures.medallion_frame {
                ui.painter().image(
                    med_tex.id(),
                    shield_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                ui.painter()
                    .circle_stroke(med_center, 36.0, Stroke::new(2.5, palette::BRASS_MID));
            }
            if resp.hovered() {
                ui.painter().circle_stroke(
                    med_center,
                    38.5,
                    Stroke::new(1.5, palette::BRASS_BRIGHT),
                );
            }
            if resp
                .on_hover_text("Кликните, чтобы выбрать активную державу")
                .clicked()
            {
                state.country_picker_open = !state.country_picker_open;
            }
        });

    // 3. Поповер выбора активной державы.
    if state.country_picker_open {
        draw_country_picker_popover(ctx, screen, &textures, state, data, &mut actions);
    }

    // 4. Нависающая лента «ПАУЗА» на базе `ribbon_crest.png` (или `header_banner`) с тёмно-бордовым тинтом.
    if data.inspector.paused {
        let ribbon_w = 216.0;
        let ribbon_h = 38.0;
        let ribbon_pos = Pos2::new(
            screen.center().x - ribbon_w * 0.5,
            screen.top() + top_bar_h + 2.0,
        );
        Area::new(Id::unique("player_pause_ribbon"))
            .order(Order::Middle)
            .fixed_pos(ribbon_pos)
            .show(ctx, |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ribbon_w, ribbon_h), Sense::hover());
                let p = ui.painter();
                p.rect_filled(
                    rect.shrink(6.0),
                    CornerRadius::same(2),
                    palette::CRIMSON_RIBBON,
                );
                if let Some(ribbon) = &textures.ribbon_crest {
                    p.image(
                        ribbon.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::from_rgb(220, 165, 165),
                    );
                } else if let Some(banner) = &textures.header_banner {
                    draw_3slice_horizontal(
                        p,
                        rect,
                        banner,
                        0.18,
                        0.09,
                        Color32::from_rgb(215, 165, 165),
                    );
                } else {
                    p.rect_stroke(
                        rect,
                        CornerRadius::same(2),
                        Stroke::new(1.2, palette::BRASS_MID),
                        StrokeKind::Inside,
                    );
                }
                p.rect_filled(
                    Rect::from_center_size(rect.center(), Vec2::new(96.0, 20.0)),
                    CornerRadius::same(2),
                    Color32::from_black_alpha(120),
                );
                draw_text_shadowed(
                    p,
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "ПАУЗА",
                    display_font(15.0),
                    palette::BRASS_BRIGHT,
                );
            });
    }

    // 5. Плашка алертов справа от выступающего медальона.
    if !country.alerts.is_empty() {
        draw_alerts_strip(
            ctx,
            screen,
            top_bar_h,
            &textures,
            state,
            country,
            &mut actions,
        );
    }

    // 6. Левый вертикальный рельс вкладок (кнопки 48x48, иконки 38x38) + выезжающий фолиант по высоте контента.
    let rail_top = screen.top() + top_bar_h + 48.0;
    let rail_w = 56.0;
    draw_left_rail(
        ctx,
        Pos2::new(screen.left() + 8.0, rail_top),
        rail_w,
        &textures,
        state,
    );

    let drawer_w = if screen.width() < 1400.0 {
        392.0
    } else {
        424.0
    };
    let drawer_t = ctx.animate_value_with_time(
        Id::unique("player_drawer_slide_anim"),
        if state.active_tab.is_some() { 1.0 } else { 0.0 },
        0.16,
    );
    if drawer_t > 0.02
        && let Some(tab) = state.active_tab
    {
        let slide_offset = (1.0 - drawer_t) * -40.0;
        let drawer_pos = Pos2::new(screen.left() + 8.0 + rail_w + 8.0 + slide_offset, rail_top);
        let max_h = (screen.bottom() - rail_top - 12.0).max(260.0);
        let measured_h = ctx
            .data(|d| d.get_temp::<f32>(Id::unique(("folio_content_h", tab))))
            .map(|ch| (ch + 66.0).clamp(220.0, max_h))
            .unwrap_or_else(|| max_h.min(480.0));
        draw_folio_drawer(
            ctx,
            drawer_pos,
            Vec2::new(drawer_w, measured_h),
            tab,
            &textures,
            state,
            data,
            &mut actions,
        );
    }

    // 7. Правый компактный планировщик (`264px` — без обрезания названий).
    draw_outliner(ctx, screen, top_bar_h, &textures, state, data, &mut actions);

    // 8. Нижний правый пульт режимов карты и времени суток (`292px`).
    draw_bottom_right_map_controls(ctx, screen, &textures, data, &mut actions);

    // 9. Нижняя карточка выбранной провинции.
    if let Some(sel) = &data.inspector.selected {
        let prov_x = if state.active_tab.is_some() {
            screen.left() + 8.0 + rail_w + 8.0 + drawer_w + 10.0
        } else {
            screen.left() + 8.0 + rail_w + 8.0
        };
        let card_w = 356.0_f32.min((screen.width() - prov_x - 304.0).max(280.0));
        if prov_x + card_w < screen.right() - 16.0 {
            draw_province_card(
                ctx,
                screen,
                prov_x,
                card_w,
                sel,
                &textures,
                data,
                &mut actions,
            );
        }
    }

    EditorOutput {
        actions,
        viewport_rect: Some(screen),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_top_bar(
    ui: &mut Ui,
    screen: Rect,
    top_bar_h: f32,
    textures: &PlayerThemeTextures,
    state: &mut PlayerHudState,
    data: &EditorFrameData<'_>,
    ui_mode: &mut UiMode,
    actions: &mut EditorActions,
) {
    let bar_rect = Rect::from_min_size(screen.min, Vec2::new(screen.width(), top_bar_h));
    draw_paradox_panel(ui.painter(), bar_rect, textures, true);

    let country = data.player_country;
    let painter = ui.painter();

    // Название державы крупной антиквой с тенью справа от медальона.
    let name_x = bar_rect.left() + 98.0;
    draw_text_shadowed(
        painter,
        Pos2::new(name_x, bar_rect.top() + 18.0),
        Align2::LEFT_CENTER,
        &country.name_ru,
        display_font(17.0),
        palette::IVORY,
    );
    painter.text(
        Pos2::new(name_x, bar_rect.top() + 38.0),
        Align2::LEFT_CENTER,
        format!(
            "Пров.: {} • Налог {}%",
            country.province_count,
            (country.tax_rate_raw * 100) / 10_000
        ),
        ui_font(11.0),
        palette::BRONZE_TEXT,
    );

    let right_medallion_w = 342.0;
    let stats_start_x = name_x + 140.0;
    let stats_limit_x = bar_rect.right() - right_medallion_w - 8.0;
    let mut cur_x = stats_start_x;

    // Казна (иконка 32x32).
    let treasury_w = 128.0;
    if cur_x + treasury_w <= stats_limit_x {
        let r = Rect::from_min_size(
            Pos2::new(cur_x, bar_rect.top() + 8.0),
            Vec2::new(treasury_w, 42.0),
        );
        draw_beveled_badge(ui.painter(), r, palette::SLATE_CARD, palette::BRASS_DIM);
        draw_icon_with_assets(
            ui.painter(),
            Rect::from_min_size(Pos2::new(r.left() + 5.0, r.top() + 5.0), Vec2::splat(32.0)),
            PlayerIconKind::Treasury,
            palette::BRASS_BRIGHT,
            textures,
        );
        ui.painter().text(
            Pos2::new(r.left() + 41.0, r.top() + 14.0),
            Align2::LEFT_CENTER,
            format_fixed_2(country.treasury_raw),
            mono_font(13.0),
            palette::IVORY,
        );
        let net_col = if country.net_treasury_delta_raw > 0 {
            palette::EMERALD
        } else if country.net_treasury_delta_raw < 0 {
            palette::RUBY
        } else {
            palette::BRONZE_TEXT
        };
        ui.painter().text(
            Pos2::new(r.left() + 41.0, r.top() + 29.0),
            Align2::LEFT_CENTER,
            format!("{}/м", format_signed_2(country.net_treasury_delta_raw)),
            ui_font(11.0),
            net_col,
        );
        let resp = ui.interact(r, Id::unique("tb_treasury"), Sense::click());
        let resp = attach_treasury_tooltip(resp, country, textures);
        if resp.clicked() {
            state.toggle_tab(PlayerDrawerTab::Country);
        }
        cur_x += treasury_w + 5.0;
    }

    // Население (иконка 32x32).
    let pop_w = 110.0;
    if cur_x + pop_w <= stats_limit_x {
        let r = Rect::from_min_size(
            Pos2::new(cur_x, bar_rect.top() + 8.0),
            Vec2::new(pop_w, 42.0),
        );
        draw_beveled_badge(ui.painter(), r, palette::SLATE_CARD, palette::BRASS_DIM);
        draw_icon_with_assets(
            ui.painter(),
            Rect::from_min_size(Pos2::new(r.left() + 5.0, r.top() + 5.0), Vec2::splat(32.0)),
            PlayerIconKind::Population,
            palette::AZURE,
            textures,
        );
        ui.painter().text(
            Pos2::new(r.left() + 40.0, r.top() + 14.0),
            Align2::LEFT_CENTER,
            format_compact_pop(country.total_population),
            ui_font(12.0),
            palette::IVORY,
        );
        ui.painter().text(
            Pos2::new(r.left() + 40.0, r.top() + 29.0),
            Align2::LEFT_CENTER,
            "Население",
            ui_font(10.0),
            palette::BRONZE_TEXT,
        );
        let resp = ui.interact(r, Id::unique("tb_pop"), Sense::click());
        let resp = attach_pop_tooltip(resp, country);
        if resp.clicked() {
            state.toggle_tab(PlayerDrawerTab::Population);
        }
        cur_x += pop_w + 5.0;
    }

    // Товары (иконки 32x32).
    let good_w = 88.0;
    let max_goods = if screen.width() >= 1560.0 { 4 } else { 2 };
    let mut shown_goods = 0usize;
    for (idx, g) in country.goods.iter().enumerate() {
        if shown_goods >= max_goods {
            break;
        }
        let reserve_more = if country.goods.len() > shown_goods + 1 {
            38.0
        } else {
            0.0
        };
        if cur_x + good_w + reserve_more + 184.0 > stats_limit_x {
            break;
        }
        let r = Rect::from_min_size(
            Pos2::new(cur_x, bar_rect.top() + 8.0),
            Vec2::new(good_w, 42.0),
        );
        draw_beveled_badge(ui.painter(), r, palette::SLATE_CARD, palette::BRASS_DIM);
        draw_icon_with_assets(
            ui.painter(),
            Rect::from_min_size(Pos2::new(r.left() + 4.0, r.top() + 5.0), Vec2::splat(32.0)),
            PlayerIconKind::for_good(&g.id, &g.category),
            palette::BRASS_MID,
            textures,
        );
        ui.painter().text(
            Pos2::new(r.left() + 39.0, r.top() + 14.0),
            Align2::LEFT_CENTER,
            format_fixed_2(g.amount_raw),
            mono_font(12.0),
            palette::IVORY,
        );
        let d_col = if g.net_delta_raw > 0 {
            palette::EMERALD
        } else if g.net_delta_raw < 0 {
            palette::RUBY
        } else {
            palette::BRONZE_TEXT
        };
        ui.painter().text(
            Pos2::new(r.left() + 39.0, r.top() + 29.0),
            Align2::LEFT_CENTER,
            format_signed_2(g.net_delta_raw),
            ui_font(10.5),
            d_col,
        );
        let resp = ui.interact(r, Id::unique(("tb_good", idx)), Sense::click());
        let resp = attach_good_tooltip(resp, g);
        if resp.clicked() {
            state.toggle_tab(PlayerDrawerTab::Economy);
        }
        cur_x += good_w + 5.0;
        shown_goods += 1;
    }

    if country.goods.len() > shown_goods && cur_x + 38.0 <= stats_limit_x {
        let rem = country.goods.len() - shown_goods;
        let r = Rect::from_min_size(
            Pos2::new(cur_x, bar_rect.top() + 14.0),
            Vec2::new(34.0, 28.0),
        );
        draw_beveled_badge(ui.painter(), r, palette::SLATE_CARD, palette::BRASS_DIM);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            format!("+{rem}"),
            ui_font(12.0),
            palette::BRASS_BRIGHT,
        );
        let resp = ui.interact(r, Id::unique("tb_goods_more"), Sense::click());
        if resp
            .on_hover_text("Открыть полный баланс товаров во вкладке «Экономика»")
            .clicked()
        {
            state.active_tab = Some(PlayerDrawerTab::Economy);
        }
        cur_x += 39.0;
    }

    // Статусная плашка Стабильности (широкая, 184px — без обрезки текста и без дыр).
    let gauge_w = 184.0;
    for (idx, g) in country.gauges.iter().take(1).enumerate() {
        if cur_x + gauge_w > stats_limit_x {
            break;
        }
        let r = Rect::from_min_size(
            Pos2::new(cur_x, bar_rect.top() + 8.0),
            Vec2::new(gauge_w, 42.0),
        );
        draw_beveled_badge(ui.painter(), r, palette::SLATE_CARD, palette::BRASS_MID);
        let span = (g.max_raw - g.min_raw).max(1) as f32;
        let frac = ((g.value_raw - g.min_raw) as f32 / span).clamp(0.0, 1.0);
        ui.painter().text(
            Pos2::new(r.left() + 8.0, r.top() + 12.0),
            Align2::LEFT_CENTER,
            format!("{} {}", g.name_ru, format_fixed_2(g.value_raw)),
            ui_font(11.5),
            palette::IVORY,
        );
        let d_col = if g.total_drift_raw > 0 {
            palette::EMERALD
        } else if g.total_drift_raw < 0 {
            palette::RUBY
        } else {
            palette::BRONZE_TEXT
        };
        if g.total_drift_raw != 0 {
            draw_trend_arrow(
                ui.painter(),
                Pos2::new(r.right() - 46.0, r.top() + 12.0),
                6.0,
                g.total_drift_raw > 0,
                d_col,
            );
        }
        ui.painter().text(
            Pos2::new(r.right() - 8.0, r.top() + 12.0),
            Align2::RIGHT_CENTER,
            format_signed_2(g.total_drift_raw),
            ui_font(11.0),
            d_col,
        );
        let bar_r = Rect::from_min_max(
            Pos2::new(r.left() + 8.0, r.top() + 24.0),
            Pos2::new(r.right() - 8.0, r.top() + 31.0),
        );
        draw_gauge_bar(ui.painter(), bar_r, frac, &[], palette::BRASS_MID);
        let resp = ui.interact(r, Id::unique(("tb_gauge", idx)), Sense::click());
        let resp = attach_gauge_tooltip(resp, g);
        if resp.clicked() {
            state.active_tab = Some(PlayerDrawerTab::Mechanics);
        }
    }

    // Правый медальон Даты, Скорости и кнопка Редактора (без дубля «День 0»).
    let med_rect = Rect::from_min_size(
        Pos2::new(
            bar_rect.right() - right_medallion_w - 6.0,
            bar_rect.top() + 7.0,
        ),
        Vec2::new(right_medallion_w, 40.0),
    );
    draw_beveled_badge(
        ui.painter(),
        med_rect,
        palette::SLATE_CARD,
        palette::BRASS_MID,
    );

    let hrs = data.inspector.look_dev.time_of_day_hours.rem_euclid(24.0);
    let is_day = (6.0..20.0).contains(&hrs);
    draw_icon(
        ui.painter(),
        Rect::from_min_size(
            Pos2::new(med_rect.left() + 6.0, med_rect.top() + 11.0),
            Vec2::splat(16.0),
        ),
        if is_day {
            PlayerIconKind::Sun
        } else {
            PlayerIconKind::Moon
        },
        if is_day {
            palette::BRASS_BRIGHT
        } else {
            palette::AZURE
        },
    );

    ui.painter().text(
        Pos2::new(med_rect.left() + 26.0, med_rect.center().y),
        Align2::LEFT_CENTER,
        format_game_date(data.inspector.day),
        ui_font(12.0),
        palette::IVORY,
    );

    // Раздельные кнопки Пауза (||) и Пуск (▶): на паузе подсвечена именно ||, а ▶ нейтральна.
    let pause_r = Rect::from_min_size(
        Pos2::new(med_rect.left() + 146.0, med_rect.top() + 7.0),
        Vec2::splat(24.0),
    );
    let pause_resp = ui.interact(pause_r, Id::unique("tb_pause_btn"), Sense::click());
    draw_beveled_badge(
        ui.painter(),
        pause_r,
        if data.inspector.paused {
            Color32::from_rgb(92, 66, 24)
        } else {
            palette::SLATE_LIGHT
        },
        if data.inspector.paused || pause_resp.hovered() {
            palette::BRASS_BRIGHT
        } else {
            palette::BRASS_DIM
        },
    );
    draw_icon(
        ui.painter(),
        pause_r.shrink(5.0),
        PlayerIconKind::Pause,
        if data.inspector.paused {
            palette::BRASS_BRIGHT
        } else {
            palette::BRONZE_TEXT
        },
    );
    if pause_resp.on_hover_text("Пауза (Space)").clicked() && !data.inspector.paused {
        actions.inspector.toggle_pause = true;
    }

    let play_r = Rect::from_min_size(
        Pos2::new(med_rect.left() + 172.0, med_rect.top() + 7.0),
        Vec2::splat(24.0),
    );
    let play_resp = ui.interact(play_r, Id::unique("tb_play_btn"), Sense::click());
    draw_beveled_badge(
        ui.painter(),
        play_r,
        if !data.inspector.paused {
            Color32::from_rgb(38, 102, 98)
        } else {
            palette::SLATE_LIGHT
        },
        if !data.inspector.paused || play_resp.hovered() {
            palette::BRASS_BRIGHT
        } else {
            palette::BRASS_DIM
        },
    );
    draw_icon(
        ui.painter(),
        play_r.shrink(5.0),
        PlayerIconKind::Play,
        if !data.inspector.paused {
            palette::IVORY
        } else {
            palette::BRONZE_TEXT
        },
    );
    if play_resp.on_hover_text("Продолжить (Space)").clicked() && data.inspector.paused {
        actions.inspector.toggle_pause = true;
    }

    // 5 нарастающих ступеней скорости (векторные столбики 1..5).
    for s in 1..=5u8 {
        let sx = med_rect.left() + 200.0 + (s as f32 - 1.0) * 11.0;
        let hit_r = Rect::from_min_size(Pos2::new(sx, med_rect.top() + 7.0), Vec2::new(9.0, 26.0));
        let bar_h = 6.0 + (s as f32) * 3.0;
        let pip_r = Rect::from_min_size(
            Pos2::new(sx + 1.0, med_rect.bottom() - 8.0 - bar_h),
            Vec2::new(7.0, bar_h),
        );
        let active = s <= data.inspector.speed;
        let fill = if active {
            if data.inspector.paused {
                palette::BRASS_DIM
            } else {
                palette::BRASS_BRIGHT
            }
        } else {
            palette::SLATE_TROUGH
        };
        ui.painter().rect_filled(pip_r, CornerRadius::same(1), fill);
        ui.painter().rect_stroke(
            pip_r,
            CornerRadius::same(1),
            Stroke::new(1.0, palette::BRASS_DIM),
            StrokeKind::Inside,
        );
        let resp = ui.interact(hit_r, Id::unique(("tb_speed", s)), Sense::click());
        if resp
            .on_hover_text(format!("Скорость x{s} (клавиша {s})"))
            .clicked()
        {
            actions.inspector.set_speed = Some(s);
        }
    }

    // Кнопка возврата в Редактор (иконка 20x20).
    let ed_r = Rect::from_min_size(
        Pos2::new(med_rect.right() - 88.0, med_rect.top() + 7.0),
        Vec2::new(82.0, 26.0),
    );
    let ed_resp = ui.interact(ed_r, Id::unique("tb_to_editor"), Sense::click());
    draw_beveled_badge(
        ui.painter(),
        ed_r,
        if ed_resp.hovered() {
            Color32::from_rgb(66, 54, 30)
        } else {
            palette::SLATE_LIGHT
        },
        if ed_resp.hovered() {
            palette::BRASS_BRIGHT
        } else {
            palette::BRASS_DIM
        },
    );
    draw_icon_with_assets(
        ui.painter(),
        Rect::from_min_size(
            Pos2::new(ed_r.left() + 4.0, ed_r.top() + 3.0),
            Vec2::splat(20.0),
        ),
        PlayerIconKind::EditorGear,
        palette::BRASS_MID,
        textures,
    );
    ui.painter().text(
        Pos2::new(ed_r.left() + 26.0, ed_r.center().y),
        Align2::LEFT_CENTER,
        "Редактор",
        ui_font(11.0),
        palette::IVORY,
    );
    if ed_resp
        .on_hover_text("Вернуться в Режим редактора (F10)")
        .clicked()
    {
        *ui_mode = UiMode::Editor;
    }
}

fn draw_country_picker_popover(
    ctx: &egui::Context,
    screen: Rect,
    textures: &PlayerThemeTextures,
    state: &mut PlayerHudState,
    data: &EditorFrameData<'_>,
    actions: &mut EditorActions,
) {
    let pop_pos = Pos2::new(screen.left() + 10.0, screen.top() + 92.0);
    let pop_size = Vec2::new(260.0, 280.0);
    Area::new(Id::unique("player_country_picker"))
        .order(Order::Foreground)
        .fixed_pos(pop_pos)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(pop_size, Sense::hover());
            draw_paradox_panel(ui.painter(), rect, textures, true);
            let inner = rect.shrink(10.0);
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Выбор державы")
                            .font(display_font(14.5))
                            .color(palette::IVORY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (cr, c_resp) =
                            ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                        draw_beveled_badge(
                            ui.painter(),
                            cr,
                            palette::SLATE_CARD,
                            palette::BRASS_DIM,
                        );
                        draw_close_x(ui.painter(), cr, palette::IVORY);
                        if c_resp.clicked() {
                            state.country_picker_open = false;
                        }
                    });
                });
                ui.add_space(4.0);
                ScrollArea::vertical()
                    .id_salt("country_picker_scroll")
                    .show(ui, |ui| {
                        for c in data.countries {
                            let is_cur = c.owner_id == data.player_country.country_id;
                            let row_resp = ui.horizontal(|ui| {
                                let (sr, _) =
                                    ui.allocate_exact_size(Vec2::new(22.0, 26.0), Sense::hover());
                                draw_coat_of_arms(ui.painter(), sr, c.owner_id, c.color);
                                draw_brass_button(
                                    ui,
                                    Vec2::new(ui.available_width(), 26.0),
                                    &c.name_ru,
                                    12.5,
                                    true,
                                    is_cur,
                                    None,
                                )
                            });
                            if row_resp.inner.clicked() {
                                actions.set_player_country = Some(c.owner_id);
                                state.country_picker_open = false;
                            }
                            ui.add_space(3.0);
                        }
                    });
            });
        });
}

fn draw_alerts_strip(
    ctx: &egui::Context,
    screen: Rect,
    top_bar_h: f32,
    textures: &PlayerThemeTextures,
    state: &mut PlayerHudState,
    country: &crate::types::PlayerCountrySnapshot,
    actions: &mut EditorActions,
) {
    // Размещаем аккуратно справа от выступающего медальона (x = 108) и с отступом от фолианта.
    let start_pos = Pos2::new(screen.left() + 108.0, screen.top() + top_bar_h + 6.0);
    Area::new(Id::unique("player_alerts_strip"))
        .order(Order::Middle)
        .fixed_pos(start_pos)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for alert in &country.alerts {
                    let sz = Vec2::new(34.0, 36.0);
                    let (r, resp) = ui.allocate_exact_size(sz, Sense::click());
                    let (bg, border, icon_c) = match alert.severity {
                        PlayerAlertSeverity::Critical => (
                            Color32::from_rgb(86, 24, 28),
                            palette::RUBY,
                            Color32::from_rgb(255, 195, 195),
                        ),
                        PlayerAlertSeverity::Warning => (
                            Color32::from_rgb(82, 58, 20),
                            palette::AMBER,
                            palette::BRASS_BRIGHT,
                        ),
                        PlayerAlertSeverity::Info => (
                            Color32::from_rgb(24, 54, 82),
                            palette::AZURE,
                            palette::IVORY,
                        ),
                    };
                    let pts = vec![
                        Pos2::new(r.left() + 2.0, r.top() + 2.0),
                        Pos2::new(r.right() - 2.0, r.top() + 2.0),
                        Pos2::new(r.right() - 2.0, r.top() + r.height() * 0.62),
                        Pos2::new(r.center().x, r.bottom() - 2.0),
                        Pos2::new(r.left() + 2.0, r.top() + r.height() * 0.62),
                    ];
                    ui.painter().add(egui::Shape::convex_polygon(
                        pts,
                        bg,
                        Stroke::new(1.5, border),
                    ));
                    let icon = match alert.kind {
                        crate::types::PlayerAlertKind::GaugeThreshold => {
                            PlayerIconKind::BalanceScale
                        }
                        crate::types::PlayerAlertKind::ReadyDecree => PlayerIconKind::ScrollSeal,
                        crate::types::PlayerAlertKind::StalledBuildings => {
                            PlayerIconKind::HammerTower
                        }
                        crate::types::PlayerAlertKind::GoodDeficit => PlayerIconKind::GoodCrate,
                        crate::types::PlayerAlertKind::ZeroProvinces => PlayerIconKind::AlertShield,
                    };
                    draw_icon_with_assets(
                        ui.painter(),
                        Rect::from_center_size(r.center(), Vec2::splat(22.0)),
                        icon,
                        icon_c,
                        textures,
                    );
                    if alert.count > 1 {
                        let b_r = Rect::from_center_size(
                            Pos2::new(r.right() - 6.0, r.top() + 7.0),
                            Vec2::splat(14.0),
                        );
                        ui.painter()
                            .circle_filled(b_r.center(), 7.0, palette::SLATE_DEEP);
                        ui.painter()
                            .circle_stroke(b_r.center(), 7.0, Stroke::new(1.0, border));
                        ui.painter().text(
                            b_r.center(),
                            Align2::CENTER_CENTER,
                            format!("{}", alert.count),
                            ui_font(9.5),
                            palette::IVORY,
                        );
                    }
                    let resp = attach_alert_tooltip(resp, alert);
                    if resp.clicked() {
                        if let Some(tab) = alert.target_tab {
                            state.active_tab = Some(tab);
                        }
                        if let Some(focus) = alert.focus_province {
                            actions.focus_province = Some(focus);
                        }
                    }
                }
            });
        });
}

fn draw_left_rail(
    ctx: &egui::Context,
    pos: Pos2,
    rail_w: f32,
    textures: &PlayerThemeTextures,
    state: &mut PlayerHudState,
) {
    let tabs = [
        (PlayerDrawerTab::Country, PlayerIconKind::Crown, "Держава"),
        (
            PlayerDrawerTab::Mechanics,
            PlayerIconKind::ScrollSeal,
            "Механики и Указы",
        ),
        (
            PlayerDrawerTab::Economy,
            PlayerIconKind::Treasury,
            "Экономика",
        ),
        (
            PlayerDrawerTab::Population,
            PlayerIconKind::Population,
            "Население",
        ),
        (
            PlayerDrawerTab::Journal,
            PlayerIconKind::ProvinceCompass,
            "Журнал и земли",
        ),
    ];
    let btn_sz = 48.0;
    let rail_h = tabs.len() as f32 * (btn_sz + 6.0) + 10.0;

    Area::new(Id::unique("player_left_rail"))
        .order(Order::Middle)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(rail_w, rail_h), Sense::hover());
            draw_paradox_panel(ui.painter(), rect, textures, false);
            for (i, (tab, icon, label)) in tabs.iter().enumerate() {
                let btn_r = Rect::from_min_size(
                    Pos2::new(
                        rect.left() + 4.0,
                        rect.top() + 7.0 + i as f32 * (btn_sz + 6.0),
                    ),
                    Vec2::splat(btn_sz),
                );
                let active = state.active_tab == Some(*tab);
                let resp = ui.interact(btn_r, Id::unique(("rail_tab", i)), Sense::click());
                let hovered = resp.hovered();
                let bg = if active {
                    Color32::from_rgb(38, 102, 98)
                } else if hovered {
                    Color32::from_rgb(56, 64, 82)
                } else {
                    Color32::from_rgb(40, 48, 62)
                };
                let border = if active || hovered {
                    palette::BRASS_BRIGHT
                } else {
                    palette::BRASS_MID
                };
                draw_beveled_badge(ui.painter(), btn_r, bg, border);
                if active {
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(btn_r.left(), btn_r.top() + 4.0),
                            Vec2::new(3.5, btn_r.height() - 8.0),
                        ),
                        CornerRadius::ZERO,
                        palette::BRASS_BRIGHT,
                    );
                }
                draw_icon_with_assets(
                    ui.painter(),
                    Rect::from_center_size(btn_r.center(), Vec2::splat(38.0)),
                    *icon,
                    if active {
                        palette::BRASS_BRIGHT
                    } else {
                        palette::IVORY
                    },
                    textures,
                );
                if resp.on_hover_text(*label).clicked() {
                    state.toggle_tab(*tab);
                }
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_folio_drawer(
    ctx: &egui::Context,
    pos: Pos2,
    size: Vec2,
    tab: PlayerDrawerTab,
    textures: &PlayerThemeTextures,
    state: &mut PlayerHudState,
    data: &EditorFrameData<'_>,
    actions: &mut EditorActions,
) {
    let title = match tab {
        PlayerDrawerTab::Country => "Держава",
        PlayerDrawerTab::Mechanics => "Механики и Указы",
        PlayerDrawerTab::Economy => "Экономика и ресурсы",
        PlayerDrawerTab::Population => "Население державы",
        PlayerDrawerTab::Journal => "Журнал и провинции",
    };

    Area::new(Id::unique("player_folio_drawer"))
        .order(Order::Middle)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            draw_paradox_panel_styled(ui.painter(), rect, textures, false, true);

            let header_r = Rect::from_min_size(
                Pos2::new(rect.left() + 14.0, rect.top() + 8.0),
                Vec2::new(rect.width() - 28.0, 38.0),
            );
            draw_ornate_header(ui.painter(), header_r, title, 16.5, textures);

            let close_r = Rect::from_min_size(
                Pos2::new(header_r.right() - 28.0, header_r.top() + 8.0),
                Vec2::splat(22.0),
            );
            let close_resp = ui.interact(close_r, Id::unique("drawer_close"), Sense::click());
            draw_beveled_badge(
                ui.painter(),
                close_r,
                palette::SLATE_CARD,
                palette::BRASS_DIM,
            );
            draw_close_x(ui.painter(), close_r, palette::IVORY);
            if close_resp.clicked() {
                state.active_tab = None;
            }

            let body_r = Rect::from_min_max(
                Pos2::new(rect.left() + 16.0, header_r.bottom() + 8.0),
                Pos2::new(rect.right() - 16.0, rect.bottom() - 16.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(body_r), |ui| {
                ScrollArea::vertical()
                    .id_salt(("folio_scroll", tab))
                    .show(ui, |ui| {
                        let top_y = ui.cursor().top();
                        match tab {
                            PlayerDrawerTab::Country => {
                                draw_tab_country(ui, textures, data, actions)
                            }
                            PlayerDrawerTab::Mechanics => {
                                draw_tab_mechanics(ui, textures, data, actions)
                            }
                            PlayerDrawerTab::Economy => draw_tab_economy(ui, textures, data),
                            PlayerDrawerTab::Population => draw_tab_population(ui, data),
                            PlayerDrawerTab::Journal => {
                                draw_tab_journal(ui, textures, data, actions)
                            }
                        }
                        let used_h = (ui.cursor().top() - top_y).max(140.0);
                        ctx.data_mut(|d| {
                            d.insert_temp(Id::unique(("folio_content_h", tab)), used_h)
                        });
                    });
            });
        });
}

fn draw_tab_country(
    ui: &mut Ui,
    textures: &PlayerThemeTextures,
    data: &EditorFrameData<'_>,
    actions: &mut EditorActions,
) {
    let c = data.player_country;
    ui.horizontal(|ui| {
        let (sr, _) = ui.allocate_exact_size(Vec2::new(44.0, 50.0), Sense::hover());
        draw_coat_of_arms(ui.painter(), sr, c.country_id, c.color);
        ui.vertical(|ui| {
            ui.label(
                RichText::new(&c.name_ru)
                    .font(display_font(16.5))
                    .color(palette::IVORY),
            );
            ui.label(
                RichText::new(format!(
                    "Провинций: {} • Население: {}",
                    c.province_count,
                    format_compact_pop(c.total_population)
                ))
                .font(ui_font(12.0))
                .color(palette::BRONZE_TEXT),
            );
            ui.label(
                RichText::new(format!(
                    "Казна: {} ({}/м)",
                    format_fixed_2(c.treasury_raw),
                    format_signed_2(c.net_treasury_delta_raw)
                ))
                .font(ui_font(12.5))
                .color(palette::BRASS_BRIGHT),
            );
        });
    });

    ui.add_space(6.0);
    let (d1, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 14.0), Sense::hover());
    draw_divider_ornate(ui.painter(), d1.left(), d1.right(), d1.center().y, textures);

    // Блок налога с кастомным бронзово-бирюзовым слайдером.
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(18, 24, 34, 215))
        .stroke(Stroke::new(1.0, palette::BRASS_DIM))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            let cur_pct_i = (c.tax_rate_raw * 100) / 10_000;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Налоговая ставка державы")
                        .font(display_font(13.5))
                        .color(palette::IVORY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{cur_pct_i}%"))
                            .font(mono_font(13.0))
                            .color(palette::BRASS_BRIGHT),
                    );
                });
            });
            let max_pct = ((c.max_tax_rate_raw.max(10_000) * 100) / 10_000) as f32;
            let cur_pct = (c.tax_rate_raw as f32 / 100.0).clamp(0.0, max_pct);
            if let Some(new_pct) = draw_brass_tax_slider(ui, cur_pct, max_pct) {
                let raw =
                    ((new_pct * 100.0).round() as i64).clamp(0, c.max_tax_rate_raw.max(10_000));
                actions.set_country_tax_rate = Some((c.country_id, raw));
            }
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Налоги: {}/м",
                        format_signed_2(c.monthly_tax_income_raw)
                    ))
                    .font(ui_font(11.5))
                    .color(palette::EMERALD),
                );
                let upkeep_col = if c.monthly_upkeep_raw > 0 {
                    palette::RUBY
                } else {
                    palette::BRONZE_TEXT
                };
                ui.label(
                    RichText::new(format!(
                        "• Содержание: {}/м",
                        format_signed_2(-c.monthly_upkeep_raw)
                    ))
                    .font(ui_font(11.5))
                    .color(upkeep_col),
                );
            });
        });

    ui.add_space(4.0);
    let (d2, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 14.0), Sense::hover());
    draw_divider_ornate(ui.painter(), d2.left(), d2.right(), d2.center().y, textures);

    ui.label(
        RichText::new("Сводка модификаторов")
            .font(display_font(13.5))
            .color(palette::IVORY),
    );
    ui.horizontal_wrapped(|ui| {
        stat_pill(
            ui,
            "Налог",
            format_signed_percent(c.modifiers.tax_income_mult_raw),
            c.modifiers.tax_income_mult_raw >= 0,
        );
        stat_pill(
            ui,
            "Рост Попов",
            format_signed_percent(c.modifiers.pop_growth_mult_raw),
            c.modifiers.pop_growth_mult_raw >= 0,
        );
        stat_pill(
            ui,
            "Дрейф шкал",
            format_signed_2(c.modifiers.stability_drift_raw),
            c.modifiers.stability_drift_raw >= 0,
        );
    });

    ui.add_space(4.0);
    let (d3, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 14.0), Sense::hover());
    draw_divider_ornate(ui.painter(), d3.left(), d3.right(), d3.center().y, textures);

    ui.label(
        RichText::new("Активные модификаторы")
            .font(display_font(13.5))
            .color(palette::IVORY),
    );
    if c.active_modifiers.is_empty() {
        ui.label(
            RichText::new("Нет активных модификаторов.")
                .font(ui_font(12.0))
                .color(palette::MUTED_TEXT),
        );
    } else {
        for m in &c.active_modifiers {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(18, 24, 34, 215))
                .stroke(Stroke::new(1.0, palette::BRASS_DIM))
                .corner_radius(CornerRadius::same(2))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // Вертикальная/адаптивная раскладка, чтобы «Довольные Элиты» никогда не обрезались!
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(&m.name_ru)
                                .font(ui_font(12.5))
                                .color(palette::BRASS_BRIGHT),
                        );
                        let dur = m
                            .days_remaining
                            .map(|d| format!("({d} дн.)"))
                            .unwrap_or_else(|| format!("— {}", m.source_ru));
                        ui.label(
                            RichText::new(dur)
                                .font(ui_font(11.5))
                                .color(palette::BRONZE_TEXT),
                        );
                    });
                    for (eff_name, eff_raw) in &m.effects {
                        let col = if *eff_raw >= 0 {
                            palette::EMERALD
                        } else {
                            palette::RUBY
                        };
                        let val_str = if eff_name.contains("Дрейф") {
                            format_signed_2(*eff_raw)
                        } else {
                            format_signed_percent(*eff_raw)
                        };
                        ui.label(
                            RichText::new(format!("  • {eff_name}: {val_str}"))
                                .font(ui_font(11.5))
                                .color(col),
                        );
                    }
                });
            ui.add_space(4.0);
        }
    }
}

fn draw_tab_mechanics(
    ui: &mut Ui,
    textures: &PlayerThemeTextures,
    data: &EditorFrameData<'_>,
    actions: &mut EditorActions,
) {
    let c = data.player_country;
    if c.gauges.is_empty() && c.button_sets.is_empty() {
        ui.label(
            RichText::new("Для этой державы нет активных механик.")
                .font(ui_font(12.5))
                .color(palette::MUTED_TEXT),
        );
        return;
    }

    for g in &c.gauges {
        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(18, 24, 34, 210))
            .stroke(Stroke::new(1.0, palette::BRASS_DIM))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&g.name_ru)
                            .font(display_font(14.5))
                            .color(palette::IVORY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let d_col = if g.total_drift_raw > 0 {
                            palette::EMERALD
                        } else if g.total_drift_raw < 0 {
                            palette::RUBY
                        } else {
                            palette::BRONZE_TEXT
                        };
                        ui.label(
                            RichText::new(format!("{}/м", format_signed_2(g.total_drift_raw)))
                                .font(ui_font(11.5))
                                .color(d_col),
                        );
                        ui.label(
                            RichText::new(format_fixed_2(g.value_raw))
                                .font(mono_font(13.0))
                                .color(palette::BRASS_BRIGHT),
                        );
                    });
                });

                let span = (g.max_raw - g.min_raw).max(1) as f32;
                let frac = ((g.value_raw - g.min_raw) as f32 / span).clamp(0.0, 1.0);
                let zones: Vec<(f32, f32, Color32, bool)> = g
                    .thresholds
                    .iter()
                    .enumerate()
                    .map(|(idx, t)| {
                        let a = ((t.min_raw - g.min_raw) as f32 / span).clamp(0.0, 1.0);
                        let b = ((t.max_raw - g.min_raw) as f32 / span).clamp(0.0, 1.0);
                        let col = if idx == 0 {
                            palette::RUBY
                        } else if idx + 1 == g.thresholds.len() {
                            palette::EMERALD
                        } else {
                            palette::AMBER
                        };
                        (a, b, col, t.is_active)
                    })
                    .collect();

                let (bar_r, bar_resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
                draw_gauge_bar(ui.painter(), bar_r, frac, &zones, palette::BRASS_MID);
                let _ = attach_gauge_tooltip(bar_resp, g);

                if let Some(t_name) = &g.threshold_name {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("Порог: {t_name}"))
                                .font(ui_font(11.5))
                                .color(palette::AMBER),
                        );
                        if let Some(m) = &g.threshold_modifier_name {
                            ui.label(
                                RichText::new(format!("({m})"))
                                    .font(ui_font(11.5))
                                    .color(palette::BRONZE_TEXT),
                            );
                        }
                    });
                }

                for act in &g.actions {
                    ui.add_space(6.0);
                    draw_decree_card(ui, textures, c.country_id, act, actions);
                }
            });
        ui.add_space(6.0);
    }

    if !c.gauges.is_empty() && !c.button_sets.is_empty() {
        let (d_mid, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 14.0), Sense::hover());
        draw_divider_ornate(
            ui.painter(),
            d_mid.left(),
            d_mid.right(),
            d_mid.center().y,
            textures,
        );
    }

    for bs in &c.button_sets {
        ui.label(
            RichText::new(&bs.name_ru)
                .font(display_font(14.5))
                .color(palette::IVORY),
        );
        let (div_r, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 12.0), Sense::hover());
        draw_divider_ornate(
            ui.painter(),
            div_r.left(),
            div_r.right(),
            div_r.center().y,
            textures,
        );
        for act in &bs.actions {
            draw_decree_card(ui, textures, c.country_id, act, actions);
            ui.add_space(6.0);
        }
    }
}

fn draw_decree_card(
    ui: &mut Ui,
    textures: &PlayerThemeTextures,
    country_id: u16,
    act: &PlayerActionSnapshot,
    actions: &mut EditorActions,
) {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(24, 31, 44, 220))
        .stroke(Stroke::new(
            1.0,
            if act.can_trigger {
                palette::BRASS_MID
            } else {
                palette::BRASS_SHADOW
            },
        ))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                draw_icon_with_assets(
                    ui.painter(),
                    ir,
                    PlayerIconKind::ScrollSeal,
                    palette::BRASS_BRIGHT,
                    textures,
                );
                ui.label(
                    RichText::new(&act.label_ru)
                        .font(display_font(14.0))
                        .color(palette::IVORY),
                );
            });

            if !act.cost_parts.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Цена:")
                            .font(ui_font(11.0))
                            .color(palette::BRONZE_TEXT),
                    );
                    for (txt, ok) in &act.cost_parts {
                        ui.label(RichText::new(txt).font(ui_font(11.0)).color(if *ok {
                            palette::EMERALD
                        } else {
                            palette::RUBY
                        }));
                    }
                });
            }

            for eff in &act.effects {
                let col = match eff.positive {
                    Some(true) => palette::EMERALD,
                    Some(false) => palette::RUBY,
                    None => palette::BRONZE_TEXT,
                };
                ui.label(
                    RichText::new(format!("• {}", eff.text_ru))
                        .font(ui_font(11.5))
                        .color(col),
                );
            }

            if act.cooldown_days > 0 {
                let denom = act.max_cooldown_days.max(act.cooldown_days).max(1) as f32;
                let cd_frac = (act.cooldown_days as f32 / denom).clamp(0.0, 1.0);
                let (cd_r, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
                ui.painter()
                    .rect_filled(cd_r, CornerRadius::same(1), palette::SLATE_TROUGH);
                ui.painter().rect_filled(
                    Rect::from_min_size(cd_r.min, Vec2::new(cd_r.width() * cd_frac, cd_r.height())),
                    CornerRadius::same(1),
                    palette::AMBER,
                );
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let btn_lbl = if act.cooldown_days > 0 {
                    format!("Перезарядка ({} дн.)", act.cooldown_days)
                } else {
                    "Применить указ".to_string()
                };
                let resp = draw_brass_button(
                    ui,
                    Vec2::new(140.0, 26.0),
                    &btn_lbl,
                    12.0,
                    act.can_trigger,
                    false,
                    None,
                );
                if resp.clicked() {
                    actions.inspector.trigger_action =
                        Some((country_id, act.mechanic_id, act.action_idx));
                }
                if let Some(reason) = &act.disabled_reason {
                    ui.label(
                        RichText::new(reason)
                            .font(ui_font(11.0))
                            .color(palette::RUBY),
                    );
                }
            });
        });
}

fn draw_tab_economy(ui: &mut Ui, textures: &PlayerThemeTextures, data: &EditorFrameData<'_>) {
    let c = data.player_country;
    if c.goods.is_empty() {
        ui.label(
            RichText::new("Нет товаров в каталоге.")
                .font(ui_font(12.5))
                .color(palette::MUTED_TEXT),
        );
        return;
    }

    for g in &c.goods {
        let resp = egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(18, 24, 34, 215))
            .stroke(Stroke::new(1.0, palette::BRASS_DIM))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                    draw_icon_with_assets(
                        ui.painter(),
                        ir,
                        PlayerIconKind::for_good(&g.id, &g.category),
                        palette::BRASS_BRIGHT,
                        textures,
                    );
                    ui.label(
                        RichText::new(&g.name_ru)
                            .font(display_font(14.0))
                            .color(palette::IVORY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let net_c = if g.net_delta_raw > 0 {
                            palette::EMERALD
                        } else if g.net_delta_raw < 0 {
                            palette::RUBY
                        } else {
                            palette::BRONZE_TEXT
                        };
                        ui.label(
                            RichText::new(format!("{}/м", format_signed_2(g.net_delta_raw)))
                                .font(ui_font(12.0))
                                .color(net_c),
                        );
                        ui.label(
                            RichText::new(format_fixed_2(g.amount_raw))
                                .font(mono_font(12.5))
                                .color(palette::BRASS_BRIGHT),
                        );
                    });
                });

                ui.label(
                    RichText::new(format!(
                        "{} • Баз. цена: {}",
                        g.category,
                        format_fixed_2(g.base_price_raw)
                    ))
                    .font(ui_font(11.0))
                    .color(palette::BRONZE_TEXT),
                );

                let inflow = (g.from_rgo_raw + g.from_buildings_raw).max(0) as f32;
                let outflow = (g.to_buildings_raw + g.to_pops_raw).max(0) as f32;
                let total = (inflow + outflow).max(1.0);
                let (bar_r, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
                ui.painter()
                    .rect_filled(bar_r, CornerRadius::same(1), palette::SLATE_TROUGH);
                let in_w = bar_r.width() * (inflow / total);
                let out_w = bar_r.width() * (outflow / total);
                if in_w > 0.5 {
                    ui.painter().rect_filled(
                        Rect::from_min_size(bar_r.min, Vec2::new(in_w, bar_r.height())),
                        CornerRadius::ZERO,
                        palette::EMERALD,
                    );
                }
                if out_w > 0.5 {
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(bar_r.left() + in_w, bar_r.top()),
                            Vec2::new(out_w, bar_r.height()),
                        ),
                        CornerRadius::ZERO,
                        palette::RUBY,
                    );
                }

                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("+RGO {}", format_fixed_2(g.from_rgo_raw)))
                            .font(ui_font(10.5))
                            .color(palette::EMERALD),
                    );
                    ui.label(
                        RichText::new(format!("+Зд. {}", format_fixed_2(g.from_buildings_raw)))
                            .font(ui_font(10.5))
                            .color(palette::EMERALD),
                    );
                    ui.label(
                        RichText::new(format!("−Зд. {}", format_fixed_2(g.to_buildings_raw)))
                            .font(ui_font(10.5))
                            .color(palette::RUBY),
                    );
                    ui.label(
                        RichText::new(format!("−Поп {}", format_fixed_2(g.to_pops_raw)))
                            .font(ui_font(10.5))
                            .color(palette::RUBY),
                    );
                });
            });
        let _ = attach_good_tooltip(resp.response, g);
        ui.add_space(5.0);
    }
}

fn draw_tab_population(ui: &mut Ui, data: &EditorFrameData<'_>) {
    let c = data.player_country;
    ui.label(
        RichText::new(format!(
            "Всего жителей: {}",
            format_compact_pop(c.total_population)
        ))
        .font(display_font(14.5))
        .color(palette::IVORY),
    );
    ui.add_space(6.0);

    let total_pop = c.total_population.max(1) as f32;
    let (seg_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
    ui.painter()
        .rect_filled(seg_r, CornerRadius::same(2), palette::SLATE_TROUGH);
    let mut cur_x = seg_r.left();
    for s in &c.pop_strata {
        if s.total_size <= 0 {
            continue;
        }
        let w = seg_r.width() * (s.total_size as f32 / total_pop);
        if w > 0.5 {
            let r = Rect::from_min_size(
                Pos2::new(cur_x, seg_r.top() + 1.0),
                Vec2::new(w, seg_r.height() - 2.0),
            );
            ui.painter().rect_filled(
                r,
                CornerRadius::ZERO,
                Color32::from_rgb(s.color[0], s.color[1], s.color[2]),
            );
            cur_x += w;
        }
    }
    ui.painter().rect_stroke(
        seg_r,
        CornerRadius::same(2),
        Stroke::new(1.0, palette::BRASS_MID),
        StrokeKind::Inside,
    );

    ui.add_space(8.0);
    for s in &c.pop_strata {
        let pct = if c.total_population > 0 {
            (s.total_size as f32 / total_pop) * 100.0
        } else {
            0.0
        };
        let swatch = Color32::from_rgb(s.color[0], s.color[1], s.color[2]);
        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(18, 24, 34, 215))
            .stroke(Stroke::new(
                1.0,
                if s.is_happy_modifier_active {
                    palette::EMERALD
                } else {
                    palette::BRASS_DIM
                },
            ))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (sw_r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    ui.painter()
                        .rect_filled(sw_r, CornerRadius::same(2), swatch);
                    ui.label(
                        RichText::new(&s.name_ru)
                            .font(display_font(13.5))
                            .color(palette::IVORY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} ({pct:.1}%)",
                                format_compact_pop(s.total_size)
                            ))
                            .font(ui_font(12.0))
                            .color(palette::BRASS_BRIGHT),
                        );
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    let happy_pct = (s.avg_happiness_raw * 100) / 10_000;
                    let lit_pct = (s.avg_literacy_raw * 100) / 10_000;
                    ui.label(
                        RichText::new(format!("Счастье: {happy_pct}%"))
                            .font(ui_font(11.0))
                            .color(if happy_pct >= 70 {
                                palette::EMERALD
                            } else {
                                palette::BRONZE_TEXT
                            }),
                    );
                    ui.label(
                        RichText::new(format!("• Грамотность: {lit_pct}%"))
                            .font(ui_font(11.0))
                            .color(palette::AZURE),
                    );
                    ui.label(
                        RichText::new(format!("• Вес: {}", format_fixed_2(s.political_weight_raw)))
                            .font(ui_font(11.0))
                            .color(palette::BRONZE_TEXT),
                    );
                });
                if s.is_happy_modifier_active {
                    ui.label(
                        RichText::new("• Активен бонус лояльности")
                            .font(ui_font(11.0))
                            .color(palette::EMERALD),
                    );
                }
            });
        ui.add_space(4.0);
    }
}

fn draw_tab_journal(
    ui: &mut Ui,
    textures: &PlayerThemeTextures,
    data: &EditorFrameData<'_>,
    actions: &mut EditorActions,
) {
    let c = data.player_country;
    ui.label(
        RichText::new("Хроника событий")
            .font(display_font(14.0))
            .color(palette::IVORY),
    );
    if c.journal_log.is_empty() {
        ui.label(
            RichText::new("Событий пока нет.")
                .font(ui_font(11.5))
                .color(palette::MUTED_TEXT),
        );
    } else {
        for entry in c.journal_log.iter().take(12) {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Д.{}:", entry.day))
                        .font(mono_font(11.0))
                        .color(palette::BRASS_MID),
                );
                ui.label(
                    RichText::new(&entry.message)
                        .font(ui_font(11.5))
                        .color(palette::IVORY),
                );
            });
        }
    }

    ui.add_space(6.0);
    let (div_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 12.0), Sense::hover());
    draw_divider_ornate(
        ui.painter(),
        div_r.left(),
        div_r.right(),
        div_r.center().y,
        textures,
    );

    ui.label(
        RichText::new(format!("Провинции державы ({})", c.provinces.len()))
            .font(display_font(14.0))
            .color(palette::IVORY),
    );
    for p in &c.provinces {
        let is_sel = data
            .inspector
            .selected
            .as_ref()
            .is_some_and(|s| s.id == p.id);
        let resp = egui::Frame::new()
            .fill(if is_sel {
                Color32::from_rgb(46, 42, 30)
            } else {
                Color32::from_rgba_unmultiplied(18, 24, 34, 215)
            })
            .stroke(Stroke::new(
                1.0,
                if p.has_stalled {
                    palette::RUBY
                } else if is_sel {
                    palette::BRASS_BRIGHT
                } else {
                    palette::BRASS_DIM
                },
            ))
            .corner_radius(CornerRadius::same(2))
            .inner_margin(egui::Margin::same(7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&p.name)
                            .font(ui_font(12.5))
                            .color(palette::IVORY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if draw_brass_button(
                            ui,
                            Vec2::new(60.0, 20.0),
                            "Фокус",
                            10.5,
                            true,
                            false,
                            None,
                        )
                        .clicked()
                        {
                            actions.focus_province = Some((p.id, p.center_x, p.center_z));
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(terrain_ru(&p.terrain))
                            .font(ui_font(11.0))
                            .color(palette::BRONZE_TEXT),
                    );
                    ui.label(
                        RichText::new(format!("• Налог {}", format_fixed_2(p.tax_raw)))
                            .font(ui_font(11.0))
                            .color(palette::BRASS_MID),
                    );
                    ui.label(
                        RichText::new(format!("• Нас. {}", format_compact_pop(p.population)))
                            .font(ui_font(11.0))
                            .color(palette::AZURE),
                    );
                    if let Some(rgo) = &p.rgo_label {
                        ui.label(
                            RichText::new(format!("• {rgo}"))
                                .font(ui_font(11.0))
                                .color(palette::EMERALD),
                        );
                    }
                });
            });
        if resp.response.interact(Sense::click()).clicked() {
            actions.focus_province = Some((p.id, p.center_x, p.center_z));
        }
        ui.add_space(4.0);
    }
}

fn draw_outliner(
    ctx: &egui::Context,
    screen: Rect,
    top_bar_h: f32,
    textures: &PlayerThemeTextures,
    state: &mut PlayerHudState,
    data: &EditorFrameData<'_>,
    actions: &mut EditorActions,
) {
    let w = 264.0;
    let c = data.player_country;
    let h = if state.outliner_collapsed {
        38.0
    } else {
        (screen.height() - top_bar_h - 140.0).clamp(160.0, 360.0)
    };
    let pos = Pos2::new(screen.right() - w - 8.0, screen.top() + top_bar_h + 10.0);

    Area::new(Id::unique("player_outliner"))
        .order(Order::Middle)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
            draw_paradox_panel(ui.painter(), rect, textures, false);

            let header_r = Rect::from_min_size(
                Pos2::new(rect.left() + 4.0, rect.top() + 4.0),
                Vec2::new(w - 8.0, 30.0),
            );
            draw_ornate_header(ui.painter(), header_r, "Планировщик", 13.5, textures);
            let tog_r = Rect::from_min_size(
                Pos2::new(header_r.right() - 24.0, header_r.top() + 5.0),
                Vec2::splat(20.0),
            );
            let tog_resp = ui.interact(tog_r, Id::unique("outliner_toggle"), Sense::click());
            draw_beveled_badge(ui.painter(), tog_r, palette::SLATE_CARD, palette::BRASS_DIM);
            ui.painter().text(
                tog_r.center(),
                Align2::CENTER_CENTER,
                if state.outliner_collapsed { "+" } else { "−" },
                ui_font(13.0),
                palette::BRASS_BRIGHT,
            );
            if tog_resp.clicked() {
                state.outliner_collapsed = !state.outliner_collapsed;
            }

            if !state.outliner_collapsed {
                let body_r = Rect::from_min_max(
                    Pos2::new(rect.left() + 10.0, header_r.bottom() + 10.0),
                    Pos2::new(rect.right() - 10.0, rect.bottom() - 10.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(body_r), |ui| {
                    ScrollArea::vertical()
                        .id_salt("outliner_scroll")
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .show(ui, |ui| {
                            if !c.gauges.is_empty() {
                                ui.label(
                                    RichText::new("Шкалы")
                                        .font(ui_font(11.5))
                                        .color(palette::BRASS_MID),
                                );
                                for g in &c.gauges {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&g.name_ru)
                                                .font(ui_font(11.5))
                                                .color(palette::IVORY),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format_fixed_2(g.value_raw))
                                                        .font(mono_font(11.5))
                                                        .color(palette::BRASS_BRIGHT),
                                                );
                                            },
                                        );
                                    });
                                }
                                ui.add_space(6.0);
                            }

                            ui.label(
                                RichText::new(format!("Провинции ({})", c.provinces.len()))
                                    .font(ui_font(11.5))
                                    .color(palette::BRASS_MID),
                            );
                            for p in &c.provinces {
                                let resp = draw_brass_button(
                                    ui,
                                    Vec2::new(ui.available_width() - 4.0, 22.0),
                                    &format!("{} • {}", p.name, format_compact_pop(p.population)),
                                    11.0,
                                    true,
                                    data.inspector
                                        .selected
                                        .as_ref()
                                        .is_some_and(|s| s.id == p.id),
                                    if p.has_stalled {
                                        Some(palette::RUBY)
                                    } else {
                                        None
                                    },
                                );
                                if resp.clicked() {
                                    actions.focus_province = Some((p.id, p.center_x, p.center_z));
                                }
                                ui.add_space(2.0);
                            }
                        });
                });
            }
        });
}

fn draw_bottom_right_map_controls(
    ctx: &egui::Context,
    screen: Rect,
    textures: &PlayerThemeTextures,
    data: &EditorFrameData<'_>,
    actions: &mut EditorActions,
) {
    let w = 294.0;
    let h = 92.0;
    let pos = Pos2::new(screen.right() - w - 8.0, screen.bottom() - h - 8.0);

    Area::new(Id::unique("player_map_controls"))
        .order(Order::Middle)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
            draw_paradox_panel(ui.painter(), rect, textures, false);

            let inner = rect.shrink(8.0);
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                let mut ld = data.inspector.look_dev;
                let mut changed = false;

                ui.label(
                    RichText::new("Режимы карты и время")
                        .font(display_font(12.5))
                        .color(palette::BRASS_BRIGHT),
                );
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    let modes = [
                        (0u8, "Ландшафт", 68.0f32),
                        (1, "Смешанный", 74.0),
                        (2, "Политика", 64.0),
                    ];
                    for (m, lbl, bw) in modes {
                        if draw_brass_button(
                            ui,
                            Vec2::new(bw, 22.0),
                            lbl,
                            10.5,
                            true,
                            ld.map_mode == m,
                            None,
                        )
                        .clicked()
                        {
                            ld.map_mode = m;
                            changed = true;
                        }
                    }
                    let is_paper = ld.paper_mode_override > 0.5;
                    if draw_brass_button(
                        ui,
                        Vec2::new(54.0, 22.0),
                        if is_paper { "Бумага" } else { "3D" },
                        10.5,
                        true,
                        is_paper,
                        None,
                    )
                    .clicked()
                    {
                        ld.paper_mode_override = if is_paper { -1.0 } else { 1.0 };
                        changed = true;
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let times = [
                        ("Утро", 7.0f32),
                        ("День", 11.5),
                        ("Закат", 19.0),
                        ("Ночь", 23.0),
                    ];
                    for (lbl, hrs) in times {
                        let active =
                            (ld.time_of_day_hours - hrs).abs() < 1.2 && !ld.day_night_enabled;
                        if draw_brass_button(
                            ui,
                            Vec2::new(64.0, 20.0),
                            lbl,
                            10.5,
                            true,
                            active,
                            None,
                        )
                        .clicked()
                        {
                            ld.time_of_day_hours = hrs;
                            ld.day_night_enabled = false;
                            changed = true;
                        }
                    }
                });
                if changed {
                    actions.inspector.update_look_dev = Some(ld);
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_province_card(
    ctx: &egui::Context,
    screen: Rect,
    pos_x: f32,
    card_w: f32,
    sel: &ProvinceSnapshot,
    textures: &PlayerThemeTextures,
    data: &EditorFrameData<'_>,
    actions: &mut EditorActions,
) {
    let card_h = if sel.is_sea {
        126.0
    } else {
        336.0_f32.min(screen.height() - 120.0)
    };
    let pos = Pos2::new(pos_x, screen.bottom() - card_h - 10.0);

    Area::new(Id::unique("player_province_card"))
        .order(Order::Middle)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::hover());
            draw_paradox_panel(ui.painter(), rect, textures, false);

            let banner_r = Rect::from_min_size(
                Pos2::new(rect.left() + 4.0, rect.top() + 4.0),
                Vec2::new(card_w - 8.0, 44.0),
            );
            draw_biome_banner(ui.painter(), banner_r, &sel.terrain);
            draw_divider_ornate(
                ui.painter(),
                banner_r.left() + 4.0,
                banner_r.right() - 4.0,
                banner_r.bottom(),
                textures,
            );

            let owner_color = data
                .countries
                .iter()
                .find(|c| c.owner_id == sel.owner)
                .map(|c| c.color)
                .unwrap_or([120, 120, 120]);
            if !sel.is_sea {
                let sh_r = Rect::from_min_size(
                    Pos2::new(banner_r.left() + 8.0, banner_r.top() + 6.0),
                    Vec2::new(28.0, 32.0),
                );
                draw_coat_of_arms(ui.painter(), sh_r, sel.owner, owner_color);
            }
            let title_x = if sel.is_sea {
                banner_r.left() + 10.0
            } else {
                banner_r.left() + 44.0
            };
            draw_text_shadowed(
                ui.painter(),
                Pos2::new(title_x, banner_r.top() + 15.0),
                Align2::LEFT_CENTER,
                &sel.name,
                display_font(15.0),
                palette::IVORY,
            );
            ui.painter().text(
                Pos2::new(title_x, banner_r.top() + 31.0),
                Align2::LEFT_CENTER,
                if sel.is_sea {
                    format!("Море • #{}", sel.id)
                } else {
                    format!("{} • {}", sel.owner_name, terrain_ru(&sel.terrain))
                },
                ui_font(11.0),
                palette::BRASS_BRIGHT,
            );

            let close_r = Rect::from_min_size(
                Pos2::new(banner_r.right() - 26.0, banner_r.top() + 6.0),
                Vec2::splat(20.0),
            );
            let close_resp = ui.interact(close_r, Id::unique("prov_card_close"), Sense::click());
            draw_beveled_badge(
                ui.painter(),
                close_r,
                palette::SLATE_CARD,
                palette::BRASS_DIM,
            );
            draw_close_x(ui.painter(), close_r, palette::IVORY);
            if close_resp.clicked() {
                actions.select_province = Some(0);
            }

            let body_r = Rect::from_min_max(
                Pos2::new(rect.left() + 10.0, banner_r.bottom() + 8.0),
                Pos2::new(rect.right() - 10.0, rect.bottom() - 10.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(body_r), |ui| {
                if sel.is_sea {
                    ui.label(
                        RichText::new("Морская акватория. Судоходство и флот.")
                            .font(ui_font(12.0))
                            .color(palette::AZURE),
                    );
                    return;
                }

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Налог: {}", format_fixed_2(sel.tax_raw)))
                            .font(ui_font(12.0))
                            .color(palette::BRASS_BRIGHT),
                    );
                    ui.label(
                        RichText::new(format!(
                            "• Нас.: {}",
                            format_compact_pop(sel.total_population)
                        ))
                        .font(ui_font(12.0))
                        .color(palette::AZURE),
                    );
                });
                if let Some(rgo) = &sel.rgo_label {
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                        draw_icon_with_assets(
                            ui.painter(),
                            ir,
                            PlayerIconKind::GoodOre,
                            palette::EMERALD,
                            textures,
                        );
                        ui.label(
                            RichText::new(format!("RGO: {rgo}"))
                                .font(ui_font(12.0))
                                .color(palette::EMERALD),
                        );
                    });
                }

                ui.add_space(4.0);
                ScrollArea::vertical()
                    .id_salt("prov_card_scroll")
                    .show(ui, |ui| {
                        for p in &sel.pops {
                            ui.label(
                                RichText::new(format!(
                                    "  • {}: {}",
                                    p.name_ru,
                                    format_compact_pop(p.size)
                                ))
                                .font(ui_font(11.0))
                                .color(palette::BRONZE_TEXT),
                            );
                        }

                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Слоты зданий")
                                .font(display_font(13.0))
                                .color(palette::IVORY),
                        );
                        if sel.buildings.is_empty() {
                            ui.label(
                                RichText::new("Нет доступных зданий.")
                                    .font(ui_font(11.0))
                                    .color(palette::MUTED_TEXT),
                            );
                        } else {
                            for b in &sel.buildings {
                                egui::Frame::new()
                                    .fill(Color32::from_rgba_unmultiplied(18, 24, 34, 215))
                                    .stroke(Stroke::new(
                                        1.0,
                                        if b.stall_label.is_some() {
                                            palette::RUBY
                                        } else {
                                            palette::BRASS_DIM
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(2))
                                    .inner_margin(egui::Margin::same(6))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let b_icon = if b
                                                .name_ru
                                                .to_lowercase()
                                                .contains("ферм")
                                            {
                                                PlayerIconKind::GoodGrain
                                            } else if b.name_ru.to_lowercase().contains("карьер")
                                                || b.name_ru.to_lowercase().contains("шахт")
                                            {
                                                PlayerIconKind::GoodOre
                                            } else {
                                                PlayerIconKind::GoodGear
                                            };
                                            let (ir, _) = ui.allocate_exact_size(
                                                Vec2::splat(34.0),
                                                Sense::hover(),
                                            );
                                            draw_icon_with_assets(
                                                ui.painter(),
                                                ir,
                                                b_icon,
                                                palette::BRASS_BRIGHT,
                                                textures,
                                            );
                                            ui.label(
                                                RichText::new(&b.name_ru)
                                                    .font(ui_font(12.5))
                                                    .color(palette::IVORY),
                                            );

                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let max_pips = b.max_level.min(6) as usize;
                                                    let (pips_r, _) = ui.allocate_exact_size(
                                                        Vec2::new(max_pips as f32 * 10.0, 12.0),
                                                        Sense::hover(),
                                                    );
                                                    for pip_i in 0..max_pips {
                                                        let cx = pips_r.left()
                                                            + 5.0
                                                            + pip_i as f32 * 10.0;
                                                        let cy = pips_r.center().y;
                                                        if pip_i < b.level as usize {
                                                            ui.painter().circle_filled(
                                                                Pos2::new(cx, cy),
                                                                3.5,
                                                                palette::BRASS_BRIGHT,
                                                            );
                                                        } else {
                                                            ui.painter().circle_stroke(
                                                                Pos2::new(cx, cy),
                                                                3.5,
                                                                Stroke::new(
                                                                    1.0,
                                                                    palette::BRASS_DIM,
                                                                ),
                                                            );
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(&b.cost_summary)
                                                    .font(ui_font(10.5))
                                                    .color(palette::BRONZE_TEXT),
                                            );
                                            if let Some(stall) = &b.stall_label {
                                                ui.label(
                                                    RichText::new(format!("• {stall}"))
                                                        .font(ui_font(10.5))
                                                        .color(palette::RUBY),
                                                );
                                            } else if b.level > 0 && b.active_last_month {
                                                ui.label(
                                                    RichText::new("• работает")
                                                        .font(ui_font(10.5))
                                                        .color(palette::EMERALD),
                                                );
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if draw_brass_button(
                                                        ui,
                                                        Vec2::new(26.0, 20.0),
                                                        "−",
                                                        12.0,
                                                        b.level > 0,
                                                        false,
                                                        None,
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.inspector.demolish_building =
                                                            Some((
                                                                sel.owner,
                                                                sel.id as u32,
                                                                b.building_id,
                                                            ));
                                                    }
                                                    let can_up =
                                                        b.can_build && b.level < b.max_level;
                                                    if draw_brass_button(
                                                        ui,
                                                        Vec2::new(26.0, 20.0),
                                                        "+",
                                                        12.0,
                                                        can_up,
                                                        false,
                                                        None,
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.inspector.build_building = Some((
                                                            sel.owner,
                                                            sel.id as u32,
                                                            b.building_id,
                                                        ));
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(3.0);
                            }
                        }
                    });
            });
        });
}

fn stat_pill(ui: &mut Ui, label: &str, value: String, positive: bool) {
    let col = if positive {
        palette::EMERALD
    } else {
        palette::RUBY
    };
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(18, 24, 34, 215))
        .stroke(Stroke::new(1.0, palette::BRASS_DIM))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{label}: {value}"))
                    .font(ui_font(11.5))
                    .color(col),
            );
        });
}
