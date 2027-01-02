use super::GameUiEngine;
use crate::draw_list::{UiDrawBatch, UiPrimitive, UiRect};
use crate::dsl::GuiNode;
use crate::input::{HitRegion, TooltipTarget};
use crate::scale::UiScale;
use crate::snapshot::UiAction;
use crate::style::{AttachmentAnchor, AttachmentSpec, ColorRgba, Edges, FontRole, StyleBox};

/// Вычисляет физический прямоугольник навесного элемента (`attach`) относительно панели
/// с учётом `expand_margin` и текущего `UiScale`.
pub fn compute_attachment_rect(
    panel_rect: UiRect,
    expand_margin: Edges,
    scale: UiScale,
    spec: &AttachmentSpec,
) -> UiRect {
    let el = scale.px(expand_margin.left);
    let et = scale.px(expand_margin.top);
    let er = scale.px(expand_margin.right);
    let eb = scale.px(expand_margin.bottom);
    let expanded = UiRect::new(
        panel_rect.x - el,
        panel_rect.y - et,
        panel_rect.w + el + er,
        panel_rect.h + et + eb,
    );
    let (ax, ay) = match spec.anchor {
        AttachmentAnchor::TopLeft => (expanded.x, expanded.y),
        AttachmentAnchor::TopCenter => (expanded.x + expanded.w * 0.5, expanded.y),
        AttachmentAnchor::TopRight => (expanded.x + expanded.w, expanded.y),
        AttachmentAnchor::MidLeft => (expanded.x, expanded.y + expanded.h * 0.5),
        AttachmentAnchor::MidRight => (expanded.x + expanded.w, expanded.y + expanded.h * 0.5),
        AttachmentAnchor::BottomLeft => (expanded.x, expanded.y + expanded.h),
        AttachmentAnchor::BottomCenter => (expanded.x + expanded.w * 0.5, expanded.y + expanded.h),
        AttachmentAnchor::BottomRight => (expanded.x + expanded.w, expanded.y + expanded.h),
    };
    let w = scale.px(spec.size[0]).max(1.0);
    let h = scale.px(spec.size[1]).max(1.0);
    let ox = scale.px(spec.offset[0]);
    let oy = scale.px(spec.offset[1]);
    UiRect::new(ax - w * 0.5 + ox, ay - h * 0.5 + oy, w, h)
}

pub(super) fn find_node_by_id<'a>(nodes: &'a [GuiNode], id: &str) -> Option<&'a GuiNode> {
    for n in nodes {
        if n.id.as_deref() == Some(id) {
            return Some(n);
        }
        if let Some(found) = find_node_by_id(&n.children, id) {
            return Some(found);
        }
    }
    None
}

impl GameUiEngine {
    pub(super) fn resolve_panel_props(
        &self,
        screen_file: &str,
        node_id: &str,
    ) -> (Option<StyleBox>, bool, Vec<AttachmentSpec>, f32, f32) {
        let node = self
            .docs
            .screens
            .get(screen_file)
            .and_then(|roots| find_node_by_id(roots, node_id));
        let named = node
            .and_then(|n| n.style_name.as_deref())
            .and_then(|sn| self.docs.styles.styles.get(sn));

        let stylebox = node
            .and_then(|n| n.visual.stylebox.clone())
            .or_else(|| named.and_then(|s| s.visual.stylebox.clone()));
        let clip_children = node
            .and_then(|n| n.visual.clip_children)
            .or_else(|| named.and_then(|s| s.visual.clip_children))
            .unwrap_or(true);

        let inner_vignette = node
            .and_then(|n| n.visual.inner_vignette)
            .or_else(|| stylebox.as_ref().and_then(|sb| sb.inner_vignette))
            .or_else(|| named.and_then(|s| s.visual.inner_vignette))
            .unwrap_or(0.0);
        let grain = node
            .and_then(|n| n.visual.grain)
            .or_else(|| stylebox.as_ref().and_then(|sb| sb.grain))
            .or_else(|| named.and_then(|s| s.visual.grain))
            .unwrap_or(0.0);

        let mut attachments = Vec::new();
        if let Some(sb) = &stylebox {
            attachments.extend(sb.attachments.iter().cloned());
        }
        if let Some(st) = named {
            attachments.extend(st.visual.attachments.iter().cloned());
        }
        if let Some(n) = node {
            attachments.extend(n.visual.attachments.iter().cloned());
        }
        attachments.sort_by_key(|a| a.z_bias);

        (stylebox, clip_children, attachments, inner_vignette, grain)
    }

    pub(super) fn emit_styled_panel(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        screen_file: &str,
        node_id: &str,
        rect: UiRect,
        ornate: bool,
    ) -> (Edges, Vec<AttachmentSpec>, bool) {
        let (stylebox_opt, clip_children, attachments, inner_vignette, grain) =
            self.resolve_panel_props(screen_file, node_id);

        if let Some(sb) = stylebox_opt {
            self.input.blocking_rects.push(rect);
            let s = self.scale;
            let el = s.px(sb.expand_margin.left);
            let et = s.px(sb.expand_margin.top);
            let er = s.px(sb.expand_margin.right);
            let eb = s.px(sb.expand_margin.bottom);
            let expanded =
                UiRect::new(rect.x - el, rect.y - et, rect.w + el + er, rect.h + et + eb);

            let bg_top = sb.bg_grad_top.or(sb.bg_color).unwrap_or_else(|| {
                self.style_color("slate_mid", ColorRgba::from_rgba8(23, 32, 37, 255))
            });
            let bg_bot = sb.bg_grad_bottom.or(sb.bg_color).unwrap_or_else(|| {
                self.style_color("slate_deep", ColorRgba::from_rgba8(18, 25, 28, 255))
            });
            let border = sb.border_color.unwrap_or_else(|| {
                self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255))
            });
            let border_w = sb.border_width.unwrap_or(0.0);
            let radius = sb.radius.unwrap_or(2.0);
            let bevel = sb.bevel.unwrap_or(false);
            let shadow = sb.shadow.unwrap_or(4.0);

            out.push(
                UiPrimitive::sdf_panel(
                    expanded,
                    bg_top,
                    bg_bot,
                    border,
                    if border_w > 0.0 {
                        s.stroke_px(border_w)
                    } else {
                        0.0
                    },
                )
                .with_style(s.px(radius), bevel, s.px(shadow))
                .with_surface_fx(inner_vignette, grain),
            );

            if let Some(tex) = sb.texture {
                let slice_px = [
                    s.px(sb.slice[0]),
                    s.px(sb.slice[1]),
                    s.px(sb.slice[2]),
                    s.px(sb.slice[3]),
                ];
                out.push(UiPrimitive::slice_9(
                    expanded,
                    tex,
                    slice_px,
                    sb.tex_slice,
                    sb.axis_stretch_h,
                    sb.axis_stretch_v,
                    sb.axis_stretch_center_h,
                    sb.axis_stretch_center_v,
                    s.effective_scale,
                    ColorRgba::WHITE,
                ));
            }

            (sb.expand_margin, attachments, clip_children)
        } else {
            self.emit_panel(out, rect, ornate);
            (Edges::default(), attachments, clip_children)
        }
    }

    pub(super) fn emit_attachments(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        batches: &mut Vec<UiDrawBatch>,
        panel_bounds: (UiRect, Edges, bool),
        attachments: &[AttachmentSpec],
        id_prefix: &str,
    ) {
        if attachments.is_empty() {
            return;
        }
        let (panel_rect, expand_margin, clip_children) = panel_bounds;
        let mut unclipped = Vec::new();
        for (idx, att) in attachments.iter().enumerate() {
            let ar = compute_attachment_rect(panel_rect, expand_margin, self.scale, att);
            let prim = UiPrimitive::sprite(
                ar,
                att.source.clone(),
                ColorRgba::WHITE.with_alpha(att.opacity),
                false,
            );
            if !clip_children {
                unclipped.push(prim);
            } else {
                out.push(prim);
            }
            if att.interactive || att.on_click.is_some() {
                let region_id = if let Some(cmd) = &att.on_click {
                    format!("cmd:{cmd}")
                } else {
                    format!("{id_prefix}_att_{idx}")
                };
                self.input.hit_regions.push(HitRegion {
                    id: region_id,
                    rect: ar,
                    action: None,
                    tooltip: att
                        .tooltip
                        .as_ref()
                        .map(|t| TooltipTarget::Simple(t.clone(), String::new())),
                    scroll_container_id: None,
                    slider_country_id: None,
                });
            }
        }
        if !unclipped.is_empty() {
            batches.push(UiDrawBatch {
                scissor: None,
                primitives: unclipped,
            });
        }
    }

    pub(super) fn resolve_good_icon(&self, good_id: &str, default_path: &str) -> String {
        if let Some(roots) = self.docs.screens.get("hud_topbar.gui") {
            let candidates = [format!("good_{good_id}"), good_id.to_string()];
            for cid in &candidates {
                if let Some(n) = find_node_by_id(roots, cid)
                    && let Some(ic) = n.icon_small.as_deref().or(n.icon.as_deref())
                {
                    return ic.to_string();
                }
            }
        }
        default_path.to_string()
    }

    pub(super) fn emit_panel(&mut self, out: &mut Vec<UiPrimitive>, rect: UiRect, ornate: bool) {
        self.input.blocking_rects.push(rect);
        let s = self.scale;
        let bg_top = self.style_color("slate_mid", ColorRgba::from_rgba8(23, 32, 37, 255));
        let bg_bot = self.style_color("slate_deep", ColorRgba::from_rgba8(18, 25, 28, 255));
        let border = self.style_color("bronze_mid", ColorRgba::from_rgba8(176, 139, 79, 255));

        out.push(
            UiPrimitive::sdf_panel(rect, bg_top, bg_bot, border, s.stroke_px(1.5)).with_style(
                s.px(2.0),
                true,
                s.px(4.0),
            ),
        );
        out.push(UiPrimitive::tiled_tex(
            rect.shrink(s.stroke_px(2.0)),
            "gfx/ui/bg_slate.png".to_string(),
            s.px(380.0),
            ColorRgba::from_rgba8(245, 245, 245, 235),
            0.22,
        ));

        if ornate {
            let bw = s.px(10.0);
            let pad_y = s.px(28.0);
            if rect.h > pad_y * 2.0 + s.px(16.0) {
                out.push(UiPrimitive::sprite(
                    UiRect::new(rect.x + s.px(2.0), rect.y + pad_y, bw, rect.h - pad_y * 2.0),
                    "gfx/ui/frames/border_vert_a.png".to_string(),
                    ColorRgba::WHITE,
                    false,
                ));
                out.push(UiPrimitive::sprite(
                    UiRect::new(
                        rect.x + rect.w - s.px(2.0) - bw,
                        rect.y + pad_y,
                        bw,
                        rect.h - pad_y * 2.0,
                    ),
                    "gfx/ui/frames/border_vert_b.png".to_string(),
                    ColorRgba::WHITE,
                    false,
                ));
            }
            let cs = s.px(36.0);
            out.push(UiPrimitive::sprite(
                UiRect::new(rect.x + 1.0, rect.y + 1.0, cs, cs),
                "gfx/ui/frames/corner_tl.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
            out.push(UiPrimitive::sprite(
                UiRect::new(rect.x + rect.w - cs - 1.0, rect.y + 1.0, cs, cs),
                "gfx/ui/frames/corner_tr.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
            out.push(UiPrimitive::sprite(
                UiRect::new(rect.x + 1.0, rect.y + rect.h - cs - 1.0, cs, cs),
                "gfx/ui/frames/corner_bl.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
            out.push(UiPrimitive::sprite(
                UiRect::new(
                    rect.x + rect.w - cs - 1.0,
                    rect.y + rect.h - cs - 1.0,
                    cs,
                    cs,
                ),
                "gfx/ui/frames/corner_br.png".to_string(),
                ColorRgba::WHITE,
                false,
            ));
        }
    }

    pub(super) fn emit_header(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        rect: UiRect,
        title: &str,
        font_size: f32,
    ) {
        let s = self.scale;
        out.push(UiPrimitive::slice_3h(
            rect,
            "gfx/ui/frames/header_banner.png".to_string(),
            0.18,
            0.09,
            ColorRgba::from_rgba8(185, 175, 155, 255),
        ));
        // Справа оставлено место под кнопку закрытия/сворачивания у панелей,
        // которые её рисуют поверх шапки.
        out.push(
            UiPrimitive::sdf_panel(
                UiRect::new(
                    rect.x + s.px(10.0),
                    rect.y + s.px(5.0),
                    rect.w - s.px(38.0),
                    rect.h - s.px(10.0),
                ),
                ColorRgba::from_rgba8(12, 16, 20, 140),
                ColorRgba::from_rgba8(12, 16, 20, 140),
                ColorRgba::TRANSPARENT,
                0.0,
            )
            .with_style(s.px(2.0), false, 0.0),
        );
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let fsz = s.text_px(font_size);
        self.text.emit_text(
            out,
            title,
            UiRect::new(
                rect.x + s.px(18.0),
                rect.y + (rect.h - fsz * 1.15) * 0.5,
                rect.w - s.px(44.0),
                0.0,
            ),
            (FontRole::Display, fsz),
            ivory,
            true,
        );
    }

    /// Шапка с РАВНЫМИ полями слева и справа — для панелей без кнопок поверх шапки.
    ///
    /// Нужна там, где асимметричный отступ `emit_header` выглядел бы как
    /// оборванная справа полоса (например, заголовок окна события).
    pub(super) fn emit_header_symmetric(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        rect: UiRect,
        title: &str,
        font_size: f32,
    ) {
        let s = self.scale;
        out.push(UiPrimitive::slice_3h(
            rect,
            "gfx/ui/frames/header_banner.png".to_string(),
            0.18,
            0.09,
            ColorRgba::from_rgba8(185, 175, 155, 255),
        ));
        let inset_x = s.px(12.0);
        out.push(
            UiPrimitive::sdf_panel(
                UiRect::new(
                    rect.x + inset_x,
                    rect.y + s.px(5.0),
                    (rect.w - inset_x * 2.0).max(s.px(8.0)),
                    rect.h - s.px(10.0),
                ),
                ColorRgba::from_rgba8(12, 16, 20, 140),
                ColorRgba::from_rgba8(12, 16, 20, 140),
                ColorRgba::TRANSPARENT,
                0.0,
            )
            .with_style(s.px(2.0), false, 0.0),
        );
        let ivory = self.style_color("ivory", ColorRgba::IVORY);
        let fsz = s.text_px(font_size);
        self.text.emit_text(
            out,
            title,
            UiRect::new(
                rect.x + s.px(18.0),
                rect.y + (rect.h - fsz * 1.15) * 0.5,
                (rect.w - s.px(36.0)).max(s.px(8.0)),
                0.0,
            ),
            (FontRole::Display, fsz),
            ivory,
            true,
        );
    }

    pub(super) fn emit_button(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        id: &str,
        rect: UiRect,
        (label, font_size): (&str, f32),
        (enabled, selected): (bool, bool),
        (action, tooltip): (Option<UiAction>, Option<TooltipTarget>),
    ) {
        let s = self.scale;
        let hovered = enabled && self.input.hovered_id.as_deref() == Some(id);
        let (top_c, bot_c, border_c, text_c) = if !enabled {
            (
                ColorRgba::from_rgba8(24, 28, 34, 255),
                ColorRgba::from_rgba8(16, 20, 24, 255),
                ColorRgba::from_rgba8(68, 64, 56, 255),
                ColorRgba::from_rgba8(116, 112, 102, 255),
            )
        } else if selected {
            (
                ColorRgba::from_rgba8(60, 139, 132, 255),
                ColorRgba::from_rgba8(34, 86, 82, 255),
                ColorRgba::from_rgba8(223, 194, 134, 255),
                ColorRgba::IVORY,
            )
        } else if hovered {
            (
                ColorRgba::from_rgba8(82, 65, 34, 255),
                ColorRgba::from_rgba8(48, 39, 24, 255),
                ColorRgba::from_rgba8(223, 194, 134, 255),
                ColorRgba::WHITE,
            )
        } else {
            (
                ColorRgba::from_rgba8(38, 48, 54, 255),
                ColorRgba::from_rgba8(24, 32, 37, 255),
                ColorRgba::from_rgba8(117, 90, 49, 255),
                ColorRgba::IVORY,
            )
        };

        out.push(
            UiPrimitive::sdf_panel(rect, top_c, bot_c, border_c, s.stroke_px(1.0)).with_style(
                s.px(2.0),
                enabled,
                0.0,
            ),
        );

        if !label.is_empty() {
            let fsz = s.text_px(font_size);
            let (tw, _) = self.text.measure(label, FontRole::Ui, fsz, rect.w);
            let tx = rect.x + (rect.w - tw).max(4.0) * 0.5;
            let ty = rect.y + (rect.h - fsz * 1.15) * 0.5;
            self.text.emit_text(
                out,
                label,
                UiRect::new(tx, ty, rect.w, 0.0),
                (FontRole::Ui, fsz),
                text_c,
                false,
            );
        }

        self.input.hit_regions.push(HitRegion {
            id: id.to_string(),
            rect,
            action: if enabled { action } else { None },
            tooltip,
            scroll_container_id: None,
            slider_country_id: None,
        });
    }

    pub(super) fn emit_close_x(&self, out: &mut Vec<UiPrimitive>, rect: UiRect, color: ColorRgba) {
        let s = self.scale;
        let cx = rect.x + rect.w * 0.5;
        let cy = rect.y + rect.h * 0.5;
        let d = rect.w.min(rect.h) * 0.24;
        // Два перекрещенных штриха через мелкие SDF-квадраты по диагонали (0 зависимости от шрифта).
        let steps = 5;
        let thick = s.stroke_px(1.8);
        for i in -steps..=steps {
            let t = i as f32 / steps as f32;
            out.push(
                UiPrimitive::sdf_panel(
                    UiRect::new(
                        cx + t * d - thick * 0.5,
                        cy + t * d - thick * 0.5,
                        thick,
                        thick,
                    ),
                    color,
                    color,
                    ColorRgba::TRANSPARENT,
                    0.0,
                )
                .with_style(0.0, false, 0.0),
            );
            out.push(
                UiPrimitive::sdf_panel(
                    UiRect::new(
                        cx + t * d - thick * 0.5,
                        cy - t * d - thick * 0.5,
                        thick,
                        thick,
                    ),
                    color,
                    color,
                    ColorRgba::TRANSPARENT,
                    0.0,
                )
                .with_style(0.0, false, 0.0),
            );
        }
    }
}
