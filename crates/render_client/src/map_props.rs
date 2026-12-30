//! Лёгкие процедурные пропы карты (хвойные/лиственные рощи, валуны и маркеры центров провинций).
//!
//! 100% детерминированная рассадка без `HashMap`/`HashSet` и без `.glb`:
//! - `conifers`: ярусные пирамиды (~20 треуг./дерево) в холмах, предгорьях и северных участках;
//! - `deciduous`: гранёная крона на стволе (~22 треуг./дерево) в низинах и мягких равнинах;
//! - `boulders`: гранёные валуны (~12 треуг./камень) у подножий гор, крутых склонов и берегов;
//! - `markers`: круглые маркеры с тёмной обводкой и латунной сердцевиной на гарантированно внутренних
//!   пикселях каждой сухопутной провинции (для вогнутых форм — самый «глубокий» внутренний пиксель).

use crate::height::{sample_visual_height_y, sample_world_normal};
use bytemuck::{Pod, Zeroable};
use std::collections::VecDeque;
use std::f32::consts::TAU;
use vfs_parser::LoadedMap;

/// Базовая вершина пропов (`pos` + `normal` + `ao_bottom` для мягкой посадки на землю).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PropVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub ao_factor: f32,
}

/// Один инстанс дерева, валуна или маркера провинции (32 байта → кратно 16).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PropInstance {
    /// `xyz` = мировая позиция основания, `w` = масштаб.
    pub pos_scale: [f32; 4],
    /// `rgb` = линейный цвет/оттенок, `a` = угол поворота вокруг Y (радианы) или тип.
    pub color_rot: [f32; 4],
}

/// Готовые CPU-буферы всех типов пропов (пригодно для юнит-тестов без GPU).
#[derive(Clone, Debug, Default)]
pub struct MapPropsData {
    pub conifers: Vec<PropInstance>,
    pub deciduous: Vec<PropInstance>,
    pub boulders: Vec<PropInstance>,
    pub markers: Vec<PropInstance>,
}

/// Проверенный внутренний пиксель провинции (используется для маркеров и юнит-тестов).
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

/// Низкочастотный кластерный шум рощ в `[0, 1]`.
fn grove_density(x: f32, z: f32) -> f32 {
    let n1 = value_noise(x * 0.016 + 3.1, z * 0.016 - 2.4, 0xF0F1);
    let n2 = value_noise(x * 0.042 - 7.3, z * 0.042 + 4.9, 0xC1C2);
    (n1 * 0.72 + n2 * 0.28).clamp(0.0, 1.0)
}

/// Находит гарантированно внутренний пиксель для каждой сухопутной провинции.
/// Если центроид лежит в воде или в чужой провинции (вогнутая форма), выполняется откат
/// на пиксель данной провинции с максимальным расстоянием до её границы.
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

    // BFS distance-to-boundary (рассчитывается один раз при загрузке карты).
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

    let mut best_deep_px = vec![(0u32, 0u32, 0u32); prov_count]; // (dist, x, y)
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let pid = map.province_ids[idx];
            if let Some(pidx) = map.index_of_id(pid) {
                let d = dist[idx];
                if d > best_deep_px[pidx].0
                    || (d == best_deep_px[pidx].0 && best_deep_px[pidx].1 == 0 && best_deep_px[pidx].2 == 0)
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

/// Строит все процедурные инстансы лесов, валунов и маркеров провинций для `LoadedMap`.
pub fn generate_map_props(map: &LoadedMap) -> MapPropsData {
    let mut out = MapPropsData::default();
    let w = map.width;
    let h = map.height;
    let sea_f = map.sea_level as f32;

    // 1. Кластеризованные леса (сетка с jitter, ориентир ~2500..5000 деревьев).
    let step = 5u32;
    let cells_x = w / step;
    let cells_z = h / step;
    for cz in 1..(cells_z.saturating_sub(1)) {
        for cx in 1..(cells_x.saturating_sub(1)) {
            let jx = (hash_u32(cx, cz, 0x11) - 0.5) * (step as f32 * 0.92);
            let jz = (hash_u32(cx, cz, 0x22) - 0.5) * (step as f32 * 0.92);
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
            if def.is_sea {
                continue;
            }
            let raw_h = map.heights[(pz * w + px) as usize] as f32;
            let elev_norm = (raw_h - sea_f) / (65535.0 - sea_f).max(1.0);
            if elev_norm < 0.03 || elev_norm > 0.64 {
                continue;
            }
            let n = sample_world_normal(&map.heights, w, h, map.sea_level, xf, zf, 1.5);
            let slope = 1.0 - n.y;
            if slope > 0.40 {
                continue;
            }

            let grove = grove_density(xf, zf);
            let roll = hash_u32(cx, cz, 0x33);

            let (density_thresh, terrain_kind) = match def.terrain.as_str() {
                "plains" => (0.44, 0u8),
                "hills" => (0.42, 1u8),
                "swamp" => (0.56, 2u8),
                "mountains" => (0.68, 1u8),
                _ => continue,
            };
            // Формируем выраженные рощи и открытые поляны.
            if grove < density_thresh {
                continue;
            }
            let local_prob =
                ((grove - density_thresh) / (1.0 - density_thresh)).clamp(0.0, 1.0) * 0.78 + 0.22;
            if roll > local_prob {
                continue;
            }

            let y = sample_visual_height_y(&map.heights, w, h, map.sea_level, xf, zf) - 0.15;
            let rot = hash_u32(cx, cz, 0x44) * TAU;
            let shade = hash_u32(cx, cz, 0x55);

            // Хвойные — холмы/высокогорье/север; лиственные — низины/равнины; болота — тёмные приземистые.
            let is_conifer = terrain_kind == 1 || elev_norm > 0.28 || (zf < h as f32 * 0.32 && shade > 0.32);

            if terrain_kind == 2 {
                let scale = 1.5 + shade * 0.85;
                let col = [
                    0.045 + shade * 0.025,
                    0.072 + shade * 0.032,
                    0.038 + shade * 0.015,
                    rot,
                ];
                out.deciduous.push(PropInstance {
                    pos_scale: [xf, y, zf, scale],
                    color_rot: col,
                });
            } else if is_conifer {
                let scale = 1.85 + shade * 1.15;
                let col = [
                    0.030 + shade * 0.022,
                    0.088 + shade * 0.042,
                    0.048 + shade * 0.020,
                    rot,
                ];
                out.conifers.push(PropInstance {
                    pos_scale: [xf, y, zf, scale],
                    color_rot: col,
                });
            } else {
                let scale = 1.80 + shade * 1.10;
                let col = [
                    0.075 + shade * 0.048,
                    0.128 + shade * 0.052,
                    0.036 + shade * 0.022,
                    rot,
                ];
                out.deciduous.push(PropInstance {
                    pos_scale: [xf, y, zf, scale],
                    color_rot: col,
                });
            }
        }
    }

    // 2. Валуны / обломки скал (~500..1200 инстансов) у подножий гор, крутых склонов и берегов.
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
            if def.is_sea {
                continue;
            }
            let raw_h = map.heights[(pz * w + px) as usize] as f32;
            let elev_norm = (raw_h - sea_f) / (65535.0 - sea_f).max(1.0);
            let n = sample_world_normal(&map.heights, w, h, map.sea_level, xf, zf, 1.5);
            let slope = 1.0 - n.y;
            let near_shore = elev_norm < 0.055;
            let foothill = elev_norm > 0.34 && slope > 0.12;
            let rocky_zone = def.terrain == "mountains" || slope > 0.18 || near_shore || foothill;
            if !rocky_zone {
                continue;
            }
            let prob = if slope > 0.28 {
                0.62
            } else if def.terrain == "mountains" {
                0.48
            } else if near_shore {
                0.28
            } else {
                0.26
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
                    0.13 + shade * 0.08,
                    0.125 + shade * 0.075,
                    0.12 + shade * 0.07,
                    rot,
                ],
            });
        }
    }

    // 3. Маркеры центров сухопутных провинций (гарантированно внутри своей провинции).
    let anchors = compute_province_anchors(map);
    for a in anchors {
        let xf = a.px as f32 + 0.5;
        let zf = a.py as f32 + 0.5;
        let y = sample_visual_height_y(&map.heights, w, h, map.sea_level, xf, zf) + 0.85;
        out.markers.push(PropInstance {
            pos_scale: [xf, y, zf, 2.35],
            // Тёплая латунь / слоновая кость.
            color_rot: [0.88, 0.74, 0.42, 0.0],
        });
    }

    out
}

fn push_cone(
    verts: &mut Vec<PropVertex>,
    inds: &mut Vec<u32>,
    sides: usize,
    y_base: f32,
    y_tip: f32,
    radius: f32,
    ao: [f32; 2],
) {
    let [ao_base, ao_tip] = ao;
    let slope_y = radius / (y_tip - y_base).max(0.01);
    for i in 0..sides {
        let a0 = (i as f32 / sides as f32) * TAU;
        let a1 = ((i + 1) as f32 / sides as f32) * TAU;
        let am = (a0 + a1) * 0.5;
        let n = glam::Vec3::new(am.cos(), slope_y, am.sin()).normalize().to_array();
        let p0 = [a0.cos() * radius, y_base, a0.sin() * radius];
        let p1 = [a1.cos() * radius, y_base, a1.sin() * radius];
        let tip = [0.0, y_tip, 0.0];
        let base = verts.len() as u32;
        verts.push(PropVertex { pos: p0, normal: n, ao_factor: ao_base });
        verts.push(PropVertex { pos: tip, normal: n, ao_factor: ao_tip });
        verts.push(PropVertex { pos: p1, normal: n, ao_factor: ao_base });
        inds.extend_from_slice(&[base, base + 1, base + 2]);
    }
}

/// Низкополигональная хвоя: 2 ярусные 5-гранные пирамиды (20 треугольников? 10 граней × 2 = 10 + 10 = 20? Нет, 5 + 5 = 10 граней; 2×6 = 12 треуг. — суперлёгко и чётко!).
pub fn build_conifer_mesh() -> (Vec<PropVertex>, Vec<u32>) {
    let mut v = Vec::new();
    let mut i = Vec::new();
    push_cone(&mut v, &mut i, 6, 0.25, 2.25, 1.05, [0.52, 1.00]);
    push_cone(&mut v, &mut i, 6, 1.25, 3.35, 0.74, [0.68, 1.08]);
    (v, i)
}

/// Низкополигональное лиственное дерево: короткий ствол + гранёная «облачная» крона (октогональный ромбоид).
pub fn build_deciduous_mesh() -> (Vec<PropVertex>, Vec<u32>) {
    let mut v = Vec::new();
    let mut inds = Vec::new();
    let sides = 7usize;
    let r_mid = 1.08;
    let y_bot = 0.70;
    let y_mid = 1.55;
    let y_top = 2.45;

    // Нижний венец (с затемнением у основания).
    for k in 0..sides {
        let a0 = (k as f32 / sides as f32) * TAU;
        let a1 = ((k + 1) as f32 / sides as f32) * TAU;
        let am = (a0 + a1) * 0.5;
        let n_low = glam::Vec3::new(am.cos(), -0.45, am.sin()).normalize().to_array();
        let n_hi = glam::Vec3::new(am.cos(), 0.72, am.sin()).normalize().to_array();
        let p0 = [a0.cos() * r_mid, y_mid, a0.sin() * r_mid];
        let p1 = [a1.cos() * r_mid, y_mid, a1.sin() * r_mid];
        let b = v.len() as u32;
        v.push(PropVertex { pos: p0, normal: n_low, ao_factor: 0.64 });
        v.push(PropVertex { pos: p1, normal: n_low, ao_factor: 0.64 });
        v.push(PropVertex { pos: [0.0, y_bot, 0.0], normal: n_low, ao_factor: 0.48 });
        inds.extend_from_slice(&[b, b + 1, b + 2]);

        let t = v.len() as u32;
        v.push(PropVertex { pos: p0, normal: n_hi, ao_factor: 0.85 });
        v.push(PropVertex { pos: [0.0, y_top, 0.0], normal: n_hi, ao_factor: 1.10 });
        v.push(PropVertex { pos: p1, normal: n_hi, ao_factor: 0.85 });
        inds.extend_from_slice(&[t, t + 1, t + 2]);
    }
    // Короткий ствол.
    push_cone(&mut v, &mut inds, 5, 0.0, 1.05, 0.24, [0.45, 0.68]);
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
        let n = glam::Vec3::new(am.cos(), 0.65, am.sin()).normalize().to_array();
        let b = v.len() as u32;
        v.push(PropVertex { pos: [a0.cos() * r0, 0.0, a0.sin() * r0], normal: n, ao_factor: 0.56 });
        v.push(PropVertex { pos: [0.0, 0.92, 0.0], normal: n, ao_factor: 1.05 });
        v.push(PropVertex { pos: [a1.cos() * r1, 0.0, a1.sin() * r1], normal: n, ao_factor: 0.56 });
        inds.extend_from_slice(&[b, b + 1, b + 2]);
    }
    (v, inds)
}

/// Плоский диск маркера провинции (на XZ, с `normal = (0, 1, 0)`).
pub fn build_marker_mesh() -> (Vec<PropVertex>, Vec<u32>) {
    let mut v = Vec::new();
    let mut inds = Vec::new();
    let sides = 14usize;
    v.push(PropVertex { pos: [0.0, 0.05, 0.0], normal: [0.0, 1.0, 0.0], ao_factor: 1.0 });
    for k in 0..sides {
        let a = (k as f32 / sides as f32) * TAU;
        // ao_factor хранит радиус (0.0 центр → 1.0 край) для рисования аккуратной тёмной обводки.
        v.push(PropVertex { pos: [a.cos(), 0.05, a.sin()], normal: [0.0, 1.0, 0.0], ao_factor: 0.0 });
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
        assert_eq!(std::mem::size_of::<PropVertex>(), 28);
    }

    #[test]
    fn concave_province_marker_lands_strictly_inside_own_province() {
        let w = 16u32;
        let h = 16u32;
        // П-образная провинция 2, центроид которой попадает в море (id 1)!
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
            definitions: vec![
                ProvinceDef {
                    id: 1,
                    rgb: [0, 0, 200],
                    is_sea: true,
                    owner_id: 0,
                    name: "Sea".to_string(),
                    terrain: "sea".to_string(),
                    base_tax: 0,
                },
                ProvinceDef {
                    id: 2,
                    rgb: [200, 0, 0],
                    is_sea: false,
                    owner_id: 1,
                    name: "Concave".to_string(),
                    terrain: "plains".to_string(),
                    base_tax: 10_000,
                },
            ],
            adjacency_edges: Vec::new(),
        };

        let anchors = compute_province_anchors(&map);
        assert_eq!(anchors.len(), 1);
        let a = anchors[0];
        assert_eq!(a.province_id, 2);
        assert_eq!(
            map.province_ids[(a.py * w + a.px) as usize],
            2,
            "marker must never fall into sea or neighbor"
        );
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
            definitions: vec![ProvinceDef {
                id: 1,
                rgb: [100, 150, 80],
                is_sea: false,
                owner_id: 1,
                name: "P".to_string(),
                terrain: "plains".to_string(),
                base_tax: 10_000,
            }],
            adjacency_edges: Vec::new(),
        };
        let a = generate_map_props(&map);
        let b = generate_map_props(&map);
        assert_eq!(a.conifers.len(), b.conifers.len());
        assert_eq!(a.deciduous.len(), b.deciduous.len());
        assert_eq!(a.boulders.len(), b.boulders.len());
        assert_eq!(a.markers.len(), 1);
        for (x, y) in a.deciduous.iter().zip(b.deciduous.iter()) {
            assert_eq!(x.pos_scale, y.pos_scale);
        }
    }
}
