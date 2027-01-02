use super::GameUiEngine;
use crate::draw_list::{UiPrimitive, UiRect};
use crate::input::TooltipTarget;
use crate::snapshot::{UiAction, UiSnapshot};
use crate::style::{ColorRgba, FontRole};
use core_sim::sdk::{UiModuleItem, UiTone};

impl GameUiEngine {
    pub(super) fn draw_modules_tab(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        body: UiRect,
        snap: &UiSnapshot,
    ) -> f32 {
        let s = self.scale;
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let bronze = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));
        let mut y = body.y;
        let bottom = body.y + body.h;

        for panel in &snap.module_panels {
            let mut card_h = s.px(52.0);
            for item in &panel.items {
                card_h += match item {
                    UiModuleItem::Text { .. } => s.px(18.0),
                    UiModuleItem::Stat { .. } => s.px(24.0),
                    UiModuleItem::Progress { .. } => s.px(30.0),
                    UiModuleItem::Button { .. } => s.px(42.0),
                    UiModuleItem::Divider => s.px(10.0),
                };
            }
            let available_h = (bottom - y).max(s.px(52.0));
            let card_h = card_h.min(available_h);
            let card = UiRect::new(body.x, y, body.w, card_h);
            if card.y >= bottom {
                break;
            }
            out.push(
                UiPrimitive::sdf_panel(
                    card,
                    ColorRgba::from_rgba8(20, 27, 32, 235),
                    ColorRgba::from_rgba8(13, 18, 22, 235),
                    bronze,
                    s.stroke_px(1.0),
                )
                .with_style(s.px(4.0), true, s.px(3.0)),
            );

            self.text.emit_text(
                out,
                panel.title_ru,
                UiRect::new(
                    card.x + s.px(10.0),
                    card.y + s.px(8.0),
                    card.w - s.px(20.0),
                    0.0,
                ),
                (FontRole::Display, s.text_px(14.5)),
                ivory,
                false,
            );
            self.text.emit_text(
                out,
                &panel.subtitle_ru,
                UiRect::new(
                    card.x + s.px(10.0),
                    card.y + s.px(27.0),
                    card.w - s.px(20.0),
                    0.0,
                ),
                (FontRole::Ui, s.text_px(10.5)),
                ColorRgba::from_rgba8(169, 164, 151, 255),
                false,
            );

            let mut iy = card.y + s.px(48.0);
            for (item_idx, item) in panel.items.iter().enumerate() {
                if iy + s.px(4.0) >= card.y + card_h {
                    break;
                }
                match item {
                    UiModuleItem::Text { text } => {
                        self.text.emit_text(
                            out,
                            text,
                            UiRect::new(card.x + s.px(10.0), iy, card.w - s.px(20.0), s.px(18.0)),
                            (FontRole::Ui, s.text_px(11.0)),
                            ivory,
                            false,
                        );
                        iy += s.px(18.0);
                    }
                    UiModuleItem::Stat {
                        label,
                        value,
                        delta,
                        tone,
                    } => {
                        let tone_color = match tone {
                            UiTone::Positive => ColorRgba::from_rgba8(92, 194, 138, 255),
                            UiTone::Warning => ColorRgba::from_rgba8(223, 194, 134, 255),
                            UiTone::Danger => ColorRgba::from_rgba8(212, 91, 91, 255),
                            UiTone::Neutral => ivory,
                        };
                        self.text.emit_text(
                            out,
                            &format!("{}: {} ({})", label, value, delta),
                            UiRect::new(card.x + s.px(10.0), iy, card.w - s.px(20.0), s.px(24.0)),
                            (FontRole::Ui, s.text_px(11.5)),
                            tone_color,
                            false,
                        );
                        iy += s.px(24.0);
                    }
                    UiModuleItem::Progress {
                        label,
                        value,
                        max,
                        tone,
                    } => {
                        let frac = if *max > 0 {
                            (*value as f64 / *max as f64).clamp(0.0, 1.0) as f32
                        } else {
                            0.0
                        };
                        let track = UiRect::new(
                            card.x + s.px(10.0),
                            iy + s.px(14.0),
                            card.w - s.px(20.0),
                            s.px(8.0),
                        );
                        out.push(
                            UiPrimitive::sdf_panel(
                                track,
                                ColorRgba::from_rgba8(10, 14, 18, 255),
                                ColorRgba::from_rgba8(10, 14, 18, 255),
                                bronze,
                                s.stroke_px(1.0),
                            )
                            .with_style(s.px(2.0), false, 0.0),
                        );
                        let fill = UiRect::new(track.x, track.y, track.w * frac, track.h);
                        let fill_color = match tone {
                            UiTone::Positive => ColorRgba::from_rgba8(92, 194, 138, 255),
                            UiTone::Warning => ColorRgba::from_rgba8(223, 194, 134, 255),
                            UiTone::Danger => ColorRgba::from_rgba8(212, 91, 91, 255),
                            UiTone::Neutral => bronze,
                        };
                        out.push(
                            UiPrimitive::sdf_panel(fill, fill_color, fill_color, fill_color, 0.0)
                                .with_style(s.px(2.0), false, 0.0),
                        );
                        self.text.emit_text(
                            out,
                            label,
                            UiRect::new(card.x + s.px(10.0), iy, card.w - s.px(20.0), s.px(14.0)),
                            (FontRole::Ui, s.text_px(10.5)),
                            ivory,
                            false,
                        );
                        iy += s.px(30.0);
                    }
                    UiModuleItem::Button {
                        label,
                        cmd,
                        enabled,
                        cost_text,
                        tooltip_lines,
                    } => {
                        let button_h = s.px(34.0);
                        let button =
                            UiRect::new(card.x + s.px(10.0), iy, card.w - s.px(20.0), button_h);
                        let tooltip = tooltip_lines.join("\n");
                        let action = UiAction::ModuleCmd(*cmd);
                        self.emit_button(
                            out,
                            &format!("module:{}:{}:{}", panel.slug, item_idx, cmd.op.0),
                            button,
                            (label, s.text_px(11.5)),
                            (*enabled, false),
                            (
                                if *enabled { Some(action) } else { None },
                                Some(TooltipTarget::Simple(cost_text.clone(), tooltip)),
                            ),
                        );
                        iy += s.px(42.0);
                    }
                    UiModuleItem::Divider => {
                        out.push(UiPrimitive::slice_3h(
                            UiRect::new(card.x + s.px(10.0), iy, card.w - s.px(20.0), s.px(8.0)),
                            "gfx/ui/frames/divider_ornate.png".to_string(),
                            0.14,
                            0.09,
                            ColorRgba::WHITE,
                        ));
                        iy += s.px(10.0);
                    }
                }
            }
            y += card_h + s.px(8.0);
        }
        y
    }
}
