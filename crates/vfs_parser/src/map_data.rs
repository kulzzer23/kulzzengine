//! Headless raster map loader, validator, and adjacency graph extractor.
//!
//! Coordinate and ID conventions:
//! - PNG `row = 0` is north (`z = 0` in world space), `col = 0` is west (`x = 0`).
//! - Province ID `0` (and `u16::MAX`) is reserved for empty/invalid pixels in `R16Uint`.
//! - Valid provinces in `definitions.toml` have unique IDs in `1..=65534`.
//! - `LoadedMap::definitions` is sorted by ascending `id`.
//! - `MapEdge` stores **dense 0-based indices** (`0..definitions.len()`) compatible with
//!   `core_sim::CsrGraph` and `core_sim::WorldState`. Use `LoadedMap::index_of_id` to map
//!   a raster `R16Uint` ID back to its dense simulation index.

use crate::diagnostics::DiagnosticReport;
use crate::vfs::{VfsRoot, normalize_rel_path};
use image::{DynamicImage, ImageFormat};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

/// Minimum recommended pixel count per province before emitting a stray-pixel warning.
pub const MIN_PROVINCE_PIXELS: u32 = 16;

/// Edge crosses between two land provinces.
pub const EDGE_FLAG_LAND: u32 = 1 << 0;
/// Edge crosses between two sea provinces.
pub const EDGE_FLAG_SEA: u32 = 1 << 1;
/// Edge crosses a coastline between a land province and a sea province.
pub const EDGE_FLAG_COASTAL: u32 = 1 << 2;
/// Edge touches at least one mountain province.
pub const EDGE_FLAG_MOUNTAIN: u32 = 1 << 3;

/// Raw TOML schema for `definitions.toml`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MapDefinitionsFile {
    pub map: MapHeader,
    #[serde(default)]
    pub provinces: Vec<ProvinceDef>,
}

/// Код биома: море / вода.
pub const BIOME_SEA: u8 = 0;
/// Код биома: равнины.
pub const BIOME_PLAINS: u8 = 1;
/// Код биома: холмы.
pub const BIOME_HILLS: u8 = 2;
/// Код биома: горы.
pub const BIOME_MOUNTAINS: u8 = 3;
/// Код биома: болота.
pub const BIOME_SWAMP: u8 = 4;

/// Преобразует строковое имя `terrain` в код биома `0..=4`.
pub fn terrain_name_to_biome_code(t: &str) -> u8 {
    match t {
        "sea" => BIOME_SEA,
        "plains" => BIOME_PLAINS,
        "hills" => BIOME_HILLS,
        "mountains" => BIOME_MOUNTAINS,
        "swamp" => BIOME_SWAMP,
        _ => BIOME_PLAINS,
    }
}

/// Преобразует код биома `0..=4` в строковое имя `terrain`.
pub fn biome_code_to_terrain_name(code: u8) -> &'static str {
    match code {
        BIOME_SEA => "sea",
        BIOME_PLAINS => "plains",
        BIOME_HILLS => "hills",
        BIOME_MOUNTAINS => "mountains",
        BIOME_SWAMP => "swamp",
        _ => "plains",
    }
}

/// Проверяет валидность кода биома для `biomes.png`.
pub const fn is_valid_biome_code(code: u8) -> bool {
    code <= BIOME_SWAMP
}

/// `[map]` metadata section in `definitions.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MapHeader {
    pub width: u32,
    pub height: u32,
    pub sea_level: u16,
    #[serde(default = "default_provinces_png")]
    pub provinces_png: String,
    #[serde(default = "default_heightmap_png")]
    pub heightmap_png: String,
    #[serde(default = "default_biomes_png")]
    pub biomes_png: String,
}

fn default_provinces_png() -> String {
    "provinces.png".to_string()
}

fn default_heightmap_png() -> String {
    "heightmap.png".to_string()
}

fn default_biomes_png() -> String {
    "biomes.png".to_string()
}

/// Single `[[provinces]]` entry in `definitions.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProvinceDef {
    /// Raster province ID (`1..=65534`; `0` is reserved for invalid/empty pixel).
    pub id: u16,
    /// Exact 24-bit RGB color in `provinces.png` (no anti-aliasing).
    pub rgb: [u8; 3],
    /// `true` if this is a sea/water province.
    #[serde(default)]
    pub is_sea: bool,
    /// Starting owner country ID (`0` for sea/neutral, `1..=N` for nations).
    #[serde(default)]
    pub owner_id: u16,
    /// Display name of the province.
    pub name: String,
    /// Terrain type: `"sea"`, `"plains"`, `"hills"`, `"mountains"`, `"swamp"`.
    #[serde(default = "default_terrain")]
    pub terrain: String,
    /// Base daily tax income in raw `Fixed64` units (`SCALE = 10_000`, e.g. `10_000 = 1.0`).
    #[serde(default)]
    pub base_tax: i64,
    /// Optional RGO good ID extracted by this province (e.g. `"good_food"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgo_good: Option<String>,
    /// Optional monthly RGO output as a `Fixed64` string (e.g. `"2.0000"`).
    /// Defaults to `"1.0000"` when `rgo_good` is set and `rgo_output` is omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgo_output: Option<String>,
}

fn default_terrain() -> String {
    "plains".to_string()
}

/// Undirected adjacency edge between two dense 0-based province indices (`a < b`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct MapEdge {
    pub a: u32,
    pub b: u32,
    /// Movement cost in raw `Fixed64` units (`SCALE = 10_000`).
    pub cost_raw: i64,
    /// Bitmask of `EDGE_FLAG_*` constants.
    pub flags: u32,
}

/// Validated raster map ready for both `core_sim` graph creation and GPU upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedMap {
    pub width: u32,
    pub height: u32,
    pub sea_level: u16,
    /// Row-major `width * height` raster of province IDs (`0` = invalid/empty).
    pub province_ids: Vec<u16>,
    /// Row-major `width * height` 16-bit elevation samples (`0..=65535`).
    pub heights: Vec<u16>,
    /// Row-major `width * height` 8-bit biome codes (`0=sea, 1=plains, 2=hills, 3=mountains, 4=swamp`).
    pub biomes: Vec<u8>,
    /// Province definitions sorted strictly by ascending `id`.
    pub definitions: Vec<ProvinceDef>,
    /// Sorted, deduplicated undirected adjacency edges using dense 0-based indices (`a < b`).
    pub adjacency_edges: Vec<MapEdge>,
}

impl LoadedMap {
    /// Maps a raster `R16Uint` province ID (`1..=65534`) to its dense 0-based index
    /// in `definitions`, `CsrGraph`, and `WorldState`.
    pub fn index_of_id(&self, id: u16) -> Option<usize> {
        if id == 0 {
            return None;
        }
        self.definitions.binary_search_by_key(&id, |d| d.id).ok()
    }

    /// Returns the province definition for a raster `R16Uint` ID.
    pub fn definition_of_id(&self, id: u16) -> Option<&ProvinceDef> {
        let idx = self.index_of_id(id)?;
        self.definitions.get(idx)
    }

    /// Returns the raster `R16Uint` ID at a dense 0-based index.
    pub fn id_at_index(&self, idx: usize) -> Option<u16> {
        self.definitions.get(idx).map(|d| d.id)
    }

    /// Returns the number of land provinces.
    pub fn land_province_count(&self) -> usize {
        self.definitions.iter().filter(|d| !d.is_sea).count()
    }

    /// Returns the number of sea provinces.
    pub fn sea_province_count(&self) -> usize {
        self.definitions.iter().filter(|d| d.is_sea).count()
    }

    /// Returns `O(1)` province ID at pixel coordinates `(x, y)` or `None` if out of bounds or `0`.
    pub fn province_id_at(&self, x: u32, y: u32) -> Option<u16> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = (y as usize)
            .checked_mul(self.width as usize)?
            .checked_add(x as usize)?;
        let id = *self.province_ids.get(idx)?;
        if id == 0 { None } else { Some(id) }
    }
}

/// Loads and validates a raster map (`definitions.toml`, `provinces.png`, `heightmap.png`)
/// strictly through `VfsRoot`. Returns `None` on fatal errors after recording diagnostics.
pub fn load_map_from_vfs(
    vfs: &VfsRoot,
    map_dir: &str,
    report: &mut DiagnosticReport,
) -> Option<LoadedMap> {
    let Some(norm_dir) = normalize_rel_path(map_dir) else {
        report.push_error(
            "MAP_PATH_INVALID",
            format!("Invalid map directory path '{}'", map_dir),
            None,
        );
        return None;
    };
    if norm_dir.is_empty() {
        report.push_error(
            "MAP_PATH_INVALID",
            "Map directory path must not be empty",
            None,
        );
        return None;
    }

    let def_rel = format!("{}/definitions.toml", norm_dir);
    let def_path_hint = vfs.resolve(&def_rel).map(|e| e.physical_path.clone());
    let def_bytes = match vfs.read_bytes(&def_rel) {
        Ok(b) => b,
        Err(err) => {
            report.push_error(
                "MAP_DEFINITIONS_MISSING",
                format!("Failed to read '{}': {}", def_rel, err),
                def_path_hint,
            );
            return None;
        }
    };

    let def_text = match std::str::from_utf8(&def_bytes) {
        Ok(s) => s,
        Err(err) => {
            report.push_error(
                "MAP_DEFINITIONS_UTF8",
                format!("'{}' is not valid UTF-8: {}", def_rel, err),
                def_path_hint,
            );
            return None;
        }
    };

    let parsed: MapDefinitionsFile = match toml::from_str(def_text) {
        Ok(p) => p,
        Err(err) => {
            report.push_error(
                "MAP_DEFINITIONS_PARSE",
                format!("Failed to parse '{}': {}", def_rel, err),
                def_path_hint,
            );
            return None;
        }
    };

    let header = parsed.map;
    if header.width == 0 || header.height == 0 {
        report.push_error(
            "MAP_DIMENSIONS_INVALID",
            format!(
                "Map dimensions must be > 0 (got {}x{})",
                header.width, header.height
            ),
            def_path_hint,
        );
        return None;
    }
    let Some(pixel_count) = (header.width as usize).checked_mul(header.height as usize) else {
        report.push_error(
            "MAP_DIMENSIONS_OVERFLOW",
            format!(
                "Map dimensions {}x{} overflow usize",
                header.width, header.height
            ),
            def_path_hint,
        );
        return None;
    };

    // Validate unique IDs, unique RGBs, and terrain names.
    let mut definitions = parsed.provinces;
    let mut seen_ids: BTreeSet<u16> = BTreeSet::new();
    let mut rgb_to_id: BTreeMap<[u8; 3], u16> = BTreeMap::new();
    let mut has_def_errors = false;

    for def in &definitions {
        if def.id == 0 || def.id == u16::MAX {
            report.push_error(
                "MAP_PROVINCE_ID_RESERVED",
                format!(
                    "Province '{}' uses reserved id {} (valid range: 1..=65534)",
                    def.name, def.id
                ),
                def_path_hint.clone(),
            );
            has_def_errors = true;
            continue;
        }
        if !seen_ids.insert(def.id) {
            report.push_error(
                "MAP_DUPLICATE_ID",
                format!("Duplicate province id {} ('{}')", def.id, def.name),
                def_path_hint.clone(),
            );
            has_def_errors = true;
        }
        if let Some(prev_id) = rgb_to_id.insert(def.rgb, def.id) {
            report.push_error(
                "MAP_DUPLICATE_RGB",
                format!(
                    "RGB {:?} collision between province id {} and id {}",
                    def.rgb, prev_id, def.id
                ),
                def_path_hint.clone(),
            );
            has_def_errors = true;
        }
        if !is_known_terrain(&def.terrain) {
            report.push_warning(
                "MAP_UNKNOWN_TERRAIN",
                format!(
                    "Province id {} ('{}') has unknown terrain '{}'",
                    def.id, def.name, def.terrain
                ),
                def_path_hint.clone(),
            );
        }
    }

    definitions.sort_by_key(|d| d.id);

    // Load provinces.png via VFS.
    let prov_rel = join_map_rel(&norm_dir, &header.provinces_png);
    let prov_path_hint = prov_rel
        .as_deref()
        .and_then(|r| vfs.resolve(r))
        .map(|e| e.physical_path.clone());
    let Some(prov_rel) = prov_rel else {
        report.push_error(
            "MAP_PATH_INVALID",
            format!("Invalid provinces_png path '{}'", header.provinces_png),
            def_path_hint,
        );
        return None;
    };
    let prov_bytes = match vfs.read_bytes(&prov_rel) {
        Ok(b) => b,
        Err(err) => {
            report.push_error(
                "MAP_PROVINCES_MISSING",
                format!("Failed to read '{}': {}", prov_rel, err),
                prov_path_hint,
            );
            return None;
        }
    };
    let prov_img = match image::load_from_memory_with_format(&prov_bytes, ImageFormat::Png) {
        Ok(img) => img,
        Err(err) => {
            report.push_error(
                "MAP_PROVINCES_DECODE",
                format!("Failed to decode PNG '{}': {}", prov_rel, err),
                prov_path_hint,
            );
            return None;
        }
    };

    let (pw, ph) = (prov_img.width(), prov_img.height());
    if pw != header.width || ph != header.height {
        report.push_error(
            "MAP_PROVINCES_SIZE_MISMATCH",
            format!(
                "'{}' dimensions {}x{} do not match definitions.toml {}x{}",
                prov_rel, pw, ph, header.width, header.height
            ),
            prov_path_hint,
        );
        return None;
    }

    let prov_rgb = match prov_img {
        DynamicImage::ImageRgb8(rgb) => rgb,
        other => {
            report.push_warning(
                "MAP_PROVINCES_FORMAT",
                format!(
                    "'{}' is not 24-bit RGB8; converting automatically (check alpha/palette)",
                    prov_rel
                ),
                prov_path_hint.clone(),
            );
            other.to_rgb8()
        }
    };

    // Load heightmap.png via VFS.
    let hm_rel = join_map_rel(&norm_dir, &header.heightmap_png);
    let hm_path_hint = hm_rel
        .as_deref()
        .and_then(|r| vfs.resolve(r))
        .map(|e| e.physical_path.clone());
    let Some(hm_rel) = hm_rel else {
        report.push_error(
            "MAP_PATH_INVALID",
            format!("Invalid heightmap_png path '{}'", header.heightmap_png),
            def_path_hint,
        );
        return None;
    };
    let hm_bytes = match vfs.read_bytes(&hm_rel) {
        Ok(b) => b,
        Err(err) => {
            report.push_error(
                "MAP_HEIGHTMAP_MISSING",
                format!("Failed to read '{}': {}", hm_rel, err),
                hm_path_hint,
            );
            return None;
        }
    };
    let hm_img = match image::load_from_memory_with_format(&hm_bytes, ImageFormat::Png) {
        Ok(img) => img,
        Err(err) => {
            report.push_error(
                "MAP_HEIGHTMAP_DECODE",
                format!("Failed to decode PNG '{}': {}", hm_rel, err),
                hm_path_hint,
            );
            return None;
        }
    };

    let (hw, hh) = (hm_img.width(), hm_img.height());
    if hw != header.width || hh != header.height {
        report.push_error(
            "MAP_HEIGHTMAP_SIZE_MISMATCH",
            format!(
                "'{}' dimensions {}x{} do not match definitions.toml {}x{}",
                hm_rel, hw, hh, header.width, header.height
            ),
            hm_path_hint,
        );
        return None;
    }

    let heights = match hm_img {
        DynamicImage::ImageLuma16(l16) => l16.into_raw(),
        DynamicImage::ImageLuma8(l8) => {
            report.push_warning(
                "MAP_HEIGHTMAP_8BIT",
                format!(
                    "'{}' is 8-bit grayscale; scaling to 16-bit (prefer 16-bit L16 PNG)",
                    hm_rel
                ),
                hm_path_hint,
            );
            l8.into_raw()
                .into_iter()
                .map(|v| (v as u16) * 257)
                .collect()
        }
        _ => {
            report.push_error(
                "MAP_HEIGHTMAP_FORMAT",
                format!(
                    "'{}' must be 16-bit grayscale (L16) or 8-bit grayscale (L8)",
                    hm_rel
                ),
                hm_path_hint,
            );
            return None;
        }
    };

    if heights.len() != pixel_count {
        report.push_error(
            "MAP_HEIGHTMAP_BUFFER_SIZE",
            format!(
                "'{}' decoded sample count {} does not match {}x{}",
                hm_rel,
                heights.len(),
                header.width,
                header.height
            ),
            None,
        );
        return None;
    }

    // Build dense id -> index lookup (sorted definitions).
    let mut id_to_idx: BTreeMap<u16, usize> = BTreeMap::new();
    for (idx, def) in definitions.iter().enumerate() {
        id_to_idx.insert(def.id, idx);
    }

    // Map RGB pixels -> province IDs and gather unknown colors & pixel counts.
    let mut province_ids = Vec::with_capacity(pixel_count);
    let mut pixel_counts = vec![0u32; definitions.len()];
    let mut unknown_colors: BTreeMap<[u8; 3], (usize, u32, u32)> = BTreeMap::new();

    for y in 0..header.height {
        for x in 0..header.width {
            let p = prov_rgb.get_pixel(x, y);
            let rgb = p.0;
            if let Some(&id) = rgb_to_id.get(&rgb) {
                province_ids.push(id);
                if let Some(&idx) = id_to_idx.get(&id)
                    && let Some(cnt) = pixel_counts.get_mut(idx)
                {
                    *cnt = cnt.saturating_add(1);
                }
            } else {
                province_ids.push(0);
                let entry = unknown_colors.entry(rgb).or_insert((0, x, y));
                entry.0 = entry.0.saturating_add(1);
            }
        }
    }

    let mut has_pixel_errors = false;
    for (rgb, (count, first_x, first_y)) in &unknown_colors {
        report.push_error(
            "MAP_UNKNOWN_COLOR",
            format!(
                "Unknown RGB {:?} in '{}' ({} px, first at {},{})",
                rgb, prov_rel, count, first_x, first_y
            ),
            prov_path_hint.clone(),
        );
        has_pixel_errors = true;
    }

    for (idx, def) in definitions.iter().enumerate() {
        let count = pixel_counts.get(idx).copied().unwrap_or(0);
        if count == 0 {
            report.push_warning(
                "MAP_PROVINCE_ZERO_PIXELS",
                format!(
                    "Province id {} ('{}') has 0 pixels on '{}'",
                    def.id, def.name, prov_rel
                ),
                prov_path_hint.clone(),
            );
        } else if count < MIN_PROVINCE_PIXELS {
            report.push_warning(
                "MAP_PROVINCE_TINY",
                format!(
                    "Province id {} ('{}') has only {} px (< {}) — possible stray/antialiased pixels",
                    def.id, def.name, count, MIN_PROVINCE_PIXELS
                ),
                prov_path_hint.clone(),
            );
        }
    }

    if has_def_errors || has_pixel_errors {
        return None;
    }

    // Load optional biomes.png (L8 grayscale) via VFS; fallback deterministically from ProvinceDef.terrain.
    let biomes_rel = join_map_rel(&norm_dir, &header.biomes_png);
    let biomes = if let Some(ref rel) = biomes_rel
        && let Some(entry) = vfs.resolve(rel)
    {
        let hint = Some(entry.physical_path.clone());
        let b_bytes = match vfs.read_bytes(rel) {
            Ok(b) => b,
            Err(err) => {
                report.push_error(
                    "MAP_BIOMES_READ",
                    format!("Failed to read '{}': {}", rel, err),
                    hint,
                );
                return None;
            }
        };
        let b_img = match image::load_from_memory_with_format(&b_bytes, ImageFormat::Png) {
            Ok(img) => img,
            Err(err) => {
                report.push_error(
                    "MAP_BIOMES_DECODE",
                    format!("Failed to decode PNG '{}': {}", rel, err),
                    hint,
                );
                return None;
            }
        };
        if b_img.width() != header.width || b_img.height() != header.height {
            report.push_error(
                "MAP_BIOMES_SIZE_MISMATCH",
                format!(
                    "'{}' dimensions {}x{} do not match definitions.toml {}x{}",
                    rel,
                    b_img.width(),
                    b_img.height(),
                    header.width,
                    header.height
                ),
                hint,
            );
            return None;
        }
        let raw_biomes = match b_img {
            DynamicImage::ImageLuma8(l8) => l8.into_raw(),
            _ => {
                report.push_error(
                    "MAP_BIOMES_FORMAT",
                    format!("'{}' must be 8-bit grayscale (L8)", rel),
                    hint,
                );
                return None;
            }
        };
        if let Some(&bad_code) = raw_biomes.iter().find(|&&c| !is_valid_biome_code(c)) {
            report.push_error(
                "MAP_BIOMES_INVALID_CODE",
                format!(
                    "'{}' contains invalid biome code {} (valid range: 0..={})",
                    rel, bad_code, BIOME_SWAMP
                ),
                hint,
            );
            return None;
        }
        raw_biomes
    } else {
        build_biomes_from_definitions(&province_ids, &definitions)
    };

    // Extract deduplicated sorted 4-neighbor undirected edges using dense 0-based indices.
    let adjacency_edges =
        rebuild_adjacency_edges(header.width, header.height, &province_ids, &definitions);

    Some(LoadedMap {
        width: header.width,
        height: header.height,
        sea_level: header.sea_level,
        province_ids,
        heights,
        biomes,
        definitions,
        adjacency_edges,
    })
}

/// Детерминированно строит попиксельный массив биомов `L8` из `ProvinceDef.terrain`
/// (для морских и пустых пикселей всегда ставится `BIOME_SEA = 0`).
pub fn build_biomes_from_definitions(province_ids: &[u16], definitions: &[ProvinceDef]) -> Vec<u8> {
    let max_id = definitions.iter().map(|d| d.id).max().unwrap_or(0) as usize;
    let mut code_by_id = vec![BIOME_SEA; max_id + 1];
    for def in definitions {
        code_by_id[def.id as usize] = if def.is_sea {
            BIOME_SEA
        } else {
            terrain_name_to_biome_code(&def.terrain)
        };
    }
    province_ids
        .iter()
        .map(|&pid| code_by_id.get(pid as usize).copied().unwrap_or(BIOME_SEA))
        .collect()
}

/// Вычисляет доминирующий сухопутный биом (`"plains"`, `"hills"`, `"mountains"`, `"swamp"`)
/// для конкретной провинции по её пикселям в `map.biomes`.
/// Игнорирует `BIOME_SEA` для сухопутных провинций; при равенстве побеждает наименьший код `1..=4`.
pub fn dominant_terrain_for_province(map: &LoadedMap, province_id: u16) -> Option<&'static str> {
    let def = map.definition_of_id(province_id)?;
    if def.is_sea {
        return Some("sea");
    }
    if map.biomes.len() != map.province_ids.len() {
        return None;
    }
    let mut counts = [0u32; 5];
    for (&pid, &b) in map.province_ids.iter().zip(map.biomes.iter()) {
        if pid == province_id && (1..=4).contains(&b) {
            counts[b as usize] = counts[b as usize].saturating_add(1);
        }
    }
    let mut best_code: u8 = 0;
    let mut best_count: u32 = 0;
    for code in 1u8..=4u8 {
        let c = counts[code as usize];
        if c > best_count {
            best_count = c;
            best_code = code;
        }
    }
    if best_count == 0 {
        None
    } else {
        Some(biome_code_to_terrain_name(best_code))
    }
}

/// Пересчитывает отсортированный список неориентированных рёбер соседства (4-соседа, `a < b`,
/// без петель и дублей) по плотным 0-индексам массива `definitions`.
///
/// Предполагается, что `definitions` отсортирован по возрастанию `id`.
pub fn rebuild_adjacency_edges(
    width: u32,
    height: u32,
    province_ids: &[u16],
    definitions: &[ProvinceDef],
) -> Vec<MapEdge> {
    let w = width as usize;
    let h = height as usize;
    let Some(expected) = w.checked_mul(h) else {
        return Vec::new();
    };
    if province_ids.len() < expected || definitions.is_empty() {
        return Vec::new();
    }

    let mut id_to_idx: BTreeMap<u16, usize> = BTreeMap::new();
    for (idx, def) in definitions.iter().enumerate() {
        id_to_idx.insert(def.id, idx);
    }

    let mut edge_pairs: BTreeSet<(u32, u32)> = BTreeSet::new();
    for y in 0..h {
        let row_off = y * w;
        for x in 0..w {
            let id_a = province_ids[row_off + x];
            if id_a == 0 {
                continue;
            }
            if x + 1 < w {
                let id_b = province_ids[row_off + x + 1];
                if id_b != 0
                    && id_b != id_a
                    && let (Some(&ia), Some(&ib)) = (id_to_idx.get(&id_a), id_to_idx.get(&id_b))
                {
                    let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
                    edge_pairs.insert((lo as u32, hi as u32));
                }
            }
            if y + 1 < h {
                let id_b = province_ids[(y + 1) * w + x];
                if id_b != 0
                    && id_b != id_a
                    && let (Some(&ia), Some(&ib)) = (id_to_idx.get(&id_a), id_to_idx.get(&id_b))
                {
                    let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
                    edge_pairs.insert((lo as u32, hi as u32));
                }
            }
        }
    }

    let mut adjacency_edges = Vec::with_capacity(edge_pairs.len());
    for (a, b) in edge_pairs {
        let (cost_raw, flags) = match (definitions.get(a as usize), definitions.get(b as usize)) {
            (Some(da), Some(db)) => compute_edge_cost_and_flags(da, db),
            _ => (10_000, EDGE_FLAG_LAND),
        };
        adjacency_edges.push(MapEdge {
            a,
            b,
            cost_raw,
            flags,
        });
    }
    adjacency_edges
}

/// Возвращает минимальный свободный ID провинции в диапазоне `1..=65534`.
pub fn next_free_province_id(map: &LoadedMap) -> u16 {
    let mut used: BTreeSet<u16> = BTreeSet::new();
    for def in &map.definitions {
        used.insert(def.id);
    }
    for candidate in 1u16..=65534u16 {
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    65534
}

/// Детерминированно подбирает уникальный контрастный 24-битный цвет RGB для новой провинции,
/// исключая `[0, 0, 0]` и все цвета уже существующих провинций.
pub fn next_free_unique_rgb(map: &LoadedMap) -> [u8; 3] {
    let mut used: BTreeSet<[u8; 3]> = BTreeSet::new();
    used.insert([0, 0, 0]);
    for def in &map.definitions {
        used.insert(def.rgb);
    }

    // Шаг по взаимно простым приращениям (золотой сдвиг в RGB-кубе) гарантирует
    // визуально различимые цвета без пересечений и без `f32`/`f64`.
    let mut seed: u32 = (map.definitions.len() as u32).saturating_add(1);
    for _ in 0..200_000u32 {
        let r = (((seed.wrapping_mul(97)).wrapping_add(53)) % 216).saturating_add(24) as u8;
        let g = (((seed.wrapping_mul(151)).wrapping_add(101)) % 216).saturating_add(24) as u8;
        let b = (((seed.wrapping_mul(211)).wrapping_add(173)) % 216).saturating_add(24) as u8;
        let rgb = [r, g, b];
        if !used.contains(&rgb) {
            return rgb;
        }
        seed = seed.wrapping_add(1);
    }

    // Гарантированный последовательный fallback.
    for r in 1u8..=255 {
        for g in 0u8..=255 {
            for b in 0u8..=255 {
                let rgb = [r, g, b];
                if !used.contains(&rgb) {
                    return rgb;
                }
            }
        }
    }
    [255, 255, 255]
}

/// Подсчитывает количество пикселей каждой провинции (индексация `0..map.definitions.len()`).
pub fn province_pixel_counts(map: &LoadedMap) -> Vec<u32> {
    let mut counts = vec![0u32; map.definitions.len()];
    let max_id = map.definitions.iter().map(|d| d.id).max().unwrap_or(0) as usize;
    let mut id_to_idx = vec![usize::MAX; max_id + 1];
    for (idx, def) in map.definitions.iter().enumerate() {
        id_to_idx[def.id as usize] = idx;
    }
    for &pid in &map.province_ids {
        if pid == 0 {
            continue;
        }
        if let Some(&idx) = id_to_idx.get(pid as usize)
            && idx != usize::MAX
            && let Some(slot) = counts.get_mut(idx)
        {
            *slot = slot.saturating_add(1);
        }
    }
    counts
}

/// Валидирует `LoadedMap` перед сохранением на диск (проверяет уникальность ID/RGB,
/// целостность ссылок и предупреждает о провинциях с 0 пикселей).
pub fn validate_map_before_save(map: &LoadedMap, report: &mut DiagnosticReport) {
    let Some(expected) = (map.width as usize).checked_mul(map.height as usize) else {
        report.push_error(
            "MAP_DIMENSIONS_OVERFLOW",
            "Размеры карты переполняют usize",
            None,
        );
        return;
    };
    if map.province_ids.len() != expected {
        report.push_error(
            "MAP_PROVINCES_BUFFER_SIZE",
            format!(
                "Размер province_ids ({}) не соответствует {}x{}",
                map.province_ids.len(),
                map.width,
                map.height
            ),
            None,
        );
    }
    if map.heights.len() != expected {
        report.push_error(
            "MAP_HEIGHTMAP_BUFFER_SIZE",
            format!(
                "Размер heights ({}) не соответствует {}x{}",
                map.heights.len(),
                map.width,
                map.height
            ),
            None,
        );
    }

    let mut seen_ids: BTreeSet<u16> = BTreeSet::new();
    let mut seen_rgbs: BTreeMap<[u8; 3], u16> = BTreeMap::new();
    for def in &map.definitions {
        if def.id == 0 || def.id == u16::MAX {
            report.push_error(
                "MAP_PROVINCE_ID_RESERVED",
                format!(
                    "Провинция '{}' использует зарезервированный id {}",
                    def.name, def.id
                ),
                None,
            );
        }
        if !seen_ids.insert(def.id) {
            report.push_error(
                "MAP_DUPLICATE_ID",
                format!("Дублируется id провинции {}", def.id),
                None,
            );
        }
        if let Some(prev) = seen_rgbs.insert(def.rgb, def.id) {
            report.push_error(
                "MAP_DUPLICATE_RGB",
                format!(
                    "Коллизия RGB {:?} между провинциями #{} и #{}",
                    def.rgb, prev, def.id
                ),
                None,
            );
        }
    }

    let mut unknown_ids: BTreeSet<u16> = BTreeSet::new();
    for &pid in &map.province_ids {
        if pid != 0 && !seen_ids.contains(&pid) {
            unknown_ids.insert(pid);
        }
    }
    for pid in unknown_ids {
        report.push_error(
            "MAP_UNKNOWN_PROVINCE_ID",
            format!(
                "В растре встречен id провинции #{}, отсутствующий в definitions",
                pid
            ),
            None,
        );
    }

    let counts = province_pixel_counts(map);
    for (idx, def) in map.definitions.iter().enumerate() {
        let count = counts.get(idx).copied().unwrap_or(0);
        if count == 0 {
            report.push_warning(
                "MAP_PROVINCE_ZERO_PIXELS",
                format!(
                    "Провинция #{} ('{}') имеет 0 пикселей на карте",
                    def.id, def.name
                ),
                None,
            );
        }
    }
}

/// Кодирует `map.province_ids` в **строго 24-битный RGB8 PNG** без сглаживания и альфы.
/// Ошибка, если встречен ненулевой `province_id`, отсутствующий в `map.definitions`.
pub fn encode_provinces_png(map: &LoadedMap) -> Result<Vec<u8>, String> {
    let expected = (map.width as usize)
        .checked_mul(map.height as usize)
        .ok_or_else(|| "Переполнение размеров карты".to_string())?;
    if map.province_ids.len() != expected {
        return Err(format!(
            "Размер province_ids ({}) не равен {}x{}",
            map.province_ids.len(),
            map.width,
            map.height
        ));
    }

    let mut id_to_rgb: BTreeMap<u16, [u8; 3]> = BTreeMap::new();
    for def in &map.definitions {
        if let Some(prev) = id_to_rgb.insert(def.id, def.rgb) {
            return Err(format!(
                "Дублируется определение провинции #{} (прежний rgb {:?})",
                def.id, prev
            ));
        }
    }

    let byte_len = expected
        .checked_mul(3)
        .ok_or_else(|| "Переполнение буфера RGB8".to_string())?;
    let mut raw = vec![0u8; byte_len];
    for (i, &pid) in map.province_ids.iter().enumerate() {
        let rgb = if pid == 0 {
            [0u8, 0, 0]
        } else {
            *id_to_rgb.get(&pid).ok_or_else(|| {
                format!(
                    "В растре встречен неизвестный province_id = {}, отсутствующий в definitions",
                    pid
                )
            })?
        };
        let off = i * 3;
        raw[off] = rgb[0];
        raw[off + 1] = rgb[1];
        raw[off + 2] = rgb[2];
    }

    let img = image::RgbImage::from_raw(map.width, map.height, raw)
        .ok_or_else(|| "Не удалось собрать RgbImage".to_string())?;
    encode_png_bytes(&DynamicImage::ImageRgb8(img))
        .map_err(|e| format!("Ошибка кодирования provinces.png: {}", e))
}

/// Кодирует `map.heights` в **строго 16-битный grayscale PNG (`L16`)**.
pub fn encode_heightmap_png(map: &LoadedMap) -> Result<Vec<u8>, String> {
    let expected = (map.width as usize)
        .checked_mul(map.height as usize)
        .ok_or_else(|| "Переполнение размеров карты".to_string())?;
    if map.heights.len() != expected {
        return Err(format!(
            "Размер heights ({}) не равен {}x{}",
            map.heights.len(),
            map.width,
            map.height
        ));
    }
    let img = image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_raw(
        map.width,
        map.height,
        map.heights.clone(),
    )
    .ok_or_else(|| "Не удалось собрать Luma16 ImageBuffer".to_string())?;
    encode_png_bytes(&DynamicImage::ImageLuma16(img))
        .map_err(|e| format!("Ошибка кодирования heightmap.png: {}", e))
}

/// Кодирует `map.biomes` в **строго 8-битный grayscale PNG (`L8`)** без сглаживания и альфы.
pub fn encode_biomes_png(map: &LoadedMap) -> Result<Vec<u8>, String> {
    let expected = (map.width as usize)
        .checked_mul(map.height as usize)
        .ok_or_else(|| "Переполнение размеров карты".to_string())?;
    if map.biomes.len() != expected {
        return Err(format!(
            "Размер biomes ({}) не равен {}x{}",
            map.biomes.len(),
            map.width,
            map.height
        ));
    }
    if let Some(&bad) = map.biomes.iter().find(|&&c| !is_valid_biome_code(c)) {
        return Err(format!(
            "Недопустимый код биома {} (допустимо 0..={})",
            bad, BIOME_SWAMP
        ));
    }
    let img = image::ImageBuffer::<image::Luma<u8>, Vec<u8>>::from_raw(
        map.width,
        map.height,
        map.biomes.clone(),
    )
    .ok_or_else(|| "Не удалось собрать Luma8 ImageBuffer".to_string())?;
    encode_png_bytes(&DynamicImage::ImageLuma8(img))
        .map_err(|e| format!("Ошибка кодирования biomes.png: {}", e))
}

/// Извлекает имена файлов `provinces_png` и `heightmap_png` из текста `definitions.toml`.
pub fn parse_map_filenames(toml_text: &str) -> Option<(String, String)> {
    let parsed: MapDefinitionsFile = toml::from_str(toml_text).ok()?;
    Some((parsed.map.provinces_png, parsed.map.heightmap_png))
}

/// Извлекает имя файла `biomes_png` из текста `definitions.toml`.
pub fn parse_map_biomes_filename(toml_text: &str) -> Option<String> {
    let parsed: MapDefinitionsFile = toml::from_str(toml_text).ok()?;
    Some(parsed.map.biomes_png)
}

/// Детерминированно сериализует `definitions.toml` (все `[[provinces]]` отсортированы по `id`).
pub fn serialize_definitions_toml(
    map: &LoadedMap,
    provinces_png: &str,
    heightmap_png: &str,
) -> Result<String, String> {
    serialize_definitions_toml_with_biomes(map, provinces_png, heightmap_png, "biomes.png")
}

/// Вариант [`serialize_definitions_toml`] с явным именем `biomes_png`.
pub fn serialize_definitions_toml_with_biomes(
    map: &LoadedMap,
    provinces_png: &str,
    heightmap_png: &str,
    biomes_png: &str,
) -> Result<String, String> {
    let mut provinces = map.definitions.clone();
    provinces.sort_by_key(|d| d.id);
    let file = MapDefinitionsFile {
        map: MapHeader {
            width: map.width,
            height: map.height,
            sea_level: map.sea_level,
            provinces_png: provinces_png.to_string(),
            heightmap_png: heightmap_png.to_string(),
            biomes_png: biomes_png.to_string(),
        },
        provinces,
    };
    toml::to_string_pretty(&file)
        .map_err(|e| format!("Ошибка сериализации definitions.toml: {}", e))
}

/// Validates and decodes an in-memory PNG slice (useful for callers checking raw assets).
pub fn decode_png_bytes(bytes: &[u8]) -> Result<DynamicImage, image::ImageError> {
    image::load_from_memory_with_format(bytes, ImageFormat::Png)
}

/// Encodes a `DynamicImage` into PNG bytes in memory.
pub fn encode_png_bytes(img: &DynamicImage) -> Result<Vec<u8>, image::ImageError> {
    let mut cursor = Cursor::new(Vec::new());
    img.write_to(&mut cursor, ImageFormat::Png)?;
    Ok(cursor.into_inner())
}

fn join_map_rel(norm_dir: &str, child: &str) -> Option<String> {
    let norm_child = normalize_rel_path(child)?;
    if norm_child.is_empty() {
        return None;
    }
    Some(format!("{}/{}", norm_dir, norm_child))
}

fn is_known_terrain(t: &str) -> bool {
    matches!(t, "sea" | "plains" | "hills" | "mountains" | "swamp")
}

fn compute_edge_cost_and_flags(a: &ProvinceDef, b: &ProvinceDef) -> (i64, u32) {
    match (a.is_sea, b.is_sea) {
        (true, true) => (15_000, EDGE_FLAG_SEA),
        (true, false) | (false, true) => (40_000, EDGE_FLAG_COASTAL),
        (false, false) => {
            let mut cost = 10_000_i64;
            let mut flags = EDGE_FLAG_LAND;
            if a.terrain == "mountains" || b.terrain == "mountains" {
                cost = 30_000;
                flags |= EDGE_FLAG_MOUNTAIN;
            } else if a.terrain == "hills" || b.terrain == "hills" {
                cost = 15_000;
            } else if a.terrain == "swamp" || b.terrain == "swamp" {
                cost = 14_000;
            }
            (cost, flags)
        }
    }
}
