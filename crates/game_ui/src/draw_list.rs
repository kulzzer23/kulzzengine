//! Компактный GPU-дружелюбный список команд отрисовки `UiDrawList`.

use crate::style::{AxisStretchMode, ColorRgba};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn shrink(&self, d: f32) -> Self {
        Self {
            x: self.x + d,
            y: self.y + d,
            w: (self.w - d * 2.0).max(0.0),
            h: (self.h - d * 2.0).max(0.0),
        }
    }

    pub fn expand(&self, d: f32) -> Self {
        Self {
            x: self.x - d,
            y: self.y - d,
            w: self.w + d * 2.0,
            h: self.h + d * 2.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PrimitiveKind {
    SdfPanel = 0,
    TiledTex = 1,
    SliceFrame = 2,
    Sprite = 3,
    Glyph = 4,
    CoatOfArms = 5,
    Slice9 = 6,
}

#[derive(Clone, Debug)]
pub struct UiPrimitive {
    pub kind: PrimitiveKind,
    pub rect: UiRect,
    pub uv: [f32; 4],
    pub color_top: ColorRgba,
    pub color_bot: ColorRgba,
    pub border_color: ColorRgba,
    /// `params`: `[radius_or_cap_u, chamfer_or_center_u, border_w, bevel_or_shadow]`
    pub params: [f32; 4],
    /// `extra`: `[shadow_size, shadow_alpha, circular_mask_or_country_id, is_3slice]`
    pub extra: [f32; 4],
    pub texture_key: Option<String>,
}

impl UiPrimitive {
    pub fn sdf_panel(
        rect: UiRect,
        grad_top: ColorRgba,
        grad_bot: ColorRgba,
        border_color: ColorRgba,
        border_w: f32,
    ) -> Self {
        Self {
            kind: PrimitiveKind::SdfPanel,
            rect,
            uv: [0.0, 0.0, 1.0, 1.0],
            color_top: grad_top,
            color_bot: grad_bot,
            border_color,
            params: [0.0, 0.0, border_w, 0.0],
            extra: [0.0; 4],
            texture_key: None,
        }
    }

    pub fn with_style(mut self, radius: f32, bevel: bool, shadow_size: f32) -> Self {
        self.params[0] = radius;
        self.params[3] = if bevel { 1.0 } else { 0.0 };
        self.extra[0] = shadow_size;
        self.extra[1] = if shadow_size > 0.0 { 0.45 } else { 0.0 };
        self
    }

    pub fn with_surface_fx(mut self, inner_vignette: f32, grain: f32) -> Self {
        self.params[1] = inner_vignette.clamp(0.0, 1.0);
        self.extra[2] = grain.clamp(0.0, 1.0);
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub fn slice_9(
        rect: UiRect,
        tex_key: String,
        slice_px: [f32; 4],
        tex_slice_px: Option<[f32; 4]>,
        axis_h: AxisStretchMode,
        axis_v: AxisStretchMode,
        center_h: AxisStretchMode,
        center_v: AxisStretchMode,
        tex_scale: f32,
        tint: ColorRgba,
    ) -> Self {
        let ts = tex_slice_px.unwrap_or([0.0; 4]);
        Self {
            kind: PrimitiveKind::Slice9,
            rect,
            uv: slice_px,
            color_top: tint,
            color_bot: tint,
            border_color: ColorRgba {
                r: ts[0],
                g: ts[1],
                b: ts[2],
                a: ts[3],
            },
            params: [
                if axis_h == AxisStretchMode::Tile {
                    1.0
                } else {
                    0.0
                },
                if axis_v == AxisStretchMode::Tile {
                    1.0
                } else {
                    0.0
                },
                if center_h == AxisStretchMode::Tile {
                    1.0
                } else {
                    0.0
                },
                if center_v == AxisStretchMode::Tile {
                    1.0
                } else {
                    0.0
                },
            ],
            extra: [tex_scale.max(0.1), tint.a, 0.0, 6.0],
            texture_key: Some(tex_key),
        }
    }

    pub fn tiled_tex(
        rect: UiRect,
        tex_key: String,
        tile_px: f32,
        tint: ColorRgba,
        vignette: f32,
    ) -> Self {
        let u1 = (rect.w / tile_px.max(16.0)).max(0.1);
        let v1 = (rect.h / tile_px.max(16.0)).max(0.1);
        Self {
            kind: PrimitiveKind::TiledTex,
            rect,
            uv: [0.0, 0.0, u1, v1],
            color_top: tint,
            color_bot: tint,
            border_color: ColorRgba::TRANSPARENT,
            params: [0.0, 0.0, 0.0, vignette],
            extra: [0.0; 4],
            texture_key: Some(tex_key),
        }
    }

    pub fn slice_3h(
        rect: UiRect,
        tex_key: String,
        cap_u: f32,
        center_u_half: f32,
        tint: ColorRgba,
    ) -> Self {
        Self {
            kind: PrimitiveKind::SliceFrame,
            rect,
            uv: [0.0, 0.0, 1.0, 1.0],
            color_top: tint,
            color_bot: tint,
            border_color: ColorRgba::TRANSPARENT,
            params: [cap_u, center_u_half, 0.0, 0.0],
            extra: [0.0, 0.0, 0.0, 1.0],
            texture_key: Some(tex_key),
        }
    }

    pub fn sprite(rect: UiRect, tex_key: String, tint: ColorRgba, circular_mask: bool) -> Self {
        Self {
            kind: PrimitiveKind::Sprite,
            rect,
            uv: [0.0, 0.0, 1.0, 1.0],
            color_top: tint,
            color_bot: tint,
            border_color: ColorRgba::TRANSPARENT,
            params: [0.0; 4],
            extra: [0.0, 0.0, if circular_mask { 1.0 } else { 0.0 }, 0.0],
            texture_key: Some(tex_key),
        }
    }

    pub fn glyph(rect: UiRect, uv: [f32; 4], color: ColorRgba, shadow: bool) -> Self {
        Self {
            kind: PrimitiveKind::Glyph,
            rect,
            uv,
            color_top: color,
            color_bot: color,
            border_color: ColorRgba::TRANSPARENT,
            params: [0.0, 0.0, 0.0, if shadow { 1.0 } else { 0.0 }],
            extra: [0.0; 4],
            texture_key: None,
        }
    }

    pub fn coat_of_arms(rect: UiRect, country_id: u16, rgb: [u8; 3], circular_mask: bool) -> Self {
        Self {
            kind: PrimitiveKind::CoatOfArms,
            rect,
            uv: [0.0, 0.0, 1.0, 1.0],
            color_top: ColorRgba::from_rgba8(rgb[0], rgb[1], rgb[2], 255),
            color_bot: ColorRgba::from_rgba8(rgb[0], rgb[1], rgb[2], 255),
            border_color: ColorRgba::from_rgba8(223, 194, 134, 255),
            params: [0.0; 4],
            extra: [
                0.0,
                0.0,
                country_id as f32,
                if circular_mask { 1.0 } else { 0.0 },
            ],
            texture_key: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct UiDrawBatch {
    pub scissor: Option<[u32; 4]>,
    pub primitives: Vec<UiPrimitive>,
}

#[derive(Clone, Debug, Default)]
pub struct UiDrawList {
    pub batches: Vec<UiDrawBatch>,
    pub atlas_version: u64,
    pub inline_svgs: BTreeMap<String, String>,
}
