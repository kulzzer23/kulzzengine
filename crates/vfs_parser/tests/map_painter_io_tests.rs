use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use vfs_parser::{
    BIOME_HILLS, BIOME_MOUNTAINS, BIOME_PLAINS, BIOME_SEA, BIOME_SWAMP, DiagnosticReport,
    LoadedMap, ProvinceDef, Severity, VfsRoot, atomic_write_bytes, atomic_write_text,
    build_biomes_from_definitions, compile_catalog_from_vfs, dominant_terrain_for_province,
    encode_biomes_png, encode_heightmap_png, encode_provinces_png, load_map_from_vfs,
    next_free_province_id, next_free_unique_rgb, rebuild_adjacency_edges,
    serialize_definitions_toml, validate_map_before_save,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "kulzzengine_map_painter_io_{}_{}_{}",
            prefix,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn minimal_project_toml() -> &'static str {
    r#"
[project]
id = "map_painter_io"
name = "Map Painter IO"
version = "0.1.0"
engine_version = "0.1"

[simulation]
entry_map = "map/test_map"
start_date = "0100-01-01"
default_ruleset = "common/defines.dsl"
"#
}

#[test]
fn map_encode_atomic_write_and_reload_roundtrip_is_bitwise_exact() {
    let tmp = TempDir::new("roundtrip");
    let w = 12u32;
    let h = 10u32;
    let definitions = vec![
        ProvinceDef {
            id: 1,
            rgb: [12, 48, 128],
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
            rgb: [64, 152, 72],
            is_sea: false,
            owner_id: 1,
            name: "Провинция #2".to_string(),
            terrain: "plains".to_string(),
            base_tax: 12_500,
            rgo_good: None,
            rgo_output: None,
        },
        ProvinceDef {
            id: 5,
            rgb: [180, 96, 54],
            is_sea: false,
            owner_id: 2,
            name: "Провинция #5".to_string(),
            terrain: "mountains".to_string(),
            base_tax: 8_000,
            rgo_good: None,
            rgo_output: None,
        },
    ];

    let mut province_ids = Vec::with_capacity((w * h) as usize);
    let mut heights = Vec::with_capacity((w * h) as usize);
    let mut biomes = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let pid = if x < 4 {
                1
            } else if y < 5 {
                2
            } else {
                5
            };
            let b = if pid == 1 {
                BIOME_SEA
            } else if (x + y) % 3 == 0 {
                BIOME_SWAMP
            } else if pid == 5 {
                BIOME_MOUNTAINS
            } else {
                BIOME_PLAINS
            };
            province_ids.push(pid);
            heights.push(10_000 + (y as u16) * 2_000 + (x as u16) * 350);
            biomes.push(b);
        }
    }

    let adjacency_edges = rebuild_adjacency_edges(w, h, &province_ids, &definitions);
    let orig = LoadedMap {
        width: w,
        height: h,
        sea_level: 15_000,
        province_ids,
        heights,
        biomes,
        definitions,
        adjacency_edges,
    };

    let mut save_diag = DiagnosticReport::new();
    validate_map_before_save(&orig, &mut save_diag);
    assert!(
        !save_diag.has_errors(),
        "unexpected save errors: {:?}",
        save_diag.items
    );

    let prov_png = encode_provinces_png(&orig).expect("encode Rgb8 provinces.png");
    let hm_png = encode_heightmap_png(&orig).expect("encode L16 heightmap.png");
    let biomes_png = encode_biomes_png(&orig).expect("encode L8 biomes.png");
    let defs_toml = serialize_definitions_toml(&orig, "provinces.png", "heightmap.png")
        .expect("serialize toml");

    let map_dir = tmp.path().join("game/map/test_map");
    atomic_write_text(&tmp.path().join("project.toml"), minimal_project_toml()).unwrap();
    atomic_write_bytes(&map_dir.join("provinces.png"), &prov_png).unwrap();
    atomic_write_bytes(&map_dir.join("heightmap.png"), &hm_png).unwrap();
    atomic_write_text(&map_dir.join("definitions.toml"), &defs_toml).unwrap();

    // Without biomes.png: load must succeed with deterministic fallback from ProvinceDef.terrain.
    let mut fb_diag = DiagnosticReport::new();
    let vfs_fb = VfsRoot::from_project_dir(tmp.path(), &[], &mut fb_diag).unwrap();
    let fb_map = load_map_from_vfs(&vfs_fb, "map/test_map", &mut fb_diag)
        .expect("map without biomes.png must fall back cleanly");
    assert!(
        fb_diag.is_ok_strict(),
        "fallback should have zero errors/warnings: {:?}",
        fb_diag.items
    );
    assert_eq!(
        fb_map.biomes,
        build_biomes_from_definitions(&orig.province_ids, &orig.definitions)
    );

    // With biomes.png: bitwise round-trip exact match.
    atomic_write_bytes(&map_dir.join("biomes.png"), &biomes_png).unwrap();
    let mut load_diag = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &[], &mut load_diag).unwrap();
    let reloaded =
        load_map_from_vfs(&vfs, "map/test_map", &mut load_diag).expect("reloaded map must succeed");
    assert!(
        load_diag.is_ok_strict(),
        "roundtrip should have zero errors/warnings: {:?}",
        load_diag.items
    );
    assert_eq!(reloaded, orig);

    // dominant_terrain_for_province ignores BIOME_SEA on land and picks majority code.
    let mut dom_map = orig.clone();
    dom_map.biomes.fill(BIOME_SEA);
    let p2_indices: Vec<usize> = dom_map
        .province_ids
        .iter()
        .enumerate()
        .filter_map(|(i, &pid)| if pid == 2 { Some(i) } else { None })
        .collect();
    for (k, idx) in p2_indices.into_iter().enumerate() {
        dom_map.biomes[idx] = if k < 2 { BIOME_HILLS } else { BIOME_SWAMP };
    }
    assert_eq!(dominant_terrain_for_province(&dom_map, 2), Some("swamp"));
    assert_eq!(dominant_terrain_for_province(&dom_map, 1), Some("sea"));

    // Invalid biome code must fail encoding cleanly.
    let mut bad_biome = orig.clone();
    bad_biome.biomes[0] = 250;
    assert!(encode_biomes_png(&bad_biome).is_err());

    // Unknown province ID in raster must fail encoding cleanly.
    let mut bad = orig.clone();
    bad.province_ids[0] = 999;
    assert!(encode_provinces_png(&bad).is_err());
}

#[test]
fn next_free_id_and_unique_rgb_avoid_collisions() {
    let defs = vec![
        ProvinceDef {
            id: 1,
            rgb: [10, 20, 30],
            is_sea: false,
            owner_id: 1,
            name: "A".to_string(),
            terrain: "plains".to_string(),
            base_tax: 10_000,
            rgo_good: None,
            rgo_output: None,
        },
        ProvinceDef {
            id: 3,
            rgb: [40, 50, 60],
            is_sea: false,
            owner_id: 1,
            name: "B".to_string(),
            terrain: "plains".to_string(),
            base_tax: 10_000,
            rgo_good: None,
            rgo_output: None,
        },
    ];
    let map = LoadedMap {
        width: 2,
        height: 2,
        sea_level: 1000,
        province_ids: vec![1, 1, 3, 3],
        heights: vec![2000; 4],
        biomes: vec![1u8; 4],
        definitions: defs,
        adjacency_edges: Vec::new(),
    };

    assert_eq!(next_free_province_id(&map), 2);
    let new_rgb = next_free_unique_rgb(&map);
    assert_ne!(new_rgb, [0, 0, 0]);
    assert_ne!(new_rgb, [10, 20, 30]);
    assert_ne!(new_rgb, [40, 50, 60]);

    // Zero-pixel warning on save validation.
    let mut zero_map = map.clone();
    zero_map.definitions.push(ProvinceDef {
        id: 2,
        rgb: new_rgb,
        is_sea: false,
        owner_id: 1,
        name: "Empty".to_string(),
        terrain: "plains".to_string(),
        base_tax: 10_000,
        rgo_good: None,
        rgo_output: None,
    });
    let mut diag = DiagnosticReport::new();
    validate_map_before_save(&zero_map, &mut diag);
    assert!(!diag.has_errors());
    assert!(
        diag.items
            .iter()
            .any(|d| d.code == "MAP_PROVINCE_ZERO_PIXELS")
    );
}

#[test]
fn country_with_zero_provinces_is_allowed_while_collisions_and_missing_owners_fail() {
    let tmp = TempDir::new("country_links");
    fs::create_dir_all(tmp.path().join("game/common/countries")).unwrap();
    atomic_write_text(&tmp.path().join("project.toml"), minimal_project_toml()).unwrap();

    // Country 1 owns prov 1; Country 2 owns 0 provinces (must be Info only, 0 errors/warnings!).
    atomic_write_text(
        &tmp.path().join("game/common/countries/c01.dsl"),
        "country \"C01\" {\n    map_owner_id = 1\n    name_ru = \"One\"\n    color = [10, 20, 30]\n    starting_treasury = 10.0\n    tax_rate = 0.2\n}\n",
    )
    .unwrap();
    atomic_write_text(
        &tmp.path().join("game/common/countries/c02.dsl"),
        "country \"C02\" {\n    map_owner_id = 2\n    name_ru = \"Two\"\n    color = [40, 50, 60]\n    starting_treasury = 10.0\n    tax_rate = 0.2\n}\n",
    )
    .unwrap();

    let map = LoadedMap {
        width: 2,
        height: 1,
        sea_level: 100,
        province_ids: vec![1, 2],
        heights: vec![200, 200],
        biomes: vec![1u8, 0u8],
        definitions: vec![
            ProvinceDef {
                id: 1,
                rgb: [10, 10, 10],
                is_sea: false,
                owner_id: 1,
                name: "P1".to_string(),
                terrain: "plains".to_string(),
                base_tax: 10_000,
                rgo_good: None,
                rgo_output: None,
            },
            ProvinceDef {
                id: 2,
                rgb: [20, 20, 20],
                is_sea: true,
                owner_id: 0,
                name: "Sea".to_string(),
                terrain: "sea".to_string(),
                base_tax: 0,
                rgo_good: None,
                rgo_output: None,
            },
        ],
        adjacency_edges: Vec::new(),
    };

    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &[], &mut report).unwrap();
    let cat = compile_catalog_from_vfs(&vfs, Some(&map), &mut report);
    assert!(
        report.is_ok_strict(),
        "zero-province country must not error/warn: {:?}",
        report.items
    );
    assert!(
        report
            .items
            .iter()
            .any(|d| d.code == "MAP_COUNTRY_ZERO_PROVINCES" && d.severity == Severity::Info)
    );
    assert_eq!(cat.next_free_map_owner_id(Some(&map)), 3);

    // Collision on map_owner_id = 2 must be an Error.
    atomic_write_text(
        &tmp.path().join("game/common/countries/c03.dsl"),
        "country \"C03\" {\n    map_owner_id = 2\n    name_ru = \"Dup\"\n    color = [70, 80, 90]\n    starting_treasury = 10.0\n    tax_rate = 0.2\n}\n",
    )
    .unwrap();
    let mut r_col = DiagnosticReport::new();
    let vfs_col = VfsRoot::from_project_dir(tmp.path(), &[], &mut r_col).unwrap();
    let _ = compile_catalog_from_vfs(&vfs_col, Some(&map), &mut r_col);
    assert!(
        r_col
            .items
            .iter()
            .any(|d| d.code == "MAP_COUNTRY_LINK_MISMATCH" && d.severity == Severity::Error)
    );

    // Land province referencing missing non-zero owner_id = 9 must be an Error.
    let mut missing_map = map.clone();
    missing_map.definitions[0].owner_id = 9;
    let mut r_miss = DiagnosticReport::new();
    let _ = compile_catalog_from_vfs(&vfs, Some(&missing_map), &mut r_miss);
    assert!(
        r_miss
            .items
            .iter()
            .any(|d| d.code == "MAP_COUNTRY_LINK_MISMATCH" && d.severity == Severity::Error)
    );
}
