use super::{GameUiEngine, LayoutBoundsReport};
use crate::draw_list::{UiDrawBatch, UiPrimitive, UiRect};
use crate::input::{HitRegion, TooltipTarget};
use crate::snapshot::{
    UiAction, UiAlertSeverity, UiDrawerTab, UiSnapshot, format_clean, format_compact_pop,
    format_game_date, format_signed_clean,
};
use crate::style::{ColorRgba, FontRole};

impl GameUiEngine {
    pub(super) fn draw_medallion(&mut self, out: &mut Vec<UiPrimitive>, snap: &UiSnapshot) {
        let s = self.scale;
        let med_rect = UiRect::new(s.px(8.0), s.px(3.0), s.px(82.0), s.px(86.0));
        self.input.blocking_rects.push(med_rect);
        out.push(UiPrimitive::coat_of_arms(
            med_rect.shrink(s.px(12.0)),
            snap.country_id,
            snap.country_color,
            true,
        ));
        out.push(UiPrimitive::sprite(
            med_rect,
            "gfx/ui/frames/medallion_frame.png".to_string(),
            ColorRgba::WHITE,
            false,
        ));
        self.input.hit_regions.push(HitRegion {
            id: "cmd:toggle_country_picker".to_string(),
            rect: med_rect,
            action: None,
            tooltip: Some(TooltipTarget::Simple(
                snap.country_name.clone(),
                "Кликните для выбора активной державы".to_string(),
            )),
            scroll_container_id: None,
            slider_country_id: None,
        });
    }

    pub(super) fn draw_top_bar(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        b: &LayoutBoundsReport,
        snap: &UiSnapshot,
    ) {
        let s = self.scale;
        let bar = b.top_bar;
        self.emit_panel(out, bar, false);

        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));
        let jade = self.style_color("jade", ColorRgba::from_rgba8(92, 194, 138, 255));
        let ruby = self.style_color("ruby", ColorRgba::from_rgba8(212, 91, 91, 255));

        let name_x = bar.x + s.px(98.0);
        self.text.emit_text(
            out,
            &snap.country_name,
            UiRect::new(name_x, bar.y + s.px(8.0), s.px(160.0), 0.0),
            (FontRole::Display, s.text_px(17.5)),
            ivory,
            true,
        );
        self.text.emit_text(
            out,
            &format!(
                "Пров.: {} • Налог {}%",
                snap.province_count,
                (snap.tax_rate_raw * 100) / 10_000
            ),
            UiRect::new(name_x, bar.y + s.px(32.0), s.px(160.0), 0.0),
            (FontRole::Ui, s.text_px(11.0)),
            sec,
            false,
        );

        let right_med_w = s.px(346.0);
        let mut cur_x = name_x + s.px(148.0);
        let limit_x = bar.x + bar.w - right_med_w - s.px(80.0);

        // Казна.
        let tr_w = s.px(128.0);
        if cur_x + tr_w <= limit_x {
            let r = UiRect::new(cur_x, bar.y + s.px(8.0), tr_w, s.px(42.0));
            out.push(
                UiPrimitive::sdf_panel(
                    r,
                    ColorRgba::from_rgba8(24, 34, 39, 255),
                    ColorRgba::from_rgba8(16, 22, 26, 255),
                    bronze,
                    s.stroke_px(1.0),
                )
                .with_style(s.px(2.0), true, 0.0),
            );
            out.push(UiPrimitive::sprite(
                UiRect::new(r.x + s.px(5.0), r.y + s.px(5.0), s.px(32.0), s.px(32.0)),
                "gfx/ui/icons/treasury.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
            self.text.emit_text(
                out,
                &format_clean(snap.treasury_raw),
                UiRect::new(r.x + s.px(41.0), r.y + s.px(6.0), s.px(80.0), 0.0),
                (FontRole::Mono, s.text_px(13.0)),
                ivory,
                false,
            );
            let nc = if snap.net_treasury_delta_raw > 0 {
                jade
            } else if snap.net_treasury_delta_raw < 0 {
                ruby
            } else {
                sec
            };
            self.text.emit_text(
                out,
                &format!("{}/м", format_signed_clean(snap.net_treasury_delta_raw)),
                UiRect::new(r.x + s.px(41.0), r.y + s.px(23.0), s.px(80.0), 0.0),
                (FontRole::Ui, s.text_px(11.0)),
                nc,
                false,
            );
            self.input.hit_regions.push(HitRegion {
                id: "cmd:toggle_tab:country".to_string(),
                rect: r,
                action: None,
                tooltip: Some(TooltipTarget::Treasury),
                scroll_container_id: None,
                slider_country_id: None,
            });
            cur_x += tr_w + s.px(5.0);
        }

        // Население.
        let pop_w = s.px(112.0);
        if cur_x + pop_w <= limit_x {
            let r = UiRect::new(cur_x, bar.y + s.px(8.0), pop_w, s.px(42.0));
            out.push(
                UiPrimitive::sdf_panel(
                    r,
                    ColorRgba::from_rgba8(24, 34, 39, 255),
                    ColorRgba::from_rgba8(16, 22, 26, 255),
                    bronze,
                    s.stroke_px(1.0),
                )
                .with_style(s.px(2.0), true, 0.0),
            );
            out.push(UiPrimitive::sprite(
                UiRect::new(r.x + s.px(5.0), r.y + s.px(5.0), s.px(32.0), s.px(32.0)),
                "gfx/ui/icons/population.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
            self.text.emit_text(
                out,
                &format_compact_pop(snap.total_population),
                UiRect::new(r.x + s.px(41.0), r.y + s.px(6.0), s.px(70.0), 0.0),
                (FontRole::Ui, s.text_px(12.0)),
                ivory,
                false,
            );
            self.text.emit_text(
                out,
                "Население",
                UiRect::new(r.x + s.px(41.0), r.y + s.px(23.0), s.px(70.0), 0.0),
                (FontRole::Ui, s.text_px(10.0)),
                sec,
                false,
            );
            self.input.hit_regions.push(HitRegion {
                id: "cmd:toggle_tab:population".to_string(),
                rect: r,
                action: None,
                tooltip: Some(TooltipTarget::Population),
                scroll_container_id: None,
                slider_country_id: None,
            });
            cur_x += pop_w + s.px(5.0);
        }

        // Товары (с лимитом и +N переливом).
        let gw = s.px(88.0);
        let max_show = if s.is_compact() {
            2
        } else {
            snap.max_pinned_goods
        };
        let mut shown = 0usize;
        for (idx, g) in snap.pinned_goods().iter().take(max_show).enumerate() {
            let reserve_more = if snap.goods.len() > shown + 1 {
                s.px(38.0)
            } else {
                0.0
            };
            if cur_x + gw + reserve_more + s.px(214.0) > limit_x {
                break;
            }
            let r = UiRect::new(cur_x, bar.y + s.px(8.0), gw, s.px(42.0));
            out.push(
                UiPrimitive::sdf_panel(
                    r,
                    ColorRgba::from_rgba8(24, 34, 39, 255),
                    ColorRgba::from_rgba8(16, 22, 26, 255),
                    bronze,
                    s.stroke_px(1.0),
                )
                .with_style(s.px(2.0), true, 0.0),
            );
            let icon_src = self.resolve_good_icon(&g.id, &g.icon_path);
            out.push(UiPrimitive::sprite(
                UiRect::new(r.x + s.px(4.0), r.y + s.px(5.0), s.px(24.0), s.px(24.0)),
                icon_src,
                ColorRgba::WHITE,
                false,
            ));
            self.text.emit_text(
                out,
                &format_clean(g.amount_raw),
                UiRect::new(r.x + s.px(38.0), r.y + s.px(6.0), s.px(48.0), 0.0),
                (FontRole::Mono, s.text_px(12.0)),
                ivory,
                false,
            );
            let dc = if g.net_delta_raw > 0 {
                jade
            } else if g.net_delta_raw < 0 {
                ruby
            } else {
                sec
            };
            self.text.emit_text(
                out,
                &format_signed_clean(g.net_delta_raw),
                UiRect::new(r.x + s.px(38.0), r.y + s.px(23.0), s.px(48.0), 0.0),
                (FontRole::Ui, s.text_px(10.5)),
                dc,
                false,
            );
            self.input.hit_regions.push(HitRegion {
                id: format!("cmd:open_tab:economy:{idx}"),
                rect: r,
                action: None,
                tooltip: Some(TooltipTarget::Good(idx)),
                scroll_container_id: None,
                slider_country_id: None,
            });
            cur_x += gw + s.px(5.0);
            shown += 1;
        }

        let rem = snap.goods.len().saturating_sub(shown);
        if rem > 0 && cur_x + s.px(36.0) <= limit_x {
            let r = UiRect::new(cur_x, bar.y + s.px(14.0), s.px(34.0), s.px(28.0));
            self.emit_button(
                out,
                "cmd:open_tab:economy_more",
                r,
                (&format!("+{rem}"), 12.0),
                (true, false),
                (
                    None,
                    Some(TooltipTarget::Simple(
                        "Все товары".to_string(),
                        "Открыть вкладку «Экономика»".to_string(),
                    )),
                ),
            );
            cur_x += s.px(39.0);
        }

        // Стабильность державы.
        let gauge_w = s.px(214.0);
        if let Some(g) = snap.gauges.first()
            && cur_x + gauge_w <= limit_x
        {
            let r = UiRect::new(cur_x, bar.y + s.px(8.0), gauge_w, s.px(42.0));
            out.push(
                UiPrimitive::sdf_panel(
                    r,
                    ColorRgba::from_rgba8(24, 34, 39, 255),
                    ColorRgba::from_rgba8(16, 22, 26, 255),
                    bronze,
                    s.stroke_px(1.0),
                )
                .with_style(s.px(2.0), true, 0.0),
            );
            self.text.emit_text(
                out,
                &format!("{} {}", g.name_ru, format_clean(g.value_raw)),
                UiRect::new(r.x + s.px(8.0), r.y + s.px(5.0), gauge_w - s.px(48.0), 0.0),
                (FontRole::Ui, s.text_px(11.5)),
                ivory,
                false,
            );
            let dc = if g.total_drift_raw > 0 {
                jade
            } else if g.total_drift_raw < 0 {
                ruby
            } else {
                sec
            };
            self.text.emit_text(
                out,
                &format_signed_clean(g.total_drift_raw),
                UiRect::new(r.x + r.w - s.px(44.0), r.y + s.px(5.0), s.px(40.0), 0.0),
                (FontRole::Ui, s.text_px(11.0)),
                dc,
                false,
            );
            let span = (g.max_raw - g.min_raw).max(1) as f32;
            let frac = ((g.value_raw - g.min_raw) as f32 / span).clamp(0.0, 1.0);
            let bar_r = UiRect::new(
                r.x + s.px(8.0),
                r.y + s.px(26.0),
                r.w - s.px(16.0),
                s.px(8.0),
            );
            out.push(
                UiPrimitive::sdf_panel(
                    bar_r,
                    ColorRgba::from_rgba8(12, 16, 20, 255),
                    ColorRgba::from_rgba8(12, 16, 20, 255),
                    bronze,
                    s.stroke_px(1.0),
                )
                .with_style(s.px(1.0), false, 0.0),
            );
            if frac > 0.01 {
                out.push(
                    UiPrimitive::sdf_panel(
                        UiRect::new(
                            bar_r.x + 1.0,
                            bar_r.y + 1.0,
                            (bar_r.w - 2.0) * frac,
                            bar_r.h - 2.0,
                        ),
                        ColorRgba::from_rgba8(223, 194, 134, 255),
                        ColorRgba::from_rgba8(176, 139, 79, 255),
                        ColorRgba::TRANSPARENT,
                        0.0,
                    )
                    .with_style(0.0, false, 0.0),
                );
            }
            self.input.hit_regions.push(HitRegion {
                id: "cmd:open_tab:mechanics".to_string(),
                rect: r,
                action: None,
                tooltip: Some(TooltipTarget::Gauge(0)),
                scroll_container_id: None,
                slider_country_id: None,
            });
        }

        // Правый медальон Даты и Скорости.
        let med = UiRect::new(
            bar.x + bar.w - right_med_w - s.px(6.0),
            bar.y + s.px(7.0),
            right_med_w,
            s.px(44.0),
        );
        let army_menu_r = UiRect::new(
            med.x - s.px(68.0),
            med.y + s.px(9.0),
            s.px(62.0),
            s.px(26.0),
        );
        self.emit_button(
            out,
            "cmd:toggle_army_menu",
            army_menu_r,
            ("Армия", 9.5),
            (true, false),
            (
                None,
                Some(TooltipTarget::Simple(
                    "Меню армии".to_string(),
                    "Открыть или закрыть (G)".to_string(),
                )),
            ),
        );
        out.push(
            UiPrimitive::sdf_panel(
                med,
                ColorRgba::from_rgba8(24, 34, 39, 255),
                ColorRgba::from_rgba8(16, 22, 26, 255),
                bronze,
                s.stroke_px(1.0),
            )
            .with_style(s.px(2.0), true, 0.0),
        );
        let clock = format!("{:02}:{:02}", snap.sim_minute / 60, snap.sim_minute % 60);
        self.text.emit_text(
            out,
            &clock,
            UiRect::new(med.x + s.px(10.0), med.y + s.px(2.0), s.px(126.0), 0.0),
            (FontRole::Ui, s.text_px(18.0)),
            ColorRgba::from_rgba8(238, 204, 139, 255),
            false,
        );
        self.text.emit_text(
            out,
            &format_game_date(snap.day),
            UiRect::new(med.x + s.px(10.0), med.y + s.px(25.0), s.px(130.0), 0.0),
            (FontRole::Ui, s.text_px(11.0)),
            ivory,
            false,
        );

        let pause_r = UiRect::new(
            med.x + s.px(142.0),
            med.y + s.px(9.0),
            s.px(24.0),
            s.px(26.0),
        );
        self.emit_button(
            out,
            "btn_pause",
            pause_r,
            ("||", 11.0),
            (true, snap.paused),
            (
                Some(UiAction::SetPaused(true)),
                Some(TooltipTarget::Simple(
                    "Пауза".to_string(),
                    "Пробел (Space)".to_string(),
                )),
            ),
        );
        let play_r = UiRect::new(
            med.x + s.px(169.0),
            med.y + s.px(9.0),
            s.px(24.0),
            s.px(26.0),
        );
        self.emit_button(
            out,
            "btn_play",
            play_r,
            ("", 11.0),
            (true, !snap.paused),
            (
                Some(UiAction::SetPaused(false)),
                Some(TooltipTarget::Simple(
                    "Пуск".to_string(),
                    "Пробел (Space)".to_string(),
                )),
            ),
        );
        // Векторный треугольник Play.
        let pcx = play_r.x + play_r.w * 0.5;
        let pcy = play_r.y + play_r.h * 0.5;
        for step in 0..4 {
            let x = pcx - s.px(3.0) + step as f32 * s.px(2.0);
            let h = (4 - step) as f32 * s.px(2.4);
            out.push(
                UiPrimitive::sdf_panel(
                    UiRect::new(x, pcy - h * 0.5, s.px(2.0), h),
                    ivory,
                    ivory,
                    ColorRgba::TRANSPARENT,
                    0.0,
                )
                .with_style(0.0, false, 0.0),
            );
        }

        // 5 ступеней скорости.
        for sp in 1..=5u8 {
            let sx = med.x + s.px(198.0) + (sp as f32 - 1.0) * s.px(11.0);
            let hit_r = UiRect::new(sx, med.y + s.px(8.0), s.px(9.0), s.px(28.0));
            let bh = s.px(6.0 + sp as f32 * 3.0);
            let bar_r = UiRect::new(sx + 1.0, med.y + med.h - s.px(9.0) - bh, s.px(7.0), bh);
            let active = sp <= snap.speed;
            let fill = if active {
                if snap.paused {
                    ColorRgba::from_rgba8(142, 110, 48, 255)
                } else {
                    ColorRgba::from_rgba8(223, 194, 134, 255)
                }
            } else {
                ColorRgba::from_rgba8(14, 18, 22, 255)
            };
            out.push(
                UiPrimitive::sdf_panel(bar_r, fill, fill, bronze, s.stroke_px(1.0))
                    .with_style(0.0, false, 0.0),
            );
            self.input.hit_regions.push(HitRegion {
                id: format!("btn_speed_{sp}"),
                rect: hit_r,
                action: Some(UiAction::SetSpeed(sp)),
                tooltip: Some(TooltipTarget::Simple(
                    format!("Скорость x{sp}"),
                    format!("Клавиша {sp}"),
                )),
                scroll_container_id: None,
                slider_country_id: None,
            });
        }

        // Кнопка Редактор.
        let ed_r = UiRect::new(
            med.x + med.w - s.px(88.0),
            med.y + s.px(8.0),
            s.px(82.0),
            s.px(28.0),
        );
        self.emit_button(
            out,
            "btn_to_editor",
            ed_r,
            ("", 11.0),
            (true, false),
            (
                Some(UiAction::SwitchToEditor),
                Some(TooltipTarget::Simple(
                    "Режим редактора".to_string(),
                    "Клавиша F10".to_string(),
                )),
            ),
        );
        out.push(UiPrimitive::sprite(
            UiRect::new(
                ed_r.x + s.px(4.0),
                ed_r.y + s.px(4.0),
                s.px(20.0),
                s.px(20.0),
            ),
            "gfx/ui/icons/caliper.png".to_string(),
            ColorRgba::WHITE,
            false,
        ));
        self.text.emit_text(
            out,
            "Редактор",
            UiRect::new(ed_r.x + s.px(26.0), ed_r.y + s.px(7.0), s.px(54.0), 0.0),
            (FontRole::Ui, s.text_px(11.0)),
            ivory,
            false,
        );

        // Лента ПАУЗА по центру под топ-баром.
        if snap.paused {
            let rw = s.px(216.0);
            let rh = s.px(38.0);
            let rr = UiRect::new((s.viewport_w - rw) * 0.5, bar.h + s.px(2.0), rw, rh);
            self.input.blocking_rects.push(rr);
            out.push(
                UiPrimitive::sdf_panel(
                    rr.shrink(s.px(6.0)),
                    ColorRgba::from_rgba8(112, 26, 32, 240),
                    ColorRgba::from_rgba8(82, 18, 22, 240),
                    ColorRgba::TRANSPARENT,
                    0.0,
                )
                .with_style(s.px(2.0), false, 0.0),
            );
            out.push(UiPrimitive::sprite(
                rr,
                "gfx/ui/frames/ribbon_crest.png".to_string(),
                ColorRgba::from_rgba8(220, 165, 165, 255),
                false,
            ));
            let (tw, _) = self
                .text
                .measure("ПАУЗА", FontRole::Display, s.text_px(15.0), rw);
            self.text.emit_text(
                out,
                "ПАУЗА",
                UiRect::new(rr.x + (rr.w - tw) * 0.5, rr.y + s.px(9.0), rw, 0.0),
                (FontRole::Display, s.text_px(15.0)),
                ColorRgba::from_rgba8(232, 201, 126, 255),
                true,
            );
        }
    }

    pub(super) fn draw_alerts(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        b: &LayoutBoundsReport,
        snap: &UiSnapshot,
    ) {
        let Some(ar) = b.alerts else { return };
        let s = self.scale;
        self.input.blocking_rects.push(ar);

        for (i, alert) in snap.alerts.iter().enumerate() {
            let r = UiRect::new(ar.x + i as f32 * s.px(40.0), ar.y, s.px(34.0), s.px(36.0));
            let (bg, border) = match alert.severity {
                UiAlertSeverity::Critical => (
                    ColorRgba::from_rgba8(92, 26, 30, 255),
                    ColorRgba::from_rgba8(212, 91, 91, 255),
                ),
                UiAlertSeverity::Warning => (
                    ColorRgba::from_rgba8(84, 58, 22, 255),
                    ColorRgba::from_rgba8(221, 161, 72, 255),
                ),
                UiAlertSeverity::Info => (
                    ColorRgba::from_rgba8(24, 56, 82, 255),
                    ColorRgba::from_rgba8(89, 171, 162, 255),
                ),
            };
            out.push(
                UiPrimitive::sdf_panel(r, bg, bg, border, s.stroke_px(1.5)).with_style(
                    s.px(3.0),
                    true,
                    0.0,
                ),
            );
            out.push(UiPrimitive::sprite(
                UiRect::new(r.x + s.px(6.0), r.y + s.px(7.0), s.px(22.0), s.px(22.0)),
                alert.icon_path.clone(),
                ColorRgba::WHITE,
                false,
            ));
            if alert.count > 1 {
                let badge = UiRect::new(
                    r.x + r.w - s.px(13.0),
                    r.y - s.px(2.0),
                    s.px(15.0),
                    s.px(15.0),
                );
                out.push(
                    UiPrimitive::sdf_panel(
                        badge,
                        ColorRgba::from_rgba8(18, 25, 28, 255),
                        ColorRgba::from_rgba8(18, 25, 28, 255),
                        border,
                        s.stroke_px(1.0),
                    )
                    .with_style(s.px(7.0), false, 0.0),
                );
                self.text.emit_text(
                    out,
                    &format!("{}", alert.count),
                    UiRect::new(badge.x + s.px(4.0), badge.y + s.px(1.0), s.px(14.0), 0.0),
                    (FontRole::Ui, s.text_px(9.5)),
                    ColorRgba::IVORY,
                    false,
                );
            }
            let id = match alert.target_tab {
                Some(UiDrawerTab::Country) => format!("cmd:open_tab:country:al{i}"),
                Some(UiDrawerTab::Mechanics) => format!("cmd:open_tab:mechanics:al{i}"),
                Some(UiDrawerTab::Economy) => format!("cmd:open_tab:economy:al{i}"),
                Some(UiDrawerTab::Population) => format!("cmd:open_tab:population:al{i}"),
                Some(UiDrawerTab::Journal) => format!("cmd:open_tab:journal:al{i}"),
                Some(UiDrawerTab::Modules) => format!("cmd:open_tab:modules:al{i}"),
                None => format!("alert_{i}"),
            };
            let act = alert
                .focus_province
                .map(|(pid, x, z)| UiAction::FocusProvince { id: pid, x, z });
            self.input.hit_regions.push(HitRegion {
                id,
                rect: r,
                action: act,
                tooltip: Some(TooltipTarget::Alert(i)),
                scroll_container_id: None,
                slider_country_id: None,
            });
        }
    }

    pub(super) fn draw_left_rail(&mut self, out: &mut Vec<UiPrimitive>, b: &LayoutBoundsReport) {
        let s = self.scale;
        let rail = b.left_rail;
        self.emit_panel(out, rail, false);

        let tabs = [
            (
                UiDrawerTab::Country,
                "country",
                "gfx/ui/icons/crown.png",
                "Держава",
            ),
            (
                UiDrawerTab::Mechanics,
                "mechanics",
                "gfx/ui/icons/seal.png",
                "Механики и Указы",
            ),
            (
                UiDrawerTab::Economy,
                "economy",
                "gfx/ui/icons/treasury.png",
                "Экономика",
            ),
            (
                UiDrawerTab::Population,
                "population",
                "gfx/ui/icons/population.png",
                "Население",
            ),
            (
                UiDrawerTab::Journal,
                "journal",
                "gfx/ui/icons/book.png",
                "Журнал и земли",
            ),
            (
                UiDrawerTab::Modules,
                "modules",
                "gfx/ui/icons/seal.png",
                "Модули",
            ),
        ];
        let btn_sz = s.px(48.0);
        for (i, (tab, key, icon, label)) in tabs.iter().enumerate() {
            let br = UiRect::new(
                rail.x + s.px(4.0),
                rail.y + s.px(6.0) + i as f32 * (btn_sz + s.px(6.0)),
                btn_sz,
                btn_sz,
            );
            let active = self.active_tab == Some(*tab);
            self.emit_button(
                out,
                &format!("cmd:toggle_tab:{key}"),
                br,
                ("", 12.0),
                (true, active),
                (
                    None,
                    Some(TooltipTarget::Simple(
                        (*label).to_string(),
                        "Открыть/закрыть вкладку".to_string(),
                    )),
                ),
            );
            out.push(UiPrimitive::sprite(
                br.shrink(s.px(5.0)),
                (*icon).to_string(),
                ColorRgba::WHITE,
                false,
            ));
        }
    }

    pub(super) fn draw_outliner(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        batches: &mut Vec<UiDrawBatch>,
        b: &LayoutBoundsReport,
        snap: &UiSnapshot,
    ) {
        let s = self.scale;
        let or = b.outliner;
        self.emit_panel(out, or, false);

        let hdr = UiRect::new(
            or.x + s.px(4.0),
            or.y + s.px(4.0),
            or.w - s.px(8.0),
            s.px(30.0),
        );
        self.emit_header(out, hdr, "Планировщик", 13.5);
        let tog = UiRect::new(
            hdr.x + hdr.w - s.px(24.0),
            hdr.y + s.px(4.0),
            s.px(20.0),
            s.px(20.0),
        );
        self.emit_button(
            out,
            "cmd:toggle_outliner",
            tog,
            (if self.outliner_collapsed { "+" } else { "−" }, 13.0),
            (true, false),
            (None, None),
        );

        if self.outliner_collapsed {
            return;
        }

        let body = UiRect::new(
            or.x + s.px(10.0),
            hdr.y + hdr.h + s.px(10.0),
            or.w - s.px(20.0),
            or.h - s.px(52.0),
        );
        let scroll_id = "scroll_outliner".to_string();
        let scroll_y = self.input.scroll_of(&scroll_id);
        let mut inner = Vec::new();
        let mut y = body.y - scroll_y;
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));

        if !snap.gauges.is_empty() {
            self.text.emit_text(
                &mut inner,
                "Шкалы",
                UiRect::new(body.x, y, body.w, 0.0),
                (FontRole::Ui, s.text_px(11.5)),
                bronze,
                false,
            );
            y += s.px(18.0);
            for g in &snap.gauges {
                self.text.emit_text(
                    &mut inner,
                    &g.name_ru,
                    UiRect::new(body.x, y, body.w - s.px(48.0), 0.0),
                    (FontRole::Ui, s.text_px(11.5)),
                    ivory,
                    false,
                );
                self.text.emit_text(
                    &mut inner,
                    &format_clean(g.value_raw),
                    UiRect::new(body.x + body.w - s.px(40.0), y, s.px(36.0), 0.0),
                    (FontRole::Mono, s.text_px(11.5)),
                    ColorRgba::from_rgba8(223, 194, 134, 255),
                    false,
                );
                y += s.px(18.0);
            }
            y += s.px(4.0);
        }

        self.text.emit_text(
            &mut inner,
            &format!("Провинции ({})", snap.provinces.len()),
            UiRect::new(body.x, y, body.w, 0.0),
            (FontRole::Ui, s.text_px(11.5)),
            bronze,
            false,
        );
        y += s.px(18.0);
        for p in &snap.provinces {
            let br = UiRect::new(body.x, y, body.w - s.px(8.0), s.px(24.0));
            let sel = snap
                .selected_province
                .as_ref()
                .is_some_and(|sp| sp.id == p.id);
            self.emit_button(
                &mut inner,
                &format!("out_prov_{}", p.id),
                br,
                (
                    &format!("{} • {}", p.name, format_compact_pop(p.population)),
                    11.0,
                ),
                (true, sel),
                (
                    Some(UiAction::FocusProvince {
                        id: p.id,
                        x: p.center_x,
                        z: p.center_z,
                    }),
                    None,
                ),
            );
            y += s.px(26.0);
        }

        let content_h = (y + scroll_y - body.y).max(0.0);
        let max_scroll = (content_h - body.h).max(0.0);
        self.input
            .scroll_regions
            .push((scroll_id, body, max_scroll));
        if max_scroll > 1.0 {
            let sb = UiRect::new(body.x + body.w - s.px(5.0), body.y, s.px(4.0), body.h);
            out.push(
                UiPrimitive::sdf_panel(
                    sb,
                    ColorRgba::from_rgba8(12, 16, 20, 255),
                    ColorRgba::from_rgba8(12, 16, 20, 255),
                    ColorRgba::TRANSPARENT,
                    0.0,
                )
                .with_style(s.px(2.0), false, 0.0),
            );
            let th = (body.h * (body.h / content_h)).max(s.px(20.0));
            let ty = body.y + (scroll_y / max_scroll) * (body.h - th);
            out.push(
                UiPrimitive::sdf_panel(
                    UiRect::new(sb.x, ty, sb.w, th),
                    bronze,
                    bronze,
                    ColorRgba::TRANSPARENT,
                    0.0,
                )
                .with_style(s.px(2.0), false, 0.0),
            );
        }

        batches.push(UiDrawBatch {
            scissor: Some([
                body.x.max(0.0) as u32,
                body.y.max(0.0) as u32,
                body.w.max(1.0) as u32,
                body.h.max(1.0) as u32,
            ]),
            primitives: inner,
        });
    }

    pub(super) fn draw_map_controls(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        b: &LayoutBoundsReport,
        snap: &UiSnapshot,
    ) {
        let s = self.scale;
        let mr = b.map_controls;
        self.emit_panel(out, mr, false);

        self.text.emit_text(
            out,
            "Режимы карты и время",
            UiRect::new(mr.x + s.px(10.0), mr.y + s.px(7.0), mr.w - s.px(20.0), 0.0),
            (FontRole::Display, s.text_px(12.5)),
            ColorRgba::from_rgba8(223, 194, 134, 255),
            false,
        );

        let row1_y = mr.y + s.px(28.0);
        let modes = [
            (0u8, "Ландшафт", 70.0f32),
            (1, "Смешанный", 78.0),
            (2, "Политика", 68.0),
        ];
        let mut x = mr.x + s.px(8.0);
        for (m, lbl, bw) in modes {
            let bw_s = s.px(bw);
            self.emit_button(
                out,
                &format!("map_mode_{m}"),
                UiRect::new(x, row1_y, bw_s, s.px(24.0)),
                (lbl, 10.5),
                (true, snap.map_mode == m),
                (Some(UiAction::SetMapMode(m)), None),
            );
            x += bw_s + s.px(4.0);
        }
        self.emit_button(
            out,
            "map_paper",
            UiRect::new(x, row1_y, s.px(56.0), s.px(24.0)),
            (
                if snap.paper_mode {
                    "Бумага"
                } else {
                    "3D"
                },
                10.5,
            ),
            (true, snap.paper_mode),
            (Some(UiAction::TogglePaperMode), None),
        );

        let row2_y = mr.y + s.px(58.0);
        let presets = [(0u8, "Утро"), (1, "День"), (2, "Закат"), (3, "Ночь")];
        let mut tx = mr.x + s.px(8.0);
        for (idx, lbl) in presets {
            let bw_s = s.px(54.0);
            self.emit_button(
                out,
                &format!("time_preset_{idx}"),
                UiRect::new(tx, row2_y, bw_s, s.px(22.0)),
                (lbl, 10.5),
                (true, snap.lighting_preset == idx),
                (Some(UiAction::SetTimePreset(idx)), None),
            );
            tx += bw_s + s.px(4.0);
        }
        if let Some((cid, cx, cz)) = snap.capital_pos {
            self.emit_button(
                out,
                "focus_capital",
                UiRect::new(tx, row2_y, s.px(56.0), s.px(22.0)),
                ("Столица", 10.0),
                (true, false),
                (
                    Some(UiAction::FocusProvince {
                        id: cid,
                        x: cx,
                        z: cz,
                    }),
                    None,
                ),
            );
        }
    }

    pub(super) fn draw_country_picker(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        _b: &LayoutBoundsReport,
        snap: &UiSnapshot,
    ) {
        let s = self.scale;
        let pr = UiRect::new(
            s.px(10.0),
            s.px(94.0),
            s.px(260.0),
            s.px(46.0 + snap.countries.len() as f32 * 32.0),
        );
        self.emit_panel(out, pr, false);
        let hdr = UiRect::new(
            pr.x + s.px(4.0),
            pr.y + s.px(4.0),
            pr.w - s.px(8.0),
            s.px(32.0),
        );
        self.emit_header(out, hdr, "Выбор державы", 14.0);
        let cr = UiRect::new(
            hdr.x + hdr.w - s.px(24.0),
            hdr.y + s.px(5.0),
            s.px(20.0),
            s.px(20.0),
        );
        self.emit_button(
            out,
            "cmd:close_country_picker",
            cr,
            ("", 11.0),
            (true, false),
            (None, None),
        );
        self.emit_close_x(out, cr, ColorRgba::IVORY);

        let mut y = hdr.y + hdr.h + s.px(6.0);
        for c in &snap.countries {
            let br = UiRect::new(pr.x + s.px(38.0), y, pr.w - s.px(48.0), s.px(26.0));
            out.push(UiPrimitive::coat_of_arms(
                UiRect::new(pr.x + s.px(10.0), y, s.px(22.0), s.px(26.0)),
                c.owner_id,
                c.color,
                false,
            ));
            self.emit_button(
                out,
                &format!("pick_c_{}", c.owner_id),
                br,
                (&c.name_ru, 12.0),
                (true, c.owner_id == snap.country_id),
                (Some(UiAction::SelectPlayerCountry(c.owner_id)), None),
            );
            y += s.px(30.0);
        }
    }
}
