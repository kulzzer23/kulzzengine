use crate::height::sample_visual_height_y;
use core_sim::{ArmyId, Fixed64};
use glam::Vec3;
use glam::Vec3Swizzles;
use std::collections::BTreeMap;
use vfs_parser::LoadedMap;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ArmyArrowVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

fn catmull_rom(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

fn terrain_point(
    map: &LoadedMap,
    heights: &[u16],
    xz: Vec3,
) -> Vec3 {
    let x = xz.x.clamp(0.0, map.width as f32);
    let z = xz.z.clamp(0.0, map.height as f32);
    let y = sample_visual_height_y(
        heights,
        map.width,
        map.height,
        map.sea_level,
        x,
        z,
    ) + 0.85;
    Vec3::new(x, y, z)
}

pub fn build_army_arrow_mesh(
    map: &LoadedMap,
    heights: &[u16],
    province_centers: &[(f32, f32)],
    armies: &BTreeMap<ArmyId, core_sim::Army>,
    selected: Option<ArmyId>,
) -> Vec<ArmyArrowVertex> {
    let mut vertices = Vec::new();
    for (&army_id, army) in armies {
        if army.path.is_empty() {
            continue;
        }
        let Some(&(cx, cz)) = province_centers.get(army.location as usize) else { continue };
        let mut points = vec![terrain_point(map, heights, Vec3::new(cx, 0.0, cz))];
        let progress = (army.move_progress.raw() as f32 / Fixed64::SCALE as f32).clamp(0.0, 1.0);
        if let Some(&(tx, tz)) = province_centers.get(army.path[0] as usize) {
            let moving = Vec3::new(
                cx + (tx - cx) * progress,
                0.0,
                cz + (tz - cz) * progress,
            );
            points[0] = terrain_point(map, heights, moving);
        }
        for &prov in &army.path {
            if let Some(&(px, pz)) = province_centers.get(prov as usize) {
                points.push(terrain_point(map, heights, Vec3::new(px, 0.0, pz)));
            }
        }
        if points.len() < 2 {
            continue;
        }

        let mut smooth = Vec::new();
        for i in 0..points.len().saturating_sub(1) {
            let p0 = if i == 0 { points[i] } else { points[i - 1] };
            let p1 = points[i];
            let p2 = points[i + 1];
            let p3 = if i + 2 < points.len() { points[i + 2] } else { p2 };
            smooth.push(p1);
            for step in 1..=8 {
                smooth.push(catmull_rom(p0, p1, p2, p3, step as f32 / 8.0));
            }
        }
        if smooth.len() < 2 {
            continue;
        }

        let selected_army = selected == Some(army_id);
        let width = if selected_army { 1.55 } else { 1.05 };
        let progress_alpha = if selected_army { 0.92 } else { 0.58 };

        for i in 0..smooth.len() - 1 {
            let a = smooth[i];
            let b = smooth[i + 1];
            let dir = (b.xz() - a.xz()).normalize_or_zero();
            let side = glam::Vec2::new(-dir.y, dir.x);
            let al = Vec3::new(a.x + side.x * (width + 0.24), a.y + 0.04, a.z + side.y * (width + 0.24));
            let ar = Vec3::new(a.x - side.x * (width + 0.24), a.y + 0.04, a.z - side.y * (width + 0.24));
            let bl = Vec3::new(b.x + side.x * (width + 0.24), b.y + 0.04, b.z + side.y * (width + 0.24));
            let br = Vec3::new(b.x - side.x * (width + 0.24), b.y + 0.04, b.z - side.y * (width + 0.24));
            let outline = [0.035, 0.045, 0.052, progress_alpha];
            push_quad(&mut vertices, al, ar, bl, br, outline);

            let t = i as f32 / (smooth.len() - 2).max(1) as f32;
            let bright = t >= progress;
            let color = if bright {
                [1.0, 0.72, 0.22, progress_alpha]
            } else {
                [0.42, 0.31, 0.16, progress_alpha * 0.70]
            };
            let inner = width * 0.72;
            let il = Vec3::new(a.x + side.x * inner, a.y + 0.10, a.z + side.y * inner);
            let ir = Vec3::new(a.x - side.x * inner, a.y + 0.10, a.z - side.y * inner);
            let jl = Vec3::new(b.x + side.x * inner, b.y + 0.10, b.z + side.y * inner);
            let jr = Vec3::new(b.x - side.x * inner, b.y + 0.10, b.z - side.y * inner);
            push_quad(&mut vertices, il, ir, jl, jr, color);
        }

        let tail = smooth[smooth.len() - 1];
        let prev = smooth[smooth.len() - 2];
        let forward = (tail.xz() - prev.xz()).normalize_or_zero();
        if forward.length_squared() > 0.0001 {
            let side = glam::Vec2::new(-forward.y, forward.x);
            let tip = tail + Vec3::new(forward.x * 3.2, 0.18, forward.y * 3.2);
            let left = tail + Vec3::new(side.x * 2.2, 0.10, side.y * 2.2);
            let right = tail - Vec3::new(side.x * 2.2, -0.10, side.y * 2.2);
            let color = if selected_army { [1.0, 0.78, 0.25, 0.95] } else { [0.75, 0.54, 0.22, 0.70] };
            vertices.push(ArmyArrowVertex { pos: tip.to_array(), color });
            vertices.push(ArmyArrowVertex { pos: left.to_array(), color });
            vertices.push(ArmyArrowVertex { pos: right.to_array(), color });
        }
    }
    vertices
}

fn push_quad(
    vertices: &mut Vec<ArmyArrowVertex>,
    a: Vec3,
    b: Vec3,
    c: Vec3,
    d: Vec3,
    color: [f32; 4],
) {
    for v in [a, c, b, b, c, d] {
        vertices.push(ArmyArrowVertex { pos: v.to_array(), color });
    }

}
