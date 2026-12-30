use glam::{Mat4, Vec2, Vec3, Vec4};

/// Стратегическая камера над плоскостью карты `XZ`.
/// Ось `X` идёт запад→восток (`0..map_width`), ось `Z` идёт север→юг (`0..map_height`).
pub struct StrategyCamera {
    pub target: Vec3,
    pub distance: f32,
    pub aspect: f32,
    pub map_width: f32,
    pub map_height: f32,
}

impl StrategyCamera {
    pub fn new(aspect: f32, map_width: u32, map_height: u32) -> Self {
        let mw = (map_width.max(1)) as f32;
        let mh = (map_height.max(1)) as f32;
        Self {
            target: Vec3::new(mw * 0.5, 0.0, mh * 0.5),
            distance: mw.max(mh) * 0.72,
            aspect: aspect.max(0.1),
            map_width: mw,
            map_height: mh,
        }
    }

    pub fn eye(&self) -> Vec3 {
        let max_dim = self.map_width.max(self.map_height).max(1.0);
        let pitch_factor = (self.distance / (max_dim * 1.1)).clamp(0.35, 1.0);
        let height = self.distance * (0.58 + 0.36 * pitch_factor);
        let back = self.distance * 0.62;
        self.target + Vec3::new(0.0, height, back)
    }

    pub fn view_proj(&self) -> Mat4 {
        let z_far = (self.map_width.max(self.map_height) * 4.0).max(500.0);
        let view = look_at_rh(self.eye(), self.target, Vec3::Y);
        let proj = perspective_rh(45.0_f32.to_radians(), self.aspect, 1.0, z_far);
        proj * view
    }

    pub fn pan(&mut self, dx: f32, dz: f32) {
        let scale = (self.distance * 0.015).max(0.15);
        self.target.x = (self.target.x + dx * scale).clamp(0.0, self.map_width);
        self.target.z = (self.target.z + dz * scale).clamp(0.0, self.map_height);
    }

    pub fn zoom(&mut self, delta: f32) {
        let max_dist = (self.map_width.max(self.map_height) * 1.65).max(180.0);
        let min_dist = (self.map_width.max(self.map_height) * 0.06).max(24.0);
        let step = (self.distance * 0.12).max(4.0);
        self.distance = (self.distance - delta * step).clamp(min_dist, max_dist);
    }

    /// Пересечение луча экрана с плоскостью `plane_y` (по умолчанию уровень моря / `y = 0`)
    /// для `O(1)` picking провинции.
    pub fn screen_to_world_xz(&self, screen_pos: Vec2, viewport_size: Vec2) -> Option<Vec2> {
        self.screen_to_world_xz_at_y(screen_pos, viewport_size, 0.0)
    }

    pub fn screen_to_world_xz_at_y(
        &self,
        screen_pos: Vec2,
        viewport_size: Vec2,
        plane_y: f32,
    ) -> Option<Vec2> {
        if viewport_size.x <= 1.0 || viewport_size.y <= 1.0 {
            return None;
        }
        let ndc_x = (2.0 * screen_pos.x) / viewport_size.x - 1.0;
        let ndc_y = 1.0 - (2.0 * screen_pos.y) / viewport_size.y;

        let inv = self.view_proj().inverse();
        let near_clip = inv * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
        let far_clip = inv * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
        if near_clip.w.abs() < 1e-6 || far_clip.w.abs() < 1e-6 {
            return None;
        }
        let near = near_clip.truncate() / near_clip.w;
        let far = far_clip.truncate() / far_clip.w;
        let dir = far - near;
        if dir.y.abs() < 1e-5 {
            return None;
        }
        let t = (plane_y - near.y) / dir.y;
        if t < 0.0 {
            return None;
        }
        let hit = near + dir * t;
        Some(Vec2::new(hit.x, hit.z))
    }
}

fn look_at_rh(eye: Vec3, center: Vec3, up: Vec3) -> Mat4 {
    let f = (center - eye).normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols(
        Vec4::new(s.x, u.x, -f.x, 0.0),
        Vec4::new(s.y, u.y, -f.y, 0.0),
        Vec4::new(s.z, u.z, -f.z, 0.0),
        Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

fn perspective_rh(fov_y_rad: f32, aspect: f32, z_near: f32, z_far: f32) -> Mat4 {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let nf = 1.0 / (z_near - z_far);
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, z_far * nf, -1.0),
        Vec4::new(0.0, 0.0, (z_near * z_far) * nf, 0.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_frames_1024x512_map_and_picks_center() {
        let cam = StrategyCamera::new(16.0 / 9.0, 1024, 512);
        assert!((cam.target.x - 512.0).abs() < 1e-3);
        assert!((cam.target.z - 256.0).abs() < 1e-3);
        assert!(cam.eye().y > 200.0);

        let vp = Vec2::new(1280.0, 720.0);
        let hit = cam
            .screen_to_world_xz_at_y(vp * 0.5, vp, 0.0)
            .expect("center ray must intersect ground plane");
        assert!((hit.x - 512.0).abs() < 1.0);
        assert!((hit.y - 256.0).abs() < 1.0);
    }
}
