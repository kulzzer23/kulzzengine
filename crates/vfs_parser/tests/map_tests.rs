use image::{DynamicImage, ImageBuffer, Luma, Rgb};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use vfs_parser::{
    DiagnosticReport, EDGE_FLAG_COASTAL, EDGE_FLAG_LAND, EDGE_FLAG_MOUNTAIN, EDGE_FLAG_SEA,
    VfsRoot, encode_png_bytes, load_map_from_vfs,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "kulzzengine_map_test_{}_{}_{}",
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

fn write_project_and_map(
    base: &Path,
    defs_toml: &str,
    prov: &ImageBuffer<Rgb<u8>, Vec<u8>>,
    hm: &ImageBuffer<Luma<u16>, Vec<u16>>,
) {
    let project_toml = r#"
[project]
id = "map_test"
name = "Map Test"
version = "0.1.0"
engine_version = "0.1"

[simulation]
entry_map = "map/test_basin"
start_date = "0382-01-01"
default_ruleset = "common/defines.dsl"
"#;
    fs::create_dir_all(base.join("game/map/test_basin")).unwrap();
    fs::write(base.join("project.toml"), project_toml).unwrap();
    fs::write(base.join("game/map/test_basin/definitions.toml"), defs_toml).unwrap();
    let prov_bytes = encode_png_bytes(&DynamicImage::ImageRgb8(prov.clone())).unwrap();
    let hm_bytes = encode_png_bytes(&DynamicImage::ImageLuma16(hm.clone())).unwrap();
    fs::write(base.join("game/map/test_basin/provinces.png"), prov_bytes).unwrap();
    fs::write(base.join("game/map/test_basin/heightmap.png"), hm_bytes).unwrap();
}

#[test]
fn valid_map_builds_sorted_edges_and_flags() {
    let tmp = TempDir::new("valid");
    // 16x16 map split into 4 quadrants (8x8 = 64 px each, >= MIN_PROVINCE_PIXELS):
    // NW=1 (sea), NE=2 (sea), SW=3 (plains), SE=4 (mountains)
    let defs = r#"
[map]
width = 16
height = 16
sea_level = 20000

[[provinces]]
id = 4
rgb = [120, 120, 120]
is_sea = false
owner_id = 2
name = "Peaks"
terrain = "mountains"
base_tax = 6000

[[provinces]]
id = 1
rgb = [10, 40, 120]
is_sea = true
owner_id = 0
name = "Sea West"
terrain = "sea"
base_tax = 0

[[provinces]]
id = 3
rgb = [60, 140, 60]
is_sea = false
owner_id = 1
name = "Valley"
terrain = "plains"
base_tax = 12000

[[provinces]]
id = 2
rgb = [20, 60, 160]
is_sea = true
owner_id = 0
name = "Sea East"
terrain = "sea"
base_tax = 0
"#;
    let mut prov = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(16, 16);
    let mut hm = ImageBuffer::<Luma<u16>, Vec<u16>>::new(16, 16);
    for y in 0..16 {
        for x in 0..16 {
            let (rgb, h) = match (x >= 8, y >= 8) {
                (false, false) => ([10, 40, 120], 10_000),
                (true, false) => ([20, 60, 160], 12_000),
                (false, true) => ([60, 140, 60], 24_000),
                (true, true) => ([120, 120, 120], 48_000),
            };
            prov.put_pixel(x, y, Rgb(rgb));
            hm.put_pixel(x, y, Luma([h]));
        }
    }

    write_project_and_map(tmp.path(), defs, &prov, &hm);
    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &[], &mut report).unwrap();
    let map = load_map_from_vfs(&vfs, "map/test_basin", &mut report).expect("valid map must load");

    assert!(
        report.is_ok_strict(),
        "unexpected diagnostics: {:?}",
        report.items
    );
    assert_eq!(
        map.definitions.iter().map(|d| d.id).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
    assert_eq!(map.index_of_id(1), Some(0));
    assert_eq!(map.index_of_id(4), Some(3));
    assert_eq!(map.province_id_at(0, 0), Some(1));
    assert_eq!(map.province_id_at(15, 0), Some(2));
    assert_eq!(map.province_id_at(0, 15), Some(3));
    assert_eq!(map.province_id_at(15, 15), Some(4));

    // Edges must be strictly sorted with a < b and no duplicates:
    // (0,1) sea-sea, (0,2) coastal, (1,3) coastal, (2,3) land-mountain.
    assert_eq!(map.adjacency_edges.len(), 4);
    assert!(
        map.adjacency_edges
            .windows(2)
            .all(|w| (w[0].a, w[0].b) < (w[1].a, w[1].b))
    );
    assert_eq!(map.adjacency_edges[0].flags, EDGE_FLAG_SEA);
    assert_eq!(map.adjacency_edges[1].flags, EDGE_FLAG_COASTAL);
    assert_eq!(map.adjacency_edges[2].flags, EDGE_FLAG_COASTAL);
    assert_eq!(
        map.adjacency_edges[3].flags,
        EDGE_FLAG_LAND | EDGE_FLAG_MOUNTAIN
    );
}

#[test]
fn rejects_duplicate_rgb_collision() {
    let tmp = TempDir::new("dup_rgb");
    let defs = r#"
[map]
width = 8
height = 8
sea_level = 1000

[[provinces]]
id = 1
rgb = [100, 100, 100]
name = "A"

[[provinces]]
id = 2
rgb = [100, 100, 100]
name = "B"
"#;
    let prov = ImageBuffer::from_pixel(8, 8, Rgb([100, 100, 100]));
    let hm = ImageBuffer::from_pixel(8, 8, Luma([20_000u16]));
    write_project_and_map(tmp.path(), defs, &prov, &hm);

    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &[], &mut report).unwrap();
    assert!(load_map_from_vfs(&vfs, "map/test_basin", &mut report).is_none());
    assert!(report.items.iter().any(|d| d.code == "MAP_DUPLICATE_RGB"));
}

#[test]
fn rejects_dimension_mismatch() {
    let tmp = TempDir::new("dim_mismatch");
    let defs = r#"
[map]
width = 16
height = 16
sea_level = 1000

[[provinces]]
id = 1
rgb = [100, 100, 100]
name = "A"
"#;
    let prov = ImageBuffer::from_pixel(8, 8, Rgb([100, 100, 100]));
    let hm = ImageBuffer::from_pixel(16, 16, Luma([20_000u16]));
    write_project_and_map(tmp.path(), defs, &prov, &hm);

    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &[], &mut report).unwrap();
    assert!(load_map_from_vfs(&vfs, "map/test_basin", &mut report).is_none());
    assert!(
        report
            .items
            .iter()
            .any(|d| d.code == "MAP_PROVINCES_SIZE_MISMATCH")
    );
}

#[test]
fn rejects_unknown_rgb_pixel() {
    let tmp = TempDir::new("unknown_rgb");
    let defs = r#"
[map]
width = 8
height = 8
sea_level = 1000

[[provinces]]
id = 1
rgb = [100, 100, 100]
name = "A"
"#;
    let mut prov = ImageBuffer::from_pixel(8, 8, Rgb([100, 100, 100]));
    prov.put_pixel(3, 5, Rgb([255, 0, 255]));
    let hm = ImageBuffer::from_pixel(8, 8, Luma([20_000u16]));
    write_project_and_map(tmp.path(), defs, &prov, &hm);

    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &[], &mut report).unwrap();
    assert!(load_map_from_vfs(&vfs, "map/test_basin", &mut report).is_none());
    let err = report
        .items
        .iter()
        .find(|d| d.code == "MAP_UNKNOWN_COLOR")
        .expect("should report unknown color");
    assert!(err.message.contains("3,5"));
}

#[test]
fn warns_on_tiny_stray_province() {
    let tmp = TempDir::new("tiny_prov");
    let defs = r#"
[map]
width = 8
height = 8
sea_level = 1000

[[provinces]]
id = 1
rgb = [100, 100, 100]
name = "Main"

[[provinces]]
id = 2
rgb = [200, 50, 50]
name = "Tiny"
"#;
    let mut prov = ImageBuffer::from_pixel(8, 8, Rgb([100, 100, 100]));
    prov.put_pixel(0, 0, Rgb([200, 50, 50]));
    prov.put_pixel(1, 0, Rgb([200, 50, 50]));
    let hm = ImageBuffer::from_pixel(8, 8, Luma([20_000u16]));
    write_project_and_map(tmp.path(), defs, &prov, &hm);

    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &[], &mut report).unwrap();
    let map =
        load_map_from_vfs(&vfs, "map/test_basin", &mut report).expect("tiny province warns only");
    assert_eq!(map.definitions.len(), 2);
    assert!(!report.has_errors());
    assert!(report.items.iter().any(|d| d.code == "MAP_PROVINCE_TINY"));
}

#[test]
fn workspace_mirror_basin_loads_cleanly() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(&root, &[], &mut report).unwrap();
    let entry_map = vfs.manifest.simulation.entry_map.clone();
    let map = load_map_from_vfs(&vfs, &entry_map, &mut report).expect("mirror_basin must load");

    assert!(
        report.is_ok_strict(),
        "unexpected diagnostics: {:?}",
        report.items
    );
    assert_eq!(map.width, 1024);
    assert_eq!(map.height, 512);
    assert!(map.definitions.len() >= 100);
    assert!(map.land_province_count() >= 80);
    assert!(map.sea_province_count() >= 15);
    assert!(!map.adjacency_edges.is_empty());
    assert!(
        map.adjacency_edges
            .windows(2)
            .all(|w| (w[0].a, w[0].b) < (w[1].a, w[1].b))
    );
}

#[test]
fn gfx_assets_only_affect_client_assets_checksum() {
    let tmp = TempDir::new("gfx_checksum");
    let base = tmp.path();
    let game_dir = base.join("game");
    fs::create_dir_all(game_dir.join("common")).unwrap();
    fs::write(
        base.join("project.toml"),
        r#"[project]
id = "t"
name = "T"
version = "0.1.0"
engine_version = "0.1"

[paths]
base_game = "game"
mods_dir = "mods"

[simulation]
entry_map = "map/m"
start_date = "0382-01-01"
default_ruleset = "common/defines.dsl"
"#,
    )
    .unwrap();
    fs::write(game_dir.join("common/defines.dsl"), "tax = 1\n").unwrap();

    let mut report = DiagnosticReport::new();
    let vfs_before = VfsRoot::from_project_dir(base, &[], &mut report).unwrap();
    let cs_before = vfs_before.checksums(&mut report);

    fs::create_dir_all(game_dir.join("gfx/terrain")).unwrap();
    fs::write(
        game_dir.join("gfx/terrain/0_plains_albedo.png"),
        b"fake_png_bytes",
    )
    .unwrap();

    let vfs_after = VfsRoot::from_project_dir(base, &[], &mut report).unwrap();
    let cs_after = vfs_after.checksums(&mut report);

    assert_eq!(cs_before.simulation, cs_after.simulation);
    assert_ne!(cs_before.client_assets, cs_after.client_assets);
}
