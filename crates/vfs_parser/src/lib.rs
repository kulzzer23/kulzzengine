//! Virtual filesystem, manifest loader, and diagnostics for Iron Ruins.

pub mod diagnostics;
pub mod manifest;
pub mod vfs;

pub use diagnostics::{Diagnostic, DiagnosticReport, Severity};
pub use manifest::{ModManifest, ProjectManifest};
pub use vfs::{VfsChecksums, VfsEntry, VfsRoot, normalize_rel_path};