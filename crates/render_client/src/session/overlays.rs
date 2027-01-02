impl super::EngineSession {
    /// Проецирует мировые координаты армий, боёв и маршрута выбранной армии на экран.
    pub fn project_military_overlays(
        &mut self,
        camera: &crate::camera::StrategyCamera,
        width: f32,
        height: f32,
    ) {
        let vp = glam::Vec2::new(width, height);
        for army in &mut self.cached_game_ui_snapshot.armies {
            let pos = self
                .map
                .index_of_id(army.province_id as u16)
                .and_then(|idx| self.province_centers.get(idx).copied())
                .and_then(|(cx, cz)| camera.world_to_screen(glam::Vec3::new(cx, 1.0, cz), vp));
            army.screen_pos = pos.map(|p| [p.x, p.y]);
        }
        for combat in &mut self.cached_game_ui_snapshot.combats {
            let pos = self
                .map
                .index_of_id(combat.province_id as u16)
                .and_then(|idx| self.province_centers.get(idx).copied())
                .and_then(|(cx, cz)| camera.world_to_screen(glam::Vec3::new(cx, 1.0, cz), vp));
            combat.screen_pos = pos.map(|p| [p.x, p.y]);
        }
        self.cached_game_ui_snapshot
            .selected_army_path_screen
            .clear();
        if let Some(sel_id) = self.selected_army
            && let Some(army) = self
                .cached_game_ui_snapshot
                .armies
                .iter()
                .find(|a| a.id == sel_id)
        {
            let mut pts = Vec::new();
            if let Some(sp) = army.screen_pos {
                pts.push(sp);
            }
            for &pid in &army.path_provinces {
                if let Some(idx) = self.map.index_of_id(pid as u16)
                    && let Some(&(cx, cz)) = self.province_centers.get(idx)
                    && let Some(sp) = camera.world_to_screen(glam::Vec3::new(cx, 1.0, cz), vp)
                {
                    pts.push([sp.x, sp.y]);
                }
            }
            self.cached_game_ui_snapshot.selected_army_path_screen = pts;
        }
    }
}
