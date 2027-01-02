impl super::EngineSession {
    /// Проецирует мировые координаты армий, боёв и маршрута выбранной армии на экран.
    pub fn project_military_overlays(
        &mut self,
        camera: &crate::camera::StrategyCamera,
        width: f32,
        height: f32,
    ) {
        let vp = glam::Vec2::new(width, height);
        let progress_values: Vec<(u32, f32)> = self
            .cached_game_ui_snapshot
            .armies
            .iter()
            .map(|army| {
                let member_id = army.member_ids.first().copied().unwrap_or(army.id);
                (
                    army.id,
                    self.army_render_progress(core_sim::ArmyId(member_id)),
                )
            })
            .collect();
        for army in &mut self.cached_game_ui_snapshot.armies {
            let member_id = army.member_ids.first().copied().unwrap_or(army.id);
            let pos = self
                .world
                .military
                .armies
                .get(&core_sim::ArmyId(member_id))
                .and_then(|world_army| {
                    let mut world_pos = self
                        .province_centers
                        .get(world_army.location as usize)
                        .copied()
                        .map(|(cx, cz)| {
                            glam::Vec3::new(
                                cx,
                                crate::height::sample_visual_height_y(
                                    &self.map.heights,
                                    self.map.width,
                                    self.map.height,
                                    self.map.sea_level,
                                    cx,
                                    cz,
                                ) + 0.9,
                                cz,
                            )
                        })?;
                    if !world_army.path.is_empty() {
                        let visual = progress_values
                            .iter()
                            .find(|(id, _)| *id == army.id)
                            .map(|(_, value)| *value)
                            .unwrap_or_else(|| {
                                (world_army.move_progress.raw() as f32
                                    / core_sim::Fixed64::SCALE as f32)
                                    .clamp(0.0, 1.0)
                            });
                        if let Some(sample) = crate::army_arrows::sample_army_path_pos(
                            &self.map,
                            &self.map.heights,
                            &self.province_centers,
                            world_army,
                            visual,
                            visual,
                        ) {
                            world_pos = sample;
                        }
                    }
                    camera.world_to_screen(world_pos, vp)
                });
            army.screen_pos = pos.map(|p| [p.x, p.y]);
        }
        for combat in &mut self.cached_game_ui_snapshot.combats {
            let pos = self
                .map
                .index_of_id(combat.province_id as u16)
                .and_then(|idx| self.province_centers.get(idx).copied())
                .and_then(|(cx, cz)| {
                    let y = crate::height::sample_visual_height_y(
                        &self.map.heights,
                        self.map.width,
                        self.map.height,
                        self.map.sea_level,
                        cx,
                        cz,
                    ) + 0.9;
                    camera.world_to_screen(glam::Vec3::new(cx, y, cz), vp)
                });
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
                    && let Some(sp) = {
                        let y = crate::height::sample_visual_height_y(
                            &self.map.heights,
                            self.map.width,
                            self.map.height,
                            self.map.sea_level,
                            cx,
                            cz,
                        ) + 0.9;
                        camera.world_to_screen(glam::Vec3::new(cx, y, cz), vp)
                    }
                {
                    pts.push([sp.x, sp.y]);
                }
            }
            self.cached_game_ui_snapshot.selected_army_path_screen = pts;
        }
    }
}
