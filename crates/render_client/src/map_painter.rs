//! Чистая логика кистей Map Painter и компактного дельта-стека Undo/Redo.
//!
//! Компилируется строго за фичей `editor`. Не зависит от `egui` и `wgpu`,
//! чтобы удобно покрываться юнит-тестами.

use core_sim::{Command, Fixed64, WorldState};
use std::collections::{BTreeMap, BTreeSet};
use vfs_parser::{BIOME_SEA, LoadedMap, ProvinceDef, terrain_name_to_biome_code};

/// Максимальное число мазков в стеке Undo/Redo.
pub const MAX_UNDO_STROKES: usize = 64;

/// Активный инструмент на 3D-карте.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PaintTool {
    #[default]
    Select,
    Owner,
    Terrain,
    Height,
    ProvincePixels,
}

impl PaintTool {
    pub const fn is_brush(self) -> bool {
        !matches!(self, Self::Select)
    }

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::Select => "Выбор",
            Self::Owner => "Владелец",
            Self::Terrain => "Биом",
            Self::Height => "Рельеф",
            Self::ProvincePixels => "Границы",
        }
    }
}

/// Режим кисти рельефа `heightmap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HeightBrushMode {
    #[default]
    Raise,
    Lower,
    Smooth,
    Flatten,
}

impl HeightBrushMode {
    pub const ALL: [Self; 4] = [Self::Raise, Self::Lower, Self::Smooth, Self::Flatten];

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::Raise => "Поднять",
            Self::Lower => "Опустить",
            Self::Smooth => "Сгладить",
            Self::Flatten => "Выровнять",
        }
    }
}

/// Форма кисти Map Painter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BrushShape {
    #[default]
    Circle,
    SoftNoise,
    Square,
    Scatter,
}

impl BrushShape {
    pub const ALL: [Self; 4] = [Self::Circle, Self::SoftNoise, Self::Square, Self::Scatter];

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::Circle => "Круг",
            Self::SoftNoise => "Шум",
            Self::Square => "Квадрат",
            Self::Scatter => "Брызги",
        }
    }
}

/// Настройки кисти Map Painter.
#[derive(Clone, Debug, PartialEq)]
pub struct MapBrushSettings {
    pub tool: PaintTool,
    pub shape: BrushShape,
    pub radius_px: f32,
    pub strength: f32,
    /// Жёсткость края кисти (`0.05` — очень мягкий край, `1.0` — жёсткий край).
    pub hardness: f32,
    pub active_owner_id: u16,
    pub active_terrain: String,
    pub active_province_id: u16,
    pub height_mode: HeightBrushMode,
    pub lock_sea_land: bool,
    pub auto_update_province_terrain: bool,
}

impl Default for MapBrushSettings {
    fn default() -> Self {
        Self {
            tool: PaintTool::Select,
            shape: BrushShape::SoftNoise,
            radius_px: 14.0,
            strength: 0.35,
            hardness: 0.45,
            active_owner_id: 1,
            active_terrain: "plains".to_string(),
            active_province_id: 1,
            height_mode: HeightBrushMode::Raise,
            lock_sea_land: true,
            auto_update_province_terrain: true,
        }
    }
}

/// Полуоткрытый прямоугольник изменённых пикселей `[x0..x1, y0..y1]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyRect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl DirtyRect {
    pub fn union(self, other: Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    pub fn merge_into(target: &mut Option<Self>, other: Self) {
        *target = Some(match *target {
            Some(existing) => existing.union(other),
            None => other,
        });
    }

    pub fn is_empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
}

/// Дельта метаданных одной провинции (владелец / биом / статус суша↔море / базовый налог).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvinceMetaDelta {
    pub prov_id: u16,
    pub old_owner: u16,
    pub new_owner: u16,
    pub old_terrain: String,
    pub new_terrain: String,
    pub old_is_sea: bool,
    pub new_is_sea: bool,
    pub old_base_tax: i64,
    pub new_base_tax: i64,
}

/// Дельта одного пикселя карты высот `L16`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeightPixelDelta {
    pub idx: usize,
    pub old_h: u16,
    pub new_h: u16,
}

/// Дельта одного пикселя маски провинций `R16Uint`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProvincePixelDelta {
    pub idx: usize,
    pub old_pid: u16,
    pub new_pid: u16,
}

/// Дельта одного пикселя слоя биомов `R8Uint`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BiomePixelDelta {
    pub idx: usize,
    pub old_b: u8,
    pub new_b: u8,
}

/// Завершённая дельта одного мазка кисти (или создания провинции).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StrokeDelta {
    pub province_meta: Vec<ProvinceMetaDelta>,
    pub height_pixels: Vec<HeightPixelDelta>,
    pub province_pixels: Vec<ProvincePixelDelta>,
    pub biome_pixels: Vec<BiomePixelDelta>,
    pub created_provinces: Vec<ProvinceDef>,
}

impl StrokeDelta {
    pub fn is_empty(&self) -> bool {
        self.province_meta.is_empty()
            && self.height_pixels.is_empty()
            && self.province_pixels.is_empty()
            && self.biome_pixels.is_empty()
            && self.created_provinces.is_empty()
    }
}

/// Аккумулятор изменений одного непрерывного мазка (между `mouse_down` и `mouse_up`).
///
/// Гарантирует отсутствие дубликатов по `prov_id` / `idx` и сохраняет строго исходное
/// значение `old_*` до начала мазка.
#[derive(Clone, Debug, Default)]
pub struct StrokeAccumulator {
    meta: BTreeMap<u16, ProvinceMetaDelta>,
    heights: BTreeMap<usize, HeightPixelDelta>,
    pixels: BTreeMap<usize, ProvincePixelDelta>,
    biomes: BTreeMap<usize, BiomePixelDelta>,
    created: Vec<ProvinceDef>,
    pub touched_owner: bool,
    pub touched_terrain: bool,
    pub touched_height: bool,
    pub touched_pixels: bool,
    pub touched_biome: bool,
    pub touched_biome_provinces: BTreeSet<u16>,
}

impl StrokeAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_meta(
        &mut self,
        prov_id: u16,
        old_owner: u16,
        new_owner: u16,
        old_terrain: &str,
        new_terrain: &str,
    ) {
        self.record_meta_full(
            prov_id,
            old_owner,
            new_owner,
            old_terrain,
            new_terrain,
            false,
            false,
            0,
            0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_meta_full(
        &mut self,
        prov_id: u16,
        old_owner: u16,
        new_owner: u16,
        old_terrain: &str,
        new_terrain: &str,
        old_is_sea: bool,
        new_is_sea: bool,
        old_base_tax: i64,
        new_base_tax: i64,
    ) {
        if old_owner == new_owner
            && old_terrain == new_terrain
            && old_is_sea == new_is_sea
            && old_base_tax == new_base_tax
        {
            return;
        }
        let entry = self
            .meta
            .entry(prov_id)
            .or_insert_with(|| ProvinceMetaDelta {
                prov_id,
                old_owner,
                new_owner: old_owner,
                old_terrain: old_terrain.to_string(),
                new_terrain: old_terrain.to_string(),
                old_is_sea,
                new_is_sea: old_is_sea,
                old_base_tax,
                new_base_tax: old_base_tax,
            });
        entry.new_owner = new_owner;
        entry.new_terrain = new_terrain.to_string();
        entry.new_is_sea = new_is_sea;
        entry.new_base_tax = new_base_tax;
        if old_owner != new_owner {
            self.touched_owner = true;
        }
        if old_terrain != new_terrain || old_is_sea != new_is_sea {
            self.touched_terrain = true;
        }
    }

    pub fn record_height(&mut self, idx: usize, old_h: u16, new_h: u16) {
        if old_h == new_h {
            return;
        }
        let entry = self.heights.entry(idx).or_insert(HeightPixelDelta {
            idx,
            old_h,
            new_h: old_h,
        });
        entry.new_h = new_h;
        self.touched_height = true;
    }

    pub fn record_pixel(&mut self, idx: usize, old_pid: u16, new_pid: u16) {
        if old_pid == new_pid {
            return;
        }
        let entry = self.pixels.entry(idx).or_insert(ProvincePixelDelta {
            idx,
            old_pid,
            new_pid: old_pid,
        });
        entry.new_pid = new_pid;
        self.touched_pixels = true;
    }

    pub fn record_biome(&mut self, idx: usize, old_b: u8, new_b: u8, prov_id: u16) {
        if old_b == new_b {
            return;
        }
        let entry = self.biomes.entry(idx).or_insert(BiomePixelDelta {
            idx,
            old_b,
            new_b: old_b,
        });
        entry.new_b = new_b;
        self.touched_biome = true;
        if prov_id != 0 {
            self.touched_biome_provinces.insert(prov_id);
        }
    }

    pub fn record_created_province(&mut self, def: ProvinceDef) {
        self.created.push(def);
    }

    pub fn finish(self) -> StrokeDelta {
        let province_meta = self
            .meta
            .into_values()
            .filter(|d| {
                d.old_owner != d.new_owner
                    || d.old_terrain != d.new_terrain
                    || d.old_is_sea != d.new_is_sea
                    || d.old_base_tax != d.new_base_tax
            })
            .collect();
        let height_pixels = self
            .heights
            .into_values()
            .filter(|d| d.old_h != d.new_h)
            .collect();
        let province_pixels = self
            .pixels
            .into_values()
            .filter(|d| d.old_pid != d.new_pid)
            .collect();
        let biome_pixels = self
            .biomes
            .into_values()
            .filter(|d| d.old_b != d.new_b)
            .collect();
        StrokeDelta {
            province_meta,
            height_pixels,
            province_pixels,
            biome_pixels,
            created_provinces: self.created,
        }
    }
}

/// Компактный дельта-стек Undo/Redo для мазков карты.
#[derive(Clone, Debug, Default)]
pub struct MapUndoStack {
    undo_buf: Vec<StrokeDelta>,
    redo_buf: Vec<StrokeDelta>,
    max_len: usize,
}

impl MapUndoStack {
    pub fn new(max_len: usize) -> Self {
        Self {
            undo_buf: Vec::new(),
            redo_buf: Vec::new(),
            max_len: max_len.max(1),
        }
    }

    pub fn push(&mut self, delta: StrokeDelta) {
        if delta.is_empty() {
            return;
        }
        self.redo_buf.clear();
        if self.undo_buf.len() >= self.max_len {
            let overflow = self.undo_buf.len() + 1 - self.max_len;
            self.undo_buf.drain(0..overflow);
        }
        self.undo_buf.push(delta);
    }

    pub fn pop_undo(&mut self) -> Option<StrokeDelta> {
        let delta = self.undo_buf.pop()?;
        self.redo_buf.push(delta.clone());
        Some(delta)
    }

    pub fn pop_redo(&mut self) -> Option<StrokeDelta> {
        let delta = self.redo_buf.pop()?;
        self.undo_buf.push(delta.clone());
        Some(delta)
    }

    pub fn clear(&mut self) {
        self.undo_buf.clear();
        self.redo_buf.clear();
    }

    pub fn undo_len(&self) -> usize {
        self.undo_buf.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.undo_buf.is_empty()
    }
}

/// Результат применения или отката `StrokeDelta`.
#[derive(Clone, Debug, Default)]
pub struct ApplyDeltaResult {
    pub owner_changed: bool,
    pub terrain_changed: bool,
    pub defs_changed: bool,
    pub height_dirty: Option<DirtyRect>,
    pub pixels_dirty: Option<DirtyRect>,
    pub biomes_dirty: Option<DirtyRect>,
}

/// Применяет (`forward = true`) или откатывает (`forward = false`) `StrokeDelta` к `LoadedMap`.
pub fn apply_stroke_delta(
    map: &mut LoadedMap,
    delta: &StrokeDelta,
    forward: bool,
) -> ApplyDeltaResult {
    let mut res = ApplyDeltaResult::default();
    let w = map.width;

    // 1. Создание / удаление провинций.
    if forward {
        for def in &delta.created_provinces {
            if map.index_of_id(def.id).is_none() {
                map.definitions.push(def.clone());
                res.defs_changed = true;
            }
        }
        if res.defs_changed {
            map.definitions.sort_by_key(|d| d.id);
        }
    }

    // 2. Пиксели провинций.
    if !delta.province_pixels.is_empty() && w > 0 {
        for px in &delta.province_pixels {
            if let Some(slot) = map.province_ids.get_mut(px.idx) {
                let target = if forward { px.new_pid } else { px.old_pid };
                if *slot != target {
                    *slot = target;
                    let x = (px.idx as u32) % w;
                    let y = (px.idx as u32) / w;
                    DirtyRect::merge_into(
                        &mut res.pixels_dirty,
                        DirtyRect {
                            x0: x,
                            y0: y,
                            x1: x + 1,
                            y1: y + 1,
                        },
                    );
                }
            }
        }
    }

    // 3. Откат созданных провинций (после очистки ссылающихся пикселей).
    if !forward && !delta.created_provinces.is_empty() {
        for def in delta.created_provinces.iter().rev() {
            let before = map.definitions.len();
            map.definitions.retain(|d| d.id != def.id);
            if map.definitions.len() != before {
                res.defs_changed = true;
            }
        }
    }

    // 4. Метаданные провинций (владелец / биом / статус суша↔море / базовый налог).
    for meta in &delta.province_meta {
        if let Some(idx) = map.index_of_id(meta.prov_id)
            && let Some(def) = map.definitions.get_mut(idx)
        {
            let target_owner = if forward {
                meta.new_owner
            } else {
                meta.old_owner
            };
            let target_terrain = if forward {
                &meta.new_terrain
            } else {
                &meta.old_terrain
            };
            let target_is_sea = if forward {
                meta.new_is_sea
            } else {
                meta.old_is_sea
            };
            let target_tax = if forward {
                meta.new_base_tax
            } else {
                meta.old_base_tax
            };
            if def.owner_id != target_owner {
                def.owner_id = target_owner;
                res.owner_changed = true;
            }
            if def.terrain != *target_terrain {
                def.terrain = target_terrain.clone();
                res.terrain_changed = true;
            }
            if def.is_sea != target_is_sea {
                def.is_sea = target_is_sea;
                res.defs_changed = true;
                res.terrain_changed = true;
            }
            if meta.old_base_tax != meta.new_base_tax && def.base_tax != target_tax {
                def.base_tax = target_tax;
                res.defs_changed = true;
            }
        }
    }

    // 5. Высоты.
    if !delta.height_pixels.is_empty() && w > 0 {
        for hp in &delta.height_pixels {
            if let Some(slot) = map.heights.get_mut(hp.idx) {
                let target = if forward { hp.new_h } else { hp.old_h };
                if *slot != target {
                    *slot = target;
                    let x = (hp.idx as u32) % w;
                    let y = (hp.idx as u32) / w;
                    DirtyRect::merge_into(
                        &mut res.height_dirty,
                        DirtyRect {
                            x0: x,
                            y0: y,
                            x1: x + 1,
                            y1: y + 1,
                        },
                    );
                }
            }
        }
    }

    // 6. Пиксельные биомы.
    if !delta.biome_pixels.is_empty() && w > 0 {
        for bp in &delta.biome_pixels {
            if let Some(slot) = map.biomes.get_mut(bp.idx) {
                let target = if forward { bp.new_b } else { bp.old_b };
                if *slot != target {
                    *slot = target;
                    let x = (bp.idx as u32) % w;
                    let y = (bp.idx as u32) / w;
                    DirtyRect::merge_into(
                        &mut res.biomes_dirty,
                        DirtyRect {
                            x0: x,
                            y0: y,
                            x1: x + 1,
                            y1: y + 1,
                        },
                    );
                }
            }
        }
    }

    res
}

#[inline]
fn smoothstep01(t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

#[inline]
fn brush_hash(x: u32, y: u32, salt: u32) -> f32 {
    let mut h = x.wrapping_mul(374_761_393);
    h = h.wrapping_add(y.wrapping_mul(668_265_263));
    h = h.wrapping_add(salt.wrapping_mul(2_147_483_647));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 16_777_215.0
}

fn brush_vnoise(x: f32, y: f32, salt: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = smoothstep01(x - x.floor());
    let fy = smoothstep01(y - y.floor());
    let n00 = brush_hash(ix as u32, iy as u32, salt);
    let n10 = brush_hash((ix + 1) as u32, iy as u32, salt);
    let n01 = brush_hash(ix as u32, (iy + 1) as u32, salt);
    let n11 = brush_hash((ix + 1) as u32, (iy + 1) as u32, salt);
    let nx0 = n00 + (n10 - n00) * fx;
    let nx1 = n01 + (n11 - n01) * fx;
    nx0 + (nx1 - nx0) * fy
}

/// Возвращает вес кисти `[0.0..=1.0]` в точке `(x, y)` относительно центра `(cx, cz)`
/// с учётом формы (`BrushShape`) и жёсткости края (`hardness`).
fn sample_brush_weight(x: u32, y: u32, cx: f32, cz: f32, settings: &MapBrushSettings) -> f32 {
    let r = settings.radius_px.clamp(1.0, 64.0);
    let hardness = settings.hardness.clamp(0.05, 1.0);
    let dx = (x as f32 + 0.5) - cx;
    let dy = (y as f32 + 0.5) - cz;
    let d_norm = match settings.shape {
        BrushShape::Square => dx.abs().max(dy.abs()) / r,
        BrushShape::Circle => (dx * dx + dy * dy).sqrt() / r,
        BrushShape::SoftNoise => {
            let base = (dx * dx + dy * dy).sqrt() / r;
            let n1 = brush_vnoise((x as f32) * 0.22, (y as f32) * 0.22, 0x51A1);
            let n2 = brush_vnoise((x as f32) * 0.51 + 7.3, (y as f32) * 0.51 - 3.9, 0x77B3);
            let warp = (n1 * 0.68 + n2 * 0.32 - 0.5) * (0.48 + (1.0 - hardness) * 0.36);
            base + warp
        }
        BrushShape::Scatter => {
            let base = (dx * dx + dy * dy).sqrt() / r;
            if base > 1.05 {
                return 0.0;
            }
            let speck = brush_hash(x, y, 0xC0DE);
            let density =
                ((1.0 - base) * 1.15).clamp(0.0, 1.0) * settings.strength.clamp(0.15, 1.0);
            if speck > density {
                return 0.0;
            }
            base
        }
    };

    if d_norm >= 1.0 {
        return 0.0;
    }
    if hardness >= 0.99 {
        return 1.0;
    }
    let inner = hardness * 0.85;
    if d_norm <= inner {
        1.0
    } else {
        smoothstep01(1.0 - (d_norm - inner) / (1.0 - inner).max(1e-4))
    }
}

/// Возвращает индекс прямоугольника, задетого кистью с центром `(cx, cz)` и радиусом `radius`.
fn brush_bounds(cx: f32, cz: f32, radius: f32, width: u32, height: u32) -> Option<DirtyRect> {
    if width == 0 || height == 0 {
        return None;
    }
    let r = radius.clamp(1.0, 64.0);
    let x0 = (cx - r).floor().max(0.0) as u32;
    let y0 = (cz - r).floor().max(0.0) as u32;
    let x1 = ((cx + r).ceil() + 1.0).min(width as f32).max(0.0) as u32;
    let y1 = ((cz + r).ceil() + 1.0).min(height as f32).max(0.0) as u32;
    if x1 <= x0 || y1 <= y0 {
        None
    } else {
        Some(DirtyRect { x0, y0, x1, y1 })
    }
}

/// Красит владельца у сухопутной провинции под курсором (с поддержкой радиуса: красит все задетые провинции).
pub fn apply_owner_brush(
    map: &mut LoadedMap,
    world: &mut WorldState,
    cx: f32,
    cz: f32,
    settings: &MapBrushSettings,
    acc: &mut StrokeAccumulator,
) -> bool {
    let Some(bounds) = brush_bounds(cx, cz, settings.radius_px, map.width, map.height) else {
        return false;
    };
    let r_sq = settings.radius_px.clamp(1.0, 64.0).powi(2);
    let w = map.width as usize;
    let mut changed = false;

    for y in bounds.y0..bounds.y1 {
        let dy = (y as f32 + 0.5) - cz;
        for x in bounds.x0..bounds.x1 {
            let dx = (x as f32 + 0.5) - cx;
            if dx * dx + dy * dy > r_sq {
                continue;
            }
            let pid = map.province_ids[(y as usize) * w + (x as usize)];
            if pid == 0 {
                continue;
            }
            let Some(idx) = map.index_of_id(pid) else {
                continue;
            };
            let is_sea = map.definitions[idx].is_sea;
            if settings.lock_sea_land && is_sea {
                continue;
            }
            let old_owner = map.definitions[idx].owner_id;
            let new_owner = settings.active_owner_id;
            if old_owner == new_owner {
                continue;
            }
            if (new_owner as usize) >= world.country_treasuries.len() {
                continue;
            }
            let old_terrain = map.definitions[idx].terrain.clone();
            let cmd = Command::SetProvinceOwner {
                province_id: idx as u32,
                new_owner,
            };
            if world.apply_command(&cmd).is_ok() {
                map.definitions[idx].owner_id = new_owner;
                acc.record_meta(pid, old_owner, new_owner, &old_terrain, &old_terrain);
                changed = true;
            }
        }
    }
    changed
}

/// Красит пиксельный биом (`map.biomes`) выбранной формой кисти и плавным краем.
/// Когда `lock_sea_land == false`, дополнительно опускает дно (для `sea`) или поднимает сушу
/// (для сухопутных биомов поверх воды), чтобы изменения сразу отображались через `water.wgsl`!
pub fn apply_terrain_brush(
    map: &mut LoadedMap,
    cx: f32,
    cz: f32,
    settings: &MapBrushSettings,
    acc: &mut StrokeAccumulator,
) -> (Option<DirtyRect>, Option<DirtyRect>) {
    let target_code = terrain_name_to_biome_code(settings.active_terrain.as_str());
    if settings.lock_sea_land && target_code == BIOME_SEA {
        return (None, None);
    }
    let Some(bounds) = brush_bounds(cx, cz, settings.radius_px * 1.25, map.width, map.height)
    else {
        return (None, None);
    };
    let w = map.width as usize;
    let sea_lvl = map.sea_level;
    let mut biome_dirty: Option<DirtyRect> = None;
    let mut height_dirty: Option<DirtyRect> = None;
    let r = settings.radius_px.clamp(1.0, 64.0);
    let smooth_r = (r * 1.15).max(3.0);

    for y in bounds.y0..bounds.y1 {
        let dy = (y as f32 + 0.5) - cz;
        for x in bounds.x0..bounds.x1 {
            let dx = (x as f32 + 0.5) - cx;
            let weight = sample_brush_weight(x, y, cx, cz, settings);
            let idx = (y as usize) * w + (x as usize);
            let pid = map.province_ids[idx];
            if pid == 0 {
                continue;
            }
            let Some(p_idx) = map.index_of_id(pid) else {
                continue;
            };
            let is_sea_prov = map.definitions[p_idx].is_sea;
            if settings.lock_sea_land && is_sea_prov {
                continue;
            }

            // 1. Биом красим по выбранной форме кисти с мягким органическим краем.
            if weight > 0.0 {
                let pass_dither = if weight >= 0.45 {
                    true
                } else {
                    brush_hash(x, y, 0x9E37) <= weight * 2.0
                };
                if pass_dither && let Some(slot) = map.biomes.get_mut(idx) {
                    let old_b = *slot;
                    if old_b != target_code {
                        *slot = target_code;
                        acc.record_biome(idx, old_b, target_code, pid);
                        DirtyRect::merge_into(
                            &mut biome_dirty,
                            DirtyRect {
                                x0: x,
                                y0: y,
                                x1: x + 1,
                                y1: y + 1,
                            },
                        );
                    }
                }
            }

            // 2. Высоту двигаем БЕЗ dither — гладким колоколообразным профилем,
            // чтобы не образовывались вертикальные «зубы» и рваные обрывы!
            if !settings.lock_sea_land
                && let Some(h_slot) = map.heights.get_mut(idx)
            {
                let dist = (dx * dx + dy * dy).sqrt();
                let h_falloff = smoothstep01(1.0 - dist / smooth_r);
                if h_falloff > 0.0 {
                    let old_h = *h_slot;
                    let target_h = if target_code == BIOME_SEA {
                        let desired = sea_lvl.saturating_sub(2_200);
                        if old_h > desired {
                            let blended =
                                old_h as f32 + (desired as f32 - old_h as f32) * (h_falloff * 0.34);
                            blended.clamp(0.0, 65_535.0).round() as u16
                        } else {
                            old_h
                        }
                    } else {
                        let desired = sea_lvl.saturating_add(1_900);
                        if old_h < desired {
                            let blended =
                                old_h as f32 + (desired as f32 - old_h as f32) * (h_falloff * 0.34);
                            blended.clamp(0.0, 65_535.0).round() as u16
                        } else {
                            old_h
                        }
                    };
                    if target_h != old_h {
                        *h_slot = target_h;
                        acc.record_height(idx, old_h, target_h);
                        DirtyRect::merge_into(
                            &mut height_dirty,
                            DirtyRect {
                                x0: x,
                                y0: y,
                                x1: x + 1,
                                y1: y + 1,
                            },
                        );
                    }
                }
            }
        }
    }

    // 3. Мягкое локальное сглаживание береговой полосы, чтобы склоны всегда были пологими.
    if let Some(hr) = height_dirty {
        let smoothed = smooth_heights_in_rect(map, hr, 2, acc);
        DirtyRect::merge_into(&mut height_dirty, smoothed);
    }
    (biome_dirty, height_dirty)
}

/// Выполняет `passes` мягких проходов 3×3 Гаусса внутри расширенного прямоугольника `rect`
/// с записью изменений в `StrokeAccumulator` (для точного Undo/Redo).
pub fn smooth_heights_in_rect(
    map: &mut LoadedMap,
    rect: DirtyRect,
    passes: u32,
    acc: &mut StrokeAccumulator,
) -> DirtyRect {
    let w = map.width as usize;
    let h = map.height as usize;
    let x0 = rect.x0.saturating_sub(3).min(map.width);
    let y0 = rect.y0.saturating_sub(3).min(map.height);
    let x1 = rect.x1.saturating_add(3).min(map.width);
    let y1 = rect.y1.saturating_add(3).min(map.height);
    if x1 <= x0 || y1 <= y0 || w < 3 || h < 3 {
        return rect;
    }
    let rw = (x1 - x0) as usize;
    let rh = (y1 - y0) as usize;
    let mut cur = vec![0.0f32; rw * rh];
    let mut next = vec![0.0f32; rw * rh];
    for yy in 0..rh {
        for xx in 0..rw {
            cur[yy * rw + xx] = map.heights[(y0 as usize + yy) * w + (x0 as usize + xx)] as f32;
        }
    }
    for _ in 0..passes {
        for yy in 0..rh {
            let yn = yy.saturating_sub(1);
            let ys = (yy + 1).min(rh - 1);
            for xx in 0..rw {
                let xw = xx.saturating_sub(1);
                let xe = (xx + 1).min(rw - 1);
                let blur = (cur[yn * rw + xw]
                    + cur[yn * rw + xx] * 2.0
                    + cur[yn * rw + xe]
                    + cur[yy * rw + xw] * 2.0
                    + cur[yy * rw + xx] * 4.0
                    + cur[yy * rw + xe] * 2.0
                    + cur[ys * rw + xw]
                    + cur[ys * rw + xx] * 2.0
                    + cur[ys * rw + xe])
                    * (1.0 / 16.0);
                let old = cur[yy * rw + xx];
                next[yy * rw + xx] = old + (blur - old) * 0.65;
            }
        }
        cur.copy_from_slice(&next);
    }
    let mut out = rect;
    for yy in 0..rh {
        let gy = y0 as usize + yy;
        for xx in 0..rw {
            let gx = x0 as usize + xx;
            let idx = gy * w + gx;
            let old_h = map.heights[idx];
            let new_h = cur[yy * rw + xx].clamp(0.0, 65_535.0).round() as u16;
            if new_h != old_h {
                map.heights[idx] = new_h;
                acc.record_height(idx, old_h, new_h);
                out = out.union(DirtyRect {
                    x0: gx as u32,
                    y0: gy as u32,
                    x1: gx as u32 + 1,
                    y1: gy as u32 + 1,
                });
            }
        }
    }
    out
}

/// Применяет плавную кисть рельефа (`Raise`/`Lower`/`Smooth`/`Flatten`) с выбранной формой
/// и жёсткостью края.
pub fn apply_height_brush(
    map: &mut LoadedMap,
    cx: f32,
    cz: f32,
    settings: &MapBrushSettings,
    flatten_target: u16,
    acc: &mut StrokeAccumulator,
) -> Option<DirtyRect> {
    let bounds = brush_bounds(cx, cz, settings.radius_px * 1.25, map.width, map.height)?;
    let strength = settings.strength.clamp(0.01, 1.0);
    let w = map.width as usize;
    let h = map.height as usize;

    // Для Smooth снимаем копию только внутри bounds (+1 пиксель рамка).
    let smooth_snapshot = if settings.height_mode == HeightBrushMode::Smooth {
        let sx0 = bounds.x0.saturating_sub(1) as usize;
        let sy0 = bounds.y0.saturating_sub(1) as usize;
        let sx1 = (bounds.x1 + 1).min(map.width) as usize;
        let sy1 = (bounds.y1 + 1).min(map.height) as usize;
        let sw = sx1 - sx0;
        let mut buf = vec![0u16; sw * (sy1 - sy0)];
        for yy in sy0..sy1 {
            for xx in sx0..sx1 {
                buf[(yy - sy0) * sw + (xx - sx0)] = map.heights[yy * w + xx];
            }
        }
        Some((sx0, sy0, sw, buf))
    } else {
        None
    };

    let mut dirty: Option<DirtyRect> = None;

    for y in bounds.y0..bounds.y1 {
        for x in bounds.x0..bounds.x1 {
            let falloff = sample_brush_weight(x, y, cx, cz, settings);
            if falloff <= 0.0 {
                continue;
            }
            let idx = (y as usize) * w + (x as usize);
            let old_h = map.heights[idx];
            let new_f = match settings.height_mode {
                HeightBrushMode::Raise => old_h as f32 + falloff * strength * 2400.0,
                HeightBrushMode::Lower => old_h as f32 - falloff * strength * 2400.0,
                HeightBrushMode::Flatten => {
                    old_h as f32 + (flatten_target as f32 - old_h as f32) * (falloff * strength)
                }
                HeightBrushMode::Smooth => {
                    if let Some((sx0, sy0, sw, ref buf)) = smooth_snapshot {
                        let mut sum = 0.0f32;
                        let mut cnt = 0.0f32;
                        for oy in -1i32..=1 {
                            let ny = y as i32 + oy;
                            if ny < 0 || ny >= h as i32 {
                                continue;
                            }
                            for ox in -1i32..=1 {
                                let nx = x as i32 + ox;
                                if nx < 0 || nx >= w as i32 {
                                    continue;
                                }
                                let bx = (nx as usize).saturating_sub(sx0);
                                let by = (ny as usize).saturating_sub(sy0);
                                if let Some(&v) = buf.get(by * sw + bx) {
                                    sum += v as f32;
                                    cnt += 1.0;
                                }
                            }
                        }
                        let avg = if cnt > 0.0 { sum / cnt } else { old_h as f32 };
                        old_h as f32 + (avg - old_h as f32) * (falloff * strength)
                    } else {
                        old_h as f32
                    }
                }
            };
            let new_h = new_f.clamp(0.0, 65_535.0).round() as u16;
            if new_h != old_h {
                map.heights[idx] = new_h;
                acc.record_height(idx, old_h, new_h);
                DirtyRect::merge_into(
                    &mut dirty,
                    DirtyRect {
                        x0: x,
                        y0: y,
                        x1: x + 1,
                        y1: y + 1,
                    },
                );
            }
        }
    }
    dirty
}

/// Кисть перерисовки `province_ids` выбранной формой (без антиалиасинга!).
pub fn apply_province_pixels_brush(
    map: &mut LoadedMap,
    cx: f32,
    cz: f32,
    settings: &MapBrushSettings,
    acc: &mut StrokeAccumulator,
) -> Option<DirtyRect> {
    let target_pid = settings.active_province_id;
    let target_is_sea = map.definition_of_id(target_pid)?.is_sea;
    let bounds = brush_bounds(cx, cz, settings.radius_px * 1.25, map.width, map.height)?;
    let w = map.width as usize;
    let mut dirty: Option<DirtyRect> = None;

    for y in bounds.y0..bounds.y1 {
        for x in bounds.x0..bounds.x1 {
            let weight = sample_brush_weight(x, y, cx, cz, settings);
            if weight < 0.35 {
                continue;
            }
            let idx = (y as usize) * w + (x as usize);
            let old_pid = map.province_ids[idx];
            if old_pid == target_pid {
                continue;
            }
            if settings.lock_sea_land
                && let Some(old_def) = map.definition_of_id(old_pid)
                && old_def.is_sea != target_is_sea
            {
                continue;
            }
            map.province_ids[idx] = target_pid;
            acc.record_pixel(idx, old_pid, target_pid);
            DirtyRect::merge_into(
                &mut dirty,
                DirtyRect {
                    x0: x,
                    y0: y,
                    x1: x + 1,
                    y1: y + 1,
                },
            );
        }
    }
    dirty
}

/// Вспомогательная проверка `Fixed64` в тестах и UI.
#[inline]
pub fn tax_fixed_from_raw(raw: i64) -> Fixed64 {
    Fixed64::from_raw(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_sim::CsrGraph;
    use vfs_parser::rebuild_adjacency_edges;

    fn make_test_map_and_world() -> (LoadedMap, WorldState) {
        let definitions = vec![
            ProvinceDef {
                id: 1,
                rgb: [10, 40, 120],
                is_sea: true,
                owner_id: 0,
                name: "Море #1".to_string(),
                terrain: "sea".to_string(),
                base_tax: 0,
                rgo_good: None,
                rgo_output: None,
            },
            ProvinceDef {
                id: 2,
                rgb: [60, 140, 60],
                is_sea: false,
                owner_id: 1,
                name: "Провинция #2".to_string(),
                terrain: "plains".to_string(),
                base_tax: 10_000,
                rgo_good: None,
                rgo_output: None,
            },
            ProvinceDef {
                id: 3,
                rgb: [160, 80, 60],
                is_sea: false,
                owner_id: 2,
                name: "Провинция #3".to_string(),
                terrain: "hills".to_string(),
                base_tax: 10_000,
                rgo_good: None,
                rgo_output: None,
            },
        ];
        let w = 16u32;
        let h = 16u32;
        let mut province_ids = vec![2u16; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                if x < 4 {
                    province_ids[(y * w + x) as usize] = 1;
                } else if x >= 10 {
                    province_ids[(y * w + x) as usize] = 3;
                }
            }
        }
        let heights = vec![20_000u16; (w * h) as usize];
        let biomes = vfs_parser::build_biomes_from_definitions(&province_ids, &definitions);
        let adjacency_edges = rebuild_adjacency_edges(w, h, &province_ids, &definitions);
        let map = LoadedMap {
            width: w,
            height: h,
            sea_level: 15_000,
            province_ids,
            heights,
            biomes,
            definitions: definitions.clone(),
            adjacency_edges,
        };
        let edges: Vec<(u32, u32, Fixed64, u32)> = map
            .adjacency_edges
            .iter()
            .map(|e| (e.a, e.b, Fixed64::from_raw(e.cost_raw), e.flags))
            .collect();
        let graph = CsrGraph::from_edges(definitions.len(), &edges);
        let owners = definitions.iter().map(|d| d.owner_id).collect();
        let taxes = definitions
            .iter()
            .map(|d| Fixed64::from_raw(d.base_tax))
            .collect();
        let world = WorldState::from_map_data(definitions.len(), 7, owners, taxes, graph, 42);
        (map, world)
    }

    #[test]
    fn owner_stroke_undo_redo_and_sea_lock() {
        let (mut map, mut world) = make_test_map_and_world();
        let mut stack = MapUndoStack::new(64);
        let settings = MapBrushSettings {
            tool: PaintTool::Owner,
            radius_px: 4.0,
            active_owner_id: 6,
            lock_sea_land: true,
            ..Default::default()
        };

        let mut acc = StrokeAccumulator::new();
        // Paint across boundary of sea (x<4) and land prov 2 (x>=4).
        assert!(apply_owner_brush(
            &mut map, &mut world, 4.5, 8.0, &settings, &mut acc
        ));
        let delta = acc.finish();
        // Sea must remain owner 0.
        assert_eq!(map.definition_of_id(1).unwrap().owner_id, 0);
        // Land prov 2 became owner 6.
        assert_eq!(map.definition_of_id(2).unwrap().owner_id, 6);
        assert_eq!(delta.province_meta.len(), 1);

        stack.push(delta);
        assert_eq!(stack.undo_len(), 1);

        let u = stack.pop_undo().unwrap();
        let r = apply_stroke_delta(&mut map, &u, false);
        assert!(r.owner_changed);
        assert_eq!(map.definition_of_id(2).unwrap().owner_id, 1);

        let redo = stack.pop_redo().unwrap();
        let r2 = apply_stroke_delta(&mut map, &redo, true);
        assert!(r2.owner_changed);
        assert_eq!(map.definition_of_id(2).unwrap().owner_id, 6);
    }

    #[test]
    fn height_brush_dedups_pixels_and_undo_restores_exact_values() {
        let (mut map, _world) = make_test_map_and_world();
        let orig_heights = map.heights.clone();
        let mut stack = MapUndoStack::new(64);
        let settings = MapBrushSettings {
            tool: PaintTool::Height,
            radius_px: 4.0,
            strength: 0.6,
            height_mode: HeightBrushMode::Raise,
            ..Default::default()
        };

        let mut acc = StrokeAccumulator::new();
        // Stamp same spot twice — no duplicate pixel entries!
        assert!(apply_height_brush(&mut map, 8.0, 8.0, &settings, 20_000, &mut acc).is_some());
        assert!(apply_height_brush(&mut map, 8.0, 8.0, &settings, 20_000, &mut acc).is_some());
        let delta = acc.finish();
        assert_ne!(map.heights, orig_heights);

        let unique_indices: std::collections::BTreeSet<usize> =
            delta.height_pixels.iter().map(|h| h.idx).collect();
        assert_eq!(unique_indices.len(), delta.height_pixels.len());

        stack.push(delta);
        let u = stack.pop_undo().unwrap();
        apply_stroke_delta(&mut map, &u, false);
        assert_eq!(map.heights, orig_heights);

        // Flatten test
        let mut acc_flat = StrokeAccumulator::new();
        let flat_settings = MapBrushSettings {
            height_mode: HeightBrushMode::Flatten,
            radius_px: 3.0,
            strength: 1.0,
            ..settings.clone()
        };
        map.heights[8 * 16 + 8] = 35_000;
        assert!(
            apply_height_brush(&mut map, 8.5, 8.5, &flat_settings, 22_000, &mut acc_flat).is_some()
        );
        assert!(map.heights[8 * 16 + 8] < 35_000);

        // Smooth test
        let mut acc_smooth = StrokeAccumulator::new();
        let smooth_settings = MapBrushSettings {
            height_mode: HeightBrushMode::Smooth,
            radius_px: 3.0,
            strength: 0.8,
            ..settings
        };
        map.heights[8 * 16 + 8] = 50_000;
        assert!(
            apply_height_brush(
                &mut map,
                8.5,
                8.5,
                &smooth_settings,
                22_000,
                &mut acc_smooth
            )
            .is_some()
        );
        assert!(map.heights[8 * 16 + 8] < 50_000);
    }

    #[test]
    fn province_pixels_create_new_and_rebuild_edges() {
        let (mut map, _world) = make_test_map_and_world();
        let mut acc = StrokeAccumulator::new();
        let new_def = ProvinceDef {
            id: 4,
            rgb: [220, 200, 40],
            is_sea: false,
            owner_id: 1,
            name: "Провинция #4".to_string(),
            terrain: "plains".to_string(),
            base_tax: 10_000,
            rgo_good: None,
            rgo_output: None,
        };
        map.definitions.push(new_def.clone());
        map.definitions.sort_by_key(|d| d.id);
        acc.record_created_province(new_def);

        let settings = MapBrushSettings {
            tool: PaintTool::ProvincePixels,
            radius_px: 2.0,
            active_province_id: 4,
            lock_sea_land: true,
            ..Default::default()
        };
        assert!(apply_province_pixels_brush(&mut map, 7.5, 7.5, &settings, &mut acc).is_some());
        let delta = acc.finish();
        assert!(!delta.province_pixels.is_empty());

        let new_edges =
            rebuild_adjacency_edges(map.width, map.height, &map.province_ids, &map.definitions);
        assert!(new_edges.iter().any(|e| e.a == 3 || e.b == 3));

        // Undo removes pixels and created province cleanly.
        let r = apply_stroke_delta(&mut map, &delta, false);
        assert!(r.defs_changed);
        assert!(map.index_of_id(4).is_none());
        assert!(map.province_ids.iter().all(|&p| p != 4));
    }

    #[test]
    fn terrain_brush_paints_only_pixels_in_radius_and_respects_sea_lock() {
        let (mut map, _world) = make_test_map_and_world();
        let orig_biomes = map.biomes.clone();
        let orig_def_terrain = map.definition_of_id(2).unwrap().terrain.clone();
        let settings = MapBrushSettings {
            tool: PaintTool::Terrain,
            shape: BrushShape::Circle,
            radius_px: 1.5,
            hardness: 1.0,
            active_terrain: "swamp".to_string(),
            lock_sea_land: true,
            ..Default::default()
        };

        let mut acc = StrokeAccumulator::new();
        // Paint right on sea/land border (x=4): sea pixels (x<4) must remain 0!
        let (dirty, _h_dirty) = apply_terrain_brush(&mut map, 4.2, 8.5, &settings, &mut acc);
        assert!(dirty.is_some());
        for y in 0..16 {
            for x in 0..4 {
                assert_eq!(map.biomes[y * 16 + x], BIOME_SEA, "sea must not be painted");
            }
        }
        // Only a small patch of province 2 changed, NOT the entire province!
        let changed_count = map
            .biomes
            .iter()
            .zip(orig_biomes.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!((1..16).contains(&changed_count));
        assert_eq!(map.definition_of_id(2).unwrap().terrain, orig_def_terrain);

        // Dominant terrain for prov 2 stays plains (only a few swamp px).
        assert_eq!(
            vfs_parser::dominant_terrain_for_province(&map, 2),
            Some("plains")
        );

        let delta = acc.finish();
        assert!(!delta.biome_pixels.is_empty());

        // Undo restores exact biome raster.
        let r = apply_stroke_delta(&mut map, &delta, false);
        assert!(r.biomes_dirty.is_some());
        assert_eq!(map.biomes, orig_biomes);

        // Redo reapplies exact biome pixels.
        let r2 = apply_stroke_delta(&mut map, &delta, true);
        assert!(r2.biomes_dirty.is_some());
        assert_ne!(map.biomes, orig_biomes);

        // Painting land into "sea" while lock_sea_land is true is blocked.
        let sea_settings = MapBrushSettings {
            active_terrain: "sea".to_string(),
            lock_sea_land: true,
            ..settings
        };
        let mut acc2 = StrokeAccumulator::new();
        let (d2, h2) = apply_terrain_brush(&mut map, 7.5, 7.5, &sea_settings, &mut acc2);
        assert!(d2.is_none() && h2.is_none());

        // Painting with lock_sea_land=false raises seabed for land biomes on sea
        // and lowers land below sea_level when painting "sea".
        let unlock_island = MapBrushSettings {
            shape: BrushShape::Circle,
            radius_px: 2.0,
            hardness: 1.0,
            active_terrain: "plains".to_string(),
            lock_sea_land: false,
            ..settings.clone()
        };
        map.heights[8 * 16 + 1] = 10_000;
        let mut acc3 = StrokeAccumulator::new();
        let (d3, h3) = apply_terrain_brush(&mut map, 1.5, 8.5, &unlock_island, &mut acc3);
        assert!(d3.is_some() && h3.is_some());
        assert!(map.heights[8 * 16 + 1] > 10_000);
        assert_eq!(map.biomes[8 * 16 + 1], vfs_parser::BIOME_PLAINS);
    }
}
