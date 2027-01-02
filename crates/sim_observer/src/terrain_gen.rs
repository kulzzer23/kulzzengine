//! Deterministic seamless procedural biome texture generator (`256×256` PNG).
//!
//! Produces `<name>_albedo.png` (RGBA8, `A` = height `0..=255`) and `<name>_normal.png`
//! (RGB8 tangent-space normal computed with wrap-around central differences) for 5 neutral
//! terrain biomes. Uses zero `HashMap`/`HashSet` and zero external RNG.

use image::{DynamicImage, ImageBuffer, Rgb, Rgba};
use std::fs;
use std::path::Path;
use vfs_parser::encode_png_bytes;

pub const TEXTURE_SIZE: u32 = 256;

struct BiomeSpec {
    name: &'static str,
    seed: u32,
    base_color: [f64; 3],
    dark_color: [f64; 3],
    accent_color: [f64; 3],
    freq_x: i32,
    freq_y: i32,
    grain_freq: i32,
    ridge_mix: f64,
    normal_strength: f64,
}

const BIOMES: [BiomeSpec; 5] = [
    BiomeSpec {
        name: "0_plains",
        seed: 0x1010_0001,
        base_color: [0.40, 0.48, 0.28],
        dark_color: [0.27, 0.34, 0.19],
        accent_color: [0.54, 0.56, 0.34],
        freq_x: 6,
        freq_y: 6,
        grain_freq: 24,
        ridge_mix: 0.10,
        normal_strength: 1.6,
    },
    BiomeSpec {
        name: "1_swamp",
        seed: 0x2020_0002,
        base_color: [0.22, 0.27, 0.18],
        dark_color: [0.12, 0.14, 0.11],
        accent_color: [0.33, 0.36, 0.22],
        freq_x: 7,
        freq_y: 7,
        grain_freq: 28,
        ridge_mix: 0.18,
        normal_strength: 2.0,
    },
    BiomeSpec {
        name: "2_hills",
        seed: 0x3030_0003,
        base_color: [0.46, 0.43, 0.31],
        dark_color: [0.31, 0.29, 0.22],
        accent_color: [0.58, 0.55, 0.42],
        freq_x: 8,
        freq_y: 6,
        grain_freq: 32,
        ridge_mix: 0.25,
        normal_strength: 2.4,
    },
    BiomeSpec {
        name: "3_rock",
        seed: 0x4040_0004,
        base_color: [0.42, 0.41, 0.39],
        dark_color: [0.24, 0.23, 0.23],
        accent_color: [0.57, 0.55, 0.52],
        freq_x: 5,
        freq_y: 9,
        grain_freq: 26,
        ridge_mix: 0.52,
        normal_strength: 3.4,
    },
    BiomeSpec {
        name: "4_shore",
        seed: 0x5050_0005,
        base_color: [0.68, 0.62, 0.47],
        dark_color: [0.50, 0.44, 0.34],
        accent_color: [0.79, 0.74, 0.60],
        freq_x: 8,
        freq_y: 8,
        grain_freq: 40,
        ridge_mix: 0.08,
        normal_strength: 1.5,
    },
];

#[inline]
fn hash_periodic(ix: i32, iy: i32, px: i32, py: i32, seed: u32) -> f64 {
    let wx = ix.rem_euclid(px) as u32;
    let wy = iy.rem_euclid(py) as u32;
    let mut h = wx.wrapping_mul(374_761_393);
    h = h.wrapping_add(wy.wrapping_mul(668_265_263));
    h = h.wrapping_add(seed.wrapping_mul(2_147_483_647));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f64 / 16_777_215.0
}

#[inline]
fn smoothstep(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// Strictly periodic value noise in `[0.0, 1.0]` over `[0, 1)^2` with integer periods `(px, py)`.
fn tileable_value_noise(u: f64, v: f64, px: i32, py: i32, seed: u32) -> f64 {
    let x = u * px as f64;
    let y = v * py as f64;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = smoothstep(x - x.floor());
    let fy = smoothstep(y - y.floor());

    let n00 = hash_periodic(ix, iy, px, py, seed);
    let n10 = hash_periodic(ix + 1, iy, px, py, seed);
    let n01 = hash_periodic(ix, iy + 1, px, py, seed);
    let n11 = hash_periodic(ix + 1, iy + 1, px, py, seed);

    let nx0 = n00 + (n10 - n00) * fx;
    let nx1 = n01 + (n11 - n01) * fx;
    nx0 + (nx1 - nx0) * fy
}

fn tileable_fbm(u: f64, v: f64, base_px: i32, base_py: i32, seed: u32, octaves: u32) -> f64 {
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut amp = 0.5;
    let mut px = base_px;
    let mut py = base_py;
    for oct in 0..octaves {
        sum += amp * tileable_value_noise(u, v, px, py, seed.wrapping_add(oct * 131));
        norm += amp;
        amp *= 0.5;
        px = px.saturating_mul(2);
        py = py.saturating_mul(2);
    }
    if norm > 0.0 { sum / norm } else { 0.5 }
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn to_u8_clamped(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub fn generate_terrain_textures(out_dir: &Path) -> Result<String, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Failed to create output dir '{}': {}", out_dir.display(), e))?;

    let size = TEXTURE_SIZE as usize;
    let mut count = 0usize;

    for spec in &BIOMES {
        let mut heights = vec![0.0_f64; size * size];
        let mut albedo = ImageBuffer::<Rgba<u8>, Vec<u8>>::new(TEXTURE_SIZE, TEXTURE_SIZE);
        let mut normal = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(TEXTURE_SIZE, TEXTURE_SIZE);

        for y in 0..size {
            let v = y as f64 / size as f64;
            for x in 0..size {
                let u = x as f64 / size as f64;

                let macro_n = tileable_fbm(u, v, spec.freq_x, spec.freq_y, spec.seed, 4);
                let ridged = 1.0 - (macro_n * 2.0 - 1.0).abs();
                let grain = tileable_fbm(
                    u,
                    v,
                    spec.grain_freq,
                    spec.grain_freq,
                    spec.seed ^ 0x5A5A,
                    3,
                );
                let speck = tileable_value_noise(u, v, 64, 64, spec.seed ^ 0xA5A5);

                // Strata accent for rock layers (strictly periodic in v).
                let strata = if spec.name == "3_rock" {
                    let wave = ((v * 6.0 + (macro_n - 0.5) * 0.9) * std::f64::consts::TAU).sin();
                    wave * 0.14
                } else {
                    0.0
                };

                let base_h = macro_n * (1.0 - spec.ridge_mix) + ridged * spec.ridge_mix;
                let h = (base_h * 0.68 + grain * 0.24 + speck * 0.08 + strata).clamp(0.0, 1.0);
                heights[y * size + x] = h;

                let tint_t = (macro_n * 0.8 + grain * 0.2).clamp(0.0, 1.0);
                let mut col = lerp3(spec.dark_color, spec.base_color, tint_t);
                let accent_t = ((h - 0.58) / 0.38).clamp(0.0, 1.0);
                col = lerp3(col, spec.accent_color, accent_t * 0.65);

                // Fine pebble/micro-detail contrast.
                let micro = (speck - 0.5) * 0.08;
                albedo.put_pixel(
                    x as u32,
                    y as u32,
                    Rgba([
                        to_u8_clamped(col[0] + micro),
                        to_u8_clamped(col[1] + micro),
                        to_u8_clamped(col[2] + micro),
                        to_u8_clamped(h),
                    ]),
                );
            }
        }

        // Wrap-around tangent-space normal map so tile borders are strictly seamless.
        for y in 0..size {
            let yu = (y + size - 1) % size;
            let yd = (y + 1) % size;
            for x in 0..size {
                let xl = (x + size - 1) % size;
                let xr = (x + 1) % size;

                let hl = heights[y * size + xl];
                let hr = heights[y * size + xr];
                let hu = heights[yu * size + x];
                let hd = heights[yd * size + x];

                let mut nx = (hl - hr) * spec.normal_strength;
                let mut ny = (hu - hd) * spec.normal_strength;
                let mut nz = 1.0_f64;
                let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
                nx /= len;
                ny /= len;
                nz /= len;

                normal.put_pixel(
                    x as u32,
                    y as u32,
                    Rgb([
                        to_u8_clamped(nx * 0.5 + 0.5),
                        to_u8_clamped(ny * 0.5 + 0.5),
                        to_u8_clamped(nz * 0.5 + 0.5),
                    ]),
                );
            }
        }

        let albedo_bytes = encode_png_bytes(&DynamicImage::ImageRgba8(albedo))
            .map_err(|e| format!("Failed to encode {}_albedo.png: {}", spec.name, e))?;
        let normal_bytes = encode_png_bytes(&DynamicImage::ImageRgb8(normal))
            .map_err(|e| format!("Failed to encode {}_normal.png: {}", spec.name, e))?;

        fs::write(
            out_dir.join(format!("{}_albedo.png", spec.name)),
            albedo_bytes,
        )
        .map_err(|e| format!("Failed to write {}_albedo.png: {}", spec.name, e))?;
        fs::write(
            out_dir.join(format!("{}_normal.png", spec.name)),
            normal_bytes,
        )
        .map_err(|e| format!("Failed to write {}_normal.png: {}", spec.name, e))?;
        count += 1;
    }

    Ok(format!(
        "Generated {} seamless {}x{} biome texture pairs ({} PNGs) in '{}'",
        count,
        TEXTURE_SIZE,
        TEXTURE_SIZE,
        count * 2,
        out_dir.display()
    ))
}
