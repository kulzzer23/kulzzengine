use super::GameUiEngine;
use crate::draw_list::{UiDrawBatch, UiPrimitive, UiRect};
use crate::input::TooltipTarget;
use crate::snapshot::{UiAction, UiSnapshot, format_clean, format_compact_pop};
use crate::style::{ColorRgba, FontRole};

impl GameUiEngine {
    pub(super) fn draw_province_card(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        batches: &mut Vec<UiDrawBatch>,
        pr: UiRect,
        sel: &crate::snapshot::UiProvince,
        snap: &UiSnapshot,
    ) {
        let player_country_id = snap.country_id;
        let s = self.scale;
        let (expand_margin, attachments, clip_children) =
            self.emit_styled_panel(out, "province_card.gui", "province_card", pr, false);
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let sec = self.style_color("text_secondary", ColorRgba::from_rgba8(169, 164, 151, 255));
        let jade = self.style_color("jade", ColorRgba::from_rgba8(92, 194, 138, 255));

        let hdr = UiRect::new(
            pr.x + s.px(4.0),
            pr.y + s.px(4.0),
            pr.w - s.px(8.0),
            s.px(44.0),
        );
        if sel.is_sea {
            self.emit_header(out, hdr, &sel.name, 15.0);
        } else {
            self.emit_header(out, hdr, "", 15.0);
            out.push(UiPrimitive::coat_of_arms(
                UiRect::new(
                    hdr.x + s.px(10.0),
                    hdr.y + s.px(7.0),
                    s.px(26.0),
                    s.px(30.0),
                ),
                sel.owner,
                sel.owner_color,
                false,
            ));
            self.text.emit_text(
                out,
                &sel.name,
                UiRect::new(
                    hdr.x + s.px(44.0),
                    hdr.y + s.px(13.0),
                    hdr.w - s.px(76.0),
                    0.0,
                ),
                (FontRole::Display, s.text_px(15.0)),
                ivory,
                true,
            );
        }
        let close_r = UiRect::new(
            hdr.x + hdr.w - s.px(26.0),
            hdr.y + s.px(10.0),
            s.px(20.0),
            s.px(20.0),
        );
        self.emit_button(
            out,
            "prov_close",
            close_r,
            ("", 11.0),
            (true, false),
            (Some(UiAction::ClearSelectedProvince), None),
        );
        self.emit_close_x(out, close_r, ivory);

        if sel.is_sea {
            self.text.emit_text(
                out,
                "Морская акватория. Судоходство и флот.",
                UiRect::new(
                    pr.x + s.px(12.0),
                    hdr.y + hdr.h + s.px(12.0),
                    pr.w - s.px(24.0),
                    0.0,
                ),
                (FontRole::Ui, s.text_px(12.0)),
                ColorRgba::from_rgba8(94, 158, 214, 255),
                false,
            );
            self.emit_attachments(
                out,
                batches,
                (pr, expand_margin, clip_children),
                &attachments,
                "province_card",
            );
            return;
        }

        let body = UiRect::new(
            pr.x + s.px(10.0),
            hdr.y + hdr.h + s.px(6.0),
            pr.w - s.px(20.0),
            pr.h - hdr.h - s.px(14.0),
        );
        let mut y = body.y;
        self.text.emit_text(
            out,
            &format!(
                "{} • {} • Налог: {} • Нас.: {}",
                sel.owner_name,
                sel.terrain_ru,
                format_clean(sel.tax_raw),
                format_compact_pop(sel.population)
            ),
            UiRect::new(body.x, y, body.w, 0.0),
            (FontRole::Ui, s.text_px(11.5)),
            ivory,
            false,
        );
        y += s.px(19.0);

        // Дипломатия (Война / Мир) с владельцем чужой провинции.
        if sel.owner != player_country_id && sel.owner != 0 {
            let at_war = snap.active_wars.contains(&sel.owner);
            let btn_r = UiRect::new(body.x, y, s.px(138.0), s.px(22.0));
            let (label, act) = if at_war {
                ("Заключить мир", UiAction::MakePeace(sel.owner))
            } else {
                ("Объявить войну", UiAction::DeclareWar(sel.owner))
            };
            self.emit_button(
                out,
                "prov_war_peace",
                btn_r,
                (label, 10.5),
                (true, false),
                (Some(act), None),
            );
            if at_war {
                self.text.emit_text(
                    out,
                    "В состоянии войны",
                    UiRect::new(
                        body.x + s.px(146.0),
                        y + s.px(4.0),
                        body.w - s.px(146.0),
                        0.0,
                    ),
                    (FontRole::Ui, s.text_px(10.5)),
                    ColorRgba::from_rgba8(224, 96, 96, 255),
                    false,
                );
            }
            y += s.px(26.0);
        }

        // Форт и оккупация.
        if let Some(fort) = &sel.fort {
            let occ_txt = fort
                .occupier_name
                .as_deref()
                .map(|n| format!(" • Оккуп.: {n}"))
                .unwrap_or_default();
            self.text.emit_text(
                out,
                &format!(
                    "Форт ур.{} • Стены {} • Прип. {}{}",
                    fort.fort_level,
                    format_clean(fort.wall_integrity_raw),
                    format_clean(fort.fort_supply_raw),
                    occ_txt
                ),
                UiRect::new(body.x, y, body.w, 0.0),
                (FontRole::Ui, s.text_px(10.5)),
                bronze,
                false,
            );
            y += s.px(17.0);
        }

        // Активный бой в провинции.
        if let Some(combat) = snap.combats.iter().find(|c| c.province_id == sel.id as u32) {
            let cr = UiRect::new(body.x, y, body.w, s.px(36.0));
            out.push(
                UiPrimitive::sdf_panel(
                    cr,
                    ColorRgba::from_rgba8(48, 16, 18, 220),
                    ColorRgba::from_rgba8(32, 12, 14, 220),
                    ColorRgba::from_rgba8(214, 72, 72, 255),
                    s.stroke_px(1.0),
                )
                .with_style(s.px(3.0), false, 0.0),
            );
            let t_a = combat.attacker_tactic.as_deref().unwrap_or("—");
            let t_d = combat.defender_tactic.as_deref().unwrap_or("—");
            self.text.emit_text(
                out,
                &format!(
                    "Бой ({}): {} ({}) vs {} ({})",
                    combat.phase_ru,
                    combat.attacker_name,
                    format_clean(combat.attacker_men_raw),
                    combat.defender_name,
                    format_clean(combat.defender_men_raw)
                ),
                UiRect::new(cr.x + s.px(6.0), cr.y + s.px(3.0), cr.w - s.px(12.0), 0.0),
                (FontRole::Ui, s.text_px(10.0)),
                ivory,
                false,
            );
            self.text.emit_text(
                out,
                &format!("Тактики: {} / {}", t_a, t_d),
                UiRect::new(cr.x + s.px(6.0), cr.y + s.px(18.0), cr.w - s.px(12.0), 0.0),
                (FontRole::Ui, s.text_px(9.5)),
                sec,
                false,
            );
            y += s.px(40.0);
        }

        // Армии в провинции.
        let prov_armies: Vec<_> = snap
            .armies
            .iter()
            .filter(|a| a.province_id == sel.id as u32)
            .collect();
        for a in prov_armies.iter().take(2) {
            let is_sel = snap.selected_army_id == Some(a.id);
            let txt = format!(
                "Армия #{} ({}): {} • Мор. {}% • Прип. {}д",
                a.id,
                a.owner_name,
                format_clean(a.total_manpower_raw),
                a.avg_morale_pct,
                format_clean(a.supply_days_raw),
            );
            self.text.emit_text(
                out,
                &txt,
                UiRect::new(body.x, y + s.px(3.0), body.w - s.px(104.0), 0.0),
                (FontRole::Ui, s.text_px(10.0)),
                ivory,
                false,
            );
            if a.owner == player_country_id {
                let sel_lbl = if is_sel {
                    "Выбр."
                } else {
                    "Выбрать"
                };
                let sel_act = if is_sel {
                    UiAction::SelectArmy(None)
                } else {
                    UiAction::SelectArmy(Some(a.id))
                };
                self.emit_button(
                    out,
                    &format!("prov_army_sel_{}", a.id),
                    UiRect::new(body.x + body.w - s.px(100.0), y, s.px(54.0), s.px(19.0)),
                    (sel_lbl, 9.5),
                    (true, is_sel),
                    (Some(sel_act), None),
                );
                self.emit_button(
                    out,
                    &format!("prov_army_stop_{}", a.id),
                    UiRect::new(body.x + body.w - s.px(42.0), y, s.px(42.0), s.px(19.0)),
                    ("Стоп", 9.5),
                    (a.is_moving && !a.in_combat, false),
                    (Some(UiAction::StopArmy(a.id)), None),
                );
            }
            y += s.px(22.0);
        }

        // Найм полков в своей неоккупированной провинции.
        let occupied = sel.fort.as_ref().is_some_and(|f| f.occupier_id.is_some());
        if sel.owner == player_country_id && !occupied && !snap.unit_types.is_empty() {
            let count = snap.unit_types.len().min(3);
            let btn_w = ((body.w - s.px(8.0)) / count as f32).max(s.px(60.0));
            for (idx, ut) in snap.unit_types.iter().take(3).enumerate() {
                let bx = body.x + idx as f32 * (btn_w + s.px(4.0));
                let can_afford = snap.treasury_raw >= ut.cost_raw;
                let lbl = format!(
                    "+{} ({})",
                    ut.name_ru.chars().take(7).collect::<String>(),
                    format_clean(ut.cost_raw)
                );
                self.emit_button(
                    out,
                    &format!("prov_recruit_{}", ut.id),
                    UiRect::new(bx, y, btn_w, s.px(20.0)),
                    (&lbl, 9.5),
                    (can_afford, false),
                    (
                        Some(UiAction::RecruitArmy {
                            province_id: sel.id as u32,
                            unit_type_id: ut.id,
                            count: 1,
                        }),
                        Some(TooltipTarget::Simple(
                            ut.name_ru.clone(),
                            format!(
                                "Нанять 1 полк ({}) за {} казны",
                                ut.category,
                                format_clean(ut.cost_raw)
                            ),
                        )),
                    ),
                );
            }
            y += s.px(24.0);
        }

        if let (Some(rgo), Some(rgo_icon)) = (&sel.rgo_label, &sel.rgo_icon) {
            out.push(UiPrimitive::sprite(
                UiRect::new(body.x, y, s.px(22.0), s.px(22.0)),
                rgo_icon.clone(),
                ColorRgba::WHITE,
                false,
            ));
            self.text.emit_text(
                out,
                &format!("RGO: {rgo}"),
                UiRect::new(body.x + s.px(26.0), y + s.px(3.0), body.w - s.px(30.0), 0.0),
                (FontRole::Ui, s.text_px(11.5)),
                jade,
                false,
            );
            y += s.px(25.0);
        }

        if !sel.pops.is_empty() && sel.population > 0 {
            let bar_r = UiRect::new(body.x, y, body.w, s.px(8.0));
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
            let mut sx = bar_r.x + 1.0;
            let usable_w = (bar_r.w - 2.0).max(1.0);
            for (_, cnt, rgb) in &sel.pops {
                let sw = (*cnt as f32 / sel.population as f32) * usable_w;
                if sw >= 1.0 {
                    let c = ColorRgba::from_rgba8(rgb[0], rgb[1], rgb[2], 255);
                    out.push(
                        UiPrimitive::sdf_panel(
                            UiRect::new(sx, bar_r.y + 1.0, sw, bar_r.h - 2.0),
                            c,
                            c,
                            ColorRgba::TRANSPARENT,
                            0.0,
                        )
                        .with_style(0.0, false, 0.0),
                    );
                }
                sx += sw;
            }
            y += s.px(11.0);
            let summary: String = sel
                .pops
                .iter()
                .map(|(n, cnt, _)| format!("{n}: {}", format_compact_pop(*cnt)))
                .collect::<Vec<_>>()
                .join(" • ");
            self.text.emit_text(
                out,
                &summary,
                UiRect::new(body.x, y, body.w, 0.0),
                (FontRole::Ui, s.text_px(10.0)),
                sec,
                false,
            );
            y += s.px(16.0);
        }

        self.text.emit_text(
            out,
            "Слоты зданий",
            UiRect::new(body.x, y, body.w, 0.0),
            (FontRole::Display, s.text_px(13.0)),
            ivory,
            false,
        );
        y += s.px(19.0);

        let bld_area = UiRect::new(body.x, y, body.w, (body.y + body.h - y).max(s.px(44.0)));
        let scroll_id = format!("scroll_prov_{}", sel.id);
        let scroll_y = self.input.scroll_of(&scroll_id);
        let mut inner = Vec::new();
        let mut by = bld_area.y - scroll_y;
        let is_own = sel.owner == player_country_id;
        let bw = bld_area.w - s.px(8.0);
        for b in &sel.buildings {
            let bh = s.px(48.0);
            let br = UiRect::new(bld_area.x, by, bw, bh);
            inner.push(
                UiPrimitive::sdf_panel(
                    br,
                    ColorRgba::from_rgba8(18, 24, 30, 220),
                    ColorRgba::from_rgba8(14, 19, 24, 220),
                    bronze,
                    s.stroke_px(1.0),
                )
                .with_style(s.px(2.0), false, 0.0),
            );
            inner.push(UiPrimitive::sprite(
                UiRect::new(br.x + s.px(6.0), br.y + s.px(7.0), s.px(34.0), s.px(34.0)),
                b.icon_path.clone(),
                ColorRgba::WHITE,
                false,
            ));
            self.text.emit_text(
                &mut inner,
                &b.name_ru,
                UiRect::new(br.x + s.px(46.0), br.y + s.px(6.0), br.w - s.px(130.0), 0.0),
                (FontRole::Ui, s.text_px(12.0)),
                ivory,
                false,
            );
            self.text.emit_text(
                &mut inner,
                &b.cost_summary,
                UiRect::new(
                    br.x + s.px(46.0),
                    br.y + s.px(25.0),
                    br.w - s.px(130.0),
                    0.0,
                ),
                (FontRole::Ui, s.text_px(10.5)),
                sec,
                false,
            );

            // Пипсы уровня ●/○.
            let max_pips = b.max_level.min(5) as usize;
            for pi in 0..max_pips {
                let px_c = br.x + br.w - s.px(72.0) + pi as f32 * s.px(11.0);
                let fill = if pi < b.level as usize {
                    ColorRgba::from_rgba8(223, 194, 134, 255)
                } else {
                    ColorRgba::from_rgba8(32, 40, 46, 255)
                };
                inner.push(
                    UiPrimitive::sdf_panel(
                        UiRect::new(px_c, br.y + s.px(8.0), s.px(8.0), s.px(8.0)),
                        fill,
                        fill,
                        bronze,
                        s.stroke_px(1.0),
                    )
                    .with_style(s.px(4.0), false, 0.0),
                );
            }

            let plus_r = UiRect::new(
                br.x + br.w - s.px(56.0),
                br.y + s.px(22.0),
                s.px(24.0),
                s.px(20.0),
            );
            let minus_r = UiRect::new(
                br.x + br.w - s.px(28.0),
                br.y + s.px(22.0),
                s.px(24.0),
                s.px(20.0),
            );
            let foreign_tip = (!is_own).then(|| {
                TooltipTarget::Simple(
                    "Чужая провинция".to_string(),
                    "Строительство и снос доступны только в своих землях.".to_string(),
                )
            });
            let plus_enabled = is_own && b.can_build && b.level < b.max_level;
            let minus_enabled = is_own && b.level > 0;
            self.emit_button(
                &mut inner,
                &format!("bld_plus_{}", b.building_id),
                plus_r,
                ("+", 12.0),
                (plus_enabled, false),
                (
                    Some(UiAction::BuildBuilding {
                        country_id: sel.owner,
                        province_id: sel.id as u32,
                        building_id: b.building_id,
                    }),
                    foreign_tip.clone(),
                ),
            );
            self.emit_button(
                &mut inner,
                &format!("bld_minus_{}", b.building_id),
                minus_r,
                ("−", 12.0),
                (minus_enabled, false),
                (
                    Some(UiAction::DemolishBuilding {
                        country_id: sel.owner,
                        province_id: sel.id as u32,
                        building_id: b.building_id,
                    }),
                    foreign_tip,
                ),
            );
            by += bh + s.px(4.0);
        }

        let content_h = (by + scroll_y - bld_area.y).max(0.0);
        let max_scroll = (content_h - bld_area.h).max(0.0);
        self.input
            .scroll_regions
            .push((scroll_id, bld_area, max_scroll));
        if max_scroll > 1.0 {
            let sb_track = UiRect::new(
                bld_area.x + bld_area.w - s.px(5.0),
                bld_area.y,
                s.px(4.0),
                bld_area.h,
            );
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
            let thumb_h = (bld_area.h * (bld_area.h / content_h)).max(s.px(18.0));
            let thumb_y = bld_area.y + (scroll_y / max_scroll) * (bld_area.h - thumb_h);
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
                bld_area.x.max(0.0) as u32,
                bld_area.y.max(0.0) as u32,
                bld_area.w.max(1.0) as u32,
                bld_area.h.max(1.0) as u32,
            ]),
            primitives: inner,
        });
        self.emit_attachments(
            out,
            batches,
            (pr, expand_margin, clip_children),
            &attachments,
            "province_card",
        );
    }
}
