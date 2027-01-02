//! Deterministic starter map generator for `map/mirror_basin` (`4X Sandbox`).
//!
//! Generates a `1024×512` map using multi-octave value-noise domain-warped Voronoi,
//! 3×3 smoothed elevation, connected-component shard cleanup (`>= 64 px` per province),
//! and structured geography around the central Mirror Sea.

use core_sim::SimRng;
use image::{DynamicImage, ImageBuffer, Luma, Rgb};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::Path;
use vfs_parser::{MapDefinitionsFile, MapHeader, ProvinceDef, encode_png_bytes};

pub const MAP_WIDTH: u32 = 1024;
pub const MAP_HEIGHT: u32 = 512;
pub const SEA_LEVEL: u16 = 20_000;

const TARGET_SEA_PROVINCES: usize = 20;
const TARGET_LAND_PROVINCES: usize = 104;
const MIN_FINAL_PROVINCE_PIXELS: usize = 64;
const MIN_COMPONENT_PIXELS: usize = 96;

#[derive(Clone, Copy)]
struct Seed {
    x: f64,
    y: f64,
    is_sea: bool,
}

/// Deterministic integer lattice hash mapped into `[0.0, 1.0]`.
#[inline]
fn hash_lattice(ix: i32, iy: i32, seed: u32) -> f64 {
    let mut h = (ix as u32).wrapping_mul(374_761_393);
    h = h.wrapping_add((iy as u32).wrapping_mul(668_265_263));
    h = h.wrapping_add(seed.wrapping_mul(2_147_483_647));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f64 / 16_777_215.0
}

#[inline]
fn smoothstep(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// Smooth 2D value noise in `[-1.0, 1.0]`.
fn value_noise_2d(x: f64, y: f64, seed: u32) -> f64 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = smoothstep(x - x.floor());
    let fy = smoothstep(y - y.floor());

    let n00 = hash_lattice(ix, iy, seed);
    let n10 = hash_lattice(ix + 1, iy, seed);
    let n01 = hash_lattice(ix, iy + 1, seed);
    let n11 = hash_lattice(ix + 1, iy + 1, seed);

    let nx0 = n00 + (n10 - n00) * fx;
    let nx1 = n01 + (n11 - n01) * fx;
    (nx0 + (nx1 - nx0) * fy) * 2.0 - 1.0
}

/// Multi-octave fractal Brownian motion in roughly `[-1.0, 1.0]`.
fn fbm_2d(x: f64, y: f64, seed: u32, octaves: u32) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        sum += amp * value_noise_2d(x * freq, y * freq, seed.wrapping_add(i * 97));
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

fn terrain_for_province(is_sea: bool, avg_height: u32) -> (&'static str, i64) {
    if is_sea {
        return ("sea", 0);
    }
    if avg_height >= 43_500 {
        ("mountains", 6_000)
    } else if avg_height >= 31_500 {
        ("hills", 10_000)
    } else if avg_height < 23_800 {
        ("swamp", 8_000)
    } else {
        ("plains", 14_000)
    }
}

fn owner_for_land(cx: f64, cy: f64) -> u16 {
    let w = MAP_WIDTH as f64;
    let h = MAP_HEIGHT as f64;
    let dx = (cx - w * 0.5) / (w * 0.5);
    let dy = (cy - h * 0.5) / (h * 0.5);

    // Central strait archipelago & bridgehead peninsulas: Держава 2.
    // Generous central ellipse guarantees a prominent 8-12 province hub.
    let r2 = dx * dx * 3.1 + dy * dy * 1.45;
    if r2 < 0.36 {
        return 2;
    }
    // West region: Держава 3
    if cx < w * 0.28 {
        return 3;
    }
    // East region: Держава 4
    if cx > w * 0.72 {
        return 4;
    }
    // North region: Держава 1
    if cy < h * 0.5 {
        return 1;
    }
    // South region: Держава 5
    5
}

/// Computes continuous raw elevation field before 3×3 smoothing and coastline clamping.
/// Returns `(raw_height, is_sea)`.
fn sample_raw_field(x: u32, y: u32) -> (f64, bool) {
    let w = MAP_WIDTH as f64;
    let h = MAP_HEIGHT as f64;
    let nx = (x as f64 / w) * 2.0 - 1.0; // -1..1
    let ny = (y as f64 / h) * 2.0 - 1.0; // -1..1

    // Two-scale smooth domain warp so the Mirror Sea, bays, peninsulas, and islands feel organic.
    let warp_x = fbm_2d(nx * 2.4 + 3.1, ny * 2.0 - 1.7, 0x1337, 4) * 0.16
        + fbm_2d(nx * 5.8 - 1.3, ny * 5.0 + 4.1, 0x51A1, 3) * 0.045;
    let warp_y = fbm_2d(nx * 2.2 - 4.3, ny * 2.4 + 2.9, 0x7331, 4) * 0.16
        + fbm_2d(nx * 5.4 + 2.7, ny * 5.2 - 3.6, 0xA515, 3) * 0.045;
    let ux = nx + warp_x;
    let uy = ny + warp_y;

    // Wide organic central basin (using warped coordinates).
    let mut basin_dist = ((ux * 1.28).powi(2) + (uy * 1.38).powi(2)).sqrt();

    // Two natural bays cutting outward into the shores (NW gulf & SE cove).
    let bay_nw = (((ux + 0.44) * 3.1).powi(2) + ((uy + 0.28) * 3.2).powi(2)).sqrt();
    let bay_se = (((ux - 0.46) * 3.0).powi(2) + ((uy - 0.29) * 3.1).powi(2)).sqrt();
    let bay_ne = (((ux - 0.34) * 3.6).powi(2) + ((uy + 0.38) * 3.8).powi(2)).sqrt();
    basin_dist -= (1.0 - bay_nw).max(0.0).powi(2) * 0.28;
    basin_dist -= (1.0 - bay_se).max(0.0).powi(2) * 0.26;
    basin_dist -= (1.0 - bay_ne).max(0.0).powi(2) * 0.18;

    // Two curved peninsulas jutting into the sea from north-west-center & south-east-center,
    // creating natural western and eastern straits around the central archipelago.
    let pen_n = (((ux + 0.10) * 6.0).powi(2) + ((uy + 0.34) * 3.4).powi(2)).sqrt();
    let pen_s = (((ux - 0.12) * 5.6).powi(2) + ((uy - 0.36) * 3.3).powi(2)).sqrt();
    basin_dist += (1.0 - pen_n).max(0.0).powi(2) * 0.34;
    basin_dist += (1.0 - pen_s).max(0.0).powi(2) * 0.34;

    // Central archipelago for owner 2 (organic warped islands).
    let isl_c = (((ux + 0.01) * 6.2).powi(2) + ((uy + 0.01) * 4.5).powi(2)).sqrt();
    let isl_w = (((ux + 0.24) * 6.0).powi(2) + ((uy - 0.06) * 4.6).powi(2)).sqrt();
    let isl_e = (((ux - 0.24) * 5.8).powi(2) + ((uy + 0.06) * 4.5).powi(2)).sqrt();
    let isl_n = (((ux - 0.08) * 7.2).powi(2) + ((uy + 0.22) * 5.4).powi(2)).sqrt();
    let island_lift = (1.0 - isl_c).max(0.0).powi(2) * 18_500.0
        + (1.0 - isl_w).max(0.0).powi(2) * 17_200.0
        + (1.0 - isl_e).max(0.0).powi(2) * 17_600.0
        + (1.0 - isl_n).max(0.0).powi(2) * 15_500.0;

    let coast_noise = fbm_2d(ux * 4.8 + 1.4, uy * 4.2 - 2.3, 0x9E37, 3) * 0.065;
    let effective_dist = basin_dist + coast_noise;

    let is_sea = effective_dist < 0.66 && island_lift < 6_800.0;

    // Smooth elevation profile without hard cliffs or white clipped plateaus.
    let terrain_fbm = fbm_2d(nx * 3.4 - 2.1, ny * 3.0 + 1.8, 0xCAFE, 5) * 6_800.0;
    let ridge_noise = (1.0 - fbm_2d(nx * 4.2 + 7.2, ny * 3.8 - 5.1, 0xBEEF, 4).abs()) * 6_500.0;

    let base = if effective_dist < 0.66 {
        let t = (effective_dist / 0.66).clamp(0.0, 1.0);
        4_800.0 + t * t * 14_400.0
    } else if effective_dist < 1.15 {
        let t = (effective_dist - 0.66) / 0.49;
        20_600.0 + t * 12_400.0
    } else {
        let t = ((effective_dist - 1.15) / 0.85).clamp(0.0, 1.0);
        33_000.0 + t * 15_500.0
    };

    // Soft radial mountain rim (no rectangular box edge, no hard clipping to 64k).
    let rad_edge = ((nx * nx * 0.72 + ny * ny * 0.92).sqrt() - 0.72).clamp(0.0, 0.85) / 0.85;
    let mountain_ring = smoothstep(rad_edge) * 11_500.0;

    // Smooth Gaussian-like west mountain pass and east gravel steppe (zero seam discontinuities).
    let west_pass = (1.0 - (((nx + 0.78) * 3.2).powi(2) + (ny * 3.0).powi(2)).sqrt())
        .max(0.0)
        .powi(2)
        * (-8_500.0);
    let east_steppe = (1.0 - (((nx - 0.68) * 2.6).powi(2) + (ny * 1.9).powi(2)).sqrt())
        .max(0.0)
        .powi(2)
        * (-6_500.0);

    // Marshy lowlands along the SW and NE inner basin shores.
    let marsh_sw = (1.0 - (((nx + 0.28) * 3.2).powi(2) + ((ny - 0.40) * 3.8).powi(2)).sqrt())
        .max(0.0)
        .powi(2)
        * (-6_200.0);
    let marsh_ne = (1.0 - (((nx - 0.30) * 3.2).powi(2) + ((ny + 0.38) * 3.8).powi(2)).sqrt())
        .max(0.0)
        .powi(2)
        * (-5_600.0);

    let mut raw = base
        + island_lift
        + terrain_fbm
        + ridge_noise * smoothstep(rad_edge.max(0.15))
        + mountain_ring
        + west_pass
        + east_steppe
        + marsh_sw
        + marsh_ne;

    if is_sea {
        raw = raw.clamp(1_800.0, (SEA_LEVEL - 180) as f64);
    } else {
        raw = raw.clamp((SEA_LEVEL + 180) as f64, 61_500.0);
    }

    (raw, is_sea)
}

/// Applies a separable 3×3 Gaussian-weighted smoothing pass over `heights`, then
/// enforces clean sea/land separation relative to `SEA_LEVEL`.
fn smooth_heights_3x3(raw: &[f64], is_sea_mask: &[bool], width: u32, height: u32) -> Vec<u16> {
    let w = width as usize;
    let h = height as usize;
    let mut temp = vec![0.0_f64; w * h];
    let mut out = vec![0u16; w * h];

    // Two gentle 3×3 passes (1-2-1 kernel) eliminate creases without flattening islands.
    let mut src = raw.to_vec();
    for _pass in 0..2 {
        for y in 0..h {
            let y0 = y.saturating_sub(1);
            let y2 = (y + 1).min(h - 1);
            for x in 0..w {
                let x0 = x.saturating_sub(1);
                let x2 = (x + 1).min(w - 1);

                let sum = src[y0 * w + x0]
                    + src[y0 * w + x] * 2.0
                    + src[y0 * w + x2]
                    + src[y * w + x0] * 2.0
                    + src[y * w + x] * 4.0
                    + src[y * w + x2] * 2.0
                    + src[y2 * w + x0]
                    + src[y2 * w + x] * 2.0
                    + src[y2 * w + x2];
                temp[y * w + x] = sum / 16.0;
            }
        }
        src.copy_from_slice(&temp);
    }

    for i in 0..(w * h) {
        let clamped = if is_sea_mask[i] {
            src[i].clamp(1_500.0, (SEA_LEVEL - 80) as f64)
        } else {
            src[i].clamp((SEA_LEVEL + 80) as f64, 64_200.0)
        };
        out[i] = clamped.round() as u16;
    }
    out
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
    while seeds.len() < target_count && attempts < 120_000 {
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
        } else if attempts % 5_000 == 0 {
            cur_min_sq *= 0.85;
        }
    }
    seeds
}

/// Reassigns detached micro-components and any province smaller than `MIN_FINAL_PROVINCE_PIXELS`
/// to the most frequent 4-neighbor (preferring the same sea/land domain).
fn cleanup_shards(
    assigned: &mut [usize],
    is_sea_mask: &[bool],
    seed_is_sea: &[bool],
    width: usize,
    height: usize,
) {
    let n_px = width * height;
    let mut visited = vec![false; n_px];
    let mut queue = VecDeque::new();
    let mut component = Vec::new();

    // Pass 1: remove tiny detached components (< MIN_COMPONENT_PIXELS) and secondary
    // disconnected fragments that share a same-domain neighbor.
    for _iter in 0..4 {
        visited.fill(false);
        let mut best_comp_size = vec![0usize; seed_is_sea.len()];
        let mut small_components: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut changed = false;

        // First measure the largest component per seed.
        for start in 0..n_px {
            if visited[start] {
                continue;
            }
            let sid = assigned[start];
            visited[start] = true;
            queue.clear();
            component.clear();
            queue.push_back(start);
            while let Some(idx) = queue.pop_front() {
                component.push(idx);
                let x = idx % width;
                let y = idx / width;
                let neighbors = [
                    if x > 0 { Some(idx - 1) } else { None },
                    if x + 1 < width { Some(idx + 1) } else { None },
                    if y > 0 { Some(idx - width) } else { None },
                    if y + 1 < height {
                        Some(idx + width)
                    } else {
                        None
                    },
                ];
                for n in neighbors.into_iter().flatten() {
                    if !visited[n] && assigned[n] == sid {
                        visited[n] = true;
                        queue.push_back(n);
                    }
                }
            }
            if component.len() > best_comp_size[sid] {
                best_comp_size[sid] = component.len();
            }
        }

        // Second walk: collect micro-components (< MIN_COMPONENT_PIXELS) or tiny detached parts.
        visited.fill(false);
        for start in 0..n_px {
            if visited[start] {
                continue;
            }
            let sid = assigned[start];
            visited[start] = true;
            queue.clear();
            component.clear();
            queue.push_back(start);
            while let Some(idx) = queue.pop_front() {
                component.push(idx);
                let x = idx % width;
                let y = idx / width;
                let neighbors = [
                    if x > 0 { Some(idx - 1) } else { None },
                    if x + 1 < width { Some(idx + 1) } else { None },
                    if y > 0 { Some(idx - width) } else { None },
                    if y + 1 < height {
                        Some(idx + width)
                    } else {
                        None
                    },
                ];
                for n in neighbors.into_iter().flatten() {
                    if !visited[n] && assigned[n] == sid {
                        visited[n] = true;
                        queue.push_back(n);
                    }
                }
            }
            let is_detached_small = component.len() < best_comp_size[sid] && component.len() < 400;
            if component.len() < MIN_COMPONENT_PIXELS || is_detached_small {
                small_components.push((sid, component.clone()));
            }
        }

        for (sid, comp) in small_components {
            let mut same_domain_counts: BTreeMap<usize, usize> = BTreeMap::new();
            let mut any_counts: BTreeMap<usize, usize> = BTreeMap::new();
            let dom = seed_is_sea[sid];
            for &idx in &comp {
                let x = idx % width;
                let y = idx / width;
                let neighbors = [
                    if x > 0 { Some(idx - 1) } else { None },
                    if x + 1 < width { Some(idx + 1) } else { None },
                    if y > 0 { Some(idx - width) } else { None },
                    if y + 1 < height {
                        Some(idx + width)
                    } else {
                        None
                    },
                ];
                for n in neighbors.into_iter().flatten() {
                    let nid = assigned[n];
                    if nid != sid {
                        *any_counts.entry(nid).or_insert(0) += 1;
                        if is_sea_mask[n] == dom && seed_is_sea[nid] == dom {
                            *same_domain_counts.entry(nid).or_insert(0) += 1;
                        }
                    }
                }
            }
            let replacement = same_domain_counts
                .into_iter()
                .max_by_key(|&(nid, cnt)| (cnt, usize::MAX - nid))
                .map(|(nid, _)| nid)
                .or_else(|| {
                    if comp.len() < MIN_FINAL_PROVINCE_PIXELS {
                        any_counts
                            .into_iter()
                            .max_by_key(|&(nid, cnt)| (cnt, usize::MAX - nid))
                            .map(|(nid, _)| nid)
                    } else {
                        None
                    }
                });
            if let Some(new_sid) = replacement {
                for &idx in &comp {
                    assigned[idx] = new_sid;
                }
                changed = true;
            }
        }

        if !changed {
            break;
        }
    }

    // Pass 2: remove isolated 1-pixel speckles surrounded by 3 or 4 neighbors of another province.
    let mut snapshot = assigned.to_vec();
    for _pass in 0..2 {
        snapshot.copy_from_slice(assigned);
        for y in 1..(height - 1) {
            for x in 1..(width - 1) {
                let idx = y * width + x;
                let sid = snapshot[idx];
                let dom = is_sea_mask[idx];
                let nbs = [
                    snapshot[idx - 1],
                    snapshot[idx + 1],
                    snapshot[idx - width],
                    snapshot[idx + width],
                ];
                let mut best_nid = sid;
                let mut best_cnt = 0usize;
                for &cand in &nbs {
                    if cand == sid || seed_is_sea[cand] != dom {
                        continue;
                    }
                    let cnt = nbs.iter().filter(|&&v| v == cand).count();
                    if cnt > best_cnt {
                        best_cnt = cnt;
                        best_nid = cand;
                    }
                }
                if best_cnt >= 3 {
                    assigned[idx] = best_nid;
                }
            }
        }
    }

    // Pass 3: guarantee every surviving province has area >= MIN_FINAL_PROVINCE_PIXELS.
    for _iter in 0..4 {
        let mut counts = vec![0usize; seed_is_sea.len()];
        for &sid in assigned.iter() {
            counts[sid] += 1;
        }
        let tiny: BTreeSet<usize> = counts
            .iter()
            .enumerate()
            .filter_map(|(sid, &cnt)| {
                if cnt > 0 && cnt < MIN_FINAL_PROVINCE_PIXELS {
                    Some(sid)
                } else {
                    None
                }
            })
            .collect();
        if tiny.is_empty() {
            break;
        }
        let mut changed = false;
        for &sid in &tiny {
            let mut same_domain_counts: BTreeMap<usize, usize> = BTreeMap::new();
            let mut any_counts: BTreeMap<usize, usize> = BTreeMap::new();
            let dom = seed_is_sea[sid];
            for idx in 0..n_px {
                if assigned[idx] != sid {
                    continue;
                }
                let x = idx % width;
                let y = idx / width;
                let neighbors = [
                    if x > 0 { Some(idx - 1) } else { None },
                    if x + 1 < width { Some(idx + 1) } else { None },
                    if y > 0 { Some(idx - width) } else { None },
                    if y + 1 < height {
                        Some(idx + width)
                    } else {
                        None
                    },
                ];
                for n in neighbors.into_iter().flatten() {
                    let nid = assigned[n];
                    if nid != sid && !tiny.contains(&nid) {
                        *any_counts.entry(nid).or_insert(0) += 1;
                        if seed_is_sea[nid] == dom {
                            *same_domain_counts.entry(nid).or_insert(0) += 1;
                        }
                    }
                }
            }
            if let Some(new_sid) = same_domain_counts
                .into_iter()
                .max_by_key(|&(nid, cnt)| (cnt, usize::MAX - nid))
                .or_else(|| {
                    any_counts
                        .into_iter()
                        .max_by_key(|&(nid, cnt)| (cnt, usize::MAX - nid))
                })
                .map(|(nid, _)| nid)
            {
                for cell in assigned.iter_mut() {
                    if *cell == sid {
                        *cell = new_sid;
                    }
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

pub fn generate_starter_map(out_dir: &Path) -> Result<String, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Failed to create output dir '{}': {}", out_dir.display(), e))?;

    let w = MAP_WIDTH as usize;
    let h = MAP_HEIGHT as usize;
    let pixel_count = w * h;
    let mut raw_heights = Vec::with_capacity(pixel_count);
    let mut is_sea_mask = Vec::with_capacity(pixel_count);
    let mut sea_candidates = Vec::new();
    let mut land_candidates = Vec::new();
    let mut central_land_candidates = Vec::new();

    for y in 0..MAP_HEIGHT {
        let ny = (y as f64 / MAP_HEIGHT as f64) * 2.0 - 1.0;
        for x in 0..MAP_WIDTH {
            let nx = (x as f64 / MAP_WIDTH as f64) * 2.0 - 1.0;
            let (raw_h, sea) = sample_raw_field(x, y);
            raw_heights.push(raw_h);
            is_sea_mask.push(sea);
            if x % 4 == 0 && y % 4 == 0 {
                if sea {
                    sea_candidates.push((x, y));
                } else {
                    land_candidates.push((x, y));
                    let r2 = nx * nx * 3.1 + ny * ny * 1.45;
                    if r2 < 0.34 {
                        central_land_candidates.push((x, y));
                    }
                }
            }
        }
    }

    let heights = smooth_heights_3x3(&raw_heights, &is_sea_mask, MAP_WIDTH, MAP_HEIGHT);

    let mut rng = SimRng::from_seed(0x0382_0002_CAFE_BEEF);
    let mut seeds = pick_spaced_seeds(
        &mut rng,
        &sea_candidates,
        TARGET_SEA_PROVINCES,
        44.0 * 44.0,
        true,
    );
    let sea_seed_count = seeds.len();

    // Seed the central archipelago / strait hub first so owner 2 always gets rich provinces.
    let central_seeds =
        pick_spaced_seeds(&mut rng, &central_land_candidates, 10, 38.0 * 38.0, false);
    let remaining_land = TARGET_LAND_PROVINCES.saturating_sub(central_seeds.len());
    seeds.extend(central_seeds);

    let mut outer_land_seeds = Vec::new();
    let mut attempts = 0usize;
    let mut min_sq = 50.0_f64 * 50.0;
    while outer_land_seeds.len() < remaining_land && attempts < 140_000 {
        attempts += 1;
        let idx = (rng.next_u64() as usize) % land_candidates.len();
        let (px, py) = land_candidates[idx];
        let x = px as f64;
        let y = py as f64;
        let ok_existing = seeds[sea_seed_count..]
            .iter()
            .chain(outer_land_seeds.iter())
            .all(|s: &Seed| {
                let dx = s.x - x;
                let dy = s.y - y;
                dx * dx + dy * dy >= min_sq
            });
        if ok_existing {
            outer_land_seeds.push(Seed {
                x,
                y,
                is_sea: false,
            });
        } else if attempts % 5_000 == 0 {
            min_sq *= 0.86;
        }
    }
    seeds.extend(outer_land_seeds);

    if seeds.is_empty() {
        return Err("Failed to generate any province seeds".to_string());
    }

    // Domain-warped Voronoi assignment using multi-octave value noise.
    let mut assigned = vec![0usize; pixel_count];
    for y in 0..MAP_HEIGHT {
        let yf = y as f64;
        for x in 0..MAP_WIDTH {
            let xf = x as f64;
            let idx = (y * MAP_WIDTH + x) as usize;
            let sea = is_sea_mask[idx];

            // Multi-octave organic warp (two scales: sweeping meanders + finer coastline bends).
            let wx = xf
                + fbm_2d(xf * 0.011 + 5.2, yf * 0.011 - 3.7, 0xA11CE, 4) * 24.0
                + fbm_2d(xf * 0.032 - 1.4, yf * 0.032 + 2.8, 0xB0B0, 3) * 7.5;
            let wy = yf
                + fbm_2d(xf * 0.011 - 6.1, yf * 0.011 + 4.3, 0xC0DE, 4) * 22.0
                + fbm_2d(xf * 0.032 + 3.9, yf * 0.032 - 2.1, 0xD00D, 3) * 7.5;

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
        }
    }

    let seed_is_sea: Vec<bool> = seeds.iter().map(|s| s.is_sea).collect();
    cleanup_shards(&mut assigned, &is_sea_mask, &seed_is_sea, w, h);

    // Recompute province statistics on the final cleaned raster.
    let mut px_count = vec![0u64; seeds.len()];
    let mut sum_x = vec![0.0_f64; seeds.len()];
    let mut sum_y = vec![0.0_f64; seeds.len()];
    let mut sum_h = vec![0u64; seeds.len()];
    for y in 0..MAP_HEIGHT {
        let yf = y as f64;
        for x in 0..MAP_WIDTH {
            let xf = x as f64;
            let idx = (y * MAP_WIDTH + x) as usize;
            let si = assigned[idx];
            px_count[si] += 1;
            sum_x[si] += xf;
            sum_y[si] += yf;
            sum_h[si] += heights[idx] as u64;
        }
    }

    // Build province definitions (skip empty seeds, remap to contiguous IDs 1..=N).
    let mut used_rgb: BTreeSet<[u8; 3]> = BTreeSet::new();
    let mut seed_to_id = vec![0u16; seeds.len()];
    let mut definitions = Vec::with_capacity(seeds.len());
    let mut next_id: u16 = 1;
    let mut land_counter = 0usize;
    let mut sea_counter = 0usize;
    let mut min_px = u64::MAX;
    let mut max_px = 0u64;
    let mut owner_counts: BTreeMap<u16, usize> = BTreeMap::new();
    let mut terrain_counts: BTreeMap<&'static str, usize> = BTreeMap::new();

    for (si, seed) in seeds.iter().enumerate() {
        let count = px_count[si];
        if count == 0 {
            continue;
        }
        min_px = min_px.min(count);
        max_px = max_px.max(count);

        let id = next_id;
        next_id = next_id.saturating_add(1);
        seed_to_id[si] = id;

        let cx = sum_x[si] / count as f64;
        let cy = sum_y[si] / count as f64;
        let avg_h = (sum_h[si] / count) as u32;
        let (terrain, base_tax) = terrain_for_province(seed.is_sea, avg_h);
        *terrain_counts.entry(terrain).or_insert(0) += 1;

        let (owner_id, name) = if seed.is_sea {
            sea_counter += 1;
            (0, format!("Море #{}", sea_counter))
        } else {
            land_counter += 1;
            let oid = owner_for_land(cx, cy);
            *owner_counts.entry(oid).or_insert(0) += 1;
            (oid, format!("Провинция #{}", land_counter))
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
            rgo_good: None,
            rgo_output: None,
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
            biomes_png: "biomes.png".to_string(),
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
        "Generated {}x{} starter map in '{}': provinces={} (land={}, sea={}), min_px={}, max_px={}, owners={:?}, terrains={:?}, sea_level={}",
        MAP_WIDTH,
        MAP_HEIGHT,
        out_dir.display(),
        defs_file.provinces.len(),
        land_counter,
        sea_counter,
        min_px,
        max_px,
        owner_counts,
        terrain_counts,
        SEA_LEVEL
    ))
}
