use crate::height::sample_visual_height_y;
use core_sim::{ArmyId, ProvinceId};
use glam::Vec3;
use std::collections::BTreeMap;
use vfs_parser::LoadedMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneAnchorKind {
    Province,
    Army,
    Combat,
    Module,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SceneAnchor {
    Province { prov: ProvinceId, height_offset: f32, display: SceneAnchorKind },
    Edge { from: ProvinceId, to: ProvinceId, t: f32, height_offset: f32, display: SceneAnchorKind },
}

impl SceneAnchor {
    pub fn resolve(
        self,
        map: &LoadedMap,
        province_centers: &[(f32, f32)],
        heights: &[u16],
    ) -> Option<Vec3> {
        let (mut x, mut z) = match self {
            SceneAnchor::Province { prov, .. } => {
                *province_centers.get(prov as usize)?
            }
            SceneAnchor::Edge { from, to, t, .. } => {
                let (ax, az) = *province_centers.get(from as usize)?;
                let (bx, bz) = *province_centers.get(to as usize)?;
                let t = t.clamp(0.0, 1.0);
                (ax + (bx - ax) * t, az + (bz - az) * t)
            }
        };
        if !x.is_finite() || !z.is_finite() {
            return None;
        }
        x = x.clamp(0.0, map.width as f32);
        z = z.clamp(0.0, map.height as f32);
        let y = sample_visual_height_y(
            heights,
            map.width,
            map.height,
            map.sea_level,
            x,
            z,
        );
        let offset = match self {
            SceneAnchor::Province { height_offset, .. } | SceneAnchor::Edge { height_offset, .. } => height_offset,
        };
        Some(Vec3::new(x, y + offset, z))
    }
}

pub fn stack_army_anchors(
    armies: &BTreeMap<ArmyId, core_sim::Army>,
    map: &LoadedMap,
    province_centers: &[(f32, f32)],
) -> BTreeMap<ArmyId, (Vec3, ProvinceId)> {
    let mut groups: BTreeMap<ProvinceId, Vec<ArmyId>> = BTreeMap::new();
    for (&id, army) in armies {
        groups.entry(army.location).or_default().push(id);
    }

    let mut out = BTreeMap::new();
    for (&location, ids) in &groups {
        let Some(&(cx, cz)) = province_centers.get(location as usize) else { continue };
        for (slot, id) in ids.iter().enumerate() {
            let total = ids.len();
            let angle = if total == 1 {
                0.0
            } else {
                core::f32::consts::TAU * slot as f32 / total as f32
            };
            let radius = if total == 1 { 0.0 } else { 2.4 + (slot % 3) as f32 * 0.8 };
            let x = cx + angle.cos() * radius;
            let z = cz + angle.sin() * radius;
            let y = sample_visual_height_y(
                &map.heights,
                map.width,
                map.height,
                map.sea_level,
                x,
                z,
            ) + 0.9;
            out.insert(*id, (Vec3::new(x, y, z), location));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::StrategyCamera;
    use glam::Vec2;
    use vfs_parser::LoadedMap;

    fn test_map() -> LoadedMap {
        LoadedMap {
            width: 64,
            height: 64,
            sea_level: 16_000,
            province_ids: vec![1; 64 * 64],
            heights: vec![0; 64 * 64],
            biomes: vec![1; 64 * 64],
            definitions: Vec::new(),
            adjacency_edges: Vec::new(),
        }
    }

    #[test]
    fn scene_anchor_project_matches_world_position_and_rejects_behind() {
        let map = test_map();
        let centers = vec![(32.0, 32.0)];
        let anchor = SceneAnchor::Province {
            prov: 0,
            height_offset: 0.9,
            display: SceneAnchorKind::Army,
        };
        let world = anchor.resolve(&map, &centers, &map.heights).expect("anchor");
        let camera = StrategyCamera::new(1280.0 / 720.0, 64, 64);
        let world = Vec3::new(camera.target.x, world.y, camera.target.z);
        let projected = camera.world_to_screen(world, Vec2::new(1280.0, 720.0)).expect("visible");
        let clip = camera.view_proj_with_aspect(1280.0 / 720.0)
            * glam::Vec4::new(world.x, world.y, world.z, 1.0);
        let ndc = clip.truncate() / clip.w;
        let expected = Vec2::new(
            (ndc.x + 1.0) * 0.5 * 1280.0,
            (1.0 - ndc.y) * 0.5 * 720.0,
        );
        assert!((projected - expected).length() < 0.001);

        let eye = camera.eye();
        let forward = (camera.target - eye).normalize();
        let behind = camera.world_to_screen(
            eye - forward * 1000.0,
            Vec2::new(1280.0, 720.0),
        );
        assert!(behind.is_none());
    }
}
