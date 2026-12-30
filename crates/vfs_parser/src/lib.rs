//! Virtual filesystem, manifest loader, and diagnostics for 4X Sandbox.

pub mod diagnostics;
pub mod manifest;
pub mod map_data;
pub mod vfs;

pub use diagnostics::{Diagnostic, DiagnosticReport, Severity};
pub use manifest::{ModManifest, ProjectManifest};
pub use map_data::{
    EDGE_FLAG_COASTAL, EDGE_FLAG_LAND, EDGE_FLAG_MOUNTAIN, EDGE_FLAG_SEA, LoadedMap,
    MIN_PROVINCE_PIXELS, MapDefinitionsFile, MapEdge, MapHeader, ProvinceDef, decode_png_bytes,
    encode_png_bytes, load_map_from_vfs,
};
pub use vfs::{VfsChecksums, VfsEntry, VfsRoot, normalize_rel_path};