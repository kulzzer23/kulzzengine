use super::GameUiEngine;
use crate::draw_list::{UiDrawBatch, UiPrimitive, UiRect};
use crate::input::{HitRegion, TooltipTarget};
use crate::snapshot::{
    UiAction, UiDrawerTab, UiSnapshot, format_clean, format_compact_pop, format_signed_clean,
    format_signed_percent,
};
use crate::style::{ColorRgba, FontRole};

impl GameUiEngine {
    pub(super) fn draw_drawer(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        batches: &mut Vec<UiDrawBatch>,
        dr: UiRect,
        tab: UiDrawerTab,
        snap: &UiSnapshot,
    ) {
        let s = self.scale;
        self.emit_panel(out, dr, true);

        let title = match tab {
            UiDrawerTab::Country => "Держава",
            UiDrawerTab::Mechanics => "Механики и Указы",
            UiDrawerTab::Economy => "Экономика и ресурсы",
            UiDrawerTab::Population => "Население державы",
            UiDrawerTab::Journal => "Журнал и провинции",
            UiDrawerTab::Modules => "Модули",
        };
        let hdr = UiRect::new(
            dr.x + s.px(14.0),
            dr.y + s.px(8.0),
            dr.w - s.px(28.0),
            s.px(38.0),
        );
        self.emit_header(out, hdr, title, 16.5);

        let close_r = UiRect::new(
            hdr.x + hdr.w - s.px(26.0),
            hdr.y + s.px(8.0),
            s.px(22.0),
            s.px(22.0),
        );
        self.emit_button(
            out,
            "cmd:close_drawer",
            close_r,
            ("", 11.0),
            (true, false),
            (None, None),
        );
        self.emit_close_x(out, close_r, ColorRgba::IVORY);

        let body = UiRect::new(
            dr.x + s.px(16.0),
            hdr.y + hdr.h + s.px(8.0),
            dr.w - s.px(32.0),
            dr.h - s.px(62.0),
        );
        let scroll_id = format!("scroll_drawer_{tab:?}");
        let scroll_y = self.input.scroll_of(&scroll_id);
        let mut inner_prims = Vec::new();
        let mut y = body.y - scroll_y;
        let x = body.x;
        let w = body.w - s.px(10.0);

        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));
        let jade = self.style_color("jade", ColorRgba::from_rgba8(92, 194, 138, 255));
        let ruby = self.style_color("ruby", ColorRgba::from_rgba8(212, 91, 91, 255));
        let turq = self.style_color("turquoise", ColorRgba::from_rgba8(60, 139, 132, 255));

        match tab {
            UiDrawerTab::Country => {
                inner_prims.push(UiPrimitive::coat_of_arms(
                    UiRect::new(x, y, s.px(44.0), s.px(50.0)),
                    snap.country_id,
                    snap.country_color,
                    false,
                ));
                self.text.emit_text(
                    &mut inner_prims,
                    &snap.country_name,
                    UiRect::new(x + s.px(54.0), y + s.px(2.0), w - s.px(54.0), 0.0),
                    (FontRole::Display, s.text_px(16.5)),
                    ivory,
                    true,
                );
                self.text.emit_text(
                    &mut inner_prims,
                    &format!(
                        "Провинций: {} • Население: {}",
                        snap.province_count,
                        format_compact_pop(snap.total_population)
                    ),
                    UiRect::new(x + s.px(54.0), y + s.px(24.0), w - s.px(54.0), 0.0),
                    (FontRole::Ui, s.text_px(11.5)),
                    sec,
                    false,
                );
                self.text.emit_text(
                    &mut inner_prims,
                    &format!(
                        "Казна: {} ({}/м)",
                        format_clean(snap.treasury_raw),
                        format_signed_clean(snap.net_treasury_delta_raw)
                    ),
                    UiRect::new(x + s.px(54.0), y + s.px(40.0), w - s.px(54.0), 0.0),
                    (FontRole::Ui, s.text_px(12.0)),
                    ColorRgba::from_rgba8(223, 194, 134, 255),
                    false,
                );
                y += s.px(60.0);

                inner_prims.push(UiPrimitive::slice_3h(
                    UiRect::new(x, y, w, s.px(14.0)),
                    "gfx/ui/frames/divider_ornate.png".to_string(),
                    0.14,
                    0.09,
                    ColorRgba::WHITE,
                ));
                y += s.px(18.0);

                // Блок налога + кастомный слайдер.
                let tax_box = UiRect::new(x, y, w, s.px(74.0));
                inner_prims.push(
                    UiPrimitive::sdf_panel(
                        tax_box,
                        ColorRgba::from_rgba8(18, 24, 30, 220),
                        ColorRgba::from_rgba8(14, 19, 24, 220),
                        bronze,
                        s.stroke_px(1.0),
                    )
                    .with_style(s.px(2.0), false, 0.0),
                );
                self.text.emit_text(
                    &mut inner_prims,
                    "Налоговая ставка державы",
                    UiRect::new(
                        tax_box.x + s.px(10.0),
                        tax_box.y + s.px(8.0),
                        w - s.px(60.0),
                        0.0,
                    ),
                    (FontRole::Display, s.text_px(13.5)),
                    ivory,
                    false,
                );
                self.text.emit_text(
                    &mut inner_prims,
                    &format!("{}%", (snap.tax_rate_raw * 100) / 10_000),
                    UiRect::new(
                        tax_box.x + tax_box.w - s.px(42.0),
                        tax_box.y + s.px(8.0),
                        s.px(36.0),
                        0.0,
                    ),
                    (FontRole::Mono, s.text_px(13.0)),
                    ColorRgba::from_rgba8(223, 194, 134, 255),
                    false,
                );

                let track = UiRect::new(
                    tax_box.x + s.px(10.0),
                    tax_box.y + s.px(34.0),
                    tax_box.w - s.px(20.0),
                    s.px(8.0),
                );
                let max_r = snap.max_tax_rate_raw.max(10_000);
                let frac = (snap.tax_rate_raw as f32 / max_r as f32).clamp(0.0, 1.0);
                inner_prims.push(
                    UiPrimitive::sdf_panel(
                        track,
                        ColorRgba::from_rgba8(10, 14, 18, 255),
                        ColorRgba::from_rgba8(10, 14, 18, 255),
                        bronze,
                        s.stroke_px(1.0),
                    )
                    .with_style(s.px(2.0), false, 0.0),
                );
                if frac > 0.01 {
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            UiRect::new(
                                track.x + 1.0,
                                track.y + 1.0,
                                (track.w - 2.0) * frac,
                                track.h - 2.0,
                            ),
                            turq,
                            turq,
                            ColorRgba::TRANSPARENT,
                            0.0,
                        )
                        .with_style(0.0, false, 0.0),
                    );
                }
                let thumb_x = track.x + track.w * frac;
                inner_prims.push(
                    UiPrimitive::sdf_panel(
                        UiRect::new(
                            thumb_x - s.px(6.0),
                            track.y - s.px(3.0),
                            s.px(12.0),
                            s.px(14.0),
                        ),
                        ColorRgba::from_rgba8(223, 194, 134, 255),
                        bronze,
                        ColorRgba::from_rgba8(10, 13, 18, 255),
                        s.stroke_px(1.0),
                    )
                    .with_style(s.px(2.0), false, 0.0),
                );
                self.input.hit_regions.push(HitRegion {
                    id: "slider_tax".to_string(),
                    rect: UiRect::new(track.x, track.y - s.px(8.0), track.w, s.px(24.0)),
                    action: None,
                    tooltip: None,
                    scroll_container_id: None,
                    slider_country_id: Some((snap.country_id, max_r)),
                });

                self.text.emit_text(
                    &mut inner_prims,
                    &format!(
                        "Налоги: {}/м",
                        format_signed_clean(snap.monthly_tax_income_raw)
                    ),
                    UiRect::new(tax_box.x + s.px(10.0), tax_box.y + s.px(50.0), w * 0.5, 0.0),
                    (FontRole::Ui, s.text_px(11.5)),
                    jade,
                    false,
                );
                let up_col = if snap.monthly_upkeep_raw > 0 {
                    ruby
                } else {
                    sec
                };
                self.text.emit_text(
                    &mut inner_prims,
                    &format!(
                        "Содержание: {}/м",
                        format_signed_clean(-snap.monthly_upkeep_raw)
                    ),
                    UiRect::new(
                        tax_box.x + s.px(130.0),
                        tax_box.y + s.px(50.0),
                        w * 0.5,
                        0.0,
                    ),
                    (FontRole::Ui, s.text_px(11.5)),
                    up_col,
                    false,
                );
                y += s.px(82.0);

                inner_prims.push(UiPrimitive::slice_3h(
                    UiRect::new(x, y, w, s.px(14.0)),
                    "gfx/ui/frames/divider_ornate.png".to_string(),
                    0.14,
                    0.09,
                    ColorRgba::WHITE,
                ));
                y += s.px(18.0);

                self.text.emit_text(
                    &mut inner_prims,
                    "Сводка модификаторов",
                    UiRect::new(x, y, w, 0.0),
                    (FontRole::Display, s.text_px(13.5)),
                    ivory,
                    false,
                );
                y += s.px(22.0);
                let pills = [
                    format!("Налог: {}", format_signed_percent(snap.tax_income_mult_raw)),
                    format!(
                        "Рост Попов: {}",
                        format_signed_percent(snap.pop_growth_mult_raw)
                    ),
                    format!("Дрейф: {}", format_signed_clean(snap.stability_drift_raw)),
                ];
                let pw = (w - s.px(8.0)) / 3.0;
                for (pi, ptxt) in pills.iter().enumerate() {
                    let pr = UiRect::new(x + pi as f32 * (pw + s.px(4.0)), y, pw, s.px(24.0));
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            pr,
                            ColorRgba::from_rgba8(18, 24, 30, 220),
                            ColorRgba::from_rgba8(14, 19, 24, 220),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(2.0), false, 0.0),
                    );
                    self.text.emit_text(
                        &mut inner_prims,
                        ptxt,
                        UiRect::new(pr.x + s.px(6.0), pr.y + s.px(5.0), pr.w - s.px(8.0), 0.0),
                        (FontRole::Ui, s.text_px(11.0)),
                        jade,
                        false,
                    );
                }
                y += s.px(32.0);

                self.text.emit_text(
                    &mut inner_prims,
                    "Активные модификаторы",
                    UiRect::new(x, y, w, 0.0),
                    (FontRole::Display, s.text_px(13.5)),
                    ivory,
                    false,
                );
                y += s.px(22.0);
                for m in &snap.active_modifiers {
                    let eff_row = s.text_px(18.0);
                    let mh = s.text_px(30.0) + m.effects.len() as f32 * eff_row;
                    let mr = UiRect::new(x, y, w, mh);
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            mr,
                            ColorRgba::from_rgba8(18, 24, 30, 220),
                            ColorRgba::from_rgba8(14, 19, 24, 220),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(2.0), false, 0.0),
                    );
                    let dur = m
                        .days_remaining
                        .map(|d| format!("({d} дн.)"))
                        .unwrap_or_else(|| format!("— {}", m.source_ru));
                    self.text.emit_text(
                        &mut inner_prims,
                        &format!("{} {}", m.name_ru, dur),
                        UiRect::new(mr.x + s.px(8.0), mr.y + s.px(6.0), w - s.px(16.0), 0.0),
                        (FontRole::Ui, s.text_px(12.0)),
                        ColorRgba::from_rgba8(223, 194, 134, 255),
                        false,
                    );
                    for (ei, (en, ev)) in m.effects.iter().enumerate() {
                        let vs = if en.contains("Дрейф") {
                            format_signed_clean(*ev)
                        } else {
                            format_signed_percent(*ev)
                        };
                        let ec = if *ev >= 0 { jade } else { ruby };
                        self.text.emit_text(
                            &mut inner_prims,
                            &format!("• {en}: {vs}"),
                            UiRect::new(
                                mr.x + s.px(12.0),
                                mr.y + s.text_px(26.0) + ei as f32 * eff_row,
                                w - s.px(20.0),
                                0.0,
                            ),
                            (FontRole::Ui, s.text_px(11.5)),
                            ec,
                            false,
                        );
                    }
                    y += mh + s.px(6.0);
                }
            }
            UiDrawerTab::Mechanics => {
                for g in &snap.gauges {
                    let gh = s.text_px(56.0);
                    let gr = UiRect::new(x, y, w, gh);
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            gr,
                            ColorRgba::from_rgba8(18, 24, 30, 220),
                            ColorRgba::from_rgba8(14, 19, 24, 220),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(2.0), false, 0.0),
                    );
                    self.text.emit_text(
                        &mut inner_prims,
                        &g.name_ru,
                        UiRect::new(gr.x + s.px(10.0), gr.y + s.px(8.0), w * 0.6, 0.0),
                        (FontRole::Display, s.text_px(14.0)),
                        ivory,
                        false,
                    );
                    self.text.emit_text(
                        &mut inner_prims,
                        &format!(
                            "{} ({}/м)",
                            format_clean(g.value_raw),
                            format_signed_clean(g.total_drift_raw)
                        ),
                        UiRect::new(
                            gr.x + gr.w - s.px(120.0),
                            gr.y + s.px(8.0),
                            s.px(112.0),
                            0.0,
                        ),
                        (FontRole::Mono, s.text_px(12.0)),
                        ColorRgba::from_rgba8(223, 194, 134, 255),
                        false,
                    );

                    let span = (g.max_raw - g.min_raw).max(1) as f32;
                    let frac = ((g.value_raw - g.min_raw) as f32 / span).clamp(0.0, 1.0);
                    let bar = UiRect::new(
                        gr.x + s.px(10.0),
                        gr.y + s.text_px(32.0),
                        gr.w - s.px(20.0),
                        s.px(12.0),
                    );
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            bar,
                            ColorRgba::from_rgba8(10, 14, 18, 255),
                            ColorRgba::from_rgba8(10, 14, 18, 255),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(1.0), false, 0.0),
                    );
                    if frac > 0.01 {
                        inner_prims.push(
                            UiPrimitive::sdf_panel(
                                UiRect::new(
                                    bar.x + 1.0,
                                    bar.y + 1.0,
                                    (bar.w - 2.0) * frac,
                                    bar.h - 2.0,
                                ),
                                ColorRgba::from_rgba8(223, 194, 134, 255),
                                bronze,
                                ColorRgba::TRANSPARENT,
                                0.0,
                            )
                            .with_style(0.0, false, 0.0),
                        );
                    }
                    y += gh + s.px(8.0);
                    for d in &g.actions {
                        y = self.emit_decree_card(&mut inner_prims, x, y, w, snap.country_id, d);
                    }
                }

                // Накопленные спецресурсы Pool.
                for (pi, p) in snap.pools.iter().enumerate() {
                    let ph = s.text_px(56.0);
                    let pr = UiRect::new(x, y, w, ph);
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            pr,
                            ColorRgba::from_rgba8(18, 24, 30, 220),
                            ColorRgba::from_rgba8(14, 19, 24, 220),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(2.0), false, 0.0),
                    );
                    self.text.emit_text(
                        &mut inner_prims,
                        &p.name_ru,
                        UiRect::new(pr.x + s.px(10.0), pr.y + s.px(8.0), w * 0.6, 0.0),
                        (FontRole::Display, s.text_px(14.0)),
                        ivory,
                        false,
                    );
                    self.text.emit_text(
                        &mut inner_prims,
                        &format!(
                            "{} / {} (+{}/м)",
                            format_clean(p.value_raw),
                            format_clean(p.max_raw),
                            format_clean(p.monthly_income_raw)
                        ),
                        UiRect::new(
                            pr.x + pr.w - s.px(160.0),
                            pr.y + s.px(8.0),
                            s.px(152.0),
                            0.0,
                        ),
                        (FontRole::Mono, s.text_px(12.0)),
                        ColorRgba::from_rgba8(223, 194, 134, 255),
                        false,
                    );

                    let span = (p.max_raw - p.min_raw).max(1) as f32;
                    let frac = ((p.value_raw - p.min_raw) as f32 / span).clamp(0.0, 1.0);
                    let bar = UiRect::new(
                        pr.x + s.px(10.0),
                        pr.y + s.text_px(32.0),
                        pr.w - s.px(20.0),
                        s.px(12.0),
                    );
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            bar,
                            ColorRgba::from_rgba8(10, 14, 18, 255),
                            ColorRgba::from_rgba8(10, 14, 18, 255),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(1.0), false, 0.0),
                    );
                    if frac > 0.01 {
                        inner_prims.push(
                            UiPrimitive::sdf_panel(
                                UiRect::new(
                                    bar.x + 1.0,
                                    bar.y + 1.0,
                                    (bar.w - 2.0) * frac,
                                    bar.h - 2.0,
                                ),
                                turq,
                                turq,
                                ColorRgba::TRANSPARENT,
                                0.0,
                            )
                            .with_style(0.0, false, 0.0),
                        );
                    }
                    self.input.hit_regions.push(HitRegion {
                        id: format!("pool_{pi}"),
                        rect: pr,
                        action: None,
                        tooltip: Some(TooltipTarget::Pool(pi)),
                        scroll_container_id: None,
                        slider_country_id: None,
                    });
                    y += ph + s.px(8.0);
                    for d in &p.actions {
                        y = self.emit_decree_card(&mut inner_prims, x, y, w, snap.country_id, d);
                    }
                }

                // Советы фракций Council.
                for (ci, c) in snap.councils.iter().enumerate() {
                    let seat_row = s.text_px(30.0);
                    let ch = s.text_px(38.0) + c.seats.len() as f32 * seat_row;
                    let cr = UiRect::new(x, y, w, ch);
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            cr,
                            ColorRgba::from_rgba8(18, 24, 30, 220),
                            ColorRgba::from_rgba8(14, 19, 24, 220),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(2.0), false, 0.0),
                    );
                    self.text.emit_text(
                        &mut inner_prims,
                        &c.name_ru,
                        UiRect::new(cr.x + s.px(10.0), cr.y + s.px(7.0), w - s.px(20.0), 0.0),
                        (FontRole::Display, s.text_px(14.0)),
                        ivory,
                        false,
                    );
                    for (si, seat) in c.seats.iter().enumerate() {
                        let sy = cr.y + s.text_px(30.0) + si as f32 * seat_row;
                        let seat_rect =
                            UiRect::new(cr.x + s.px(6.0), sy, w - s.px(12.0), s.text_px(28.0));
                        let loy_frac = ((seat.loyalty_raw as f32) / 10_000.0).clamp(0.0, 1.0);
                        let loy_col = if loy_frac >= 0.7 {
                            jade
                        } else if loy_frac <= 0.3 {
                            ruby
                        } else {
                            sec
                        };
                        self.text.emit_text(
                            &mut inner_prims,
                            &seat.name_ru,
                            UiRect::new(
                                seat_rect.x + s.px(6.0),
                                seat_rect.y + s.px(5.0),
                                w * 0.45,
                                0.0,
                            ),
                            (FontRole::Ui, s.text_px(12.0)),
                            ivory,
                            false,
                        );
                        self.text.emit_text(
                            &mut inner_prims,
                            &format!(
                                "Влияние {}  •  Лояльность {}",
                                format_clean(seat.influence_raw),
                                format_clean(seat.loyalty_raw)
                            ),
                            UiRect::new(
                                seat_rect.x + s.px(6.0) + w * 0.32,
                                seat_rect.y + s.px(6.0),
                                w * 0.5,
                                0.0,
                            ),
                            (FontRole::Mono, s.text_px(11.0)),
                            loy_col,
                            false,
                        );
                        self.input.hit_regions.push(HitRegion {
                            id: format!("council_{ci}_seat_{si}"),
                            rect: seat_rect,
                            action: None,
                            tooltip: Some(TooltipTarget::CouncilSeat {
                                council: ci,
                                seat: si,
                            }),
                            scroll_container_id: None,
                            slider_country_id: None,
                        });
                    }
                    y += ch + s.px(8.0);
                    for d in &c.actions {
                        y = self.emit_decree_card(&mut inner_prims, x, y, w, snap.country_id, d);
                    }
                }

                // Многофазные кризисы Situation.
                for (si, sit) in snap.situations.iter().enumerate() {
                    let sh = s.text_px(64.0);
                    let sr = UiRect::new(x, y, w, sh);
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            sr,
                            ColorRgba::from_rgba8(18, 24, 30, 220),
                            ColorRgba::from_rgba8(14, 19, 24, 220),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(2.0), false, 0.0),
                    );
                    let phase_txt = sit.phase_name.as_deref().unwrap_or("—");
                    let title_col = if sit.active { ivory } else { sec };
                    self.text.emit_text(
                        &mut inner_prims,
                        &format!("{} — {phase_txt}", sit.name_ru),
                        UiRect::new(sr.x + s.px(10.0), sr.y + s.px(7.0), w * 0.7, 0.0),
                        (FontRole::Display, s.text_px(13.5)),
                        title_col,
                        false,
                    );
                    let status = if sit.active {
                        format!(
                            "{} ({}/м)",
                            format_clean(sit.value_raw),
                            format_signed_clean(sit.drift_raw)
                        )
                    } else {
                        "Завершено".to_string()
                    };
                    self.text.emit_text(
                        &mut inner_prims,
                        &status,
                        UiRect::new(
                            sr.x + sr.w - s.px(150.0),
                            sr.y + s.px(7.0),
                            s.px(142.0),
                            0.0,
                        ),
                        (FontRole::Mono, s.text_px(11.5)),
                        ColorRgba::from_rgba8(223, 194, 134, 255),
                        false,
                    );

                    let span = (sit.max_raw - sit.min_raw).max(1) as f32;
                    let frac = ((sit.value_raw - sit.min_raw) as f32 / span).clamp(0.0, 1.0);
                    let bar = UiRect::new(
                        sr.x + s.px(10.0),
                        sr.y + s.text_px(30.0),
                        sr.w - s.px(20.0),
                        s.px(12.0),
                    );
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            bar,
                            ColorRgba::from_rgba8(10, 14, 18, 255),
                            ColorRgba::from_rgba8(10, 14, 18, 255),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(1.0), false, 0.0),
                    );
                    if frac > 0.01 {
                        inner_prims.push(
                            UiPrimitive::sdf_panel(
                                UiRect::new(
                                    bar.x + 1.0,
                                    bar.y + 1.0,
                                    (bar.w - 2.0) * frac,
                                    bar.h - 2.0,
                                ),
                                ruby,
                                ruby,
                                ColorRgba::TRANSPARENT,
                                0.0,
                            )
                            .with_style(0.0, false, 0.0),
                        );
                    }
                    // Деления фаз на полосе прогресса.
                    for phase in &sit.phases {
                        if phase.is_active {
                            continue;
                        }
                        let px_frac = ((phase.min_raw - sit.min_raw) as f32 / span).clamp(0.0, 1.0);
                        let tick = UiRect::new(
                            bar.x + bar.w * px_frac,
                            bar.y - s.px(2.0),
                            s.stroke_px(1.0),
                            bar.h + s.px(4.0),
                        );
                        inner_prims.push(
                            UiPrimitive::sdf_panel(tick, sec, sec, ColorRgba::TRANSPARENT, 0.0)
                                .with_style(0.0, false, 0.0),
                        );
                    }
                    self.input.hit_regions.push(HitRegion {
                        id: format!("situation_{si}"),
                        rect: sr,
                        action: None,
                        tooltip: Some(TooltipTarget::Situation(si)),
                        scroll_container_id: None,
                        slider_country_id: None,
                    });
                    y += sh + s.px(8.0);
                    for d in &sit.actions {
                        y = self.emit_decree_card(&mut inner_prims, x, y, w, snap.country_id, d);
                    }
                }
                if !snap.decrees.is_empty() {
                    inner_prims.push(UiPrimitive::slice_3h(
                        UiRect::new(x, y, w, s.px(14.0)),
                        "gfx/ui/frames/divider_ornate.png".to_string(),
                        0.14,
                        0.09,
                        ColorRgba::WHITE,
                    ));
                    y += s.px(18.0);
                    self.text.emit_text(
                        &mut inner_prims,
                        "Указы управления",
                        UiRect::new(x, y, w, 0.0),
                        (FontRole::Display, s.text_px(14.5)),
                        ivory,
                        false,
                    );
                    y += s.px(22.0);
                    for d in &snap.decrees {
                        y = self.emit_decree_card(&mut inner_prims, x, y, w, snap.country_id, d);
                    }
                }
            }
            UiDrawerTab::Economy => {
                for g in &snap.goods {
                    let gh = s.px(66.0);
                    let gr = UiRect::new(x, y, w, gh);
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            gr,
                            ColorRgba::from_rgba8(18, 24, 30, 220),
                            ColorRgba::from_rgba8(14, 19, 24, 220),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(2.0), false, 0.0),
                    );
                    inner_prims.push(UiPrimitive::sprite(
                        UiRect::new(gr.x + s.px(8.0), gr.y + s.px(8.0), s.px(30.0), s.px(30.0)),
                        g.icon_path.clone(),
                        ColorRgba::WHITE,
                        false,
                    ));
                    self.text.emit_text(
                        &mut inner_prims,
                        &g.name_ru,
                        UiRect::new(gr.x + s.px(44.0), gr.y + s.px(8.0), w - s.px(130.0), 0.0),
                        (FontRole::Display, s.text_px(14.0)),
                        ivory,
                        false,
                    );
                    let nc = if g.net_delta_raw > 0 {
                        jade
                    } else if g.net_delta_raw < 0 {
                        ruby
                    } else {
                        sec
                    };
                    self.text.emit_text(
                        &mut inner_prims,
                        &format!(
                            "{} ({}/м)",
                            format_clean(g.amount_raw),
                            format_signed_clean(g.net_delta_raw)
                        ),
                        UiRect::new(
                            gr.x + gr.w - s.px(110.0),
                            gr.y + s.px(10.0),
                            s.px(102.0),
                            0.0,
                        ),
                        (FontRole::Mono, s.text_px(12.0)),
                        nc,
                        false,
                    );
                    self.text.emit_text(
                        &mut inner_prims,
                        &format!(
                            "+RGO {}  +Зд. {}  −Зд. {}  −Поп {}",
                            format_clean(g.from_rgo_raw),
                            format_clean(g.from_buildings_raw),
                            format_clean(g.to_buildings_raw),
                            format_clean(g.to_pops_raw)
                        ),
                        UiRect::new(gr.x + s.px(10.0), gr.y + s.px(44.0), w - s.px(20.0), 0.0),
                        (FontRole::Ui, s.text_px(10.5)),
                        sec,
                        false,
                    );
                    y += gh + s.px(6.0);
                }
            }
            UiDrawerTab::Population => {
                self.text.emit_text(
                    &mut inner_prims,
                    &format!(
                        "Всего жителей: {}",
                        format_compact_pop(snap.total_population)
                    ),
                    UiRect::new(x, y, w, 0.0),
                    (FontRole::Display, s.text_px(14.5)),
                    ivory,
                    false,
                );
                y += s.px(24.0);
                let seg = UiRect::new(x, y, w, s.px(16.0));
                inner_prims.push(
                    UiPrimitive::sdf_panel(
                        seg,
                        ColorRgba::from_rgba8(10, 14, 18, 255),
                        ColorRgba::from_rgba8(10, 14, 18, 255),
                        bronze,
                        s.stroke_px(1.0),
                    )
                    .with_style(s.px(2.0), false, 0.0),
                );
                let tot = snap.total_population.max(1) as f32;
                let mut sx = seg.x + 1.0;
                for p in &snap.pop_strata {
                    let pw = (seg.w - 2.0) * (p.total_size as f32 / tot);
                    if pw > 1.0 {
                        let c = ColorRgba::from_rgba8(p.color[0], p.color[1], p.color[2], 255);
                        inner_prims.push(
                            UiPrimitive::sdf_panel(
                                UiRect::new(sx, seg.y + 1.0, pw, seg.h - 2.0),
                                c,
                                c,
                                ColorRgba::TRANSPARENT,
                                0.0,
                            )
                            .with_style(0.0, false, 0.0),
                        );
                        sx += pw;
                    }
                }
                y += s.px(24.0);
                for p in &snap.pop_strata {
                    let ph = s.px(52.0);
                    let pr = UiRect::new(x, y, w, ph);
                    inner_prims.push(
                        UiPrimitive::sdf_panel(
                            pr,
                            ColorRgba::from_rgba8(18, 24, 30, 220),
                            ColorRgba::from_rgba8(14, 19, 24, 220),
                            bronze,
                            s.stroke_px(1.0),
                        )
                        .with_style(s.px(2.0), false, 0.0),
                    );
                    let pct = (p.total_size as f32 / tot) * 100.0;
                    self.text.emit_text(
                        &mut inner_prims,
                        &format!(
                            "{} — {} ({pct:.1}%)",
                            p.name_ru,
                            format_compact_pop(p.total_size)
                        ),
                        UiRect::new(pr.x + s.px(10.0), pr.y + s.px(6.0), w - s.px(20.0), 0.0),
                        (FontRole::Display, s.text_px(13.0)),
                        ivory,
                        false,
                    );
                    let hp = (p.avg_happiness_raw * 100) / 10_000;
                    let lt = (p.avg_literacy_raw * 100) / 10_000;
                    self.text.emit_text(
                        &mut inner_prims,
                        &format!(
                            "Счастье: {hp}%  •  Грамотность: {lt}%  •  Вес: {}",
                            format_clean(p.political_weight_raw)
                        ),
                        UiRect::new(pr.x + s.px(10.0), pr.y + s.px(28.0), w - s.px(20.0), 0.0),
                        (FontRole::Ui, s.text_px(11.0)),
                        sec,
                        false,
                    );
                    y += ph + s.px(6.0);
                }
            }
            UiDrawerTab::Modules => {
                let _ = self.draw_modules_tab(
                    &mut inner_prims,
                    UiRect::new(x, y, w, body.h),
                    snap,
                );
            }
            UiDrawerTab::Journal => {
                self.text.emit_text(
                    &mut inner_prims,
                    "Хроника событий",
                    UiRect::new(x, y, w, 0.0),
                    (FontRole::Display, s.text_px(14.0)),
                    ivory,
                    false,
                );
                y += s.px(22.0);
                for j in snap.journal.iter().take(10) {
                    self.text.emit_text(
                        &mut inner_prims,
                        &format!("Д.{}: {}", j.day, j.message),
                        UiRect::new(x, y, w, 0.0),
                        (FontRole::Ui, s.text_px(11.5)),
                        ivory,
                        false,
                    );
                    y += s.px(18.0);
                }
                inner_prims.push(UiPrimitive::slice_3h(
                    UiRect::new(x, y, w, s.px(14.0)),
                    "gfx/ui/frames/divider_ornate.png".to_string(),
                    0.14,
                    0.09,
                    ColorRgba::WHITE,
                ));
                y += s.px(18.0);
                self.text.emit_text(
                    &mut inner_prims,
                    &format!("Провинции державы ({})", snap.provinces.len()),
                    UiRect::new(x, y, w, 0.0),
                    (FontRole::Display, s.text_px(14.0)),
                    ivory,
                    false,
                );
                y += s.px(22.0);
                for p in &snap.provinces {
                    let br = UiRect::new(x, y, w, s.px(28.0));
                    self.emit_button(
                        out,
                        &format!("j_prov_{}", p.id),
                        br,
                        (
                            &format!(
                                "{} • Налог {} • {}",
                                p.name,
                                format_clean(p.tax_raw),
                                format_compact_pop(p.population)
                            ),
                            11.5,
                        ),
                        (
                            true,
                            snap.selected_province
                                .as_ref()
                                .is_some_and(|sp| sp.id == p.id),
                        ),
                        (
                            Some(UiAction::FocusProvince {
                                id: p.id,
                                x: p.center_x,
                                z: p.center_z,
                            }),
                            None,
                        ),
                    );
                    y += s.px(32.0);
                }
            }
        }

        let content_h = (y + scroll_y - body.y).max(0.0);
        let max_scroll = (content_h - body.h).max(0.0);
        self.input
            .scroll_regions
            .push((scroll_id, body, max_scroll));

        if max_scroll > 1.0 {
            let sb_track = UiRect::new(body.x + body.w - s.px(6.0), body.y, s.px(5.0), body.h);
            out.push(
                UiPrimitive::sdf_panel(
                    sb_track,
                    ColorRgba::from_rgba8(12, 16, 20, 255),
                    ColorRgba::from_rgba8(12, 16, 20, 255),
                    ColorRgba::TRANSPARENT,
                    0.0,
                )
                .with_style(s.px(2.0), false, 0.0),
            );
            let thumb_h = (body.h * (body.h / content_h)).max(s.px(24.0));
            let thumb_y = body.y + (scroll_y / max_scroll) * (body.h - thumb_h);
            out.push(
                UiPrimitive::sdf_panel(
                    UiRect::new(sb_track.x, thumb_y, sb_track.w, thumb_h),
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
            primitives: inner_prims,
        });
    }

    fn emit_decree_card(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        x: f32,
        y: f32,
        w: f32,
        country_id: u16,
        d: &crate::snapshot::UiDecree,
    ) -> f32 {
        let s = self.scale;
        let line_h = s.text_px(18.0);
        let h = s.text_px(74.0) + d.effects.len() as f32 * line_h;
        let r = UiRect::new(x, y, w, h);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let jade = self.style_color("jade", ColorRgba::from_rgba8(92, 194, 138, 255));
        let ruby = self.style_color("ruby", ColorRgba::from_rgba8(212, 91, 91, 255));
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));

        out.push(
            UiPrimitive::sdf_panel(
                r,
                ColorRgba::from_rgba8(22, 29, 36, 225),
                ColorRgba::from_rgba8(16, 21, 26, 225),
                bronze,
                s.stroke_px(1.0),
            )
            .with_style(s.px(2.0), true, 0.0),
        );
        out.push(UiPrimitive::sprite(
            UiRect::new(r.x + s.px(8.0), r.y + s.px(8.0), s.px(32.0), s.px(32.0)),
            "gfx/ui/icons/seal.png".to_string(),
            ColorRgba::WHITE,
            false,
        ));
        self.text.emit_text(
            out,
            &d.label_ru,
            UiRect::new(r.x + s.px(46.0), r.y + s.px(10.0), w - s.px(54.0), 0.0),
            (FontRole::Display, s.text_px(14.0)),
            ivory,
            false,
        );

        let cost_txt = if d.cost_parts.is_empty() {
            "бесплатно".to_string()
        } else {
            d.cost_parts
                .iter()
                .map(|(t, _)| t.as_str())
                .collect::<Vec<_>>()
                .join("  ")
        };
        let cost_ok = d.cost_parts.iter().all(|(_, ok)| *ok);
        self.text.emit_text(
            out,
            &format!("Цена: {cost_txt}"),
            UiRect::new(r.x + s.px(10.0), r.y + s.px(42.0), w - s.px(20.0), 0.0),
            (FontRole::Ui, s.text_px(11.0)),
            if cost_ok { jade } else { ruby },
            false,
        );

        let mut ey = r.y + s.text_px(58.0);
        for eff in &d.effects {
            let ec = match eff.positive {
                Some(true) => jade,
                Some(false) => ruby,
                None => sec,
            };
            self.text.emit_text(
                out,
                &format!("• {}", eff.text_ru),
                UiRect::new(r.x + s.px(10.0), ey, w - s.px(140.0), 0.0),
                (FontRole::Ui, s.text_px(11.5)),
                ec,
                false,
            );
            ey += line_h;
        }

        let btn_lbl = if d.cooldown_days > 0 {
            format!("КД {} дн.", d.cooldown_days)
        } else {
            "Применить".to_string()
        };
        let btn_r = UiRect::new(
            r.x + r.w - s.px(116.0),
            r.y + r.h - s.text_px(34.0),
            s.px(106.0),
            s.text_px(26.0),
        );
        self.emit_button(
            out,
            &format!("decree_{}_{}", d.mechanic_id, d.action_idx),
            btn_r,
            (&btn_lbl, 11.5),
            (d.can_trigger, false),
            (
                Some(UiAction::TriggerDecree {
                    country_id,
                    mechanic_id: d.mechanic_id,
                    action_idx: d.action_idx,
                }),
                None,
            ),
        );
        y + h + s.px(6.0)
    }
}
