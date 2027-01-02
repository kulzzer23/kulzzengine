//! Текстовый движок на `cosmic-text` с динамическим R8-атласом глифов и кириллицей.

use crate::draw_list::{UiPrimitive, UiRect};
use crate::style::{ColorRgba, FontRole};
use cosmic_text::{
    Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, SwashCache, Weight,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
struct AtlasEntry {
    uv: [f32; 4],
    left: i32,
    top: i32,
    width: u32,
    height: u32,
}

#[derive(Clone, Debug)]
struct ShapedLineCache {
    width: f32,
    height: f32,
    glyphs: Vec<(f32, f32, CacheKey)>,
}

pub struct UiTextEngine {
    font_system: FontSystem,
    swash_cache: SwashCache,
    pub atlas_width: u32,
    pub atlas_height: u32,
    pub atlas_pixels: Vec<u8>,
    pub atlas_version: u64,
    cursor_x: u32,
    cursor_y: u32,
    row_h: u32,
    glyph_map: BTreeMap<CacheKey, AtlasEntry>,
    text_cache: BTreeMap<(String, u8, u32, u32), ShapedLineCache>,
    display_family: String,
    ui_family: String,
}

impl Default for UiTextEngine {
    fn default() -> Self {
        Self::new(&[])
    }
}

impl UiTextEngine {
    /// Создаёт `UiTextEngine`, загружая переданные системные шрифты (байты `.ttf`/`.ttc`).
    pub fn new(extra_fonts: &[(&str, Vec<u8>)]) -> Self {
        let mut font_system = FontSystem::new();
        for (_, bytes) in extra_fonts {
            font_system.db_mut().load_font_data(bytes.clone());
        }

        let display_family = ["Palatino Linotype", "Georgia", "Cambria", "Times New Roman"]
            .into_iter()
            .find(|name| {
                font_system
                    .db()
                    .faces()
                    .any(|f| f.families.iter().any(|(fam, _)| fam == name))
            })
            .unwrap_or("serif")
            .to_string();

        let ui_family = ["Segoe UI", "Calibri", "Arial"]
            .into_iter()
            .find(|name| {
                font_system
                    .db()
                    .faces()
                    .any(|f| f.families.iter().any(|(fam, _)| fam == name))
            })
            .unwrap_or("sans-serif")
            .to_string();

        let atlas_width = 1024;
        let atlas_height = 1024;
        let mut atlas_pixels = vec![0u8; (atlas_width * atlas_height) as usize];
        // Белый 2x2 пиксель в (0,0) для SDF-спрайтов при необходимости.
        atlas_pixels[0] = 255;
        atlas_pixels[1] = 255;
        atlas_pixels[atlas_width as usize] = 255;
        atlas_pixels[atlas_width as usize + 1] = 255;

        Self {
            font_system,
            swash_cache: SwashCache::new(),
            atlas_width,
            atlas_height,
            atlas_pixels,
            atlas_version: 1,
            cursor_x: 4,
            cursor_y: 4,
            row_h: 0,
            glyph_map: BTreeMap::new(),
            text_cache: BTreeMap::new(),
            display_family,
            ui_family,
        }
    }

    fn attrs_for(&self, role: FontRole) -> Attrs<'_> {
        match role {
            FontRole::Display => Attrs::new()
                .family(Family::Name(&self.display_family))
                .weight(Weight::BOLD),
            FontRole::Ui => Attrs::new().family(Family::Name(&self.ui_family)),
            FontRole::Mono => Attrs::new().family(Family::Monospace),
        }
    }

    fn ensure_shaped(
        &mut self,
        text: &str,
        role: FontRole,
        font_size: f32,
        max_width: f32,
    ) -> ShapedLineCache {
        let size_q = (font_size.clamp(6.0, 96.0) * 10.0).round() as u32;
        let max_w_q = max_width.clamp(16.0, 4096.0).round() as u32;
        let role_id = match role {
            FontRole::Display => 0,
            FontRole::Ui => 1,
            FontRole::Mono => 2,
        };
        let key = (text.to_string(), role_id, size_q, max_w_q);
        if let Some(cached) = self.text_cache.get(&key) {
            return cached.clone();
        }
        if self.text_cache.len() > 2048 {
            self.text_cache.clear();
        }

        let line_h = (font_size * 1.25).round().max(font_size + 2.0);
        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(font_size, line_h));
        buffer.set_size(Some(max_width), None);
        let attrs = self.attrs_for(role);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut max_x = 0.0f32;
        let mut max_y = 0.0f32;
        let mut glyphs = Vec::new();
        for run in buffer.layout_runs() {
            max_y = max_y.max(run.line_top + run.line_height);
            max_x = max_x.max(run.line_w);
            for g in run.glyphs.iter() {
                let phys = g.physical((0.0, 0.0), 1.0);
                glyphs.push((phys.x as f32, run.line_y + phys.y as f32, phys.cache_key));
            }
        }
        if max_y <= 0.0 {
            max_y = line_h;
        }
        let shaped = ShapedLineCache {
            width: max_x.ceil(),
            height: max_y.ceil(),
            glyphs,
        };
        self.text_cache.insert(key, shaped.clone());
        shaped
    }

    pub fn measure(
        &mut self,
        text: &str,
        role: FontRole,
        font_size: f32,
        max_width: f32,
    ) -> (f32, f32) {
        let s = self.ensure_shaped(text, role, font_size, max_width);
        (s.width, s.height)
    }

    fn get_or_rasterize_glyph(&mut self, key: CacheKey) -> Option<AtlasEntry> {
        if let Some(e) = self.glyph_map.get(&key) {
            return Some(*e);
        }
        let img = self
            .swash_cache
            .get_image(&mut self.font_system, key)
            .as_ref()?;
        let gw = img.placement.width;
        let gh = img.placement.height;
        if gw == 0 || gh == 0 {
            return None;
        }
        if self.cursor_x + gw + 2 > self.atlas_width {
            self.cursor_x = 2;
            self.cursor_y += self.row_h + 2;
            self.row_h = 0;
        }
        if self.cursor_y + gh + 2 > self.atlas_height {
            // Сброс атласа при переполнении.
            self.atlas_pixels.fill(0);
            self.glyph_map.clear();
            self.cursor_x = 4;
            self.cursor_y = 4;
            self.row_h = 0;
        }

        let ox = self.cursor_x;
        let oy = self.cursor_y;
        self.cursor_x += gw + 2;
        self.row_h = self.row_h.max(gh);

        let is_rgba = matches!(img.content, cosmic_text::SwashContent::Color);
        for y in 0..gh {
            for x in 0..gw {
                let alpha = if is_rgba {
                    let i = ((y * gw + x) * 4 + 3) as usize;
                    img.data.get(i).copied().unwrap_or(0)
                } else {
                    let i = (y * gw + x) as usize;
                    img.data.get(i).copied().unwrap_or(0)
                };
                let dst = ((oy + y) * self.atlas_width + (ox + x)) as usize;
                if dst < self.atlas_pixels.len() {
                    self.atlas_pixels[dst] = alpha;
                }
            }
        }
        self.atlas_version = self.atlas_version.wrapping_add(1);

        let entry = AtlasEntry {
            uv: [
                ox as f32 / self.atlas_width as f32,
                oy as f32 / self.atlas_height as f32,
                (ox + gw) as f32 / self.atlas_width as f32,
                (oy + gh) as f32 / self.atlas_height as f32,
            ],
            left: img.placement.left,
            top: img.placement.top,
            width: gw,
            height: gh,
        };
        self.glyph_map.insert(key, entry);
        Some(entry)
    }

    pub fn emit_text(
        &mut self,
        out: &mut Vec<UiPrimitive>,
        text: &str,
        rect: UiRect,
        (role, font_size): (FontRole, f32),
        color: ColorRgba,
        shadow: bool,
    ) {
        let x = rect.x;
        let y = rect.y;
        let max_width = rect.w;
        let shaped = self.ensure_shaped(text, role, font_size, max_width);
        let shadow_col = ColorRgba::from_rgba8(8, 10, 14, (color.a * 210.0) as u8);
        for (gx, gy, key) in shaped.glyphs {
            if let Some(entry) = self.get_or_rasterize_glyph(key) {
                let rx = (x + gx + entry.left as f32).round();
                let ry = (y + gy - entry.top as f32).round();
                let rect = UiRect::new(rx, ry, entry.width as f32, entry.height as f32);
                if shadow {
                    out.push(UiPrimitive::glyph(
                        UiRect::new(rx + 1.0, ry + 1.0, rect.w, rect.h),
                        entry.uv,
                        shadow_col,
                        false,
                    ));
                }
                out.push(UiPrimitive::glyph(rect, entry.uv, color, false));
            }
        }
    }
}
