//! CPU-генератор гладких антиалиаснутых векторных границ держав
//! (`Marching Squares` → `Ramer-Douglas-Peucker` → `Chaikin`).
//!
//! Вершины хранят осевую линию `pos`, единичный/ограниченный miter-вектор `side_dir`,
//! поперечную координату `across ∈ [-1, 1]` и базовую полуширину `base_half_width`.
//! Финальное расширение ленты выполняется в `vs_border` с компенсацией по дистанции камеры,
//! чтобы толщина границы оставалась ~2.2..3.5 экранных пикселя на любом зуме.

use crate::height::sample_visual_height_y;
use bytemuck::{Pod, Zeroable};
use std::collections::BTreeMap;
use vfs_parser::LoadedMap;

/// Вершина ленты векторных границ (48 байт = `12 * f32`, кратно 16).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct BorderVertex {
    pub pos: [f32; 3],
    pub side_dir: [f32; 2],
    pub across: f32,
    pub base_half_width: f32,
    /// `1.0` = внутренняя граница провинций, `2.0` = берег, `3.0` = внешняя граница держав.
    pub kind: f32,
    pub color: [f32; 4],
}

/// Готовый меш границ для загрузки в GPU-буферы.
#[derive(Clone, Debug, Default)]
pub struct BorderMesh {
    pub vertices: Vec<BorderVertex>,
    pub indices: Vec<u32>,
    pub segment_count: usize,
    pub frontier_segments: usize,
    pub inner_segments: usize,
    pub coast_segments: usize,
    pub polyline_count: usize,
    pub raw_point_count: usize,
    pub simplified_point_count: usize,
}

/// Настройки построения и сглаживания векторных границ.
#[derive(Clone, Copy, Debug)]
pub struct BorderMeshOptions {
    /// Базовая полуширина внешней границы держав (суша↔суша, разные `owner_id`).
    pub land_half_width: f32,
    /// Базовая полуширина тонкой внутренней границы провинций одного владельца.
    pub inner_half_width: f32,
    /// Базовая полуширина деликатной картографической линии берега (суша↔море).
    pub coast_half_width: f32,
    /// Смещение по высоте `+eps` над рельефом для защиты от утопания в диагоналях склонов.
    pub y_offset: f32,
    /// Допуск упрощения Ramer-Douglas-Peucker в пикселях карты (~0.45 px).
    pub rdp_epsilon: f32,
    /// Количество проходов сглаживания Чайкина (1..=3).
    pub chaikin_iters: u32,
    /// Уровень моря из `LoadedMap`.
    pub sea_level: u16,
    /// Мировая высота уровня моря.
    pub sea_y: f32,
    /// Цвет внешней границы держав (sRGB).
    pub land_color: [f32; 4],
    /// Цвет внутренней границы провинций одного владельца (sRGB).
    pub inner_color: [f32; 4],
    /// Цвет деликатной береговой линии (sRGB).
    pub coast_color: [f32; 4],
}

impl BorderMeshOptions {
    pub fn for_map(sea_level: u16, sea_y: f32) -> Self {
        Self {
            land_half_width: 0.92,
            inner_half_width: 0.40,
            coast_half_width: 0.36,
            y_offset: 0.48,
            rdp_epsilon: 0.45,
            chaikin_iters: 2,
            sea_level,
            sea_y,
            land_color: [0.07, 0.06, 0.06, 0.88],
            inner_color: [0.16, 0.14, 0.12, 0.38],
            coast_color: [0.12, 0.19, 0.22, 0.22],
        }
    }
}

/// Тип ребра границы в `Marching Squares`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BorderKind {
    /// Внутренняя граница между двумя сухопутными провинциями одного владельца.
    InnerProvince = 1,
    /// Деликатная береговая линия: суша (владелец > 0) ↔ море.
    Coast = 2,
    /// Внешняя сухопутная граница держав: владелец A ≠ владелец B (оба на суше).
    LandFrontier = 3,
}

/// Сшитая полилиния в мировых координатах `(x, z)`.
#[derive(Clone, Debug, PartialEq)]
pub struct BorderPolyline {
    pub kind: BorderKind,
    pub closed: bool,
    pub points: Vec<[f32; 2]>,
}

type QPoint = (i32, i32);

/// Строит полный меш сглаженных границ для `LoadedMap` с текущими владельцами из `owners_by_index`.
pub fn build_border_mesh_for_map(
    map: &LoadedMap,
    owners_by_index: &[u16],
    opts: BorderMeshOptions,
) -> BorderMesh {
    let max_id = map.definitions.iter().map(|d| d.id).max().unwrap_or(0) as usize;
    let mut owner_by_id = vec![0u16; max_id + 1];
    let mut is_sea_by_id = vec![true; max_id + 1];

    for (idx, def) in map.definitions.iter().enumerate() {
        let slot = def.id as usize;
        if slot < owner_by_id.len() {
            is_sea_by_id[slot] = def.is_sea;
            owner_by_id[slot] = if def.is_sea {
                0
            } else {
                owners_by_index.get(idx).copied().unwrap_or(def.owner_id)
            };
        }
    }

    build_border_mesh(
        &map.province_ids,
        &map.heights,
        map.width,
        map.height,
        &owner_by_id,
        &is_sea_by_id,
        opts,
    )
}

/// Чистая функция построения меша границ по плоским массивам растра.
pub fn build_border_mesh(
    province_ids: &[u16],
    heights: &[u16],
    width: u32,
    height: u32,
    owner_by_id: &[u16],
    is_sea_by_id: &[bool],
    opts: BorderMeshOptions,
) -> BorderMesh {
    let (polylines, raw_point_count, simplified_point_count) = extract_simplify_and_smooth_borders(
        province_ids,
        width,
        height,
        owner_by_id,
        is_sea_by_id,
        opts.rdp_epsilon,
        opts.chaikin_iters,
    );

    let mut mesh = BorderMesh {
        polyline_count: polylines.len(),
        raw_point_count,
        simplified_point_count,
        ..Default::default()
    };

    // Порядок слоёв: тонкие внутренние границы → деликатный берег → чёткие внешние границы держав.
    for pass_kind in [
        BorderKind::InnerProvince,
        BorderKind::Coast,
        BorderKind::LandFrontier,
    ] {
        let (half_w, color) = match pass_kind {
            BorderKind::InnerProvince => (opts.inner_half_width, opts.inner_color),
            BorderKind::Coast => (opts.coast_half_width, opts.coast_color),
            BorderKind::LandFrontier => (opts.land_half_width, opts.land_color),
        };
        if half_w <= 1e-4 {
            continue;
        }
        let before = mesh.segment_count;
        for pl in &polylines {
            if pl.kind != pass_kind {
                continue;
            }
            extrude_polyline_centerline(
                pl,
                heights,
                width,
                height,
                opts.sea_level,
                half_w,
                opts.y_offset,
                opts.sea_y,
                pass_kind as u32 as f32,
                color,
                &mut mesh,
            );
        }
        let added = mesh.segment_count - before;
        match pass_kind {
            BorderKind::InnerProvince => mesh.inner_segments += added,
            BorderKind::Coast => mesh.coast_segments += added,
            BorderKind::LandFrontier => mesh.frontier_segments += added,
        }
    }

    mesh
}

/// Извлекает рёбра `Marching Squares`, сшивает их, упрощает через `Ramer-Douglas-Peucker`
/// (с сохранением узлов стыка 3 держав) и сглаживает проходами `Chaikin`.
pub fn extract_simplify_and_smooth_borders(
    province_ids: &[u16],
    width: u32,
    height: u32,
    owner_by_id: &[u16],
    is_sea_by_id: &[bool],
    rdp_epsilon: f32,
    chaikin_iters: u32,
) -> (Vec<BorderPolyline>, usize, usize) {
    if width < 2 || height < 2 {
        return (Vec::new(), 0, 0);
    }
    let w = width as usize;
    let h = height as usize;
    if province_ids.len() < w * h {
        return (Vec::new(), 0, 0);
    }

    let lookup_cell = |x: usize, y: usize| -> (u16, u16, bool) {
        let pid = province_ids[y * w + x];
        let is_sea = is_sea_by_id.get(pid as usize).copied().unwrap_or(true);
        let owner = if is_sea {
            0
        } else {
            owner_by_id.get(pid as usize).copied().unwrap_or(0)
        };
        (pid, owner, is_sea)
    };

    let mut segments: BTreeMap<(QPoint, QPoint), BorderKind> = BTreeMap::new();

    for y in 0..(h - 1) {
        for x in 0..(w - 1) {
            let (p0, o0, s0) = lookup_cell(x, y); // TL
            let (p1, o1, s1) = lookup_cell(x + 1, y); // TR
            let (p2, o2, s2) = lookup_cell(x + 1, y + 1); // BR
            let (p3, o3, s3) = lookup_cell(x, y + 1); // BL

            if s0 && s1 && s2 && s3 {
                continue;
            }
            if !s0 && !s1 && !s2 && !s3 && p0 == p1 && p1 == p2 && p2 == p3 {
                continue;
            }

            let has_sea = s0 || s1 || s2 || s3;
            let unique_land_owners = collect_unique_owners([o0, o1, o2, o3], [s0, s1, s2, s3]);
            if unique_land_owners.0 == 0 {
                continue;
            }

            let cx = (x as i32) * 2 + 1;
            let cy = (y as i32) * 2 + 1;
            let top = (cx + 1, cy);
            let right = (cx + 2, cy + 1);
            let bottom = (cx + 1, cy + 2);
            let left = (cx, cy + 1);

            // 1. Внешние границы держав (разные owner_id) и береговая кромка (суша↔море).
            let default_kind = if unique_land_owners.0 >= 2 {
                BorderKind::LandFrontier
            } else {
                BorderKind::Coast
            };
            if unique_land_owners.0 >= 2 || has_sea {
                for owner in unique_land_owners.1.into_iter().take(unique_land_owners.0) {
                    let mut mask = 0u8;
                    if !s0 && o0 == owner {
                        mask |= 8;
                    }
                    if !s1 && o1 == owner {
                        mask |= 4;
                    }
                    if !s2 && o2 == owner {
                        mask |= 2;
                    }
                    if !s3 && o3 == owner {
                        mask |= 1;
                    }
                    let edge_kind = if has_sea && unique_land_owners.0 >= 2 {
                        classify_cell_kind_for_owner(mask, [s0, s1, s2, s3])
                    } else {
                        default_kind
                    };
                    for (a, b) in marching_squares_segments(mask, top, right, bottom, left) {
                        if a == b {
                            continue;
                        }
                        let key = canonical_edge(a, b);
                        segments
                            .entry(key)
                            .and_modify(|k| {
                                if edge_kind > *k {
                                    *k = edge_kind;
                                }
                            })
                            .or_insert(edge_kind);
                    }
                }
            }

            // 2. Внутренние границы провинций (обе суша, один владелец, разные province_id).
            let unique_land_provs = collect_unique_provs([p0, p1, p2, p3], [s0, s1, s2, s3]);
            if unique_land_provs.0 >= 2 {
                for prov in unique_land_provs.1.into_iter().take(unique_land_provs.0) {
                    let mut mask = 0u8;
                    if !s0 && p0 == prov {
                        mask |= 8;
                    }
                    if !s1 && p1 == prov {
                        mask |= 4;
                    }
                    if !s2 && p2 == prov {
                        mask |= 2;
                    }
                    if !s3 && p3 == prov {
                        mask |= 1;
                    }
                    for (a, b) in marching_squares_segments(mask, top, right, bottom, left) {
                        if a == b {
                            continue;
                        }
                        let key = canonical_edge(a, b);
                        // Не понижаем уже записанное внешнее ребро или берег.
                        segments.entry(key).or_insert(BorderKind::InnerProvince);
                    }
                }
            }
        }
    }

    let mut result = Vec::new();
    let mut raw_points_total = 0usize;
    let mut simplified_points_total = 0usize;

    for target_kind in [
        BorderKind::InnerProvince,
        BorderKind::Coast,
        BorderKind::LandFrontier,
    ] {
        let mut adj: BTreeMap<QPoint, Vec<QPoint>> = BTreeMap::new();
        let mut edges: BTreeMap<(QPoint, QPoint), bool> = BTreeMap::new();

        for (&(a, b), &k) in &segments {
            if k != target_kind {
                continue;
            }
            edges.insert((a, b), false);
            adj.entry(a).or_default().push(b);
            adj.entry(b).or_default().push(a);
        }

        // 1. Открытые цепочки от узлов степени != 2 (стыки 3 держав и края карты).
        let start_nodes: Vec<QPoint> = adj
            .iter()
            .filter_map(|(&pt, nbs)| if nbs.len() != 2 { Some(pt) } else { None })
            .collect();

        for start in start_nodes {
            let neighbors = match adj.get(&start) {
                Some(v) => v.clone(),
                None => continue,
            };
            for next in neighbors {
                let first_key = canonical_edge(start, next);
                if edges.get(&first_key).copied().unwrap_or(true) {
                    continue;
                }
                let chain = trace_chain(start, next, &adj, &mut edges);
                if chain.len() >= 2 {
                    let pts_f: Vec<[f32; 2]> = chain
                        .into_iter()
                        .map(|(qx, qy)| [qx as f32 * 0.5, qy as f32 * 0.5])
                        .collect();
                    raw_points_total += pts_f.len();
                    let simplified = rdp_simplify(&pts_f, false, rdp_epsilon);
                    simplified_points_total += simplified.len();
                    let smoothed = chaikin_smooth(&simplified, false, chaikin_iters);
                    if smoothed.len() >= 2 {
                        result.push(BorderPolyline {
                            kind: target_kind,
                            closed: false,
                            points: smoothed,
                        });
                    }
                }
            }
        }

        // 2. Замкнутые петли (все узлы степени 2).
        let all_keys: Vec<(QPoint, QPoint)> = edges.keys().copied().collect();
        for (a, b) in all_keys {
            if edges.get(&(a, b)).copied().unwrap_or(true) {
                continue;
            }
            let mut chain = trace_chain(a, b, &adj, &mut edges);
            let is_closed = chain.len() >= 3 && chain.first() == chain.last();
            if is_closed {
                chain.pop();
            }
            if chain.len() >= 3 {
                let pts_f: Vec<[f32; 2]> = chain
                    .into_iter()
                    .map(|(qx, qy)| [qx as f32 * 0.5, qy as f32 * 0.5])
                    .collect();
                raw_points_total += pts_f.len();
                let simplified = rdp_simplify(&pts_f, is_closed, rdp_epsilon);
                simplified_points_total += simplified.len();
                let smoothed = chaikin_smooth(&simplified, is_closed, chaikin_iters);
                if smoothed.len() >= 2 {
                    result.push(BorderPolyline {
                        kind: target_kind,
                        closed: is_closed,
                        points: smoothed,
                    });
                }
            }
        }
    }

    (result, raw_points_total, simplified_points_total)
}

#[inline]
fn canonical_edge(a: QPoint, b: QPoint) -> (QPoint, QPoint) {
    if a < b { (a, b) } else { (b, a) }
}

fn collect_unique_provs(provs: [u16; 4], is_sea: [bool; 4]) -> (usize, [u16; 4]) {
    let mut out = [0u16; 4];
    let mut count = 0usize;
    for i in 0..4 {
        if is_sea[i] || provs[i] == 0 {
            continue;
        }
        let pid = provs[i];
        if !out[..count].contains(&pid) {
            out[count] = pid;
            count += 1;
        }
    }
    (count, out)
}

fn collect_unique_owners(owners: [u16; 4], is_sea: [bool; 4]) -> (usize, [u16; 4]) {
    let mut out = [0u16; 4];
    let mut count = 0usize;
    for i in 0..4 {
        if is_sea[i] || owners[i] == 0 {
            continue;
        }
        let oid = owners[i];
        let mut exists = false;
        for slot in &out[..count] {
            if *slot == oid {
                exists = true;
                break;
            }
        }
        if !exists {
            out[count] = oid;
            count += 1;
        }
    }
    (count, out)
}

fn classify_cell_kind_for_owner(mask: u8, is_sea: [bool; 4]) -> BorderKind {
    let bits = [8u8, 4, 2, 1];
    for i in 0..4 {
        if (mask & bits[i]) == 0 && !is_sea[i] {
            return BorderKind::LandFrontier;
        }
    }
    BorderKind::Coast
}

fn marching_squares_segments(
    mask: u8,
    top: QPoint,
    right: QPoint,
    bottom: QPoint,
    left: QPoint,
) -> Vec<(QPoint, QPoint)> {
    match mask {
        0 | 15 => Vec::new(),
        1 => vec![(left, bottom)],
        2 => vec![(bottom, right)],
        3 => vec![(left, right)],
        4 => vec![(top, right)],
        5 => vec![(left, top), (bottom, right)],
        6 => vec![(top, bottom)],
        7 => vec![(left, top)],
        8 => vec![(top, left)],
        9 => vec![(top, bottom)],
        10 => vec![(top, right), (left, bottom)],
        11 => vec![(top, right)],
        12 => vec![(right, left)],
        13 => vec![(bottom, right)],
        14 => vec![(left, bottom)],
        _ => Vec::new(),
    }
}

fn trace_chain(
    start: QPoint,
    first_next: QPoint,
    adj: &BTreeMap<QPoint, Vec<QPoint>>,
    edges: &mut BTreeMap<(QPoint, QPoint), bool>,
) -> Vec<QPoint> {
    let mut chain = vec![start, first_next];
    if let Some(used) = edges.get_mut(&canonical_edge(start, first_next)) {
        *used = true;
    }

    let mut cur = first_next;
    loop {
        if cur == start {
            break;
        }
        let Some(nbs) = adj.get(&cur) else {
            break;
        };
        if nbs.len() != 2 {
            break;
        }
        let mut next_opt = None;
        for &cand in nbs {
            let key = canonical_edge(cur, cand);
            if !edges.get(&key).copied().unwrap_or(true) {
                next_opt = Some(cand);
                if let Some(used) = edges.get_mut(&key) {
                    *used = true;
                }
                break;
            }
        }
        match next_opt {
            Some(next) => {
                chain.push(next);
                cur = next;
            }
            None => break,
        }
    }
    chain
}

/// Упрощение полилинии алгоритмом Ramer-Douglas-Peucker.
/// Для открытых цепочек концы (включая стыки 3 держав) строго сохраняются.
pub fn rdp_simplify(points: &[[f32; 2]], closed: bool, epsilon: f32) -> Vec<[f32; 2]> {
    if epsilon <= 0.0 || points.len() <= 3 {
        return points.to_vec();
    }
    if closed {
        // Находим самую дальнюю от points[0] вершину и упрощаем две половины контура.
        let p0 = points[0];
        let mut far_idx = 0usize;
        let mut far_d2 = -1.0_f32;
        for (i, &p) in points.iter().enumerate().skip(1) {
            let dx = p[0] - p0[0];
            let dz = p[1] - p0[1];
            let d2 = dx * dx + dz * dz;
            if d2 > far_d2 {
                far_d2 = d2;
                far_idx = i;
            }
        }
        if far_idx == 0 || far_idx == points.len() - 1 {
            return rdp_open(points, epsilon);
        }
        let mut part_a = rdp_open(&points[..=far_idx], epsilon);
        let mut second = points[far_idx..].to_vec();
        second.push(p0);
        let part_b = rdp_open(&second, epsilon);
        part_a.pop();
        part_a.extend_from_slice(&part_b[..part_b.len().saturating_sub(1)]);
        if part_a.len() < 3 {
            points.to_vec()
        } else {
            part_a
        }
    } else {
        rdp_open(points, epsilon)
    }
}

fn rdp_open(points: &[[f32; 2]], epsilon: f32) -> Vec<[f32; 2]> {
    let n = points.len();
    if n <= 2 {
        return points.to_vec();
    }
    let eps2 = epsilon * epsilon;
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;

    let mut stack = vec![(0usize, n - 1)];
    while let Some((start, end)) = stack.pop() {
        if end <= start + 1 {
            continue;
        }
        let a = points[start];
        let b = points[end];
        let mut max_d2 = -1.0_f32;
        let mut split = start;
        for (i, &p) in points.iter().enumerate().take(end).skip(start + 1) {
            let d2 = point_to_segment_dist_sq(p, a, b);
            if d2 > max_d2 {
                max_d2 = d2;
                split = i;
            }
        }
        if max_d2 > eps2 {
            keep[split] = true;
            stack.push((start, split));
            stack.push((split, end));
        }
    }

    let mut out = Vec::new();
    for (i, &p) in points.iter().enumerate() {
        if keep[i] {
            out.push(p);
        }
    }
    out
}

fn point_to_segment_dist_sq(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let abz = b[1] - a[1];
    let len2 = abx * abx + abz * abz;
    if len2 < 1e-10 {
        let dx = p[0] - a[0];
        let dz = p[1] - a[1];
        return dx * dx + dz * dz;
    }
    let t = (((p[0] - a[0]) * abx + (p[1] - a[1]) * abz) / len2).clamp(0.0, 1.0);
    let proj_x = a[0] + abx * t;
    let proj_z = a[1] + abz * t;
    let dx = p[0] - proj_x;
    let dz = p[1] - proj_z;
    dx * dx + dz * dz
}

/// Сглаживание полилинии методом Чайкина (corner cutting).
/// Для открытых цепочек концы жёстко фиксируются.
pub fn chaikin_smooth(points: &[[f32; 2]], closed: bool, iterations: u32) -> Vec<[f32; 2]> {
    if points.len() < 3 || iterations == 0 {
        return points.to_vec();
    }

    let mut cur = points.to_vec();
    for _ in 0..iterations {
        let n = cur.len();
        if n < 3 {
            break;
        }
        if closed {
            let mut next = Vec::with_capacity(n * 2);
            for i in 0..n {
                let p0 = cur[i];
                let p1 = cur[(i + 1) % n];
                let dx = p1[0] - p0[0];
                let dz = p1[1] - p0[1];
                if dx * dx + dz * dz < 1e-8 {
                    continue;
                }
                next.push([p0[0] + dx * 0.25, p0[1] + dz * 0.25]);
                next.push([p0[0] + dx * 0.75, p0[1] + dz * 0.75]);
            }
            cur = next;
        } else {
            let mut next = Vec::with_capacity(n * 2);
            next.push(cur[0]);
            for i in 0..(n - 1) {
                let p0 = cur[i];
                let p1 = cur[i + 1];
                let dx = p1[0] - p0[0];
                let dz = p1[1] - p0[1];
                if dx * dx + dz * dz < 1e-8 {
                    continue;
                }
                if i > 0 {
                    next.push([p0[0] + dx * 0.25, p0[1] + dz * 0.25]);
                }
                if i + 1 < n - 1 {
                    next.push([p0[0] + dx * 0.75, p0[1] + dz * 0.75]);
                }
            }
            next.push(cur[n - 1]);
            cur = next;
        }
    }

    cur
}

#[allow(clippy::too_many_arguments)]
fn extrude_polyline_centerline(
    pl: &BorderPolyline,
    heights: &[u16],
    width: u32,
    height: u32,
    sea_level: u16,
    base_half_width: f32,
    y_offset: f32,
    sea_y: f32,
    kind_f: f32,
    color: [f32; 4],
    mesh: &mut BorderMesh,
) {
    let n = pl.points.len();
    if n < 2 || (pl.closed && n < 3) {
        return;
    }

    let base_vertex = mesh.vertices.len() as u32;
    let mut emitted = 0usize;

    for i in 0..n {
        let p = pl.points[i];
        let prev = if i == 0 {
            if pl.closed { pl.points[n - 1] } else { p }
        } else {
            pl.points[i - 1]
        };
        let next = if i + 1 == n {
            if pl.closed { pl.points[0] } else { p }
        } else {
            pl.points[i + 1]
        };

        let mut tx = next[0] - prev[0];
        let mut tz = next[1] - prev[1];
        let tlen = (tx * tx + tz * tz).sqrt();
        if !tlen.is_finite() || tlen < 1e-5 {
            tx = 1.0;
            tz = 0.0;
        } else {
            tx /= tlen;
            tz /= tlen;
        }

        let nx = -tz;
        let nz = tx;
        let mut miter = 1.0_f32;

        // Ограничиваем удлинение miter против «иголок» на острых углах.
        if (pl.closed || (i > 0 && i + 1 < n)) && tlen >= 1e-5 {
            let d1x = p[0] - prev[0];
            let d1z = p[1] - prev[1];
            let l1 = (d1x * d1x + d1z * d1z).sqrt();
            if l1 > 1e-5 {
                let n1x = -d1z / l1;
                let n1z = d1x / l1;
                let dot = (nx * n1x + nz * n1z).abs().max(0.58);
                miter = (1.0 / dot).min(1.65);
            }
        }

        let sx = nx * miter;
        let sz = nz * miter;

        // Максимум высоты по центру и ближайшему окружению, чтобы лента не пропадала на склонах.
        let yc = sample_visual_height_y(heights, width, height, sea_level, p[0], p[1]);
        let yl = sample_visual_height_y(heights, width, height, sea_level, p[0] + nx, p[1] + nz);
        let yr = sample_visual_height_y(heights, width, height, sea_level, p[0] - nx, p[1] - nz);
        let yd = sample_visual_height_y(heights, width, height, sea_level, p[0] + tx, p[1] + tz);
        let yb = sample_visual_height_y(heights, width, height, sea_level, p[0] - tx, p[1] - tz);
        let y = yc.max(yl).max(yr).max(yd).max(yb).max(sea_y) + y_offset;

        mesh.vertices.push(BorderVertex {
            pos: [p[0], y, p[1]],
            side_dir: [sx, sz],
            across: -1.0,
            base_half_width,
            kind: kind_f,
            color,
        });
        mesh.vertices.push(BorderVertex {
            pos: [p[0], y, p[1]],
            side_dir: [-sx, -sz],
            across: 1.0,
            base_half_width,
            kind: kind_f,
            color,
        });
        emitted += 1;
    }

    let segs = if pl.closed {
        emitted
    } else {
        emitted.saturating_sub(1)
    };
    for i in 0..segs {
        let i_next = (i + 1) % emitted;
        let a = base_vertex + (i * 2) as u32;
        let b = a + 1;
        let c = base_vertex + (i_next * 2) as u32;
        let d = c + 1;
        mesh.indices.extend_from_slice(&[a, b, c, c, b, d]);
        mesh.segment_count += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_two_owner_8x8() -> (Vec<u16>, Vec<u16>, Vec<u16>, Vec<bool>) {
        let w = 8usize;
        let h = 8usize;
        let mut ids = vec![1u16; w * h];
        for y in 0..h {
            for x in 0..w {
                if x >= 4 {
                    ids[y * w + x] = 2;
                }
            }
        }
        let heights = vec![30_000u16; w * h];
        let owners = vec![0u16, 1, 2];
        let is_sea = vec![true, false, false];
        (ids, heights, owners, is_sea)
    }

    #[test]
    fn marching_squares_builds_non_empty_border_without_nan() {
        let (ids, heights, owners, is_sea) = make_two_owner_8x8();
        let opts = BorderMeshOptions::for_map(20_000, 22.0);
        let mesh = build_border_mesh(&ids, &heights, 8, 8, &owners, &is_sea, opts);

        assert!(mesh.segment_count > 0);
        assert!(!mesh.vertices.is_empty());
        assert_eq!(mesh.indices.len() % 3, 0);
        for v in &mesh.vertices {
            assert!(v.pos[0].is_finite() && v.pos[1].is_finite() && v.pos[2].is_finite());
            assert!(v.side_dir[0].is_finite() && v.side_dir[1].is_finite());
            assert!(v.across == -1.0 || v.across == 1.0);
            assert!(v.pos[1] >= opts.sea_y + opts.y_offset - 1e-4);
        }
    }

    #[test]
    fn rdp_simplification_reduces_collinear_jitter_and_pins_endpoints() {
        let jittered = vec![
            [0.0, 0.0],
            [1.0, 0.12],
            [2.0, -0.08],
            [3.0, 0.05],
            [4.0, 0.0],
            [5.0, 3.0],
            [6.0, 2.9],
            [7.0, 3.1],
            [8.0, 3.0],
        ];
        let simp = rdp_simplify(&jittered, false, 0.45);
        assert!(simp.len() < jittered.len());
        assert_eq!(simp.first(), jittered.first());
        assert_eq!(simp.last(), jittered.last());
        // Вершина сгиба (5.0, 3.0) должна сохраниться.
        assert!(
            simp.iter()
                .any(|p| (p[0] - 5.0).abs() < 1e-3 && (p[1] - 3.0).abs() < 1e-3)
        );
    }

    #[test]
    fn chaikin_smoothing_preserves_closed_and_open_sanity() {
        let square = vec![[1.0, 1.0], [5.0, 1.0], [5.0, 5.0], [1.0, 5.0]];
        let smoothed_closed = chaikin_smooth(&square, true, 2);
        assert!(smoothed_closed.len() > square.len());
        for p in &smoothed_closed {
            assert!(p[0].is_finite() && p[1].is_finite());
        }

        let line = vec![[0.0, 0.0], [2.0, 0.0], [2.0, 3.0], [4.0, 3.0]];
        let smoothed_open = chaikin_smooth(&line, false, 2);
        assert_eq!(smoothed_open.first(), line.first());
        assert_eq!(smoothed_open.last(), line.last());
    }

    #[test]
    fn island_owner_creates_closed_loop_and_owner_swap_changes_borders() {
        let w = 8usize;
        let h = 8usize;
        let mut ids = vec![1u16; w * h];
        ids[3 * w + 3] = 2;
        ids[3 * w + 4] = 2;
        ids[4 * w + 3] = 2;
        ids[4 * w + 4] = 2;

        let heights = vec![32_000u16; w * h];
        let is_sea = vec![true, false, false];
        let owners_split = vec![0u16, 1, 2];
        let owners_unified = vec![0u16, 1, 1];

        let (polylines_split, _, _) =
            extract_simplify_and_smooth_borders(&ids, 8, 8, &owners_split, &is_sea, 0.45, 1);
        assert!(
            polylines_split
                .iter()
                .any(|p| p.closed && p.kind == BorderKind::LandFrontier),
            "expected closed land frontier loop around island"
        );

        let (polylines_unified, _, _) =
            extract_simplify_and_smooth_borders(&ids, 8, 8, &owners_unified, &is_sea, 0.45, 1);
        let mesh_split = build_border_mesh(
            &ids,
            &heights,
            8,
            8,
            &owners_split,
            &is_sea,
            BorderMeshOptions::for_map(20_000, 22.0),
        );
        let mesh_unified = build_border_mesh(
            &ids,
            &heights,
            8,
            8,
            &owners_unified,
            &is_sea,
            BorderMeshOptions::for_map(20_000, 22.0),
        );
        // После объединения владельца внешняя граница исчезает и превращается во внутреннюю.
        assert!(
            polylines_unified
                .iter()
                .all(|p| p.kind != BorderKind::LandFrontier),
            "unified island must have no LandFrontier borders"
        );
        assert!(
            polylines_unified
                .iter()
                .any(|p| p.kind == BorderKind::InnerProvince),
            "unified island should keep InnerProvince border between prov 1 and 2"
        );
        assert_ne!(mesh_split.frontier_segments, mesh_unified.frontier_segments);
        assert_eq!(mesh_unified.frontier_segments, 0);
        assert!(mesh_unified.inner_segments > 0);
    }

    #[test]
    fn border_vertex_size_is_48_bytes_and_16_byte_aligned() {
        assert_eq!(std::mem::size_of::<BorderVertex>(), 48);
        assert_eq!(std::mem::size_of::<BorderVertex>() % 16, 0);
        assert_eq!(std::mem::align_of::<BorderVertex>(), 4);
    }

    #[test]
    fn builds_both_frontier_and_inner_borders_without_overlap_or_sea_sea() {
        let w = 8usize;
        let h = 8usize;
        // Левая половина (x < 4): owner 1, разделена горизонтально на prov 1 (верх) и prov 2 (низ).
        // Правая половина (x >= 4): owner 2 (prov 3).
        // Полоска моря (y == 7): prov 4 (is_sea = true) и prov 5 (is_sea = true).
        let mut ids = vec![0u16; w * h];
        for y in 0..h {
            for x in 0..w {
                ids[y * w + x] = if y == 7 {
                    if x < 4 { 4 } else { 5 }
                } else if x >= 4 {
                    3
                } else if y < 3 {
                    1
                } else {
                    2
                };
            }
        }
        let heights = vec![30_000u16; w * h];
        let owners = vec![0u16, 1, 1, 2, 0, 0];
        let is_sea = vec![true, false, false, false, true, true];
        let opts = BorderMeshOptions::for_map(20_000, 22.0);
        let mesh = build_border_mesh(&ids, &heights, 8, 8, &owners, &is_sea, opts);

        assert!(
            mesh.frontier_segments > 0,
            "expected country frontier segments"
        );
        assert!(
            mesh.inner_segments > 0,
            "expected internal province segments"
        );
        assert!(mesh.coast_segments > 0, "expected coastline segments");
        // Сумма классов должна точно равняться общему числу сегментов (без дублирования).
        assert_eq!(
            mesh.frontier_segments + mesh.inner_segments + mesh.coast_segments,
            mesh.segment_count
        );

        // Проверяем, что ни один внутренний или внешний сегмент не заходит в sea↔sea зону (z > 7.0).
        for v in &mesh.vertices {
            if v.kind == BorderKind::InnerProvince as u32 as f32
                || v.kind == BorderKind::LandFrontier as u32 as f32
            {
                assert!(
                    v.pos[2] <= 7.01,
                    "land border leaked into sea↔sea zone: {:?}",
                    v.pos
                );
            }
        }
    }
}
