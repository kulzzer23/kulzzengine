//! Built-in editor UI (compiled only with the `editor` feature).
//!
//! Зависит только от `core_sim`, `vfs_parser`, `egui`, `egui_dock`, `egui_extras`.
//! Не зависит от `wgpu`, `winit`, `notify`.

pub mod data_grid;
pub mod diagnostics_panel;
pub mod entity_editor;
pub mod inspector;
pub mod map_painter_panel;
pub mod types;
pub mod workspace;

pub use inspector::{draw_inspector, draw_inspector_panel_contents};
pub use map_painter_panel::draw_map_painter_section;
pub use types::{
    CountryChoice, DirtySummaryRow, EditorActions, EditorFrameData, EditorOutput,
    EntityPatchRequest, GaugeSnapshot, GoodStockSnapshot, InspectorActions, InspectorSnapshot,
    LookDevParams, MapBrushShapeKind, MapHeightModeKind, MapPaintToolKind, MapPainterParams,
    MapPainterSnapshot, MechanicActionSnapshot, ModifierSummarySnapshot, PopRowSnapshot,
    ProvinceBuildingSnapshot, ProvinceGridRow, ProvinceSnapshot, format_fixed,
};
pub use workspace::{EditorTab, EditorWorkspace};
