use glam::{Mat4, Vec2, Vec3, Vec4};

/// Стратегическая камера над плоскостью карты `XZ`.
pub struct StrategyCamera {
    pub target: Vec3,
    pub distance: f32,
    pub aspect: f32,
}

impl StrategyCamera {
    pub fn new(aspect: f32) -> Self {
        Self {
            target: Vec3::new(50.0, 0.0, 50.0),
            distance: 75.0,
            aspect: aspect.max(0.1),
        }
    }

    pub fn eye(&self) -> Vec3 {
        let pitch_factor = (self.distance / 140.0).clamp(0.35, 1.0);
        let height = self.distance * (0.55 + 0.35 * pitch_factor);
        let back = self.distance * 0.65;
        self.target + Vec3::new(0.0, height, back)
    }

    pub fn view_proj(&self) -> Mat4 {
        let view = look_at_rh(self.eye(), self.target, Vec3::Y);
        let proj = perspective_rh(45.0_f32.to_radians(), self.aspect, 0.5, 500.0);
        proj * view
    }

    pub fn pan(&mut self, dx: f32, dz: f32) {
        let scale = (self.distance * 0.015).max(0.1);
        self.target.x = (self.target.x + dx * scale).clamp(0.0, 100.0);
        self.target.z = (self.target.z + dz * scale).clamp(0.0, 100.0);
    }

    pub fn zoom(&mut self, delta: f32) {
        self.distance = (self.distance - delta * 5.0).clamp(12.0, 180.0);
    }

    /// Пересечение луча экрана с плоскостью `y = 0` для O(1) picking провинции.
    pub fn screen_to_world_xz(&self, screen_pos: Vec2, viewport_size: Vec2) -> Option<Vec2> {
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
        let t = -near.y / dir.y;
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