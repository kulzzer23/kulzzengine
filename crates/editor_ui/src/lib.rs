//! Built-in editor UI (compiled only with the `editor` feature).
//!
//! Зависит только от `core_sim`, `vfs_parser`, `egui`, `egui_dock`, `egui_extras`.
//! Не зависит от `wgpu`, `winit`, `notify`.

pub mod data_grid;
pub mod diagnostics_panel;
pub mod entity_editor;
pub mod inspector;
pub mod map_painter_panel;
pub mod player_hud;
pub mod player_icons;
pub mod player_state;
pub mod player_theme;
pub mod player_tooltips;
pub mod types;
pub mod workspace;

pub use inspector::{draw_inspector, draw_inspector_panel_contents};
pub use map_painter_panel::draw_map_painter_section;
pub use player_theme::PlayerDiskTextures;
pub use types::{
    CountryChoice, DirtySummaryRow, EditorActions, EditorFrameData, EditorOutput,
    EntityPatchRequest, GaugeSnapshot, GoodStockSnapshot, InspectorActions, InspectorSnapshot,
    LookDevParams, MapBrushShapeKind, MapHeightModeKind, MapPaintToolKind, MapPainterParams,
    MapPainterSnapshot, MechanicActionSnapshot, ModifierSummarySnapshot, PlayerActionSnapshot,
    PlayerActiveModifierSnapshot, PlayerAlertKind, PlayerAlertSeverity, PlayerAlertSnapshot,
    PlayerButtonSetSnapshot, PlayerCountryBuildingRow, PlayerCountrySnapshot, PlayerDrawerTab,
    PlayerEffectLine, PlayerGaugeSnapshot, PlayerGoodSnapshot, PlayerLogEntry,
    PlayerPopStrataSnapshot, PlayerProvinceRow, PlayerThresholdSnapshot, PopRowSnapshot,
    ProvinceBuildingSnapshot, ProvinceGridRow, ProvinceSnapshot, UiMode, format_fixed,
};
pub use workspace::{EditorTab, EditorWorkspace};
