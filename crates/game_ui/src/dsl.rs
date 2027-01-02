//! Zero-Panic парсер декларативного `.gui`-формата в духе Jomini с точными ошибками `(file, line, col, msg)`.

use crate::style::{
    AlignKind, AttachmentAnchor, AttachmentSpec, AxisStretchMode, ColorRgba, DimValue, Edges,
    FontRole, JustifyKind, LayoutProps, NamedStyle, OverflowKind, StyleBox, StyleSheet,
    VisualProps,
};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuiParseError {
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub message: String,
}

impl fmt::Display for GuiParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: {}",
            self.file, self.line, self.col, self.message
        )
    }
}

impl std::error::Error for GuiParseError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetKind {
    Panel,
    Row,
    Col,
    Spacer,
    Text,
    RichText,
    Icon,
    Button,
    Bar,
    Slider,
    Scroll,
    Divider,
}

impl WidgetKind {
    pub fn from_kw(s: &str) -> Option<Self> {
        match s {
            "panel" => Some(Self::Panel),
            "row" => Some(Self::Row),
            "col" => Some(Self::Col),
            "spacer" => Some(Self::Spacer),
            "text" => Some(Self::Text),
            "rich_text" => Some(Self::RichText),
            "icon" => Some(Self::Icon),
            "button" => Some(Self::Button),
            "bar" => Some(Self::Bar),
            "slider" => Some(Self::Slider),
            "scroll" => Some(Self::Scroll),
            "divider" => Some(Self::Divider),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct GuiNode {
    pub kind: Option<WidgetKind>,
    pub id: Option<String>,
    pub style_name: Option<String>,
    pub layout: LayoutProps,
    pub visual: VisualProps,
    pub text: Option<String>,
    pub icon: Option<String>,
    pub icon_small: Option<String>,
    pub bind: Option<String>,
    pub repeat: Option<String>,
    pub visible_if: Option<String>,
    pub enabled_if: Option<String>,
    pub on_click: Option<String>,
    pub tooltip: Option<String>,
    pub children: Vec<GuiNode>,
}

#[derive(Clone, Debug, Default)]
pub struct GuiDocument {
    pub styles: StyleSheet,
    pub includes: Vec<String>,
    pub roots: Vec<GuiNode>,
}

#[derive(Clone, Debug, Default)]
pub struct GuiDocumentSet {
    pub styles: StyleSheet,
    pub screens: BTreeMap<String, Vec<GuiNode>>,
}

impl GuiDocumentSet {
    /// Загружает набор `.gui` документов из пары `(rel_path, content)`.
    /// Ошибка синтаксиса в любом файле возвращает `Err(GuiParseError)` без паники.
    pub fn parse_all(files: &[(String, String)]) -> Result<Self, GuiParseError> {
        let mut set = Self::default();
        let mut ordered: Vec<&(String, String)> = files.iter().collect();
        ordered.sort_by_key(|(p, _)| {
            let fname = p.rsplit(['/', '\\']).next().unwrap_or(p.as_str());
            (fname != "styles.gui", p.as_str())
        });

        for (path, src) in ordered {
            let doc = parse_gui_document_with_colors(path, src, &set.styles.colors)?;
            for (cname, col) in &doc.styles.colors {
                set.styles.colors.insert(cname.clone(), *col);
            }
            for (sname, st) in &doc.styles.styles {
                set.styles.styles.insert(sname.clone(), st.clone());
            }
            for (svg_key, svg_xml) in &doc.styles.inline_svgs {
                set.styles
                    .inline_svgs
                    .insert(svg_key.clone(), svg_xml.clone());
            }
            let file_key = path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(path.as_str())
                .to_string();
            set.screens.insert(file_key, doc.roots);
        }
        Ok(set)
    }
}

#[derive(Clone, Debug)]
enum TokenKind {
    Ident(String),
    Str(String),
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Eq,
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    line: usize,
    col: usize,
}

fn tokenize(file: &str, src: &str) -> Result<Vec<Token>, GuiParseError> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\n' {
            line += 1;
            col = 1;
            i += 1;
            continue;
        }
        if ch.is_whitespace() {
            col += 1;
            i += 1;
            continue;
        }
        if ch == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '{' {
            tokens.push(Token {
                kind: TokenKind::LBrace,
                line,
                col,
            });
            i += 1;
            col += 1;
            continue;
        }
        if ch == '}' {
            tokens.push(Token {
                kind: TokenKind::RBrace,
                line,
                col,
            });
            i += 1;
            col += 1;
            continue;
        }
        if ch == ',' {
            col += 1;
            i += 1;
            continue;
        }
        if ch == '[' {
            tokens.push(Token {
                kind: TokenKind::LBracket,
                line,
                col,
            });
            i += 1;
            col += 1;
            continue;
        }
        if ch == ']' {
            tokens.push(Token {
                kind: TokenKind::RBracket,
                line,
                col,
            });
            i += 1;
            col += 1;
            continue;
        }
        if ch == '=' {
            tokens.push(Token {
                kind: TokenKind::Eq,
                line,
                col,
            });
            i += 1;
            col += 1;
            continue;
        }
        if ch == '`' && i + 2 < chars.len() && chars[i + 1] == '`' && chars[i + 2] == '`' {
            let start_line = line;
            let start_col = col;
            i += 3;
            col += 3;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '`'
                    && i + 2 < chars.len()
                    && chars[i + 1] == '`'
                    && chars[i + 2] == '`'
                {
                    closed = true;
                    i += 3;
                    col += 3;
                    break;
                }
                if chars[i] == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                s.push(chars[i]);
                i += 1;
            }
            if !closed {
                return Err(GuiParseError {
                    file: file.to_string(),
                    line: start_line,
                    col: start_col,
                    message: "unterminated fenced block".to_string(),
                });
            }
            let trimmed = s.trim_start();
            let cleaned = if let Some(rest) = trimmed.strip_prefix("svg") {
                if rest.starts_with(char::is_whitespace) {
                    rest.trim().to_string()
                } else {
                    s.trim().to_string()
                }
            } else {
                s.trim().to_string()
            };
            tokens.push(Token {
                kind: TokenKind::Str(cleaned),
                line: start_line,
                col: start_col,
            });
            continue;
        }
        if ch == '"' && i + 2 < chars.len() && chars[i + 1] == '"' && chars[i + 2] == '"' {
            let start_line = line;
            let start_col = col;
            i += 3;
            col += 3;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '"'
                    && i + 2 < chars.len()
                    && chars[i + 1] == '"'
                    && chars[i + 2] == '"'
                {
                    closed = true;
                    i += 3;
                    col += 3;
                    break;
                }
                if chars[i] == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                s.push(chars[i]);
                i += 1;
            }
            if !closed {
                return Err(GuiParseError {
                    file: file.to_string(),
                    line: start_line,
                    col: start_col,
                    message: "unterminated triple-quoted string".to_string(),
                });
            }
            tokens.push(Token {
                kind: TokenKind::Str(s.trim().to_string()),
                line: start_line,
                col: start_col,
            });
            continue;
        }
        if ch == '"' {
            let start_line = line;
            let start_col = col;
            i += 1;
            col += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                let c = chars[i];
                if c == '"' {
                    closed = true;
                    i += 1;
                    col += 1;
                    break;
                }
                if c == '\\' && i + 1 < chars.len() {
                    let next = chars[i + 1];
                    match next {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        '"' => s.push('"'),
                        '\\' => s.push('\\'),
                        other => s.push(other),
                    }
                    i += 2;
                    col += 2;
                    continue;
                }
                if c == '\n' {
                    return Err(GuiParseError {
                        file: file.to_string(),
                        line: start_line,
                        col: start_col,
                        message: "unterminated string literal".to_string(),
                    });
                }
                s.push(c);
                i += 1;
                col += 1;
            }
            if !closed {
                return Err(GuiParseError {
                    file: file.to_string(),
                    line: start_line,
                    col: start_col,
                    message: "unterminated string literal".to_string(),
                });
            }
            tokens.push(Token {
                kind: TokenKind::Str(s),
                line: start_line,
                col: start_col,
            });
            continue;
        }

        let start_col = col;
        let mut ident = String::new();
        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() || matches!(c, '{' | '}' | '[' | ']' | ',' | '=' | '"' | '#' | '`')
            {
                break;
            }
            ident.push(c);
            i += 1;
            col += 1;
        }
        tokens.push(Token {
            kind: TokenKind::Ident(ident),
            line,
            col: start_col,
        });
    }

    Ok(tokens)
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn validate_svg_xml(src: &str) -> bool {
    let t = src.trim();
    t.contains("<svg") && (t.contains("</svg>") || t.contains("/>"))
}

struct Parser<'a> {
    file: &'a str,
    tokens: &'a [Token],
    pos: usize,
    colors: &'a mut BTreeMap<String, ColorRgba>,
    inline_svgs: &'a mut BTreeMap<String, String>,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn err_here(&self, msg: impl Into<String>) -> GuiParseError {
        let (line, col) = self.peek().map(|t| (t.line, t.col)).unwrap_or((1, 1));
        GuiParseError {
            file: self.file.to_string(),
            line,
            col,
            message: msg.into(),
        }
    }

    fn expect_ident_or_str(&mut self) -> Result<String, GuiParseError> {
        let t = self.next().ok_or_else(|| self.err_here("unexpected EOF"))?;
        match &t.kind {
            TokenKind::Ident(s) | TokenKind::Str(s) => Ok(s.clone()),
            _ => Err(GuiParseError {
                file: self.file.to_string(),
                line: t.line,
                col: t.col,
                message: "expected identifier or string".to_string(),
            }),
        }
    }

    fn expect_eq(&mut self) -> Result<(), GuiParseError> {
        let t = self.next().ok_or_else(|| self.err_here("expected '='"))?;
        if matches!(t.kind, TokenKind::Eq) {
            Ok(())
        } else {
            Err(GuiParseError {
                file: self.file.to_string(),
                line: t.line,
                col: t.col,
                message: "expected '='".to_string(),
            })
        }
    }

    fn expect_lbrace(&mut self) -> Result<(), GuiParseError> {
        let t = self.next().ok_or_else(|| self.err_here("expected '{'"))?;
        if matches!(t.kind, TokenKind::LBrace) {
            Ok(())
        } else {
            Err(GuiParseError {
                file: self.file.to_string(),
                line: t.line,
                col: t.col,
                message: "expected '{'".to_string(),
            })
        }
    }

    fn parse_color_val(
        &self,
        s: &str,
        line: usize,
        col: usize,
    ) -> Result<ColorRgba, GuiParseError> {
        if let Some(c) = ColorRgba::from_hex(s) {
            return Ok(c);
        }
        if let Some(c) = self.colors.get(s) {
            return Ok(*c);
        }
        Err(GuiParseError {
            file: self.file.to_string(),
            line,
            col,
            message: format!("invalid color '{s}'"),
        })
    }

    fn parse_f32(&self, s: &str, line: usize, col: usize) -> Result<f32, GuiParseError> {
        s.trim_end_matches("px")
            .parse::<f32>()
            .map_err(|_| GuiParseError {
                file: self.file.to_string(),
                line,
                col,
                message: format!("invalid number '{s}'"),
            })
    }

    fn parse_dim(&self, s: &str, line: usize, col: usize) -> Result<DimValue, GuiParseError> {
        if s == "auto" {
            return Ok(DimValue::Auto);
        }
        if let Some(pct) = s.strip_suffix('%') {
            let v = pct.parse::<f32>().map_err(|_| GuiParseError {
                file: self.file.to_string(),
                line,
                col,
                message: format!("invalid percent '{s}'"),
            })?;
            return Ok(DimValue::Percent(v / 100.0));
        }
        let px = self.parse_f32(s, line, col)?;
        Ok(DimValue::Px(px))
    }

    fn parse_bool(&self, s: &str, line: usize, col: usize) -> Result<bool, GuiParseError> {
        match s {
            "true" | "yes" | "1" => Ok(true),
            "false" | "no" | "0" => Ok(false),
            _ => Err(GuiParseError {
                file: self.file.to_string(),
                line,
                col,
                message: format!("invalid bool '{s}'"),
            }),
        }
    }

    fn parse_axis_stretch(
        &self,
        s: &str,
        line: usize,
        col: usize,
    ) -> Result<AxisStretchMode, GuiParseError> {
        match s {
            "stretch" => Ok(AxisStretchMode::Stretch),
            "tile" => Ok(AxisStretchMode::Tile),
            _ => Err(GuiParseError {
                file: self.file.to_string(),
                line,
                col,
                message: format!("invalid axis_stretch '{s}' (expected stretch or tile)"),
            }),
        }
    }

    fn parse_f32_list(&mut self, expected_max: usize) -> Result<Vec<f32>, GuiParseError> {
        if self
            .peek()
            .is_some_and(|t| matches!(t.kind, TokenKind::LBracket))
        {
            let lb = self.next().unwrap();
            let mut vals = Vec::new();
            while let Some(t) = self.peek() {
                if matches!(t.kind, TokenKind::RBracket) {
                    self.next();
                    if vals.is_empty() || vals.len() > expected_max {
                        return Err(GuiParseError {
                            file: self.file.to_string(),
                            line: lb.line,
                            col: lb.col,
                            message: format!("expected 1..={expected_max} numbers in [...]"),
                        });
                    }
                    return Ok(vals);
                }
                let (line, col) = (t.line, t.col);
                let s = self.expect_ident_or_str()?;
                vals.push(self.parse_f32(&s, line, col)?);
            }
            Err(GuiParseError {
                file: self.file.to_string(),
                line: lb.line,
                col: lb.col,
                message: "unclosed '[' list".to_string(),
            })
        } else {
            let t = self
                .peek()
                .ok_or_else(|| self.err_here("expected number or '['"))?;
            let (line, col) = (t.line, t.col);
            let s = self.expect_ident_or_str()?;
            Ok(vec![self.parse_f32(&s, line, col)?])
        }
    }

    fn parse_edges_value(&mut self) -> Result<Edges, GuiParseError> {
        let pos = self.peek().map(|t| (t.line, t.col)).unwrap_or((1, 1));
        let vals = self.parse_f32_list(4)?;
        match vals.as_slice() {
            [v] => Ok(Edges::all(*v)),
            [x, y] => Ok(Edges::xy(*x, *y)),
            [l, t, r, b] => Ok(Edges {
                left: *l,
                top: *t,
                right: *r,
                bottom: *b,
            }),
            _ => Err(GuiParseError {
                file: self.file.to_string(),
                line: pos.0,
                col: pos.1,
                message: "expected 1, 2, or 4 margin values [left, top, right, bottom]".to_string(),
            }),
        }
    }

    fn parse_slice4_value(&mut self) -> Result<[f32; 4], GuiParseError> {
        let pos = self.peek().map(|t| (t.line, t.col)).unwrap_or((1, 1));
        let vals = self.parse_f32_list(4)?;
        match vals.as_slice() {
            [v] => Ok([*v, *v, *v, *v]),
            [h, v] => Ok([*h, *v, *h, *v]),
            [l, t, r, b] => Ok([*l, *t, *r, *b]),
            _ => Err(GuiParseError {
                file: self.file.to_string(),
                line: pos.0,
                col: pos.1,
                message: "expected 1, 2, or 4 slice values [left, top, right, bottom]".to_string(),
            }),
        }
    }

    fn parse_vec2_value(&mut self) -> Result<[f32; 2], GuiParseError> {
        let vals = self.parse_f32_list(2)?;
        match vals.as_slice() {
            [v] => Ok([*v, *v]),
            [x, y] => Ok([*x, *y]),
            _ => unreachable!(),
        }
    }

    fn resolve_asset_source(
        &mut self,
        val: &str,
        line: usize,
        col: usize,
    ) -> Result<String, GuiParseError> {
        let trimmed = val.trim();
        if trimmed.starts_with('<') || trimmed.contains("<svg") {
            if !validate_svg_xml(trimmed) {
                return Err(GuiParseError {
                    file: self.file.to_string(),
                    line,
                    col,
                    message: "invalid inline SVG block: expected <svg ...>...</svg>".to_string(),
                });
            }
            let key = format!("inline_svg:{:016x}", fnv1a_64(trimmed.as_bytes()));
            self.inline_svgs.insert(key.clone(), trimmed.to_string());
            return Ok(key);
        }
        Ok(val.to_string())
    }

    fn apply_prop(
        &mut self,
        key: &str,
        val: &str,
        pos: (usize, usize),
        layout: &mut LayoutProps,
        visual: &mut VisualProps,
        node_opt: Option<&mut GuiNode>,
    ) -> Result<(), GuiParseError> {
        let (line, col) = pos;
        match key {
            "width" => layout.width = Some(self.parse_dim(val, line, col)?),
            "height" => layout.height = Some(self.parse_dim(val, line, col)?),
            "min_width" => layout.min_width = Some(self.parse_f32(val, line, col)?),
            "max_width" => layout.max_width = Some(self.parse_f32(val, line, col)?),
            "min_height" => layout.min_height = Some(self.parse_f32(val, line, col)?),
            "max_height" => layout.max_height = Some(self.parse_f32(val, line, col)?),
            "padding" => layout.padding = Some(Edges::all(self.parse_f32(val, line, col)?)),
            "padding_x" => {
                let mut e = layout.padding.unwrap_or_default();
                let v = self.parse_f32(val, line, col)?;
                e.left = v;
                e.right = v;
                layout.padding = Some(e);
            }
            "padding_y" => {
                let mut e = layout.padding.unwrap_or_default();
                let v = self.parse_f32(val, line, col)?;
                e.top = v;
                e.bottom = v;
                layout.padding = Some(e);
            }
            "margin" => layout.margin = Some(Edges::all(self.parse_f32(val, line, col)?)),
            "gap" => layout.gap = Some(self.parse_f32(val, line, col)?),
            "flex_grow" => layout.flex_grow = Some(self.parse_f32(val, line, col)?),
            "flex_shrink" => layout.flex_shrink = Some(self.parse_f32(val, line, col)?),
            "flex_wrap" => layout.flex_wrap = Some(self.parse_bool(val, line, col)?),
            "align" => {
                layout.align = Some(match val {
                    "start" => AlignKind::Start,
                    "center" => AlignKind::Center,
                    "end" => AlignKind::End,
                    "stretch" => AlignKind::Stretch,
                    _ => {
                        return Err(GuiParseError {
                            file: self.file.to_string(),
                            line,
                            col,
                            message: format!("invalid align '{val}'"),
                        });
                    }
                });
            }
            "justify" => {
                layout.justify = Some(match val {
                    "start" => JustifyKind::Start,
                    "center" => JustifyKind::Center,
                    "end" => JustifyKind::End,
                    "space_between" => JustifyKind::SpaceBetween,
                    _ => {
                        return Err(GuiParseError {
                            file: self.file.to_string(),
                            line,
                            col,
                            message: format!("invalid justify '{val}'"),
                        });
                    }
                });
            }
            "position" => layout.absolute = Some(val == "absolute"),
            "top" => layout.top = Some(self.parse_f32(val, line, col)?),
            "right" => layout.right = Some(self.parse_f32(val, line, col)?),
            "bottom" => layout.bottom = Some(self.parse_f32(val, line, col)?),
            "left" => layout.left = Some(self.parse_f32(val, line, col)?),
            "overflow" => {
                layout.overflow = Some(match val {
                    "visible" => OverflowKind::Visible,
                    "clip" => OverflowKind::Clip,
                    "scroll" => OverflowKind::Scroll,
                    _ => {
                        return Err(GuiParseError {
                            file: self.file.to_string(),
                            line,
                            col,
                            message: format!("invalid overflow '{val}'"),
                        });
                    }
                });
            }
            "bg_color" => visual.bg_color = Some(self.parse_color_val(val, line, col)?),
            "bg_grad_top" => visual.bg_grad_top = Some(self.parse_color_val(val, line, col)?),
            "bg_grad_bottom" => visual.bg_grad_bottom = Some(self.parse_color_val(val, line, col)?),
            "bg_tex" => visual.bg_tex = Some(self.resolve_asset_source(val, line, col)?),
            "bg_tile_px" => visual.bg_tile_px = Some(self.parse_f32(val, line, col)?),
            "frame_9slice" => {
                visual.frame_9slice = Some(self.resolve_asset_source(val, line, col)?)
            }
            "frame_3slice" => {
                visual.frame_3slice = Some(self.resolve_asset_source(val, line, col)?)
            }
            "border_width" => visual.border_width = Some(self.parse_f32(val, line, col)?),
            "border_color" => visual.border_color = Some(self.parse_color_val(val, line, col)?),
            "bevel" => visual.bevel = Some(self.parse_bool(val, line, col)?),
            "shadow" => visual.shadow = Some(self.parse_f32(val, line, col)?),
            "radius" => visual.radius = Some(self.parse_f32(val, line, col)?),
            "chamfer" => visual.chamfer = Some(self.parse_f32(val, line, col)?),
            "text_color" => visual.text_color = Some(self.parse_color_val(val, line, col)?),
            "font" => {
                visual.font = Some(match val {
                    "display" => FontRole::Display,
                    "ui" => FontRole::Ui,
                    "mono" => FontRole::Mono,
                    _ => {
                        return Err(GuiParseError {
                            file: self.file.to_string(),
                            line,
                            col,
                            message: format!("invalid font '{val}'"),
                        });
                    }
                });
            }
            "font_size" => visual.font_size = Some(self.parse_f32(val, line, col)?),
            "text_shadow" => visual.text_shadow = Some(self.parse_bool(val, line, col)?),
            "opacity" => visual.opacity = Some(self.parse_f32(val, line, col)?),
            "clip_children" => visual.clip_children = Some(self.parse_bool(val, line, col)?),
            "inner_vignette" => {
                visual.inner_vignette = Some(self.parse_f32(val, line, col)?.clamp(0.0, 1.0));
            }
            "grain" => {
                visual.grain = Some(self.parse_f32(val, line, col)?.clamp(0.0, 1.0));
            }
            other => {
                if let Some(node) = node_opt {
                    match other {
                        "id" => node.id = Some(val.to_string()),
                        "style" => node.style_name = Some(val.to_string()),
                        "text" => node.text = Some(val.to_string()),
                        "icon" => node.icon = Some(self.resolve_asset_source(val, line, col)?),
                        "icon_small" => {
                            node.icon_small = Some(self.resolve_asset_source(val, line, col)?);
                        }
                        "bind" => node.bind = Some(val.to_string()),
                        "repeat" => node.repeat = Some(val.to_string()),
                        "visible_if" => node.visible_if = Some(val.to_string()),
                        "enabled_if" => node.enabled_if = Some(val.to_string()),
                        "on_click" => node.on_click = Some(val.to_string()),
                        "tooltip" => node.tooltip = Some(val.to_string()),
                        _ => {
                            return Err(GuiParseError {
                                file: self.file.to_string(),
                                line,
                                col,
                                message: format!("unknown property '{other}'"),
                            });
                        }
                    }
                } else {
                    return Err(GuiParseError {
                        file: self.file.to_string(),
                        line,
                        col,
                        message: format!("unknown style property '{other}'"),
                    });
                }
            }
        }
        Ok(())
    }

    fn parse_attach_block(&mut self, pos: (usize, usize)) -> Result<AttachmentSpec, GuiParseError> {
        let anchor_tok = self
            .peek()
            .cloned()
            .ok_or_else(|| self.err_here("expected attachment anchor"))?;
        let anchor_kw = self.expect_ident_or_str()?;
        let anchor = AttachmentAnchor::from_kw(&anchor_kw).ok_or_else(|| GuiParseError {
            file: self.file.to_string(),
            line: anchor_tok.line,
            col: anchor_tok.col,
            message: format!("unknown attach anchor '{anchor_kw}'"),
        })?;
        self.expect_lbrace()?;
        let mut spec = AttachmentSpec::new(anchor, String::new());
        let mut has_source = false;
        while let Some(t) = self.peek() {
            if matches!(t.kind, TokenKind::RBrace) {
                self.next();
                if !has_source || spec.source.is_empty() {
                    return Err(GuiParseError {
                        file: self.file.to_string(),
                        line: pos.0,
                        col: pos.1,
                        message: "attach block requires non-empty 'source'".to_string(),
                    });
                }
                return Ok(spec);
            }
            let line = t.line;
            let col = t.col;
            let key = self.expect_ident_or_str()?;
            self.expect_eq()?;
            match key.as_str() {
                "source" => {
                    let val = self.expect_ident_or_str()?;
                    spec.source = self.resolve_asset_source(&val, line, col)?;
                    has_source = true;
                }
                "size" => spec.size = self.parse_vec2_value()?,
                "offset" => spec.offset = self.parse_vec2_value()?,
                "z_bias" => {
                    let val = self.expect_ident_or_str()?;
                    spec.z_bias = val.parse::<i32>().map_err(|_| GuiParseError {
                        file: self.file.to_string(),
                        line,
                        col,
                        message: format!("invalid z_bias '{val}'"),
                    })?;
                }
                "opacity" => {
                    let val = self.expect_ident_or_str()?;
                    spec.opacity = self.parse_f32(&val, line, col)?.clamp(0.0, 1.0);
                }
                "interactive" => {
                    let val = self.expect_ident_or_str()?;
                    spec.interactive = self.parse_bool(&val, line, col)?;
                }
                "on_click" => {
                    spec.on_click = Some(self.expect_ident_or_str()?);
                }
                "tooltip" => {
                    spec.tooltip = Some(self.expect_ident_or_str()?);
                }
                other => {
                    return Err(GuiParseError {
                        file: self.file.to_string(),
                        line,
                        col,
                        message: format!("unknown attach property '{other}'"),
                    });
                }
            }
        }
        Err(self.err_here("unclosed attach block"))
    }

    fn parse_stylebox_block(&mut self) -> Result<StyleBox, GuiParseError> {
        self.expect_lbrace()?;
        let mut sb = StyleBox::default();
        while let Some(t) = self.peek() {
            if matches!(t.kind, TokenKind::RBrace) {
                self.next();
                return Ok(sb);
            }
            let line = t.line;
            let col = t.col;
            let key = self.expect_ident_or_str()?;
            if key == "attach" {
                sb.attachments.push(self.parse_attach_block((line, col))?);
                continue;
            }
            self.expect_eq()?;
            match key.as_str() {
                "texture" => {
                    let val = self.expect_ident_or_str()?;
                    sb.texture = Some(self.resolve_asset_source(&val, line, col)?);
                }
                "slice" => sb.slice = self.parse_slice4_value()?,
                "tex_slice" => sb.tex_slice = Some(self.parse_slice4_value()?),
                "axis_stretch" => {
                    let val = self.expect_ident_or_str()?;
                    let m = self.parse_axis_stretch(&val, line, col)?;
                    sb.axis_stretch_h = m;
                    sb.axis_stretch_v = m;
                    sb.axis_stretch_center_h = m;
                    sb.axis_stretch_center_v = m;
                }
                "axis_stretch_h" => {
                    let val = self.expect_ident_or_str()?;
                    sb.axis_stretch_h = self.parse_axis_stretch(&val, line, col)?;
                }
                "axis_stretch_v" => {
                    let val = self.expect_ident_or_str()?;
                    sb.axis_stretch_v = self.parse_axis_stretch(&val, line, col)?;
                }
                "axis_stretch_center" => {
                    let val = self.expect_ident_or_str()?;
                    let m = self.parse_axis_stretch(&val, line, col)?;
                    sb.axis_stretch_center_h = m;
                    sb.axis_stretch_center_v = m;
                }
                "axis_stretch_center_h" => {
                    let val = self.expect_ident_or_str()?;
                    sb.axis_stretch_center_h = self.parse_axis_stretch(&val, line, col)?;
                }
                "axis_stretch_center_v" => {
                    let val = self.expect_ident_or_str()?;
                    sb.axis_stretch_center_v = self.parse_axis_stretch(&val, line, col)?;
                }
                "content_margin" => sb.content_margin = self.parse_edges_value()?,
                "expand_margin" => sb.expand_margin = self.parse_edges_value()?,
                "inner_vignette" => {
                    let val = self.expect_ident_or_str()?;
                    sb.inner_vignette = Some(self.parse_f32(&val, line, col)?.clamp(0.0, 1.0));
                }
                "grain" => {
                    let val = self.expect_ident_or_str()?;
                    sb.grain = Some(self.parse_f32(&val, line, col)?.clamp(0.0, 1.0));
                }
                "shadow" => {
                    let val = self.expect_ident_or_str()?;
                    sb.shadow = Some(self.parse_f32(&val, line, col)?);
                }
                "bevel" => {
                    let val = self.expect_ident_or_str()?;
                    sb.bevel = Some(self.parse_bool(&val, line, col)?);
                }
                "bg_color" => {
                    let val = self.expect_ident_or_str()?;
                    sb.bg_color = Some(self.parse_color_val(&val, line, col)?);
                }
                "bg_grad_top" => {
                    let val = self.expect_ident_or_str()?;
                    sb.bg_grad_top = Some(self.parse_color_val(&val, line, col)?);
                }
                "bg_grad_bottom" => {
                    let val = self.expect_ident_or_str()?;
                    sb.bg_grad_bottom = Some(self.parse_color_val(&val, line, col)?);
                }
                "border_width" => {
                    let val = self.expect_ident_or_str()?;
                    sb.border_width = Some(self.parse_f32(&val, line, col)?);
                }
                "border_color" => {
                    let val = self.expect_ident_or_str()?;
                    sb.border_color = Some(self.parse_color_val(&val, line, col)?);
                }
                "radius" => {
                    let val = self.expect_ident_or_str()?;
                    sb.radius = Some(self.parse_f32(&val, line, col)?);
                }
                other => {
                    return Err(GuiParseError {
                        file: self.file.to_string(),
                        line,
                        col,
                        message: format!("unknown stylebox property '{other}'"),
                    });
                }
            }
        }
        Err(self.err_here("unclosed stylebox block"))
    }

    fn parse_style_block(&mut self) -> Result<NamedStyle, GuiParseError> {
        self.expect_lbrace()?;
        let mut st = NamedStyle::default();
        while let Some(t) = self.peek() {
            if matches!(t.kind, TokenKind::RBrace) {
                self.next();
                return Ok(st);
            }
            let line = t.line;
            let col = t.col;
            let key = self.expect_ident_or_str()?;
            if key == "stylebox" {
                st.visual.stylebox = Some(self.parse_stylebox_block()?);
                continue;
            }
            if key == "attach" {
                st.visual
                    .attachments
                    .push(self.parse_attach_block((line, col))?);
                continue;
            }
            self.expect_eq()?;
            let val = self.expect_ident_or_str()?;
            self.apply_prop(
                &key,
                &val,
                (line, col),
                &mut st.layout,
                &mut st.visual,
                None,
            )?;
        }
        Err(self.err_here("unclosed style block"))
    }

    fn parse_widget(&mut self, kind: WidgetKind) -> Result<GuiNode, GuiParseError> {
        self.expect_lbrace()?;
        let mut node = GuiNode {
            kind: Some(kind),
            ..Default::default()
        };
        while let Some(t) = self.peek() {
            if matches!(t.kind, TokenKind::RBrace) {
                self.next();
                return Ok(node);
            }
            let line = t.line;
            let col = t.col;
            let kw = self.expect_ident_or_str()?;
            if kw == "stylebox" {
                node.visual.stylebox = Some(self.parse_stylebox_block()?);
                continue;
            }
            if kw == "attach" {
                node.visual
                    .attachments
                    .push(self.parse_attach_block((line, col))?);
                continue;
            }
            let next_is_lbrace = self
                .peek()
                .is_some_and(|nt| matches!(nt.kind, TokenKind::LBrace));
            if next_is_lbrace && let Some(child_kind) = WidgetKind::from_kw(&kw) {
                let child = self.parse_widget(child_kind)?;
                node.children.push(child);
            } else {
                self.expect_eq()?;
                let val = self.expect_ident_or_str()?;
                let mut layout = std::mem::take(&mut node.layout);
                let mut visual = std::mem::take(&mut node.visual);
                let res = self.apply_prop(
                    &kw,
                    &val,
                    (line, col),
                    &mut layout,
                    &mut visual,
                    Some(&mut node),
                );
                node.layout = layout;
                node.visual = visual;
                res?;
            }
        }
        Err(self.err_here("unclosed widget block"))
    }
}

pub fn parse_gui_document(file: &str, src: &str) -> Result<GuiDocument, GuiParseError> {
    parse_gui_document_with_colors(file, src, &BTreeMap::new())
}

pub fn parse_gui_document_with_colors(
    file: &str,
    src: &str,
    seed_colors: &BTreeMap<String, ColorRgba>,
) -> Result<GuiDocument, GuiParseError> {
    let tokens = tokenize(file, src)?;
    let mut doc = GuiDocument::default();
    doc.styles.colors = seed_colors.clone();
    let mut parser = Parser {
        file,
        tokens: &tokens,
        pos: 0,
        colors: &mut doc.styles.colors,
        inline_svgs: &mut doc.styles.inline_svgs,
    };

    while let Some(t) = parser.peek() {
        let line = t.line;
        let col = t.col;
        let kw = parser.expect_ident_or_str()?;
        match kw.as_str() {
            "color" => {
                let name = parser.expect_ident_or_str()?;
                parser.expect_eq()?;
                let hex = parser.expect_ident_or_str()?;
                let c = parser.parse_color_val(&hex, line, col)?;
                parser.colors.insert(name, c);
            }
            "svg" => {
                let name = parser.expect_ident_or_str()?;
                if parser
                    .peek()
                    .is_some_and(|nt| matches!(nt.kind, TokenKind::Eq))
                {
                    parser.next();
                }
                let xml = parser.expect_ident_or_str()?;
                if !validate_svg_xml(&xml) {
                    return Err(GuiParseError {
                        file: file.to_string(),
                        line,
                        col,
                        message: format!(
                            "invalid inline SVG '{name}': expected <svg ...>...</svg>"
                        ),
                    });
                }
                parser
                    .inline_svgs
                    .insert(format!("svg:{name}"), xml.trim().to_string());
            }
            "style" => {
                let name = parser.expect_ident_or_str()?;
                let st = parser.parse_style_block()?;
                doc.styles.styles.insert(name, st);
            }
            "include" => {
                let inc = parser.expect_ident_or_str()?;
                doc.includes.push(inc);
            }
            other => {
                let kind = WidgetKind::from_kw(other).ok_or_else(|| GuiParseError {
                    file: file.to_string(),
                    line,
                    col,
                    message: format!("unknown top-level keyword '{other}'"),
                })?;
                let node = parser.parse_widget(kind)?;
                doc.roots.push(node);
            }
        }
    }

    Ok(doc)
}
