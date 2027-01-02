use super::GameUiEngine;
use crate::draw_list::{UiPrimitive, UiRect};
use crate::input::{HitRegion, TooltipTarget};
use crate::snapshot::{UiAction, UiSnapshot};
use crate::style::{ColorRgba, FontRole};

fn format_manpower(raw: i64) -> String {
    if raw >= 1_000_000 {
        format!("{:.1}м", raw as f64 / 1_000_000.0)
    } else if raw >= 1_000 {
        format!("{:.1}к", raw as f64 / 1_000.0)
    } else {
        raw.to_string()
    }
}

fn draw_micro_bar(
    out: &mut Vec<UiPrimitive>,
    rect: UiRect,
    fraction: f32,
    color: ColorRgba,
    s: &crate::scale::UiScale,
) {
    let track = ColorRgba::from_rgba8(8, 12, 15, 255);
    out.push(UiPrimitive::sdf_panel(rect, track, track, track, s.stroke_px(0.5)).with_style(s.px(1.5), false, 0.0));
    let fill_w = (rect.w * fraction.clamp(0.0, 1.0)).max(0.0);
    if fill_w > 0.0 {
        let fill = UiRect::new(rect.x, rect.y, fill_w, rect.h);
        out.push(UiPrimitive::sdf_panel(fill, color, color, color, 0.0).with_style(s.px(1.5), false, 0.0));
    }
}

impl GameUiEngine {
    pub(super) fn draw_map_military_overlays(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        snap: &UiSnapshot,
    ) {
        let s = self.scale;
        let gold = ColorRgba::from_rgba8(236, 198, 112, 255);
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let crimson = ColorRgba::from_rgba8(214, 72, 72, 255);

        // Маркеры армий на карте.
        for army in &snap.armies {
            let Some([sx, sy]) = army.screen_pos else {
                continue;
            };
            let is_selected = snap.selected_army_id == Some(army.id);
            let w = s.px(84.0);
            let h = s.px(44.0);
            let r = UiRect::new(sx - w * 0.5, sy - h - s.px(10.0), w, h);
            let slate = ColorRgba::from_rgba8(18, 24, 29, 238);
            let border = if is_selected { gold } else { ColorRgba::from_rgba8(151, 118, 67, 255) };
            out.push(
                UiPrimitive::sdf_panel(
                    r,
                    slate,
                    slate,
                    border,
                    s.stroke_px(if is_selected { 2.0 } else { 1.0 }),
                )
                .with_style(s.px(4.0), false, 0.0),
            );

            let strip = UiRect::new(r.x + s.px(3.0), r.y + s.px(4.0), s.px(5.0), r.h - s.px(8.0));
            out.push(UiPrimitive::sdf_panel(
                strip,
                ColorRgba::from_rgba8(army.owner_color[0], army.owner_color[1], army.owner_color[2], 255),
                ColorRgba::from_rgba8(army.owner_color[0], army.owner_color[1], army.owner_color[2], 255),
                ColorRgba::TRANSPARENT,
                0.0,
            ).with_style(s.px(2.0), false, 0.0));

            let label = format_manpower(army.total_manpower_raw);
            self.text.emit_text(
                out,
                &label,
                UiRect::new(r.x + s.px(12.0), r.y + s.px(5.0), r.w - s.px(16.0), s.px(14.0)),
                (FontRole::Ui, s.text_px(11.5)),
                ivory,
                false,
            );

            let morale = army.avg_morale_pct as f32 / 100.0;
            let morale_color = if army.avg_morale_pct >= 70 {
                ColorRgba::from_rgba8(92, 194, 138, 255)
            } else if army.avg_morale_pct >= 40 {
                ColorRgba::from_rgba8(236, 198, 112, 255)
            } else {
                crimson
            };
            draw_micro_bar(out, UiRect::new(r.x + s.px(12.0), r.y + s.px(21.0), r.w - s.px(18.0), s.px(4.0)), morale, morale_color, &s);

            let supply = (army.supply_days_raw as f32 / 50.0).clamp(0.0, 1.0);
            let supply_color = if army.supply_days_raw > 10 {
                ColorRgba::from_rgba8(190, 151, 82, 255)
            } else {
                crimson
            };
            draw_micro_bar(out, UiRect::new(r.x + s.px(12.0), r.y + s.px(28.0), r.w - s.px(18.0), s.px(4.0)), supply, supply_color, &s);

            if army.in_combat {
                let badge = UiRect::new(r.x + r.w - s.px(36.0), r.y - s.px(12.0), s.px(34.0), s.px(14.0));
                out.push(UiPrimitive::sdf_panel(badge, crimson, crimson, gold, s.stroke_px(1.0)).with_style(s.px(3.0), false, 0.0));
                self.text.emit_text(out, "Бой", UiRect::new(badge.x + s.px(4.0), badge.y + s.px(1.0), badge.w - s.px(8.0), 0.0), (FontRole::Ui, s.text_px(9.0)), ivory, false);
            }

            let pointer = UiRect::new(sx - s.px(5.0), r.y + r.h - s.px(1.0), s.px(10.0), s.px(9.0));
            out.push(UiPrimitive::sdf_panel(pointer, gold, gold, gold, 0.0).with_style(s.px(1.0), false, 0.0));

            if army.owner == snap.country_id {
                self.input.hit_regions.push(HitRegion {
                    id: format!("map_army_{}", army.id),
                    rect: r,
                    action: Some(UiAction::SelectArmy(Some(army.id))),
                    tooltip: Some(TooltipTarget::Simple(
                        format!("Армия #{}", army.id),
                        "ЛКМ — выбрать, ПКМ по провинции — марш".to_string(),
                    )),
                    scroll_container_id: None,
                    slider_country_id: None,
                });
            }
        }

        // Маркеры активных боёв на карте.
        for combat in &snap.combats {
            let Some([sx, sy]) = combat.screen_pos else {
                continue;
            };
            let w = s.px(86.0);
            let h = s.px(20.0);
            let r = UiRect::new(sx - w * 0.5, sy - s.px(30.0), w, h);
            let bg = ColorRgba::from_rgba8(64, 18, 20, 240);
            out.push(
                UiPrimitive::sdf_panel(r, bg, bg, crimson, s.stroke_px(1.5)).with_style(
                    s.px(4.0),
                    false,
                    0.0,
                ),
            );
            self.text.emit_text(
                out,
                &format!("Бой: {}", combat.phase_ru),
                UiRect::new(r.x + s.px(5.0), r.y + s.px(2.5), r.w - s.px(10.0), 0.0),
                (FontRole::Ui, s.text_px(10.0)),
                ivory,
                false,
            );
        }
    }
}
