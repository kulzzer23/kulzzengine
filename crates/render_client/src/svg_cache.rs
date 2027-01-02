//! SVG-растеризатор на `resvg` (без текстового пайплайна) с кэшем по `(asset_key, w, h)`,
//! полной цепочкой mipmap'ов и Zero-Panic Hot-Reload через `VfsRoot`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use vfs_parser::VfsRoot;

pub const MAX_SVG_RASTER_DIM: u32 = 1024;

pub struct GpuUiTexture {
    pub _tex: wgpu::Texture,
    pub bind_group: wgpu::BindGroup,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SvgCacheKey {
    pub asset_key: String,
    pub width: u32,
    pub height: u32,
}

/// Чистая CPU-растеризация SVG-байтов в прямой (unpremultiplied) RGBA8-буфер.
pub fn rasterize_svg_rgba(
    svg_bytes: &[u8],
    target_w: u32,
    target_h: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    let w = target_w.clamp(1, MAX_SVG_RASTER_DIM);
    let h = target_h.clamp(1, MAX_SVG_RASTER_DIM);

    let opt = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_data(svg_bytes, &opt, &resolvers)
        .map_err(|e| format!("SVG parse error: {e}"))?;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| format!("failed to allocate {w}x{h} pixmap"))?;

    let tree_size = tree.size();
    let sx = w as f32 / tree_size.width().max(1.0);
    let sy = h as f32 / tree_size.height().max(1.0);
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);

    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // tiny_skia рендерит premultiplied RGBA; переводим в straight RGBA для ALPHA_BLENDING.
    let mut rgba = pixmap.take();
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            let a16 = a as u16;
            px[0] = (((px[0] as u16) * 255) / a16).min(255) as u8;
            px[1] = (((px[1] as u16) * 255) / a16).min(255) as u8;
            px[2] = (((px[2] as u16) * 255) / a16).min(255) as u8;
        }
    }

    Ok((rgba, w, h))
}

/// Читает натуральный размер `viewBox` SVG (если нужно для 9-slice), без паники.
pub fn probe_svg_size(svg_bytes: &[u8]) -> Option<(u32, u32)> {
    let opt = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_data(svg_bytes, &opt, &resolvers).ok()?;
    let sz = tree.size();
    Some((
        (sz.width().round() as u32).clamp(1, MAX_SVG_RASTER_DIM),
        (sz.height().round() as u32).clamp(1, MAX_SVG_RASTER_DIM),
    ))
}

pub struct SvgCache {
    gpu_entries: BTreeMap<SvgCacheKey, Arc<GpuUiTexture>>,
    stale_fallback: BTreeMap<String, Arc<GpuUiTexture>>,
    logged_errors: BTreeSet<String>,
}

impl Default for SvgCache {
    fn default() -> Self {
        Self::new()
    }
}

pub type MipTexBuilder = fn(
    &wgpu::Device,
    &wgpu::Queue,
    &wgpu::BindGroupLayout,
    &wgpu::Sampler,
    &str,
    &[u8],
    u32,
    u32,
) -> GpuUiTexture;

pub struct SvgGpuCtx<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub bgl: &'a wgpu::BindGroupLayout,
    pub sampler: &'a wgpu::Sampler,
}

impl SvgCache {
    pub fn new() -> Self {
        Self {
            gpu_entries: BTreeMap::new(),
            stale_fallback: BTreeMap::new(),
            logged_errors: BTreeSet::new(),
        }
    }

    /// Сбрасывает кэш при Hot-Reload, сохраняя последние валидные текстуры как fallback.
    pub fn invalidate_for_hot_reload(&mut self) {
        let old = std::mem::take(&mut self.gpu_entries);
        for (k, tex) in old {
            self.stale_fallback.insert(k.asset_key, tex);
        }
        self.logged_errors.clear();
    }

    pub fn get_or_rasterize(
        &mut self,
        ctx: &SvgGpuCtx<'_>,
        vfs: &VfsRoot,
        asset_key: &str,
        inline_svgs: &BTreeMap<String, String>,
        target_size: (u32, u32),
        mip_tex_builder: MipTexBuilder,
    ) -> Option<Arc<GpuUiTexture>> {
        let w = target_size.0.clamp(1, MAX_SVG_RASTER_DIM);
        let h = target_size.1.clamp(1, MAX_SVG_RASTER_DIM);
        let cache_key = SvgCacheKey {
            asset_key: asset_key.to_string(),
            width: w,
            height: h,
        };

        if let Some(hit) = self.gpu_entries.get(&cache_key) {
            return Some(Arc::clone(hit));
        }

        let bytes_res: Result<Vec<u8>, String> = if let Some(xml) = inline_svgs.get(asset_key) {
            Ok(xml.as_bytes().to_vec())
        } else {
            vfs.read_bytes(asset_key)
                .map_err(|e| format!("VFS read failed: {e}"))
        };

        let bytes = match bytes_res {
            Ok(b) => b,
            Err(err) => {
                if self.logged_errors.insert(format!("{asset_key}:{err}")) {
                    println!("  [UI SVG] {asset_key}: ERROR {err}");
                }
                return self.stale_fallback.get(asset_key).cloned();
            }
        };

        match rasterize_svg_rgba(&bytes, w, h) {
            Ok((rgba, rw, rh)) => {
                let mips = (rw.max(rh).max(1) as f32).log2().floor() as u32 + 1;
                let tex = Arc::new(mip_tex_builder(
                    ctx.device,
                    ctx.queue,
                    ctx.bgl,
                    ctx.sampler,
                    asset_key,
                    &rgba,
                    rw,
                    rh,
                ));
                println!("  [UI SVG] {asset_key}: OK {rw}x{rh} (mips={mips})");
                self.stale_fallback
                    .insert(asset_key.to_string(), Arc::clone(&tex));
                self.gpu_entries.insert(cache_key, Arc::clone(&tex));
                Some(tex)
            }
            Err(err) => {
                if self.logged_errors.insert(format!("{asset_key}:{err}")) {
                    println!("  [UI SVG] {asset_key}: ERROR {err}");
                }
                self.stale_fallback.get(asset_key).cloned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rasterizes_valid_svg_to_non_empty_rgba() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
            <rect x="8" y="8" width="48" height="48" fill="#B08B4F" stroke="#0A0E10" stroke-width="4"/>
        </svg>"##;
        let (rgba, w, h) = rasterize_svg_rgba(svg, 48, 48).expect("valid SVG must rasterize");
        assert_eq!(w, 48);
        assert_eq!(h, 48);
        assert_eq!(rgba.len(), (48 * 48 * 4) as usize);
        assert!(
            rgba.iter().any(|&b| b > 0),
            "rasterized buffer must not be empty"
        );
    }

    #[test]
    fn broken_svg_returns_err_without_panic() {
        let broken = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect x=\"";
        let res = rasterize_svg_rgba(broken, 32, 32);
        assert!(res.is_err());
    }
}
