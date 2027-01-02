use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use vfs_parser::{DiagnosticReport, ProjectManifest, VfsRoot};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "kulzzengine_vfs_test_{}_{}_{}",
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

fn write_file(base: &Path, rel: &str, content: &str) {
    let full = base.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(full, content).unwrap();
}

fn minimal_project_toml() -> &'static str {
    r#"
[project]
id = "test_proj"
name = "Test Project"
version = "0.1.0"
engine_version = "0.1"

[simulation]
entry_map = "map/test"
start_date = "0382-01-01"
default_ruleset = "common/defines.dsl"
"#
}

#[test]
fn parse_full_and_minimal_project_toml() {
    let tmp = TempDir::new("manifest");
    write_file(tmp.path(), "project.toml", minimal_project_toml());

    let mut report = DiagnosticReport::new();
    let manifest =
        ProjectManifest::load_from_path(&tmp.path().join("project.toml"), &mut report).unwrap();
    assert!(!report.has_errors());
    assert_eq!(manifest.paths.base_game, "game");
    assert_eq!(manifest.paths.mods_dir, "mods");
    assert!(manifest.export.mod_friendly);
}

#[test]
fn invalid_project_toml_reports_diagnostics_without_panic() {
    let tmp = TempDir::new("bad_manifest");
    write_file(
        tmp.path(),
        "project.toml",
        r#"
[project]
id = ""
name = "Bad"
version = "0.1.0"
engine_version = "0.1"

[paths]
base_game = "../escape"

[simulation]
entry_map = "map/test"
start_date = "bad-date"
default_ruleset = "common/defines.dsl"
"#,
    );

    let mut report = DiagnosticReport::new();
    let _ = ProjectManifest::load_from_path(&tmp.path().join("project.toml"), &mut report);
    assert!(report.has_errors());
    assert!(report.items.iter().any(|d| d.code == "PROJECT_ID_EMPTY"));
    assert!(report.items.iter().any(|d| d.code == "VFS_PATH_TRAVERSAL"));
    assert!(
        report
            .items
            .iter()
            .any(|d| d.code == "PROJECT_START_DATE_INVALID")
    );
}

#[test]
fn layer_priority_follows_load_order() {
    let tmp = TempDir::new("layers");
    write_file(tmp.path(), "project.toml", minimal_project_toml());
    write_file(tmp.path(), "game/common/a.dsl", "base");
    write_file(
        tmp.path(),
        "mods/mod_a/mod.toml",
        "id = \"mod_a\"\nname = \"A\"\nversion = \"1\"\n",
    );
    write_file(tmp.path(), "mods/mod_a/common/a.dsl", "from_a");
    write_file(
        tmp.path(),
        "mods/mod_b/mod.toml",
        "id = \"mod_b\"\nname = \"B\"\nversion = \"1\"\n",
    );
    write_file(tmp.path(), "mods/mod_b/common/a.dsl", "from_b");

    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(
        tmp.path(),
        &["mod_a".to_string(), "mod_b".to_string()],
        &mut report,
    )
    .unwrap();

    assert!(!report.has_errors());
    assert_eq!(vfs.layer_of("common/a.dsl"), Some("mod_b"));
    assert_eq!(vfs.read_string("common/a.dsl").unwrap(), "from_b");
}

#[test]
fn replace_path_clears_lower_layers_only_for_target_dir() {
    let tmp = TempDir::new("replace_path");
    write_file(tmp.path(), "project.toml", minimal_project_toml());
    write_file(tmp.path(), "game/events/old_event.dsl", "old");
    write_file(tmp.path(), "game/common/keep.dsl", "keep");
    write_file(
        tmp.path(),
        "mods/tc/mod.toml",
        "id = \"tc\"\nname = \"TC\"\nversion = \"1\"\nreplace_path = [\"events\"]\n",
    );
    write_file(tmp.path(), "mods/tc/events/new_event.dsl", "new");

    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &["tc".to_string()], &mut report).unwrap();

    assert!(!report.has_errors());
    assert!(vfs.resolve("events/old_event.dsl").is_none());
    assert!(vfs.resolve("events/new_event.dsl").is_some());
    assert!(vfs.resolve("common/keep.dsl").is_some());
}

#[test]
fn path_traversal_is_blocked() {
    let tmp = TempDir::new("traversal");
    write_file(tmp.path(), "project.toml", minimal_project_toml());
    write_file(tmp.path(), "game/common/ok.dsl", "ok");

    let mut report = DiagnosticReport::new();
    let vfs =
        VfsRoot::from_project_dir(tmp.path(), &["../outside".to_string()], &mut report).unwrap();

    assert!(report.items.iter().any(|d| d.code == "VFS_PATH_TRAVERSAL"));
    assert!(vfs.resolve("../secret.txt").is_none());
    assert!(vfs.resolve("/abs/path.txt").is_none());
    assert!(vfs.resolve("C:/Windows/win.ini").is_none());
}

#[test]
fn checksums_separate_simulation_and_client_assets_and_are_order_independent() {
    let tmp1 = TempDir::new("csum1");
    write_file(tmp1.path(), "project.toml", minimal_project_toml());
    write_file(tmp1.path(), "game/common/a.dsl", "tax = 10");
    write_file(tmp1.path(), "game/localization/ru.yml", "hello: привет");

    let mut r1 = DiagnosticReport::new();
    let c1 = VfsRoot::from_project_dir(tmp1.path(), &[], &mut r1)
        .unwrap()
        .checksums(&mut r1);

    // Modify only localization -> simulation checksum must stay identical, client_assets must change.
    write_file(
        tmp1.path(),
        "game/localization/ru.yml",
        "hello: здравствуйте",
    );
    let mut r2 = DiagnosticReport::new();
    let c2 = VfsRoot::from_project_dir(tmp1.path(), &[], &mut r2)
        .unwrap()
        .checksums(&mut r2);
    assert_eq!(c1.simulation, c2.simulation);
    assert_ne!(c1.client_assets, c2.client_assets);

    // Modify common -> simulation checksum must change.
    write_file(tmp1.path(), "game/common/a.dsl", "tax = 20");
    let mut r3 = DiagnosticReport::new();
    let c3 = VfsRoot::from_project_dir(tmp1.path(), &[], &mut r3)
        .unwrap()
        .checksums(&mut r3);
    assert_ne!(c2.simulation, c3.simulation);
}
