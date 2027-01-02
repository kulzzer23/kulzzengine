use glam::{Mat4, Vec2, Vec3, Vec4};

/// Прямоугольник 3D-вьюпорта (в тех же координатах, что и `screen_pos`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ViewportRect {
    pub fn full(width: f32, height: f32) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width,
            height,
        }
    }

    pub fn contains(&self, pos: Vec2) -> bool {
        pos.x >= self.x
            && pos.x <= self.x + self.width
            && pos.y >= self.y
            && pos.y <= self.y + self.height
    }

    pub fn aspect(&self) -> f32 {
        (self.width / self.height.max(1.0)).max(0.1)
    }
}

/// Стратегическая камера над плоскостью карты `XZ`.
/// Ось `X` идёт запад→восток (`0..map_width`), ось `Z` идёт север→юг (`0..map_height`).
pub struct StrategyCamera {
    pub target: Vec3,
    pub distance: f32,
    pub target_distance: f32,
    pub pan_velocity: Vec2,
    pub aspect: f32,
    pub map_width: f32,
    pub map_height: f32,
}

impl StrategyCamera {
    pub fn new(aspect: f32, map_width: u32, map_height: u32) -> Self {
        let mw = (map_width.max(1)) as f32;
        let mh = (map_height.max(1)) as f32;
        let dist = mw.max(mh) * 0.86;
        Self {
            target: Vec3::new(mw * 0.5, 0.0, mh * 0.5),
            distance: dist,
            target_distance: dist,
            pan_velocity: Vec2::ZERO,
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
        self.view_proj_with_aspect(self.aspect)
    }

    pub fn view_proj_with_aspect(&self, aspect: f32) -> Mat4 {
        let z_far = (self.map_width.max(self.map_height) * 4.0).max(500.0);
        let view = look_at_rh(self.eye(), self.target, Vec3::Y);
        let proj = perspective_rh(45.0_f32.to_radians(), aspect.max(0.1), 1.0, z_far);
        proj * view
    }

    pub fn focus_on(&mut self, world_x: f32, world_z: f32) {
        self.target.x = world_x.clamp(0.0, self.map_width);
        self.target.z = world_z.clamp(0.0, self.map_height);
        self.pan_velocity = Vec2::ZERO;
        let ideal_dist = self.map_width.max(self.map_height) * 0.28;
        if self.target_distance > ideal_dist {
            self.target_distance = ideal_dist;
        }
    }

    pub fn pan(&mut self, dx: f32, dz: f32) {
        let scale = (self.distance * 0.015).max(0.15);
        self.target.x = (self.target.x + dx * scale).clamp(-24.0, self.map_width + 24.0);
        self.target.z = (self.target.z + dz * scale).clamp(-112.0, self.map_height + 56.0);
    }

    /// Прямой сдвиг цели камеры на величину в пикселях экрана (СКМ / ПКМ),
    /// масштабированный по текущей высоте камеры и высоте вьюпорта, чтобы карта
    /// «липла» под курсором на любом зуме.
    pub fn drag_pan_pixels(&mut self, delta_px: Vec2, viewport_height: f32, dt: f32) {
        let vh = viewport_height.max(120.0);
        let world_span_y = 2.0 * self.distance * (45.0_f32.to_radians() * 0.5).tan();
        let px_to_world = (world_span_y / vh).max(0.02);
        let world_delta = Vec2::new(-delta_px.x * px_to_world, -delta_px.y * px_to_world * 1.18);
        self.target.x = (self.target.x + world_delta.x).clamp(-24.0, self.map_width + 24.0);
        self.target.z = (self.target.z + world_delta.y).clamp(-112.0, self.map_height + 56.0);

        // Запоминаем сглаженную скорость для лёгкой инерции при отпускании СКМ.
        if dt > 0.0005 {
            let inst_vel = (world_delta / dt).clamp_length_max(self.distance * 4.5);
            self.pan_velocity = self.pan_velocity.lerp(inst_vel, 0.35);
        }
    }

    pub fn zoom(&mut self, delta: f32) {
        let max_dist = (self.map_width.max(self.map_height) * 1.65).max(180.0);
        let min_dist = (self.map_width.max(self.map_height) * 0.06).max(24.0);
        let factor = (1.0 - delta * 0.14).clamp(0.55, 1.8);
        self.target_distance = (self.target_distance * factor).clamp(min_dist, max_dist);
    }

    /// Плавное обновление инерции движения (WASD/стрелки/бросок СКМ) и зума.
    pub fn update(&mut self, input_dir: Vec2, dragging_pan: bool, dt: f32) {
        let dt = dt.clamp(0.0, 0.05);
        if dt <= 0.0 {
            return;
        }

        // 1. Плавный экспоненциальный зум.
        let zoom_blend = 1.0 - (-12.0 * dt).exp();
        self.distance += (self.target_distance - self.distance) * zoom_blend;

        // 2. Инерционное перемещение (как в EU4 / CK3 / HoI4).
        if !dragging_pan {
            let speed = (self.distance * 1.15).max(85.0);
            if input_dir.length_squared() > 0.001 {
                let desired_vel = input_dir.normalize() * speed;
                let accel_blend = 1.0 - (-10.5 * dt).exp();
                self.pan_velocity = self.pan_velocity.lerp(desired_vel, accel_blend);
            } else {
                let damp = (-6.5 * dt).exp();
                self.pan_velocity *= damp;
                if self.pan_velocity.length_squared() < 0.25 {
                    self.pan_velocity = Vec2::ZERO;
                }
            }

            if self.pan_velocity != Vec2::ZERO {
                let next_x =
                    (self.target.x + self.pan_velocity.x * dt).clamp(-24.0, self.map_width + 24.0);
                let next_z = (self.target.z + self.pan_velocity.y * dt)
                    .clamp(-112.0, self.map_height + 56.0);
                // Обнуляем компоненту скорости при упоре в край карты, чтобы не «залипала».
                if (next_x == -24.0 && self.pan_velocity.x < 0.0)
                    || (next_x == self.map_width + 24.0 && self.pan_velocity.x > 0.0)
                {
                    self.pan_velocity.x = 0.0;
                }
                if (next_z == -112.0 && self.pan_velocity.y < 0.0)
                    || (next_z == self.map_height + 56.0 && self.pan_velocity.y > 0.0)
                {
                    self.pan_velocity.y = 0.0;
                }
                self.target.x = next_x;
                self.target.z = next_z;
            }
        }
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
        self.screen_to_world_xz_in_rect(
            screen_pos,
            ViewportRect::full(viewport_size.x, viewport_size.y),
            plane_y,
        )
    }

    /// Пересечение луча экрана внутри произвольного `viewport_rect` (например, центральной вкладки редактора).
    pub fn screen_to_world_xz_in_rect(
        &self,
        screen_pos: Vec2,
        rect: ViewportRect,
        plane_y: f32,
    ) -> Option<Vec2> {
        if rect.width <= 1.0 || rect.height <= 1.0 || !rect.contains(screen_pos) {
            return None;
        }
        let lx = screen_pos.x - rect.x;
        let ly = screen_pos.y - rect.y;
        let ndc_x = (2.0 * lx) / rect.width - 1.0;
        let ndc_y = 1.0 - (2.0 * ly) / rect.height;

        let inv = self.view_proj_with_aspect(rect.aspect()).inverse();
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

    /// Проецирует мировую позицию на экранные координаты viewport.
    pub fn world_to_screen(&self, world_pos: Vec3, viewport_size: Vec2) -> Option<Vec2> {
        if viewport_size.x <= 1.0 || viewport_size.y <= 1.0 {
            return None;
        }
        let clip = self.view_proj_with_aspect(viewport_size.x / viewport_size.y)
            * Vec4::new(world_pos.x, world_pos.y, world_pos.z, 1.0);
        if clip.w <= 1e-4 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        if ndc.z < 0.0 || ndc.z > 1.0 {
            return None;
        }
        if ndc.x < -1.0 || ndc.x > 1.0 || ndc.y < -1.0 || ndc.y > 1.0 {
            return None;
        }
        let sx = (ndc.x + 1.0) * 0.5 * viewport_size.x;
        let sy = (1.0 - ndc.y) * 0.5 * viewport_size.y;
        Some(Vec2::new(sx, sy))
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

    #[test]
    fn camera_raycast_respects_offset_viewport_rect() {
        let cam = StrategyCamera::new(16.0 / 9.0, 1024, 512);
        let rect = ViewportRect {
            x: 240.0,
            y: 42.0,
            width: 730.0,
            height: 620.0,
        };

        // Cursor outside viewport (on left browser panel) must return None.
        assert!(
            cam.screen_to_world_xz_in_rect(Vec2::new(100.0, 300.0), rect, 0.0)
                .is_none()
        );
        // Cursor above viewport (on top toolbar) must return None.
        assert!(
            cam.screen_to_world_xz_in_rect(Vec2::new(400.0, 20.0), rect, 0.0)
                .is_none()
        );

        // Center of offset viewport hits camera target (512, 256).
        let center = Vec2::new(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
        let hit = cam
            .screen_to_world_xz_in_rect(center, rect, 0.0)
            .expect("center of offset viewport must hit ground plane");
        assert!((hit.x - 512.0).abs() < 1.0);
        assert!((hit.y - 256.0).abs() < 1.0);
    }

    #[test]
    fn camera_pans_smoothly_with_inertia_and_smooth_zoom() {
        let mut cam = StrategyCamera::new(16.0 / 9.0, 1024, 512);
        let start_x = cam.target.x;
        let start_dist = cam.distance;

        // Hold right for 0.2s -> velocity builds up and camera moves right.
        for _ in 0..12 {
            cam.update(Vec2::new(1.0, 0.0), false, 1.0 / 60.0);
        }
        assert!(cam.target.x > start_x);
        assert!(cam.pan_velocity.x > 0.0);

        // Release keys -> camera continues gliding smoothly (inertia) and decelerates.
        let x_on_release = cam.target.x;
        let vel_on_release = cam.pan_velocity.x;
        cam.update(Vec2::ZERO, false, 1.0 / 60.0);
        assert!(cam.target.x > x_on_release);
        assert!(cam.pan_velocity.x < vel_on_release);

        // Eventually comes to a full stop.
        for _ in 0..180 {
            cam.update(Vec2::ZERO, false, 1.0 / 60.0);
        }
        assert_eq!(cam.pan_velocity, Vec2::ZERO);

        // Smooth zoom eases toward target_distance instead of snapping in 1 frame.
        cam.zoom(2.0);
        assert!(cam.target_distance < start_dist);
        cam.update(Vec2::ZERO, false, 1.0 / 60.0);
        assert!(cam.distance < start_dist && cam.distance > cam.target_distance);
    }
}
