use super::compute_province_centers;
use crate::editor_state::DirtyEntry;
use crate::map_painter::{
    BrushShape, DirtyRect, HeightBrushMode, PaintTool, StrokeAccumulator, apply_height_brush,
    apply_owner_brush, apply_province_pixels_brush, apply_stroke_delta, apply_terrain_brush,
    smooth_heights_in_rect,
};
use core_sim::{CsrGraph, Fixed64, WorldState};
use editor_ui::{
    MapBrushShapeKind, MapHeightModeKind, MapPaintToolKind, MapPainterParams, MapPainterSnapshot,
};
use vfs_parser::{
    DiagnosticReport, ProvinceDef, atomic_write_bytes, atomic_write_text,
    biome_code_to_terrain_name, build_sim_rules, bytes_hash, clear_all_autosaves,
    configure_world_from_catalog, dominant_terrain_for_province, encode_biomes_png,
    encode_heightmap_png, encode_provinces_png, list_autosaves, next_free_province_id,
    next_free_unique_rgb, province_pixel_counts, rebuild_adjacency_edges,
    serialize_definitions_toml_with_biomes, validate_map_before_save,
};

impl super::EngineSession {
    #[cfg(feature = "editor")]
    pub(super) fn refresh_map_pixel_and_choice_caches(&mut self) {
        self.cached_province_pixel_counts = province_pixel_counts(&self.map);
        self.cached_province_choices = self
            .map
            .definitions
            .iter()
            .map(|d| (d.id, d.name.clone(), d.is_sea))
            .collect();
        self.cached_ui_key = (u64::MAX, u64::MAX, u64::MAX, 0);
    }

    #[cfg(feature = "editor")]
    pub fn map_painter_snapshot(&self) -> MapPainterSnapshot {
        let active_idx = self.map.index_of_id(self.brush.active_province_id);
        let active_province_pixels = active_idx
            .and_then(|i| self.cached_province_pixel_counts.get(i).copied())
            .unwrap_or(0);
        MapPainterSnapshot {
            params: MapPainterParams {
                tool: match self.brush.tool {
                    PaintTool::Select => MapPaintToolKind::Select,
                    PaintTool::Owner => MapPaintToolKind::Owner,
                    PaintTool::Terrain => MapPaintToolKind::Terrain,
                    PaintTool::Height => MapPaintToolKind::Height,
                    PaintTool::ProvincePixels => MapPaintToolKind::ProvincePixels,
                },
                shape: match self.brush.shape {
                    BrushShape::Circle => MapBrushShapeKind::Circle,
                    BrushShape::SoftNoise => MapBrushShapeKind::SoftNoise,
                    BrushShape::Square => MapBrushShapeKind::Square,
                    BrushShape::Scatter => MapBrushShapeKind::Scatter,
                },
                radius_px: self.brush.radius_px,
                strength: self.brush.strength,
                hardness: self.brush.hardness,
                active_owner_id: self.brush.active_owner_id,
                active_terrain: self.brush.active_terrain.clone(),
                active_province_id: self.brush.active_province_id,
                height_mode: match self.brush.height_mode {
                    HeightBrushMode::Raise => MapHeightModeKind::Raise,
                    HeightBrushMode::Lower => MapHeightModeKind::Lower,
                    HeightBrushMode::Smooth => MapHeightModeKind::Smooth,
                    HeightBrushMode::Flatten => MapHeightModeKind::Flatten,
                },
                lock_sea_land: self.brush.lock_sea_land,
                auto_update_province_terrain: self.brush.auto_update_province_terrain,
            },
            active_province_pixels,
            undo_len: self.undo_stack.undo_len(),
            redo_len: self.undo_stack.redo_len(),
            map_dirty: self.map_dirty,
            map_conflict_on_disk: self.map_conflict_on_disk,
            province_choices: self.cached_province_choices.clone(),
        }
    }

    #[cfg(feature = "editor")]
    pub fn apply_map_painter_params(&mut self, p: MapPainterParams) {
        self.brush.tool = match p.tool {
            MapPaintToolKind::Select => PaintTool::Select,
            MapPaintToolKind::Owner => PaintTool::Owner,
            MapPaintToolKind::Terrain => PaintTool::Terrain,
            MapPaintToolKind::Height => PaintTool::Height,
            MapPaintToolKind::ProvincePixels => PaintTool::ProvincePixels,
        };
        self.brush.shape = match p.shape {
            MapBrushShapeKind::Circle => BrushShape::Circle,
            MapBrushShapeKind::SoftNoise => BrushShape::SoftNoise,
            MapBrushShapeKind::Square => BrushShape::Square,
            MapBrushShapeKind::Scatter => BrushShape::Scatter,
        };
        self.brush.radius_px = p.radius_px.clamp(1.0, 64.0);
        self.brush.strength = p.strength.clamp(0.01, 1.0);
        self.brush.hardness = p.hardness.clamp(0.05, 1.0);
        self.brush.active_owner_id = p.active_owner_id;
        self.brush.active_terrain = p.active_terrain;
        self.brush.active_province_id = p.active_province_id;
        self.brush.height_mode = match p.height_mode {
            MapHeightModeKind::Raise => HeightBrushMode::Raise,
            MapHeightModeKind::Lower => HeightBrushMode::Lower,
            MapHeightModeKind::Smooth => HeightBrushMode::Smooth,
            MapHeightModeKind::Flatten => HeightBrushMode::Flatten,
        };
        self.brush.lock_sea_land = p.lock_sea_land;
        self.brush.auto_update_province_terrain = p.auto_update_province_terrain;
        if !self.brush.tool.is_brush() {
            self.brush_world_pos = None;
        }
    }

    #[cfg(feature = "editor")]
    pub fn begin_brush_stroke(&mut self, wx: f32, wz: f32) {
        if !self.brush.tool.is_brush() {
            return;
        }
        let px = wx
            .floor()
            .clamp(0.0, self.map.width.saturating_sub(1) as f32) as usize;
        let pz = wz
            .floor()
            .clamp(0.0, self.map.height.saturating_sub(1) as f32) as usize;
        let idx = pz * (self.map.width as usize) + px;
        self.flatten_target_height = self.map.heights.get(idx).copied().unwrap_or(20_000);
        self.active_stroke = Some(StrokeAccumulator::new());
        self.continue_brush_stroke(wx, wz);
    }

    #[cfg(feature = "editor")]
    pub fn continue_brush_stroke(&mut self, wx: f32, wz: f32) {
        let Some(mut acc) = self.active_stroke.take() else {
            return;
        };
        match self.brush.tool {
            PaintTool::Select => {}
            PaintTool::Owner => {
                if apply_owner_brush(
                    &mut self.map,
                    &mut self.world,
                    wx,
                    wz,
                    &self.brush,
                    &mut acc,
                ) {
                    self.province_dirty = true;
                    self.map_dirty = true;
                }
            }
            PaintTool::Terrain => {
                let (b_rect, h_rect) =
                    apply_terrain_brush(&mut self.map, wx, wz, &self.brush, &mut acc);
                if let Some(rect) = b_rect {
                    DirtyRect::merge_into(&mut self.biomes_dirty_rect, rect);
                    self.map_dirty = true;
                }
                if let Some(rect) = h_rect {
                    DirtyRect::merge_into(&mut self.height_dirty_rect, rect);
                    self.map_dirty = true;
                }
            }
            PaintTool::Height => {
                if let Some(rect) = apply_height_brush(
                    &mut self.map,
                    wx,
                    wz,
                    &self.brush,
                    self.flatten_target_height,
                    &mut acc,
                ) {
                    DirtyRect::merge_into(&mut self.height_dirty_rect, rect);
                    self.map_dirty = true;
                }
            }
            PaintTool::ProvincePixels => {
                if let Some(rect) =
                    apply_province_pixels_brush(&mut self.map, wx, wz, &self.brush, &mut acc)
                {
                    DirtyRect::merge_into(&mut self.province_pixels_dirty_rect, rect);
                    self.map_dirty = true;
                }
            }
        }
        self.active_stroke = Some(acc);
    }

    #[cfg(feature = "editor")]
    pub fn end_brush_stroke(&mut self) {
        let Some(mut acc) = self.active_stroke.take() else {
            return;
        };
        let touched_owner = acc.touched_owner;
        let touched_biome = acc.touched_biome;
        let touched_height = acc.touched_height;
        let touched_pixels = acc.touched_pixels;

        if touched_biome && self.brush.auto_update_province_terrain {
            let pids: Vec<u16> = acc.touched_biome_provinces.iter().copied().collect();
            for pid in pids {
                if let Some(dom) = dominant_terrain_for_province(&self.map, pid)
                    && let Some(idx) = self.map.index_of_id(pid)
                    && let Some(def) = self.map.definitions.get_mut(idx)
                    && !def.is_sea
                    && def.terrain != dom
                {
                    let old_t = def.terrain.clone();
                    let owner = def.owner_id;
                    def.terrain = dom.to_string();
                    acc.record_meta(pid, owner, owner, &old_t, dom);
                }
            }
        }
        let touched_terrain = acc.touched_terrain;

        let delta = acc.finish();
        if delta.is_empty() {
            return;
        }
        self.undo_stack.push(delta);
        self.map_dirty = true;

        if touched_owner {
            self.borders_dirty = true;
            self.province_dirty = true;
        }
        if touched_biome || touched_terrain {
            self.props_dirty = true;
            if touched_terrain {
                self.province_dirty = true;
            }
        }
        if touched_height {
            self.borders_dirty = true;
            self.props_dirty = true;
        }
        if touched_pixels {
            self.map.adjacency_edges = rebuild_adjacency_edges(
                self.map.width,
                self.map.height,
                &self.map.province_ids,
                &self.map.definitions,
            );
            self.rebuild_world_from_current_map(None);
            self.refresh_map_pixel_and_choice_caches();
            self.borders_dirty = true;
            self.props_dirty = true;
            self.province_dirty = true;
        }
        if touched_owner || touched_terrain {
            self.cached_ui_key = (u64::MAX, u64::MAX, u64::MAX, 0);
        }
    }

    #[cfg(feature = "editor")]
    pub fn apply_eyedropper(&mut self, wx: f32, wz: f32) {
        let px = wx
            .floor()
            .clamp(0.0, self.map.width.saturating_sub(1) as f32) as usize;
        let pz = wz
            .floor()
            .clamp(0.0, self.map.height.saturating_sub(1) as f32) as usize;
        let idx = pz * (self.map.width as usize) + px;
        if let Some(&h) = self.map.heights.get(idx) {
            self.flatten_target_height = h;
        }
        let pixel_biome = self
            .map
            .biomes
            .get(idx)
            .copied()
            .map(biome_code_to_terrain_name);
        let pid = self.map.province_ids.get(idx).copied().unwrap_or(0);
        if let Some(def) = self.map.definition_of_id(pid) {
            self.brush.active_province_id = def.id;
            self.brush.active_owner_id = def.owner_id;
            self.brush.active_terrain = pixel_biome.unwrap_or(def.terrain.as_str()).to_string();
            self.selected_province = Some(def.id);
            self.status_banner = Some(format!(
                "Пипетка: #{} ({}, владелец #{}, биом {})",
                def.id, def.name, def.owner_id, self.brush.active_terrain
            ));
        }
    }

    #[cfg(feature = "editor")]
    pub fn undo_map_stroke(&mut self) {
        self.end_brush_stroke();
        let Some(delta) = self.undo_stack.pop_undo() else {
            return;
        };
        let res = apply_stroke_delta(&mut self.map, &delta, false);
        self.apply_delta_side_effects(res, "Отменён мазок карты");
    }

    #[cfg(feature = "editor")]
    pub fn redo_map_stroke(&mut self) {
        self.end_brush_stroke();
        let Some(delta) = self.undo_stack.pop_redo() else {
            return;
        };
        let res = apply_stroke_delta(&mut self.map, &delta, true);
        self.apply_delta_side_effects(res, "Повторён мазок карты");
    }

    #[cfg(feature = "editor")]
    fn apply_delta_side_effects(&mut self, res: crate::map_painter::ApplyDeltaResult, label: &str) {
        self.map_dirty = true;
        if let Some(hr) = res.height_dirty {
            DirtyRect::merge_into(&mut self.height_dirty_rect, hr);
            self.borders_dirty = true;
            self.props_dirty = true;
        }
        if let Some(pr) = res.pixels_dirty {
            DirtyRect::merge_into(&mut self.province_pixels_dirty_rect, pr);
            self.borders_dirty = true;
            self.props_dirty = true;
        }
        if let Some(br) = res.biomes_dirty {
            DirtyRect::merge_into(&mut self.biomes_dirty_rect, br);
            self.props_dirty = true;
        }
        if res.owner_changed || res.terrain_changed {
            self.province_dirty = true;
            if res.owner_changed {
                self.borders_dirty = true;
            }
            if res.terrain_changed {
                self.props_dirty = true;
            }
        }
        if res.defs_changed || res.pixels_dirty.is_some() {
            self.map.adjacency_edges = rebuild_adjacency_edges(
                self.map.width,
                self.map.height,
                &self.map.province_ids,
                &self.map.definitions,
            );
            self.definitions_dirty = true;
            self.rebuild_world_from_current_map(Some(label));
            self.refresh_map_pixel_and_choice_caches();
        } else {
            for (idx, def) in self.map.definitions.iter().enumerate() {
                if let Some(slot) = self.world.owners.get_mut(idx) {
                    *slot = def.owner_id;
                }
            }
            self.cached_ui_key = (u64::MAX, u64::MAX, u64::MAX, 0);
            self.status_banner = Some(label.to_string());
        }
    }

    #[cfg(feature = "editor")]
    pub fn set_province_is_sea(&mut self, prov_id: u16, to_sea: bool) {
        let Some(idx) = self.map.index_of_id(prov_id) else {
            return;
        };
        if self.map.definitions[idx].is_sea == to_sea {
            return;
        }
        let old_owner = self.map.definitions[idx].owner_id;
        let old_terrain = self.map.definitions[idx].terrain.clone();
        let old_is_sea = self.map.definitions[idx].is_sea;
        let old_tax = self.map.definitions[idx].base_tax;

        let (new_owner, new_terrain, new_tax, target_biome) = if to_sea {
            (0u16, "sea".to_string(), 0i64, vfs_parser::BIOME_SEA)
        } else {
            let terrain = if self.brush.active_terrain == "sea" {
                "plains".to_string()
            } else {
                self.brush.active_terrain.clone()
            };
            let b = vfs_parser::terrain_name_to_biome_code(&terrain);
            (self.brush.active_owner_id, terrain, 10_000i64, b)
        };

        let mut acc = StrokeAccumulator::new();
        {
            let def = &mut self.map.definitions[idx];
            def.is_sea = to_sea;
            def.owner_id = new_owner;
            def.terrain = new_terrain.clone();
            def.base_tax = new_tax;
        }
        acc.record_meta_full(
            prov_id,
            old_owner,
            new_owner,
            &old_terrain,
            &new_terrain,
            old_is_sea,
            to_sea,
            old_tax,
            new_tax,
        );

        let w = self.map.width;
        let sea_lvl = self.map.sea_level;
        let target_h = if to_sea {
            sea_lvl.saturating_sub(2_400)
        } else {
            sea_lvl.saturating_add(2_100)
        };
        let mut h_dirty: Option<DirtyRect> = None;
        let mut b_dirty: Option<DirtyRect> = None;

        for px_idx in 0..self.map.province_ids.len() {
            if self.map.province_ids[px_idx] != prov_id {
                continue;
            }
            let x = (px_idx as u32) % w;
            let y = (px_idx as u32) / w;
            let r = DirtyRect {
                x0: x,
                y0: y,
                x1: x + 1,
                y1: y + 1,
            };
            if let Some(b_slot) = self.map.biomes.get_mut(px_idx) {
                let old_b = *b_slot;
                if old_b != target_biome {
                    *b_slot = target_biome;
                    acc.record_biome(px_idx, old_b, target_biome, prov_id);
                    DirtyRect::merge_into(&mut b_dirty, r);
                }
            }
            if let Some(h_slot) = self.map.heights.get_mut(px_idx) {
                let old_h = *h_slot;
                let should_move = if to_sea {
                    old_h > target_h
                } else {
                    old_h < target_h
                };
                if should_move {
                    *h_slot = target_h;
                    acc.record_height(px_idx, old_h, target_h);
                    DirtyRect::merge_into(&mut h_dirty, r);
                }
            }
        }

        if let Some(hr) = h_dirty {
            let smoothed = smooth_heights_in_rect(&mut self.map, hr, 4, &mut acc);
            DirtyRect::merge_into(&mut h_dirty, smoothed);
        }

        self.undo_stack.push(acc.finish());
        self.map.adjacency_edges = rebuild_adjacency_edges(
            self.map.width,
            self.map.height,
            &self.map.province_ids,
            &self.map.definitions,
        );
        let msg = if to_sea {
            format!(
                "Провинция #{} переведена в морскую (Ctrl+Z — отменить)",
                prov_id
            )
        } else {
            format!(
                "Провинция #{} переведена в сухопутную (Ctrl+Z — отменить)",
                prov_id
            )
        };
        self.rebuild_world_from_current_map(Some(&msg));
        self.refresh_map_pixel_and_choice_caches();
        if let Some(hr) = h_dirty {
            DirtyRect::merge_into(&mut self.height_dirty_rect, hr);
        }
        if let Some(br) = b_dirty {
            DirtyRect::merge_into(&mut self.biomes_dirty_rect, br);
        }
        self.map_dirty = true;
        self.definitions_dirty = true;
        self.province_dirty = true;
        self.borders_dirty = true;
        self.props_dirty = true;
    }

    #[cfg(feature = "editor")]
    pub fn create_new_province(&mut self, is_sea: bool) {
        let id = next_free_province_id(&self.map);
        let rgb = next_free_unique_rgb(&self.map);
        let (owner_id, terrain, base_tax, name) = if is_sea {
            (0, "sea".to_string(), 0, format!("Море #{}", id))
        } else {
            let terrain = if self.brush.active_terrain == "sea" {
                "plains".to_string()
            } else {
                self.brush.active_terrain.clone()
            };
            (
                self.brush.active_owner_id,
                terrain,
                10_000,
                format!("Провинция #{}", id),
            )
        };
        let def = ProvinceDef {
            id,
            rgb,
            is_sea,
            owner_id,
            name,
            terrain,
            base_tax,
            rgo_good: None,
            rgo_output: None,
        };
        self.map.definitions.push(def.clone());
        self.map.definitions.sort_by_key(|d| d.id);

        let mut acc = StrokeAccumulator::new();
        acc.record_created_province(def);
        self.undo_stack.push(acc.finish());

        self.map.adjacency_edges = rebuild_adjacency_edges(
            self.map.width,
            self.map.height,
            &self.map.province_ids,
            &self.map.definitions,
        );
        self.rebuild_world_from_current_map(Some(&format!(
            "Создана провинция #{} — симуляция перезапущена, закрасьте область кистью «Границы»",
            id
        )));
        self.brush.active_province_id = id;
        self.brush.tool = PaintTool::ProvincePixels;
        self.selected_province = Some(id);
        self.refresh_map_pixel_and_choice_caches();
        self.map_dirty = true;
        self.definitions_dirty = true;
        self.province_dirty = true;
    }

    #[cfg(feature = "editor")]
    fn rebuild_world_from_current_map(&mut self, msg: Option<&str>) {
        let edges: Vec<(u32, u32, Fixed64, u32)> = self
            .map
            .adjacency_edges
            .iter()
            .map(|e| (e.a, e.b, Fixed64::from_raw(e.cost_raw), e.flags))
            .collect();
        let province_count = self.map.definitions.len();
        let graph = CsrGraph::from_edges(province_count, &edges);
        let mut owners = Vec::with_capacity(province_count);
        let mut taxes = Vec::with_capacity(province_count);
        let mut max_owner: u16 = 5;
        for def in &self.map.definitions {
            owners.push(def.owner_id);
            taxes.push(Fixed64::from_raw(def.base_tax));
            if def.owner_id > max_owner {
                max_owner = def.owner_id;
            }
        }
        for c in &self.catalog.countries {
            if c.map_owner_id > max_owner {
                max_owner = c.map_owner_id;
            }
        }
        let country_count = (max_owner as usize) + 1;
        let mut new_world =
            WorldState::from_map_data(province_count, country_count, owners, taxes, graph, 42);
        let mut diag = DiagnosticReport::new();
        let rules = build_sim_rules(&self.catalog, &mut diag);
        if let Err(err) =
            configure_world_from_catalog(&mut new_world, &self.map, &self.catalog, rules)
        {
            diag.push_error(
                "SIM_INIT_FAILED",
                format!("configure_world_from_catalog failed: {}", err),
                None,
            );
        }
        self.world = new_world;
        self.province_centers = compute_province_centers(&self.map);
        if let Some(m) = msg {
            self.status_banner = Some(m.to_string());
        }
    }

    #[cfg(feature = "editor")]
    pub fn save_map_changes(&mut self) -> bool {
        let mut diag = DiagnosticReport::new();
        validate_map_before_save(&self.map, &mut diag);
        if diag.has_errors() {
            self.diagnostics = diag;
            self.status_banner =
                Some("Сохранение карты отменено: ошибки валидации в консоли".to_string());
            return false;
        }
        let prov_bytes = match encode_provinces_png(&self.map) {
            Ok(b) => b,
            Err(err) => {
                self.status_banner = Some(err);
                return false;
            }
        };
        let hm_bytes = match encode_heightmap_png(&self.map) {
            Ok(b) => b,
            Err(err) => {
                self.status_banner = Some(err);
                return false;
            }
        };
        let biomes_bytes = match encode_biomes_png(&self.map) {
            Ok(b) => b,
            Err(err) => {
                self.status_banner = Some(err);
                return false;
            }
        };
        let (prov_name, hm_name, biomes_name) = self.saved_map_filenames.clone();
        let defs_toml = match serialize_definitions_toml_with_biomes(
            &self.map,
            &prov_name,
            &hm_name,
            &biomes_name,
        ) {
            Ok(s) => s,
            Err(err) => {
                self.status_banner = Some(err);
                return false;
            }
        };

        let entry_map = self
            .vfs
            .manifest
            .simulation
            .entry_map
            .trim_end_matches('/')
            .to_string();
        let base_dir = self
            .project_dir
            .join(&self.vfs.manifest.paths.base_game)
            .join(&entry_map);

        let prov_path = base_dir.join(&prov_name);
        let hm_path = base_dir.join(&hm_name);
        let biomes_path = base_dir.join(&biomes_name);
        let defs_path = base_dir.join("definitions.toml");

        if let Err(err) = atomic_write_bytes(&prov_path, &prov_bytes) {
            self.status_banner = Some(format!("Ошибка записи {}: {err}", prov_name));
            return false;
        }
        if let Err(err) = atomic_write_bytes(&hm_path, &hm_bytes) {
            self.status_banner = Some(format!("Ошибка записи {}: {err}", hm_name));
            return false;
        }
        if let Err(err) = atomic_write_bytes(&biomes_path, &biomes_bytes) {
            self.status_banner = Some(format!("Ошибка записи {}: {err}", biomes_name));
            return false;
        }
        if let Err(err) = atomic_write_text(&defs_path, &defs_toml) {
            self.status_banner = Some(format!("Ошибка записи definitions.toml: {err}"));
            return false;
        }

        if let Some(w) = self.hot_reload.as_mut() {
            w.record_self_write(&format!("{entry_map}/{prov_name}"), bytes_hash(&prov_bytes));
            w.record_self_write(&format!("{entry_map}/{hm_name}"), bytes_hash(&hm_bytes));
            w.record_self_write(
                &format!("{entry_map}/{biomes_name}"),
                bytes_hash(&biomes_bytes),
            );
            w.record_self_write(
                &format!("{entry_map}/definitions.toml"),
                bytes_hash(defs_toml.as_bytes()),
            );
        }

        self.diagnostics = diag;
        self.map_dirty = false;
        self.map_conflict_on_disk = false;
        true
    }

    #[cfg(feature = "editor")]
    pub fn discard_map_changes(&mut self) {
        self.active_stroke = None;
        self.undo_stack.clear();
        self.map_dirty = false;
        self.map_conflict_on_disk = false;
        self.reload_catalog_from_disk();
    }

    #[cfg(feature = "editor")]
    pub fn restore_autosaves(&mut self) {
        match list_autosaves(&self.project_dir) {
            Ok(entries) => {
                let count = entries.len();
                for entry in entries {
                    let is_new = self.vfs.resolve(&entry.rel_path).is_none();
                    let target_layer = self
                        .vfs
                        .layer_of(&entry.rel_path)
                        .unwrap_or("base")
                        .to_string();
                    self.dirty_queue.stage(DirtyEntry {
                        rel_path: entry.rel_path,
                        target_layer,
                        disk_base_hash: None,
                        pending_content: entry.content,
                        entity_kind: None,
                        entity_id: None,
                        is_new,
                        is_delete: false,
                        conflict_on_disk: false,
                    });
                }
                self.pending_autosaves.clear();
                self.status_banner = Some(format!("Восстановлено автосохранений: {count}"));
            }
            Err(err) => {
                self.status_banner = Some(format!("Ошибка чтения .autosave/: {err}"));
            }
        }
    }

    #[cfg(feature = "editor")]
    pub fn clear_autosaves(&mut self) {
        let _ = clear_all_autosaves(&self.project_dir);
        self.pending_autosaves.clear();
        self.status_banner = Some("Автосохранения удалены".to_string());
    }
}
