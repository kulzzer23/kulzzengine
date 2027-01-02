use crate::diagnostics::DiagnosticReport;
use crate::manifest::{ModManifest, ProjectManifest, has_windows_drive_prefix};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use xxhash_rust::xxh3::Xxh3;

/// A single resolved file entry inside `VfsRoot`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VfsEntry {
    /// Normalized relative path using `/` separators.
    pub rel_path: String,
    /// Absolute or project-rooted physical path on disk.
    pub physical_path: PathBuf,
    /// Name of the layer that provided this file (`"base"` or mod id).
    pub layer: String,
}

/// Deterministic XXH3 checksums separated into simulation-critical and client-only assets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct VfsChecksums {
    pub simulation: u64,
    pub client_assets: u64,
}

/// Layered virtual filesystem rooted at `project.toml`.
#[derive(Clone, Debug)]
pub struct VfsRoot {
    pub project_root: PathBuf,
    pub manifest: ProjectManifest,
    layer_order: Vec<String>,
    entries: BTreeMap<String, VfsEntry>,
}

impl VfsRoot {
    /// Loads `project.toml`, mounts `base_game` and `active_mods` in `load_order`.
    pub fn from_project_dir(
        project_root: &Path,
        active_mods: &[String],
        report: &mut DiagnosticReport,
    ) -> Option<Self> {
        let project_toml_path = project_root.join("project.toml");
        let manifest = ProjectManifest::load_from_path(&project_toml_path, report)?;

        let mut root = Self {
            project_root: project_root.to_path_buf(),
            manifest: manifest.clone(),
            layer_order: vec!["base".to_string()],
            entries: BTreeMap::new(),
        };

        let base_dir = project_root.join(&manifest.paths.base_game);
        if base_dir.is_dir() {
            root.mount_dir(&base_dir, "base", report);
        } else {
            report.push_warning(
                "VFS_BASE_DIR_MISSING",
                format!(
                    "Base game directory '{}' does not exist",
                    base_dir.display()
                ),
                Some(base_dir),
            );
        }

        let mods_root = project_root.join(&manifest.paths.mods_dir);
        for mod_id in active_mods {
            if !is_safe_rel_path(mod_id) {
                report.push_error(
                    "VFS_PATH_TRAVERSAL",
                    format!("Invalid mod id '{}'", mod_id),
                    None,
                );
                continue;
            }
            let mod_dir = mods_root.join(mod_id);
            let mod_toml = mod_dir.join("mod.toml");
            if let Some(mod_manifest) = ModManifest::load_from_path(&mod_toml, report) {
                for rp in &mod_manifest.replace_path {
                    if let Some(norm_rp) = normalize_rel_path(rp) {
                        root.apply_replace_path(&norm_rp);
                    } else {
                        report.push_error(
                            "MOD_REPLACE_PATH_INVALID",
                            format!("Invalid replace_path '{}' in mod '{}'", rp, mod_id),
                            Some(mod_toml.clone()),
                        );
                    }
                }
                root.layer_order.push(mod_manifest.id.clone());
                root.mount_dir(&mod_dir, &mod_manifest.id, report);
            }
        }

        Some(root)
    }

    /// Resolves a relative VFS path to its winning `VfsEntry`.
    pub fn resolve(&self, rel_path: &str) -> Option<&VfsEntry> {
        let norm = normalize_rel_path(rel_path)?;
        self.entries.get(&norm)
    }

    /// Reads raw bytes of a VFS file.
    pub fn read_bytes(&self, rel_path: &str) -> std::io::Result<Vec<u8>> {
        let entry = self.resolve(rel_path).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("VFS path not found or invalid: {}", rel_path),
            )
        })?;
        fs::read(&entry.physical_path)
    }

    /// Reads UTF-8 string of a VFS file.
    pub fn read_string(&self, rel_path: &str) -> std::io::Result<String> {
        let entry = self.resolve(rel_path).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("VFS path not found or invalid: {}", rel_path),
            )
        })?;
        fs::read_to_string(&entry.physical_path)
    }

    /// Lists all entries under `rel_dir` in deterministic sorted order.
    pub fn list_dir(&self, rel_dir: &str) -> Vec<&VfsEntry> {
        let Some(norm) = normalize_rel_path(rel_dir) else {
            return Vec::new();
        };
        let prefix = if norm.is_empty() {
            String::new()
        } else {
            format!("{}/", norm)
        };
        self.entries
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(_, v)| v)
            .collect()
    }

    /// Returns the winning layer name (`"base"` or mod id) for `rel_path`.
    pub fn layer_of(&self, rel_path: &str) -> Option<&str> {
        self.resolve(rel_path).map(|e| e.layer.as_str())
    }

    /// Returns the priority rank of a mounted layer (`0` = `"base"`, higher overrides lower).
    pub fn layer_rank(&self, layer: &str) -> Option<usize> {
        self.layer_order.iter().position(|l| l == layer)
    }

    /// Returns the ordered list of mounted layers (`"base"` followed by active mods).
    pub fn layer_order(&self) -> &[String] {
        &self.layer_order
    }

    /// Total number of mounted files.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no files are mounted.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Computes deterministic XXH3 checksums for simulation and client-only assets.
    pub fn checksums(&self, report: &mut DiagnosticReport) -> VfsChecksums {
        let mut sim_hasher = Xxh3::new();
        let mut client_hasher = Xxh3::new();

        for (rel_path, entry) in &self.entries {
            let bytes = match fs::read(&entry.physical_path) {
                Ok(b) => b,
                Err(err) => {
                    report.push_error(
                        "VFS_READ_FAILED",
                        format!("Failed to read '{}': {}", rel_path, err),
                        Some(entry.physical_path.clone()),
                    );
                    continue;
                }
            };

            let mut file_hasher = Xxh3::new();
            file_hasher.update(&bytes);
            let file_digest = file_hasher.digest();

            if is_simulation_path(rel_path) {
                sim_hasher.update(rel_path.as_bytes());
                sim_hasher.update(&[0]);
                sim_hasher.update(&file_digest.to_le_bytes());
            } else {
                client_hasher.update(rel_path.as_bytes());
                client_hasher.update(&[0]);
                client_hasher.update(&file_digest.to_le_bytes());
            }
        }

        VfsChecksums {
            simulation: sim_hasher.digest(),
            client_assets: client_hasher.digest(),
        }
    }

    fn apply_replace_path(&mut self, norm_prefix: &str) {
        let dir_prefix = format!("{}/", norm_prefix);
        self.entries
            .retain(|k, _| k != norm_prefix && !k.starts_with(&dir_prefix));
    }

    fn mount_dir(&mut self, dir: &Path, layer: &str, report: &mut DiagnosticReport) {
        let mut stack = vec![dir.to_path_buf()];
        while let Some(current) = stack.pop() {
            let read_dir = match fs::read_dir(&current) {
                Ok(rd) => rd,
                Err(err) => {
                    report.push_error(
                        "VFS_DIR_READ_FAILED",
                        format!("Failed to read directory '{}': {}", current.display(), err),
                        Some(current),
                    );
                    continue;
                }
            };

            let mut children = Vec::new();
            for item in read_dir {
                match item {
                    Ok(entry) => children.push(entry.path()),
                    Err(err) => report.push_error(
                        "VFS_DIR_ENTRY_FAILED",
                        format!("Failed to read directory entry: {}", err),
                        Some(current.clone()),
                    ),
                }
            }
            children.sort();

            for path in children {
                if path.is_dir() {
                    stack.push(path);
                } else if path.is_file() {
                    let Ok(rel) = path.strip_prefix(dir) else {
                        continue;
                    };
                    let rel_str = rel.to_string_lossy();
                    if rel_str == "mod.toml" && layer != "base" {
                        continue;
                    }
                    if let Some(norm) = normalize_rel_path(&rel_str) {
                        self.entries.insert(
                            norm.clone(),
                            VfsEntry {
                                rel_path: norm,
                                physical_path: path,
                                layer: layer.to_string(),
                            },
                        );
                    } else {
                        report.push_error(
                            "VFS_PATH_TRAVERSAL",
                            format!("Rejected unsafe VFS path '{}'", rel_str),
                            Some(path),
                        );
                    }
                }
            }
        }
    }
}

fn is_simulation_path(rel_path: &str) -> bool {
    rel_path.starts_with("common/")
        || rel_path.starts_with("events/")
        || rel_path.starts_with("history/")
        || rel_path.starts_with("map/")
}

fn is_safe_rel_path(raw: &str) -> bool {
    normalize_rel_path(raw).is_some_and(|s| !s.is_empty())
}

/// Normalizes a relative VFS path to `/` separators and rejects traversal/absolute paths.
pub fn normalize_rel_path(raw: &str) -> Option<String> {
    let replaced = raw.trim().replace('\\', "/");
    if replaced.starts_with('/') || has_windows_drive_prefix(&replaced) {
        return None;
    }
    let mut parts = Vec::new();
    for seg in replaced.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        parts.push(seg);
    }
    Some(parts.join("/"))
}
