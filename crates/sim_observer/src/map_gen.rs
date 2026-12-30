//! Deterministic starter map generator for `map/mirror_basin` ("Железные руины").

use core_sim::SimRng;
use image::{DynamicImage, ImageBuffer, Luma, Rgb};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use vfs_parser::{MapDefinitionsFile, MapHeader, ProvinceDef, encode_png_bytes};

pub const MAP_WIDTH: u32 = 512;
pub const MAP_HEIGHT: u32 = 256;
pub const SEA_LEVEL: u16 = 20_000;

const TARGET_SEA_PROVINCES: usize = 18;
const TARGET_LAND_PROVINCES: usize = 96;

#[derive(Clone, Copy)]
struct Seed {
    x: f64,
    y: f64,
    is_sea: bool,
}

fn terrain_for_province(is_sea: bool, avg_height: u32) -> (&'static str, i64) {
    if is_sea {
        return ("sea", 0);
    }
    if avg_height >= 42_000 {
        ("mountains", 6_000)
    } else if avg_height >= 30_000 {
        ("hills", 10_000)
    } else if avg_height < 22_400 {
        ("swamp", 8_000)
    } else {
        ("plains", 14_000)
    }
}

fn owner_for_land(cx: f64, cy: f64) -> (u16, &'static str) {
    let w = MAP_WIDTH as f64;
    let h = MAP_HEIGHT as f64;
    let dx = (cx - w * 0.5) / (w * 0.5);
    let dy = (cy - h * 0.5) / (h * 0.5);

    // Central strait islands & close inner shores: Союз Семи Мостов (2)
    let r2 = dx * dx * 2.1 + dy * dy * 1.4;
    if r2 < 0.24 {
        return (2, "Семимостье");
    }
    // West mountain pass: Аббатство Ржавого Кодекса (3)
    if cx < w * 0.34 {
        return (3, "Кодекс");
    }
    // East gravel steppe: Каганат Пыльных Колей (4)
    if cx > w * 0.66 {
        return (4, "Колеи");
    }
    // North dam empire: Архонат Стеклянного Вала (1)
    if cy < h * 0.5 {
        return (1, "Стеклянный Вал");
    }
    // South basin republic: Республика Нижнего Котла (5)
    (5, "Нижний Котёл")
}

/// Computes deterministic elevation (`0..=65535`) for `map/mirror_basin`.
/// Strictly `< SEA_LEVEL` in the Mirror Sea and `>= SEA_LEVEL` on land.
fn sample_height(x: u32, y: u32) -> u16 {
    let w = MAP_WIDTH as f64;
    let h = MAP_HEIGHT as f64;
    let nx = (x as f64 / w) * 2.0 - 1.0; // -1..1
    let ny = (y as f64 / h) * 2.0 - 1.0; // -1..1

    // Elliptical central basin with organic shoreline harmonics.
    let angle = ny.atan2(nx);
    let shore_warp = 0.08 * (angle * 3.0 + 0.4).sin()
        + 0.05 * (angle * 5.0 - 1.1).cos()
        + 0.03 * (angle * 7.0 + 0.7).sin();

    let basin_dist = ((nx * 1.38).powi(2) + (ny * 1.62).powi(2)).sqrt() + shore_warp;

    // Two central strait islands (for Союз Семи Мостов).
    let isl1 = (((nx + 0.09) * 8.2).powi(2) + ((ny + 0.04) * 5.2).powi(2)).sqrt();
    let isl2 = (((nx - 0.11) * 7.4).powi(2) + ((ny - 0.05) * 4.8).powi(2)).sqrt();
    let island_lift = (1.0 - isl1).max(0.0).powi(2) * 18_500.0
        + (1.0 - isl2).max(0.0).powi(2) * 17_500.0;

    // Narrow north-south land bridge squeeze in the center (straits).
    let detail = 2_400.0 * (nx * 9.0).sin() * (ny * 7.0).cos()
        + 1_400.0 * (nx * 17.0 + ny * 11.0).sin()
        + 900.0 * (nx * 23.0 - ny * 19.0).cos();

    // Base elevation curve: deep basin center -> gentle shore -> rolling plains -> outer mountains.
    let base = if basin_dist < 0.62 {
        let t = basin_dist / 0.62;
        5_500.0 + t * t * 14_000.0
    } else if basin_dist < 1.05 {
        let t = (basin_dist - 0.62) / 0.43;
        20_600.0 + t * 10_500.0
    } else {
        let t = (basin_dist - 1.05).min(0.8);
        31_100.0 + t * 38_000.0
    };

    // Slight lower pass on the west (Abstey), slightly flatter steppe on the east (Kaganat).
    let edge_ring = ((nx.abs().max(ny.abs()) - 0.72).max(0.0) / 0.28).clamp(0.0, 1.0);
    let mountain_ring = edge_ring * edge_ring * 22_000.0;

    let west_pass = if nx < -0.55 && ny.abs() < 0.26 {
        -9_000.0 * (1.0 - (ny.abs() / 0.26))
    } else {
        0.0
    };
    let east_steppe = if nx > 0.45 && nx < 0.90 && ny.abs() < 0.45 {
        -5_500.0 * (1.0 - (ny.abs() / 0.45))
    } else {
        0.0
    };

    let mut raw = base + island_lift + detail + mountain_ring + west_pass + east_steppe;

    // Enforce crisp sea/land elevation margin around SEA_LEVEL for unambiguous coastline.
    if basin_dist < 0.62 && island_lift < 8_500.0 {
        raw = raw.min((SEA_LEVEL - 250) as f64);
    } else if basin_dist >= 0.62 || island_lift >= 8_500.0 {
        raw = raw.max((SEA_LEVEL + 250) as f64);
    }

    raw.clamp(1_000.0, 64_500.0) as u16
}

fn generate_unique_rgb(index: usize, is_sea: bool, used: &mut BTreeSet<[u8; 3]>) -> [u8; 3] {
    let mut attempt = index as u32 + 1;
    loop {
        let h1 = attempt.wrapping_mul(2_654_435_761);
        let h2 = attempt.wrapping_mul(2_246_822_519);
        let h3 = attempt.wrapping_mul(3_266_489_917);
        let rgb = if is_sea {
            [
                16 + ((h1 >> 24) as u8 % 52),
                75 + ((h2 >> 24) as u8 % 90),
                145 + ((h3 >> 24) as u8 % 95),
            ]
        } else {
            [
                64 + ((h1 >> 24) as u8 % 175),
                48 + ((h2 >> 24) as u8 % 180),
                36 + ((h3 >> 24) as u8 % 165),
            ]
        };
        if rgb != [0, 0, 0] && used.insert(rgb) {
            return rgb;
        }
        attempt = attempt.wrapping_add(1);
    }
}

fn pick_spaced_seeds(
    rng: &mut SimRng,
    candidates: &[(u32, u32)],
    target_count: usize,
    min_dist_sq: f64,
    is_sea: bool,
) -> Vec<Seed> {
    let mut seeds = Vec::with_capacity(target_count);
    if candidates.is_empty() {
        return seeds;
    }

    let mut cur_min_sq = min_dist_sq;
    let mut attempts = 0usize;
    while seeds.len() < target_count && attempts < 80_000 {
        attempts += 1;
        let idx = (rng.next_u64() as usize) % candidates.len();
        let (px, py) = candidates[idx];
        let x = px as f64;
        let y = py as f64;

        let ok = seeds.iter().all(|s: &Seed| {
            let dx = s.x - x;
            let dy = s.y - y;
            dx * dx + dy * dy >= cur_min_sq
        });
        if ok {
            seeds.push(Seed { x, y, is_sea });
        } else if attempts % 4_000 == 0 {
            cur_min_sq *= 0.85;
        }
    }
    seeds
}

pub fn generate_starter_map(out_dir: &Path) -> Result<String, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Failed to create output dir '{}': {}", out_dir.display(), e))?;

    let pixel_count = (MAP_WIDTH * MAP_HEIGHT) as usize;
    let mut heights = Vec::with_capacity(pixel_count);
    let mut is_sea_mask = Vec::with_capacity(pixel_count);
    let mut sea_candidates = Vec::new();
    let mut land_candidates = Vec::new();

    for y in 0..MAP_HEIGHT {
        for x in 0..MAP_WIDTH {
            let h = sample_height(x, y);
            let sea = h < SEA_LEVEL;
            heights.push(h);
            is_sea_mask.push(sea);
            if x % 2 == 0 && y % 2 == 0 {
                if sea {
                    sea_candidates.push((x, y));
                } else {
                    land_candidates.push((x, y));
                }
            }
        }
    }

    let mut rng = SimRng::from_seed(0x0382_0001_CAFE_BEEF);
    let mut seeds = pick_spaced_seeds(&mut rng, &sea_candidates, TARGET_SEA_PROVINCES, 22.0 * 22.0, true);
    let land_seeds = pick_spaced_seeds(&mut rng, &land_candidates, TARGET_LAND_PROVINCES, 24.0 * 24.0, false);
    let sea_seed_count = seeds.len();
    seeds.extend(land_seeds);

    if seeds.is_empty() {
        return Err("Failed to generate any province seeds".to_string());
    }

    // Organic domain-separated Voronoi assignment.
    let mut assigned = vec![0usize; pixel_count];
    let mut px_count = vec![0u64; seeds.len()];
    let mut sum_x = vec![0.0_f64; seeds.len()];
    let mut sum_y = vec![0.0_f64; seeds.len()];
    let mut sum_h = vec![0u64; seeds.len()];

    for y in 0..MAP_HEIGHT {
        let yf = y as f64;
        for x in 0..MAP_WIDTH {
            let xf = x as f64;
            let idx = (y * MAP_WIDTH + x) as usize;
            let sea = is_sea_mask[idx];

            // Gentle deterministic coordinate warp for organic borders (no AA).
            let wx = xf + (yf * 0.09).sin() * 4.2 + (xf * 0.04 + yf * 0.05).cos() * 2.5;
            let wy = yf + (xf * 0.08).cos() * 4.0 + (yf * 0.06 - xf * 0.03).sin() * 2.2;

            let (start, end) = if sea {
                (0, sea_seed_count)
            } else {
                (sea_seed_count, seeds.len())
            };

            let mut best_i = start;
            let mut best_d2 = f64::MAX;
            for (si, seed) in seeds[start..end].iter().enumerate() {
                let dx = wx - seed.x;
                let dy = wy - seed.y;
                let d2 = dx * dx + dy * dy;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_i = start + si;
                }
            }

            assigned[idx] = best_i;
            px_count[best_i] += 1;
            sum_x[best_i] += xf;
            sum_y[best_i] += yf;
            sum_h[best_i] += heights[idx] as u64;
        }
    }

    // Build province definitions (skip empty seeds if any, remap to contiguous IDs 1..=N).
    let mut used_rgb: BTreeSet<[u8; 3]> = BTreeSet::new();
    let mut seed_to_id = vec![0u16; seeds.len()];
    let mut definitions = Vec::with_capacity(seeds.len());
    let mut next_id: u16 = 1;
    let mut land_counter = 0usize;
    let mut sea_counter = 0usize;

    for (si, seed) in seeds.iter().enumerate() {
        let count = px_count[si];
        if count == 0 {
            continue;
        }
        let id = next_id;
        next_id = next_id.saturating_add(1);
        seed_to_id[si] = id;

        let cx = sum_x[si] / count as f64;
        let cy = sum_y[si] / count as f64;
        let avg_h = (sum_h[si] / count) as u32;
        let (terrain, base_tax) = terrain_for_province(seed.is_sea, avg_h);
        let (owner_id, name) = if seed.is_sea {
            sea_counter += 1;
            (0, format!("Зеркальное Море {}", sea_counter))
        } else {
            land_counter += 1;
            let (oid, region) = owner_for_land(cx, cy);
            (oid, format!("{} #{}", region, land_counter))
        };
        let rgb = generate_unique_rgb(id as usize, seed.is_sea, &mut used_rgb);

        definitions.push(ProvinceDef {
            id,
            rgb,
            is_sea: seed.is_sea,
            owner_id,
            name,
            terrain: terrain.to_string(),
            base_tax,
        });
    }

    // Render crisp 24-bit RGB provinces.png.
    let mut prov_img = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(MAP_WIDTH, MAP_HEIGHT);
    for y in 0..MAP_HEIGHT {
        for x in 0..MAP_WIDTH {
            let idx = (y * MAP_WIDTH + x) as usize;
            let pid = seed_to_id[assigned[idx]];
            let rgb = definitions
                .get((pid.saturating_sub(1)) as usize)
                .map(|d| d.rgb)
                .unwrap_or([0, 0, 0]);
            prov_img.put_pixel(x, y, Rgb(rgb));
        }
    }

    // Render 16-bit grayscale heightmap.png.
    let hm_img = ImageBuffer::<Luma<u16>, Vec<u16>>::from_raw(MAP_WIDTH, MAP_HEIGHT, heights)
        .ok_or_else(|| "Failed to build L16 heightmap buffer".to_string())?;

    let prov_bytes = encode_png_bytes(&DynamicImage::ImageRgb8(prov_img))
        .map_err(|e| format!("Failed to encode provinces.png: {}", e))?;
    let hm_bytes = encode_png_bytes(&DynamicImage::ImageLuma16(hm_img))
        .map_err(|e| format!("Failed to encode heightmap.png: {}", e))?;

    let defs_file = MapDefinitionsFile {
        map: MapHeader {
            width: MAP_WIDTH,
            height: MAP_HEIGHT,
            sea_level: SEA_LEVEL,
            provinces_png: "provinces.png".to_string(),
            heightmap_png: "heightmap.png".to_string(),
        },
        provinces: definitions,
    };
    let defs_toml = toml::to_string_pretty(&defs_file)
        .map_err(|e| format!("Failed to serialize definitions.toml: {}", e))?;

    fs::write(out_dir.join("provinces.png"), prov_bytes)
        .map_err(|e| format!("Failed to write provinces.png: {}", e))?;
    fs::write(out_dir.join("heightmap.png"), hm_bytes)
        .map_err(|e| format!("Failed to write heightmap.png: {}", e))?;
    fs::write(out_dir.join("definitions.toml"), defs_toml)
        .map_err(|e| format!("Failed to write definitions.toml: {}", e))?;

    Ok(format!(
        "Generated {}x{} starter map in '{}': provinces={} (land={}, sea={}), sea_level={}",
        MAP_WIDTH,
        MAP_HEIGHT,
        out_dir.display(),
        defs_file.provinces.len(),
        land_counter,
        sea_counter,
        SEA_LEVEL
    ))
}
