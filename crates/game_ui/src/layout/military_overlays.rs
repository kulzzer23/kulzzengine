use super::GameUiEngine;
use crate::draw_list::{UiPrimitive, UiRect};
use crate::input::{HitRegion, TooltipTarget};
use crate::snapshot::{UiAction, UiSnapshot, format_clean};
use crate::style::{ColorRgba, FontRole};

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

        // Маршрут выбранной армии.
        for pair in snap.selected_army_path_screen.windows(2) {
            let [x0, y0] = pair[0];
            let [x1, y1] = pair[1];
            let steps = 5usize;
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let px = x0 + (x1 - x0) * t;
                let py = y0 + (y1 - y0) * t;
                let dot = UiRect::new(px - s.px(3.0), py - s.px(3.0), s.px(6.0), s.px(6.0));
                out.push(
                    UiPrimitive::sdf_panel(dot, gold, gold, ColorRgba::TRANSPARENT, 0.0)
                        .with_style(s.px(3.0), false, 0.0),
                );
            }
        }

        // Маркеры армий на карте.
        for army in &snap.armies {
            let Some([sx, sy]) = army.screen_pos else {
                continue;
            };
            let is_selected = snap.selected_army_id == Some(army.id);
            let w = s.px(68.0);
            let h = s.px(22.0);
            let r = UiRect::new(sx - w * 0.5, sy - h * 0.5, w, h);
            let bg = ColorRgba::from_rgba8(
                army.owner_color[0] / 2 + 12,
                army.owner_color[1] / 2 + 12,
                army.owner_color[2] / 2 + 12,
                235,
            );
            let border = if is_selected { gold } else { ivory };
            out.push(
                UiPrimitive::sdf_panel(
                    r,
                    bg,
                    bg,
                    border,
                    s.stroke_px(if is_selected { 2.0 } else { 1.0 }),
                )
                .with_style(s.px(4.0), false, 0.0),
            );
            let tag = if army.in_combat {
                "!"
            } else if army.retreating {
                "<"
            } else if army.is_moving {
                ">"
            } else {
                ""
            };
            let label = format!("{}{}", format_clean(army.total_manpower_raw), tag);
            self.text.emit_text(
                out,
                &label,
                UiRect::new(r.x + s.px(4.0), r.y + s.px(3.0), r.w - s.px(8.0), 0.0),
                (FontRole::Ui, s.text_px(10.5)),
                ivory,
                false,
            );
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
