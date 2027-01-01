//! Стили, цвета и параметры лейаута для data-driven `.gui`.

use std::collections::BTreeMap;

/// Цвет в линейно-экранном пространстве `RGBA` (`0.0..=1.0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorRgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Default for ColorRgba {
    fn default() -> Self {
        Self::TRANSPARENT
    }
}

impl ColorRgba {
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    pub const WHITE: Self = Self {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    pub const IVORY: Self = Self {
        r: 0.925,
        g: 0.894,
        b: 0.824,
        a: 1.0,
    };

    pub const fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        let hex = s.trim().strip_prefix('#')?;
        match hex.len() {
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(Self::from_rgba8(r, g, b, 255))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                Some(Self::from_rgba8(r, g, b, a))
            }
            _ => None,
        }
    }

    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FontRole {
    Display,
    #[default]
    Ui,
    Mono,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlignKind {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JustifyKind {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverflowKind {
    #[default]
    Visible,
    Clip,
    Scroll,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DimValue {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub const fn all(v: f32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    pub const fn xy(x: f32, y: f32) -> Self {
        Self {
            top: y,
            right: x,
            bottom: y,
            left: x,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutProps {
    pub width: Option<DimValue>,
    pub height: Option<DimValue>,
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    pub padding: Option<Edges>,
    pub margin: Option<Edges>,
    pub gap: Option<f32>,
    pub flex_grow: Option<f32>,
    pub flex_shrink: Option<f32>,
    pub flex_wrap: Option<bool>,
    pub align: Option<AlignKind>,
    pub justify: Option<JustifyKind>,
    pub absolute: Option<bool>,
    pub top: Option<f32>,
    pub right: Option<f32>,
    pub bottom: Option<f32>,
    pub left: Option<f32>,
    pub overflow: Option<OverflowKind>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AxisStretchMode {
    #[default]
    Stretch,
    Tile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentAnchor {
    TopLeft,
    TopCenter,
    TopRight,
    MidLeft,
    MidRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl AttachmentAnchor {
    pub fn from_kw(s: &str) -> Option<Self> {
        match s {
            "top_left" => Some(Self::TopLeft),
            "top_center" => Some(Self::TopCenter),
            "top_right" => Some(Self::TopRight),
            "mid_left" => Some(Self::MidLeft),
            "mid_right" => Some(Self::MidRight),
            "bottom_left" => Some(Self::BottomLeft),
            "bottom_center" => Some(Self::BottomCenter),
            "bottom_right" => Some(Self::BottomRight),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentSpec {
    pub anchor: AttachmentAnchor,
    pub source: String,
    pub size: [f32; 2],
    pub offset: [f32; 2],
    pub z_bias: i32,
    pub opacity: f32,
    pub interactive: bool,
    pub on_click: Option<String>,
    pub tooltip: Option<String>,
}

impl AttachmentSpec {
    pub fn new(anchor: AttachmentAnchor, source: String) -> Self {
        Self {
            anchor,
            source,
            size: [24.0, 24.0],
            offset: [0.0, 0.0],
            z_bias: 1,
            opacity: 1.0,
            interactive: false,
            on_click: None,
            tooltip: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StyleBox {
    pub texture: Option<String>,
    /// `[left, top, right, bottom]` в логических px.
    pub slice: [f32; 4],
    /// Опциональный срез в пикселях текстуры `[left, top, right, bottom]` (для HiDPI/supersampled PNG).
    pub tex_slice: Option<[f32; 4]>,
    pub axis_stretch_h: AxisStretchMode,
    pub axis_stretch_v: AxisStretchMode,
    pub axis_stretch_center_h: AxisStretchMode,
    pub axis_stretch_center_v: AxisStretchMode,
    pub content_margin: Edges,
    pub expand_margin: Edges,
    pub inner_vignette: Option<f32>,
    pub grain: Option<f32>,
    pub shadow: Option<f32>,
    pub bevel: Option<bool>,
    pub bg_color: Option<ColorRgba>,
    pub bg_grad_top: Option<ColorRgba>,
    pub bg_grad_bottom: Option<ColorRgba>,
    pub border_width: Option<f32>,
    pub border_color: Option<ColorRgba>,
    pub radius: Option<f32>,
    pub attachments: Vec<AttachmentSpec>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisualProps {
    pub bg_color: Option<ColorRgba>,
    pub bg_grad_top: Option<ColorRgba>,
    pub bg_grad_bottom: Option<ColorRgba>,
    pub bg_tex: Option<String>,
    pub bg_tile_px: Option<f32>,
    pub frame_9slice: Option<String>,
    pub frame_3slice: Option<String>,
    pub border_width: Option<f32>,
    pub border_color: Option<ColorRgba>,
    pub bevel: Option<bool>,
    pub shadow: Option<f32>,
    pub radius: Option<f32>,
    pub chamfer: Option<f32>,
    pub text_color: Option<ColorRgba>,
    pub font: Option<FontRole>,
    pub font_size: Option<f32>,
    pub text_shadow: Option<bool>,
    pub opacity: Option<f32>,
    pub clip_children: Option<bool>,
    pub inner_vignette: Option<f32>,
    pub grain: Option<f32>,
    pub stylebox: Option<StyleBox>,
    pub attachments: Vec<AttachmentSpec>,
}

#[derive(Clone, Debug, Default)]
pub struct NamedStyle {
    pub layout: LayoutProps,
    pub visual: VisualProps,
}

#[derive(Clone, Debug, Default)]
pub struct StyleSheet {
    pub colors: BTreeMap<String, ColorRgba>,
    pub styles: BTreeMap<String, NamedStyle>,
    pub inline_svgs: BTreeMap<String, String>,
}
