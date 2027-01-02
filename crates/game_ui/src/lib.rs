//! Data-driven игровой UI (`game_ui`) на `taffy` + `cosmic-text` (без зависимостей от `wgpu`, `winit`, `egui`).

pub mod draw_list;
pub mod dsl;
pub mod input;
pub mod layout;
pub mod scale;
pub mod snapshot;
pub mod style;
pub mod text;

pub use draw_list::{PrimitiveKind, UiDrawBatch, UiDrawList, UiPrimitive, UiRect};
pub use dsl::{
    GuiDocument, GuiDocumentSet, GuiNode, GuiParseError, WidgetKind, parse_gui_document,
};
pub use input::{HitRegion, TooltipTarget, UiInputState};
pub use layout::{
    ArmyMenuTab, EventOptionGeometry, GameUiEngine, LayoutBoundsReport, avoid_army_card_overlaps,
    compute_attachment_rect,
};
pub use scale::UiScale;
pub use snapshot::{
    UiAction, UiAlert, UiAlertKind, UiAlertSeverity, UiArmy, UiBuilding, UiCombat, UiCouncil,
    UiCouncilSeat, UiCountryChoice, UiDecree, UiDrawerTab, UiEffectLine, UiGauge, UiGood,
    UiJournalEntry, UiModifier, UiPendingEvent, UiPendingOption, UiPool, UiPopStratum, UiProvince,
    UiProvinceFort, UiSituation, UiSituationPhase, UiSnapshot, UiThreshold, UiUnitType,
    format_army_manpower, format_clean, format_compact_pop, format_game_date, format_signed_clean,
    format_signed_percent, group_armies_for_overlay,
};
pub use style::{
    AttachmentAnchor, AttachmentSpec, AxisStretchMode, ColorRgba, Edges, FontRole, LayoutProps,
    NamedStyle, StyleBox, StyleSheet, VisualProps,
};
pub use text::UiTextEngine;
