use super::GameUiEngine;
use crate::draw_list::{UiPrimitive, UiRect};
use crate::input::{HitRegion, TooltipTarget};
use crate::snapshot::{UiAction, UiSnapshot, format_army_manpower};
use crate::style::{ColorRgba, FontRole};

fn draw_micro_bar(
    out: &mut Vec<UiPrimitive>,
    rect: UiRect,
    fraction: f32,
    color: ColorRgba,
    s: &crate::scale::UiScale,
) {
    let track = ColorRgba::from_rgba8(8, 12, 15, 255);
    out.push(
        UiPrimitive::sdf_panel(rect, track, track, track, s.stroke_px(0.5)).with_style(
            s.px(1.5),
            false,
            0.0,
        ),
    );
    let fill_w = (rect.w * fraction.clamp(0.0, 1.0)).max(0.0);
    if fill_w > 0.0 {
        let fill = UiRect::new(rect.x, rect.y, fill_w, rect.h);
        out.push(
            UiPrimitive::sdf_panel(fill, color, color, color, 0.0).with_style(
                s.px(1.5),
                false,
                0.0,
            ),
        );
    }
}

pub fn avoid_army_card_overlaps(rects: &mut [UiRect], viewport_h: f32) {
    for _ in 0..3 {
        for i in 0..rects.len() {
            for j in 0..i {
                let (before, after) = rects.split_at_mut(i);
                let current = &mut after[0];
                let other = &before[j];
                let overlap = current.x < other.x + other.w
                    && current.x + current.w > other.x
                    && current.y < other.y + other.h
                    && current.y + current.h > other.y;
                if overlap {
                    current.y =
                        (current.y + current.h + 6.0).min((viewport_h - current.h - 8.0).max(8.0));
                }
            }
        }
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

        // Маркеры армий на карте: детерминированно развести прямоугольники в screen-space.
        let mut placed: Vec<UiRect> = Vec::new();
        for army in &snap.armies {
            let Some([sx, sy]) = army.screen_pos else {
                continue;
            };
            let is_selected = snap.selected_army_id == Some(army.id);
            let w = s.px(84.0);
            let h = s.px(44.0);
            let mut r = UiRect::new(sx - w * 0.5, sy - h - s.px(10.0), w, h);
            placed.push(r);
            avoid_army_card_overlaps(&mut placed, self.scale.viewport_h);
            if let Some(last) = placed.last() {
                r = *last;
            }
            let slate = ColorRgba::from_rgba8(18, 24, 29, 238);
            let border = if is_selected {
                gold
            } else {
                ColorRgba::from_rgba8(151, 118, 67, 255)
            };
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
            out.push(
                UiPrimitive::sdf_panel(
                    strip,
                    ColorRgba::from_rgba8(
                        army.owner_color[0],
                        army.owner_color[1],
                        army.owner_color[2],
                        255,
                    ),
                    ColorRgba::from_rgba8(
                        army.owner_color[0],
                        army.owner_color[1],
                        army.owner_color[2],
                        255,
                    ),
                    ColorRgba::TRANSPARENT,
                    0.0,
                )
                .with_style(s.px(2.0), false, 0.0),
            );

            let label = format_army_manpower(army.total_manpower_raw);
            self.text.emit_text(
                out,
                &label,
                UiRect::new(
                    r.x + s.px(12.0),
                    r.y + s.px(5.0),
                    r.w - s.px(16.0),
                    s.px(14.0),
                ),
                (FontRole::Ui, s.text_px(11.5)),
                ivory,
                false,
            );
            if army.stack_count > 1 {
                let badge_w = s.px(34.0);
                let badge = UiRect::new(
                    r.x + r.w - badge_w - s.px(4.0),
                    r.y + s.px(3.0),
                    badge_w,
                    s.px(14.0),
                );
                out.push(
                    UiPrimitive::sdf_panel(
                        badge,
                        ColorRgba::from_rgba8(70, 62, 46, 255),
                        ColorRgba::from_rgba8(70, 62, 46, 255),
                        gold,
                        s.stroke_px(1.0),
                    )
                    .with_style(s.px(3.0), false, 0.0),
                );
                self.text.emit_text(
                    out,
                    &format!("×{}", army.stack_count),
                    UiRect::new(
                        badge.x + s.px(3.0),
                        badge.y + s.px(1.0),
                        badge.w - s.px(6.0),
                        0.0,
                    ),
                    (FontRole::Ui, s.text_px(9.5)),
                    ivory,
                    false,
                );
            }

            let morale = army.avg_morale_pct as f32 / 100.0;
            let morale_color = if army.avg_morale_pct >= 70 {
                ColorRgba::from_rgba8(92, 194, 138, 255)
            } else if army.avg_morale_pct >= 40 {
                ColorRgba::from_rgba8(236, 198, 112, 255)
            } else {
                crimson
            };
            draw_micro_bar(
                out,
                UiRect::new(
                    r.x + s.px(12.0),
                    r.y + s.px(21.0),
                    r.w - s.px(18.0),
                    s.px(4.0),
                ),
                morale,
                morale_color,
                &s,
            );

            let supply = (army.supply_days_raw as f32 / 50.0).clamp(0.0, 1.0);
            let supply_color = if army.supply_days_raw > 10 {
                ColorRgba::from_rgba8(190, 151, 82, 255)
            } else {
                crimson
            };
            draw_micro_bar(
                out,
                UiRect::new(
                    r.x + s.px(12.0),
                    r.y + s.px(28.0),
                    r.w - s.px(18.0),
                    s.px(4.0),
                ),
                supply,
                supply_color,
                &s,
            );

            if army.in_combat {
                let badge = UiRect::new(
                    r.x + r.w - s.px(36.0),
                    r.y - s.px(12.0),
                    s.px(34.0),
                    s.px(14.0),
                );
                out.push(
                    UiPrimitive::sdf_panel(badge, crimson, crimson, gold, s.stroke_px(1.0))
                        .with_style(s.px(3.0), false, 0.0),
                );
                self.text.emit_text(
                    out,
                    "Бой",
                    UiRect::new(
                        badge.x + s.px(4.0),
                        badge.y + s.px(1.0),
                        badge.w - s.px(8.0),
                        0.0,
                    ),
                    (FontRole::Ui, s.text_px(9.0)),
                    ivory,
                    false,
                );
            }

            let pointer = UiRect::new(sx - s.px(5.0), r.y + r.h - s.px(1.0), s.px(10.0), s.px(9.0));
            out.push(
                UiPrimitive::sdf_panel(pointer, gold, gold, gold, 0.0).with_style(
                    s.px(1.0),
                    false,
                    0.0,
                ),
            );

            if army.owner == snap.country_id {
                self.input.hit_regions.push(HitRegion {
                    id: format!("map_army_{}", army.id),
                    rect: r,
                    action: Some(UiAction::CycleArmy(army.member_ids.clone())),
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
