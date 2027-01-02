use crate::diagnostics::DiagnosticReport;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Root manifest describing a game project (`project.toml`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectManifest {
    pub project: ProjectInfo,
    #[serde(default)]
    pub paths: ProjectPaths,
    pub simulation: SimulationConfig,
    #[serde(default)]
    pub export: ExportConfig,
    #[serde(default)]
    pub repository: RepositoryConfig,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub engine_version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPaths {
    #[serde(default = "default_base_game")]
    pub base_game: String,
    #[serde(default = "default_raw_assets")]
    pub raw_assets: String,
    #[serde(default = "default_mods_dir")]
    pub mods_dir: String,
}

impl Default for ProjectPaths {
    fn default() -> Self {
        Self {
            base_game: default_base_game(),
            raw_assets: default_raw_assets(),
            mods_dir: default_mods_dir(),
        }
    }
}

fn default_base_game() -> String {
    "game".to_string()
}

fn default_raw_assets() -> String {
    "assets_raw".to_string()
}

fn default_mods_dir() -> String {
    "mods".to_string()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulationConfig {
    pub entry_map: String,
    pub start_date: String,
    pub default_ruleset: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportConfig {
    #[serde(default)]
    pub executable_name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default = "default_true")]
    pub mod_friendly: bool,
}

impl Default for ExportConfig {
    fn default() -> Self {
        Self {
            executable_name: String::new(),
            icon: String::new(),
            mod_friendly: true,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryConfig {
    #[serde(default)]
    pub github_repo: String,
    #[serde(default)]
    pub default_branch: String,
    #[serde(default)]
    pub content_branch_prefix: String,
    #[serde(default)]
    pub use_lfs_locks: bool,
}

/// Manifest describing a mod (`mods/<mod_id>/mod.toml`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub replace_path: Vec<String>,
}

impl ProjectManifest {
    /// Loads and validates `project.toml` from disk without panicking.
    pub fn load_from_path(path: &Path, report: &mut DiagnosticReport) -> Option<Self> {
        let content = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) => {
                report.push_error(
                    "PROJECT_TOML_MISSING",
                    format!("Failed to read project.toml: {}", err),
                    Some(path.to_path_buf()),
                );
                return None;
            }
        };

        let manifest: Self = match toml::from_str(&content) {
            Ok(parsed) => parsed,
            Err(err) => {
                let (line, col) = err
                    .span()
                    .map(|span| byte_offset_to_line_col(&content, span.start))
                    .unwrap_or((None, None));
                report.push_error_at(
                    "PROJECT_TOML_PARSE",
                    format!("Invalid project.toml syntax: {}", err.message()),
                    Some(path.to_path_buf()),
                    line,
                    col,
                    Some(
                        "Check TOML syntax and required sections [project], [simulation]"
                            .to_string(),
                    ),
                );
                return None;
            }
        };

        manifest.validate(path, report);
        Some(manifest)
    }

    fn validate(&self, path: &Path, report: &mut DiagnosticReport) {
        let p = Some(path.to_path_buf());
        if self.project.id.trim().is_empty() {
            report.push_error(
                "PROJECT_ID_EMPTY",
                "project.id must not be empty",
                p.clone(),
            );
        }
        if self.project.name.trim().is_empty() {
            report.push_error(
                "PROJECT_NAME_EMPTY",
                "project.name must not be empty",
                p.clone(),
            );
        }
        if self.project.version.trim().is_empty() {
            report.push_error(
                "PROJECT_VERSION_EMPTY",
                "project.version must not be empty",
                p.clone(),
            );
        }
        if self.project.engine_version.trim().is_empty() {
            report.push_error(
                "PROJECT_ENGINE_VERSION_EMPTY",
                "project.engine_version must not be empty",
                p.clone(),
            );
        }

        validate_rel_path(&self.paths.base_game, "paths.base_game", p.clone(), report);
        validate_rel_path(
            &self.paths.raw_assets,
            "paths.raw_assets",
            p.clone(),
            report,
        );
        validate_rel_path(&self.paths.mods_dir, "paths.mods_dir", p.clone(), report);
        validate_rel_path(
            &self.simulation.entry_map,
            "simulation.entry_map",
            p.clone(),
            report,
        );
        validate_rel_path(
            &self.simulation.default_ruleset,
            "simulation.default_ruleset",
            p.clone(),
            report,
        );

        if !is_valid_date_yyyy_mm_dd(&self.simulation.start_date) {
            report.push_error(
                "PROJECT_START_DATE_INVALID",
                format!(
                    "simulation.start_date '{}' must match YYYY-MM-DD",
                    self.simulation.start_date
                ),
                p,
            );
        }
    }
}

impl ModManifest {
    /// Loads and validates `mod.toml` from disk without panicking.
    pub fn load_from_path(path: &Path, report: &mut DiagnosticReport) -> Option<Self> {
        let content = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) => {
                report.push_error(
                    "MOD_TOML_MISSING",
                    format!("Failed to read mod.toml: {}", err),
                    Some(path.to_path_buf()),
                );
                return None;
            }
        };

        let manifest: Self = match toml::from_str(&content) {
            Ok(parsed) => parsed,
            Err(err) => {
                let (line, col) = err
                    .span()
                    .map(|span| byte_offset_to_line_col(&content, span.start))
                    .unwrap_or((None, None));
                report.push_error_at(
                    "MOD_TOML_PARSE",
                    format!("Invalid mod.toml syntax: {}", err.message()),
                    Some(path.to_path_buf()),
                    line,
                    col,
                    None,
                );
                return None;
            }
        };

        let p = Some(path.to_path_buf());
        if manifest.id.trim().is_empty() {
            report.push_error("MOD_ID_EMPTY", "mod.id must not be empty", p.clone());
        }
        if manifest.name.trim().is_empty() {
            report.push_error("MOD_NAME_EMPTY", "mod.name must not be empty", p.clone());
        }
        if manifest.version.trim().is_empty() {
            report.push_error(
                "MOD_VERSION_EMPTY",
                "mod.version must not be empty",
                p.clone(),
            );
        }
        for rp in &manifest.replace_path {
            validate_rel_path(rp, "replace_path", p.clone(), report);
        }

        Some(manifest)
    }
}

fn validate_rel_path(raw: &str, field: &str, path: Option<PathBuf>, report: &mut DiagnosticReport) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        report.push_error(
            "MANIFEST_PATH_EMPTY",
            format!("{} must not be empty", field),
            path,
        );
        return;
    }
    let normalized = trimmed.replace('\\', "/");
    if normalized.starts_with('/') || has_windows_drive_prefix(&normalized) {
        report.push_error(
            "VFS_PATH_TRAVERSAL",
            format!("{} '{}' must be a relative path", field, raw),
            path,
        );
        return;
    }
    if normalized.split('/').any(|seg| seg == "..") {
        report.push_error(
            "VFS_PATH_TRAVERSAL",
            format!("{} '{}' must not contain '..'", field, raw),
            path,
        );
    }
}

pub(crate) fn has_windows_drive_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn is_valid_date_yyyy_mm_dd(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let year_ok = bytes[0..4].iter().all(u8::is_ascii_digit);
    let month_ok = bytes[5..7].iter().all(u8::is_ascii_digit);
    let day_ok = bytes[8..10].iter().all(u8::is_ascii_digit);
    if !(year_ok && month_ok && day_ok) {
        return false;
    }
    let month: u8 = s[5..7].parse().unwrap_or(0);
    let day: u8 = s[8..10].parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

fn byte_offset_to_line_col(text: &str, offset: usize) -> (Option<usize>, Option<usize>) {
    let clamped = offset.min(text.len());
    let prefix = &text[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix
        .rsplit('\n')
        .next()
        .map(|s| s.chars().count() + 1)
        .unwrap_or(1);
    (Some(line), Some(col))
}
