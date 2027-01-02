//! Лёгкие процедурные пропы карты:
//! - 3 выраженных силуэта деревьев (`spruces` узкие высокие ели, `pines` широкие пушистые сосны,
//!   `deciduous` лиственные с осенними акцентами) с богатой вариацией масштаба и цвета;
//! - гранёные валуны (`boulders`);
//! - изящные маркеры центров сухопутных провинций (`markers`, проверены на принадлежность через BFS).
//!
//! 100% детерминированная рассадка без `HashMap`/`HashSet` и без `.glb`.

use crate::height::{sample_visual_height_y, sample_world_normal};
use bytemuck::{Pod, Zeroable};
use std::collections::VecDeque;
use std::f32::consts::TAU;
use vfs_parser::{
    BIOME_HILLS, BIOME_MOUNTAINS, BIOME_PLAINS, BIOME_SWAMP, LoadedMap, terrain_name_to_biome_code,
};

/// Базовая вершина пропов (`pos` + `normal` + `ao_factor`, также кодирует высоту кроны).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PropVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub ao_factor: f32,
    pub uv: [f32; 2],
}

/// Один инстанс дерева, валуна или маркера провинции (32 байта → кратно 16).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PropInstance {
    /// `xyz` = мировая позиция основания, `w` = масштаб.
    pub pos_scale: [f32; 4],
    /// `rgb` = линейный цвет, `a` = угол поворота вокруг Y (радианы).
    pub color_rot: [f32; 4],
}

/// Готовые CPU-буферы всех типов пропов (пригодно для юнит-тестов без GPU).
#[derive(Clone, Debug, Default)]
pub struct MapPropsData {
    pub spruces: Vec<PropInstance>,
    pub pines: Vec<PropInstance>,
    pub deciduous: Vec<PropInstance>,
    pub boulders: Vec<PropInstance>,
    pub markers: Vec<PropInstance>,
}

/// Проверенный внутренний пиксель провинции.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProvinceAnchor {
    pub province_id: u16,
    pub px: u32,
    pub py: u32,
}

#[inline]
fn hash_u32(x: u32, y: u32, salt: u32) -> f32 {
    let mut h = x.wrapping_mul(374_761_393);
    h = h.wrapping_add(y.wrapping_mul(668_265_263));
    h = h.wrapping_add(salt.wrapping_mul(2_147_483_647));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 16_777_215.0
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn value_noise(x: f32, y: f32, salt: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = smoothstep(x - x.floor());
    let fy = smoothstep(y - y.floor());
    let n00 = hash_u32(ix as u32, iy as u32, salt);
    let n10 = hash_u32((ix + 1) as u32, iy as u32, salt);
    let n01 = hash_u32(ix as u32, (iy + 1) as u32, salt);
    let n11 = hash_u32((ix + 1) as u32, (iy + 1) as u32, salt);
    let nx0 = n00 + (n10 - n00) * fx;
    let nx1 = n01 + (n11 - n01) * fx;
    nx0 + (nx1 - nx0) * fy
}

/// Низкочастотный кластерный шум рощ (синхронизирован по частотам с подлеском в `map.wgsl`).
pub fn grove_density(x: f32, z: f32) -> f32 {
    let n1 = value_noise(x * 0.016 + 3.1, z * 0.016 - 2.4, 0xF0F1);
    let n2 = value_noise(x * 0.042 - 7.3, z * 0.042 + 4.9, 0xC1C2);
    (n1 * 0.72 + n2 * 0.28).clamp(0.0, 1.0)
}

/// Находит гарантированно внутренний пиксель для каждой сухопутной провинции.
pub fn compute_province_anchors(map: &LoadedMap) -> Vec<ProvinceAnchor> {
    let w = map.width as usize;
    let h = map.height as usize;
    let n_px = w * h;
    let prov_count = map.definitions.len();

    let mut sum_x = vec![0u64; prov_count];
    let mut sum_y = vec![0u64; prov_count];
    let mut count = vec![0u64; prov_count];

    for y in 0..h {
        for x in 0..w {
            let pid = map.province_ids[y * w + x];
            if let Some(idx) = map.index_of_id(pid) {
                sum_x[idx] += x as u64;
                sum_y[idx] += y as u64;
                count[idx] += 1;
            }
        }
    }

    let mut dist = vec![u32::MAX; n_px];
    let mut queue = VecDeque::new();
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let pid = map.province_ids[idx];
            if pid == 0 {
                dist[idx] = 0;
                queue.push_back(idx);
                continue;
            }
            let is_edge = x == 0
                || y == 0
                || x + 1 == w
                || y + 1 == h
                || map.province_ids[idx - 1] != pid
                || map.province_ids[idx + 1] != pid
                || map.province_ids[idx - w] != pid
                || map.province_ids[idx + w] != pid;
            if is_edge {
                dist[idx] = 0;
                queue.push_back(idx);
            }
        }
    }
    while let Some(idx) = queue.pop_front() {
        let d = dist[idx] + 1;
        let x = idx % w;
        let y = idx / w;
        let pid = map.province_ids[idx];
        let neighbors = [
            if x > 0 { Some(idx - 1) } else { None },
            if x + 1 < w { Some(idx + 1) } else { None },
            if y > 0 { Some(idx - w) } else { None },
            if y + 1 < h { Some(idx + w) } else { None },
        ];
        for n in neighbors.into_iter().flatten() {
            if map.province_ids[n] == pid && dist[n] > d {
                dist[n] = d;
                queue.push_back(n);
            }
        }
    }

    let mut best_deep_px = vec![(0u32, 0u32, 0u32); prov_count];
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let pid = map.province_ids[idx];
            if let Some(pidx) = map.index_of_id(pid) {
                let d = dist[idx];
                if d > best_deep_px[pidx].0
                    || (d == best_deep_px[pidx].0
                        && best_deep_px[pidx].1 == 0
                        && best_deep_px[pidx].2 == 0)
                {
                    best_deep_px[pidx] = (d, x as u32, y as u32);
                }
            }
        }
    }

    let mut anchors = Vec::new();
    for (idx, def) in map.definitions.iter().enumerate() {
        if def.is_sea || count[idx] == 0 {
            continue;
        }
        let cx = (sum_x[idx] / count[idx]) as u32;
        let cy = (sum_y[idx] / count[idx]) as u32;
        let c_idx = (cy as usize) * w + (cx as usize);
        let centroid_valid = map.province_ids[c_idx] == def.id && dist[c_idx] >= 2;
        let (px, py) = if centroid_valid {
            (cx, cy)
        } else {
            (best_deep_px[idx].1, best_deep_px[idx].2)
        };
        anchors.push(ProvinceAnchor {
            province_id: def.id,
            px,
            py,
        });
    }

    anchors
}

/// Строит разнообразные хвойно-лиственные рощи, валуны и изящные маркеры провинций.
pub fn generate_map_props(map: &LoadedMap) -> MapPropsData {
    let mut out = MapPropsData::default();
    let w = map.width;
    let h = map.height;
    let sea_f = map.sea_level as f32;

    let step = 5u32;
    let cells_x = w / step;
    let cells_z = h / step;
    for cz in 1..(cells_z.saturating_sub(1)) {
        for cx in 1..(cells_x.saturating_sub(1)) {
            let jx = (hash_u32(cx, cz, 0x11) - 0.5) * (step as f32 * 0.94);
            let jz = (hash_u32(cx, cz, 0x22) - 0.5) * (step as f32 * 0.94);
            let xf = (cx as f32 + 0.5) * step as f32 + jx;
            let zf = (cz as f32 + 0.5) * step as f32 + jz;
            if xf < 6.0 || zf < 6.0 || xf >= (w - 6) as f32 || zf >= (h - 6) as f32 {
                continue;
            }
            let px = xf.floor() as u32;
            let pz = zf.floor() as u32;
            let pid = map.province_ids[(pz * w + px) as usize];
            let Some(def) = map.definition_of_id(pid) else {
                continue;
            };
            let p_idx = (pz * w + px) as usize;
            let raw_h = map.heights[p_idx] as f32;
            let biome_code = map
                .biomes
                .get(p_idx)
                .copied()
                .unwrap_or_else(|| terrain_name_to_biome_code(&def.terrain));
            if biome_code == 0 || (def.is_sea && raw_h <= sea_f + 40.0) {
                continue;
            }
            let elev_norm = (raw_h - sea_f) / (65535.0 - sea_f).max(1.0);
            if !(0.055..=0.56).contains(&elev_norm) {
                continue;
            }
            let n = sample_world_normal(&map.heights, w, h, map.sea_level, xf, zf, 1.5);
            let slope = 1.0 - n.y;
            if slope > 0.38 {
                continue;
            }

            let grove = grove_density(xf, zf);
            let roll = hash_u32(cx, cz, 0x33);

            let (density_thresh, terrain_kind) = match biome_code {
                BIOME_PLAINS => (0.43, 0u8),
                BIOME_HILLS => (0.41, 1u8),
                BIOME_SWAMP => (0.55, 2u8),
                BIOME_MOUNTAINS => (0.72, 1u8),
                _ => continue,
            };
            if grove < density_thresh {
                continue;
            }
            let local_prob =
                ((grove - density_thresh) / (1.0 - density_thresh)).clamp(0.0, 1.0) * 0.78 + 0.22;
            if roll > local_prob {
                continue;
            }

            let y = sample_visual_height_y(&map.heights, w, h, map.sea_level, xf, zf) - 0.14;
            let rot = hash_u32(cx, cz, 0x44) * TAU;
            let shade = hash_u32(cx, cz, 0x55);
            let species = hash_u32(cx, cz, 0x66);
            let tint = hash_u32(cx, cz, 0x88);
            // Высокие деревья в центре рощи, молодые и мелкие — по опушкам.
            let core_boost = ((grove - density_thresh) / (1.0 - density_thresh)).clamp(0.0, 1.0);
            let scale_jitter = if species > 0.88 { 1.35 } else { 1.0 };

            let is_conifer = terrain_kind == 1
                || (elev_norm > 0.26 && species > 0.25)
                || (zf < h as f32 * 0.34 && species > 0.32);

            if terrain_kind == 2 {
                // Болотные ольхи и приземистые тёмные сосны.
                let scale = (1.35 + shade * 1.15 + core_boost * 0.50) * scale_jitter;
                let col = if tint > 0.5 {
                    [
                        0.062 + shade * 0.038,
                        0.118 + shade * 0.050,
                        0.044 + shade * 0.022,
                        rot,
                    ]
                } else {
                    [
                        0.088 + shade * 0.042,
                        0.112 + shade * 0.045,
                        0.040 + shade * 0.018,
                        rot,
                    ]
                };
                if species > 0.55 {
                    out.pines.push(PropInstance {
                        pos_scale: [xf, y, zf, scale],
                        color_rot: col,
                    });
                } else {
                    out.deciduous.push(PropInstance {
                        pos_scale: [xf, y, zf, scale],
                        color_rot: col,
                    });
                }
            } else if is_conifer {
                // Богатая палитра елей/сосен: голубая ель, изумруд, мшистая олива, тёплая хвоя.
                let col = match (tint * 4.0) as u32 {
                    0 => [
                        0.036 + shade * 0.024,
                        0.125 + shade * 0.055,
                        0.095 + shade * 0.035,
                        rot,
                    ], // голубая ель
                    1 => [
                        0.048 + shade * 0.032,
                        0.148 + shade * 0.062,
                        0.052 + shade * 0.024,
                        rot,
                    ], // свежая пихта
                    2 => [
                        0.078 + shade * 0.044,
                        0.142 + shade * 0.052,
                        0.042 + shade * 0.020,
                        rot,
                    ], // мшистая сосна
                    _ => [
                        0.055 + shade * 0.036,
                        0.115 + shade * 0.048,
                        0.062 + shade * 0.028,
                        rot,
                    ], // горная хвоя
                };
                let scale = (1.35 + shade * 1.55 + core_boost * 0.85) * scale_jitter;
                if species > 0.44 {
                    out.spruces.push(PropInstance {
                        pos_scale: [xf, y, zf, scale],
                        color_rot: col,
                    });
                } else {
                    out.pines.push(PropInstance {
                        pos_scale: [xf, y, zf, scale * 0.96],
                        color_rot: col,
                    });
                }
            } else {
                // Лиственные рощи: весенний лист, тёплый дуб, олива, редкие осенние акценты.
                let col = if tint > 0.84 {
                    [
                        0.34 + shade * 0.12,
                        0.21 + shade * 0.06,
                        0.045 + shade * 0.020,
                        rot,
                    ] // янтарный клён
                } else if tint > 0.68 {
                    [
                        0.24 + shade * 0.08,
                        0.21 + shade * 0.06,
                        0.048 + shade * 0.022,
                        rot,
                    ] // тёплая берёза
                } else if tint > 0.34 {
                    [
                        0.105 + shade * 0.058,
                        0.205 + shade * 0.068,
                        0.048 + shade * 0.025,
                        rot,
                    ] // сочная листва
                } else {
                    [
                        0.072 + shade * 0.042,
                        0.158 + shade * 0.055,
                        0.042 + shade * 0.020,
                        rot,
                    ] // тёмный дуб
                };
                let scale = (1.35 + shade * 1.45 + core_boost * 0.72) * scale_jitter;
                out.deciduous.push(PropInstance {
                    pos_scale: [xf, y, zf, scale],
                    color_rot: col,
                });
            }
        }
    }

    // Валуны у подножий гор и на крутых склонах (вне пляжной кромки и снежных гребней).
    let rock_step = 8u32;
    let rcx = w / rock_step;
    let rcz = h / rock_step;
    for cz in 1..(rcz.saturating_sub(1)) {
        for cx in 1..(rcx.saturating_sub(1)) {
            let jx = (hash_u32(cx, cz, 0x71) - 0.5) * (rock_step as f32 * 0.9);
            let jz = (hash_u32(cx, cz, 0x72) - 0.5) * (rock_step as f32 * 0.9);
            let xf = (cx as f32 + 0.5) * rock_step as f32 + jx;
            let zf = (cz as f32 + 0.5) * rock_step as f32 + jz;
            if xf < 6.0 || zf < 6.0 || xf >= (w - 6) as f32 || zf >= (h - 6) as f32 {
                continue;
            }
            let px = xf.floor() as u32;
            let pz = zf.floor() as u32;
            let pid = map.province_ids[(pz * w + px) as usize];
            let Some(def) = map.definition_of_id(pid) else {
                continue;
            };
            let p_idx = (pz * w + px) as usize;
            let raw_h = map.heights[p_idx] as f32;
            let biome_code = map
                .biomes
                .get(p_idx)
                .copied()
                .unwrap_or_else(|| terrain_name_to_biome_code(&def.terrain));
            if biome_code == 0 || (def.is_sea && raw_h <= sea_f + 40.0) {
                continue;
            }
            let elev_norm = (raw_h - sea_f) / (65535.0 - sea_f).max(1.0);
            if !(0.055..=0.72).contains(&elev_norm) {
                continue;
            }
            let n = sample_world_normal(&map.heights, w, h, map.sea_level, xf, zf, 1.5);
            let slope = 1.0 - n.y;
            let is_mountain = biome_code == BIOME_MOUNTAINS;
            let foothill = elev_norm > 0.34 && slope > 0.14;
            if !(is_mountain || slope > 0.20 || foothill) {
                continue;
            }
            let prob = if slope > 0.30 {
                0.62
            } else if is_mountain {
                0.48
            } else {
                0.28
            };
            if hash_u32(cx, cz, 0x73) > prob {
                continue;
            }
            let y = sample_visual_height_y(&map.heights, w, h, map.sea_level, xf, zf) - 0.35;
            let shade = hash_u32(cx, cz, 0x74);
            let scale = 1.25 + shade * 1.45;
            let rot = hash_u32(cx, cz, 0x75) * TAU;
            out.boulders.push(PropInstance {
                pos_scale: [xf, y, zf, scale],
                color_rot: [
                    0.11 + shade * 0.08,
                    0.108 + shade * 0.076,
                    0.106 + shade * 0.072,
                    rot,
                ],
            });
        }
    }

    // Более изящные маркеры центров сухопутных провинций.
    let anchors = compute_province_anchors(map);
    for a in anchors {
        let xf = a.px as f32 + 0.5;
        let zf = a.py as f32 + 0.5;
        let y = sample_visual_height_y(&map.heights, w, h, map.sea_level, xf, zf) + 0.90;
        out.markers.push(PropInstance {
            pos_scale: [xf, y, zf, 1.78],
            color_rot: [0.92, 0.78, 0.44, 0.0],
        });
    }

    out
}

fn push_cone(
    verts: &mut Vec<PropVertex>,
    inds: &mut Vec<u32>,
    sides: usize,
    y_range: [f32; 2],
    radius: f32,
    rot_offset: f32,
    ao: [f32; 2],
) {
    let [y_base, y_tip] = y_range;
    let [ao_base, ao_tip] = ao;
    let slope_y = radius / (y_tip - y_base).max(0.01);
    for i in 0..sides {
        let a0 = (i as f32 / sides as f32) * TAU + rot_offset;
        let a1 = ((i + 1) as f32 / sides as f32) * TAU + rot_offset;
        let am = (a0 + a1) * 0.5;
        let n = glam::Vec3::new(am.cos(), slope_y, am.sin())
            .normalize()
            .to_array();
        let p0 = [a0.cos() * radius, y_base, a0.sin() * radius];
        let p1 = [a1.cos() * radius, y_base, a1.sin() * radius];
        let tip = [0.0, y_tip, 0.0];
        let base = verts.len() as u32;
        verts.push(PropVertex {
            uv: [0.0; 2],
            pos: p0,
            normal: n,
            ao_factor: ao_base,
        });
        verts.push(PropVertex {
            uv: [0.0; 2],
            pos: tip,
            normal: n,
            ao_factor: ao_tip,
        });
        verts.push(PropVertex {
            uv: [0.0; 2],
            pos: p1,
            normal: n,
            ao_factor: ao_base,
        });
        inds.extend_from_slice(&[base, base + 1, base + 2]);
    }
}

/// Узкая высокая 3-ярусная альпийская ель (18 треугольников).
pub fn build_spruce_mesh() -> (Vec<PropVertex>, Vec<u32>) {
    let mut v = Vec::new();
    let mut i = Vec::new();
    push_cone(&mut v, &mut i, 6, [0.18, 2.05], 0.88, 0.0, [0.38, 0.92]);
    push_cone(&mut v, &mut i, 6, [1.15, 2.95], 0.68, 0.52, [0.55, 1.04]);
    push_cone(&mut v, &mut i, 5, [2.05, 3.85], 0.44, 0.25, [0.76, 1.22]);
    (v, i)
}

/// Широкая пушистая сосна/кедр (2-ярусный несимметричный силуэт, 14 треугольников).
pub fn build_pine_mesh() -> (Vec<PropVertex>, Vec<u32>) {
    let mut v = Vec::new();
    let mut i = Vec::new();
    push_cone(&mut v, &mut i, 7, [0.42, 2.15], 1.22, 0.0, [0.42, 0.98]);
    push_cone(&mut v, &mut i, 7, [1.28, 2.98], 0.88, 0.45, [0.68, 1.18]);
    (v, i)
}

/// Лиственное дерево: короткий ствол + гранёная «облачная» крона.
pub fn build_deciduous_mesh() -> (Vec<PropVertex>, Vec<u32>) {
    let mut v = Vec::new();
    let mut inds = Vec::new();
    let sides = 7usize;
    let r_mid = 1.16;
    let y_bot = 0.68;
    let y_mid = 1.56;
    let y_top = 2.52;

    for k in 0..sides {
        let a0 = (k as f32 / sides as f32) * TAU;
        let a1 = ((k + 1) as f32 / sides as f32) * TAU;
        let am = (a0 + a1) * 0.5;
        let n_low = glam::Vec3::new(am.cos(), -0.45, am.sin())
            .normalize()
            .to_array();
        let n_hi = glam::Vec3::new(am.cos(), 0.72, am.sin())
            .normalize()
            .to_array();
        let p0 = [a0.cos() * r_mid, y_mid, a0.sin() * r_mid];
        let p1 = [a1.cos() * r_mid, y_mid, a1.sin() * r_mid];
        let b = v.len() as u32;
        v.push(PropVertex {
            uv: [0.0; 2],
            pos: p0,
            normal: n_low,
            ao_factor: 0.62,
        });
        v.push(PropVertex {
            uv: [0.0; 2],
            pos: p1,
            normal: n_low,
            ao_factor: 0.62,
        });
        v.push(PropVertex {
            uv: [0.0; 2],
            pos: [0.0, y_bot, 0.0],
            normal: n_low,
            ao_factor: 0.40,
        });
        inds.extend_from_slice(&[b, b + 1, b + 2]);

        let t = v.len() as u32;
        v.push(PropVertex {
            uv: [0.0; 2],
            pos: p0,
            normal: n_hi,
            ao_factor: 0.88,
        });
        v.push(PropVertex {
            uv: [0.0; 2],
            pos: [0.0, y_top, 0.0],
            normal: n_hi,
            ao_factor: 1.22,
        });
        v.push(PropVertex {
            uv: [0.0; 2],
            pos: p1,
            normal: n_hi,
            ao_factor: 0.88,
        });
        inds.extend_from_slice(&[t, t + 1, t + 2]);
    }
    push_cone(&mut v, &mut inds, 5, [0.0, 1.05], 0.24, 0.0, [0.40, 0.62]);
    (v, inds)
}

/// Низкополигональный гранёный валун (12 треугольников).
pub fn build_boulder_mesh() -> (Vec<PropVertex>, Vec<u32>) {
    let mut v = Vec::new();
    let mut inds = Vec::new();
    let sides = 6usize;
    let r = 1.05;
    for k in 0..sides {
        let a0 = (k as f32 / sides as f32) * TAU;
        let a1 = ((k + 1) as f32 / sides as f32) * TAU;
        let am = (a0 + a1) * 0.5;
        let r0 = r * if k % 2 == 0 { 1.08 } else { 0.88 };
        let r1 = r * if (k + 1) % 2 == 0 { 1.08 } else { 0.88 };
        let n = glam::Vec3::new(am.cos(), 0.65, am.sin())
            .normalize()
            .to_array();
        let b = v.len() as u32;
        v.push(PropVertex {
            uv: [0.0; 2],
            pos: [a0.cos() * r0, 0.0, a0.sin() * r0],
            normal: n,
            ao_factor: 0.50,
        });
        v.push(PropVertex {
            uv: [0.0; 2],
            pos: [0.0, 0.92, 0.0],
            normal: n,
            ao_factor: 1.08,
        });
        v.push(PropVertex {
            uv: [0.0; 2],
            pos: [a1.cos() * r1, 0.0, a1.sin() * r1],
            normal: n,
            ao_factor: 0.50,
        });
        inds.extend_from_slice(&[b, b + 1, b + 2]);
    }
    (v, inds)
}

/// Плоский квад отбрасываемой/контактной тени (поднят на `y = 0.36`, чтобы не тонуть в склонах).
pub fn build_shadow_quad_mesh() -> (Vec<PropVertex>, Vec<u32>) {
    let r = 2.05;
    let v = vec![
        PropVertex {
            uv: [0.0; 2],
            pos: [-r, 0.36, -r],
            normal: [0.0, 1.0, 0.0],
            ao_factor: 1.0,
        },
        PropVertex {
            uv: [0.0; 2],
            pos: [r, 0.36, -r],
            normal: [0.0, 1.0, 0.0],
            ao_factor: 1.0,
        },
        PropVertex {
            uv: [0.0; 2],
            pos: [-r, 0.36, r],
            normal: [0.0, 1.0, 0.0],
            ao_factor: 1.0,
        },
        PropVertex {
            uv: [0.0; 2],
            pos: [r, 0.36, r],
            normal: [0.0, 1.0, 0.0],
            ao_factor: 1.0,
        },
    ];
    let i = vec![0, 2, 1, 1, 2, 3];
    (v, i)
}

/// Плоский диск маркера провинции.
pub fn build_marker_mesh() -> (Vec<PropVertex>, Vec<u32>) {
    let mut v = Vec::new();
    let mut inds = Vec::new();
    let sides = 14usize;
    v.push(PropVertex {
        uv: [0.0; 2],
        pos: [0.0, 0.05, 0.0],
        normal: [0.0, 1.0, 0.0],
        ao_factor: 1.0,
    });
    for k in 0..sides {
        let a = (k as f32 / sides as f32) * TAU;
        v.push(PropVertex {
            uv: [0.0; 2],
            pos: [a.cos(), 0.05, a.sin()],
            normal: [0.0, 1.0, 0.0],
            ao_factor: 0.0,
        });
    }
    for k in 0..sides {
        let cur = 1 + k as u32;
        let next = 1 + ((k + 1) % sides) as u32;
        inds.extend_from_slice(&[0, next, cur]);
    }
    (v, inds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vfs_parser::ProvinceDef;

    #[test]
    fn prop_structs_are_16_byte_aligned_instances() {
        assert_eq!(std::mem::size_of::<PropInstance>(), 32);
        assert_eq!(std::mem::size_of::<PropInstance>() % 16, 0);
        assert_eq!(std::mem::size_of::<PropVertex>(), 36);
    }

    #[test]
    fn concave_province_marker_lands_strictly_inside_own_province() {
        let w = 16u32;
        let h = 16u32;
        let mut ids = vec![1u16; (w * h) as usize];
        for y in 2..=13 {
            for x in 2..=4 {
                ids[(y * w + x) as usize] = 2;
            }
            for x in 11..=13 {
                ids[(y * w + x) as usize] = 2;
            }
        }
        for y in 2..=4 {
            for x in 2..=13 {
                ids[(y * w + x) as usize] = 2;
            }
        }
        let map = LoadedMap {
            width: w,
            height: h,
            sea_level: 20_000,
            province_ids: ids,
            heights: vec![30_000u16; (w * h) as usize],
            biomes: vec![1u8; (w * h) as usize],
            definitions: vec![
                ProvinceDef {
                    id: 1,
                    rgb: [0, 0, 200],
                    is_sea: true,
                    owner_id: 0,
                    name: "Sea".to_string(),
                    terrain: "sea".to_string(),
                    base_tax: 0,
                    rgo_good: None,
                    rgo_output: None,
                },
                ProvinceDef {
                    id: 2,
                    rgb: [200, 0, 0],
                    is_sea: false,
                    owner_id: 1,
                    name: "Concave".to_string(),
                    terrain: "plains".to_string(),
                    base_tax: 10_000,
                    rgo_good: None,
                    rgo_output: None,
                },
            ],
            adjacency_edges: Vec::new(),
        };

        let anchors = compute_province_anchors(&map);
        assert_eq!(anchors.len(), 1);
        let a = anchors[0];
        assert_eq!(a.province_id, 2);
        assert_eq!(map.province_ids[(a.py * w + a.px) as usize], 2);
    }

    #[test]
    fn map_props_generation_is_deterministic() {
        let w = 64u32;
        let h = 64u32;
        let map = LoadedMap {
            width: w,
            height: h,
            sea_level: 20_000,
            province_ids: vec![1u16; (w * h) as usize],
            heights: vec![30_000u16; (w * h) as usize],
            biomes: vec![1u8; (w * h) as usize],
            definitions: vec![ProvinceDef {
                id: 1,
                rgb: [100, 150, 80],
                is_sea: false,
                owner_id: 1,
                name: "P".to_string(),
                terrain: "plains".to_string(),
                base_tax: 10_000,
                rgo_good: None,
                rgo_output: None,
            }],
            adjacency_edges: Vec::new(),
        };
        let a = generate_map_props(&map);
        let b = generate_map_props(&map);
        assert_eq!(a.spruces.len(), b.spruces.len());
        assert_eq!(a.pines.len(), b.pines.len());
        assert_eq!(a.deciduous.len(), b.deciduous.len());
        assert_eq!(a.boulders.len(), b.boulders.len());
        assert_eq!(a.markers.len(), 1);
    }
}
