//! Virtual filesystem, manifest loader, DSL parser, schema, catalog, and diagnostics for 4X Sandbox.

pub mod catalog;
pub mod diagnostics;
pub mod dsl;
pub mod manifest;
pub mod map_data;
pub mod schema;
pub mod sim_bridge;
pub mod vfs;

pub use catalog::{
    CatalogChanged, CatalogCountryInit, CatalogRevision, CategoryChecksums, CompiledCatalog,
    CountryDef, DeclarativeEffect, DefinesDef, EnabledFor, GaugeThresholdDef, GoodDef,
    MechanicActionDef, MechanicArchetype, MechanicDef, ModifierDef, PopTypeDef,
    compile_catalog_from_vfs,
};
pub use diagnostics::{Diagnostic, DiagnosticReport, Severity};
pub use dsl::{
    DslDecl, DslDocument, DslField, DslValue, FixedParseError, Span, format_dsl_document,
    format_fixed64, parse_dsl_document, parse_fixed64,
};
pub use manifest::{ModManifest, ProjectManifest};
pub use map_data::{
    EDGE_FLAG_COASTAL, EDGE_FLAG_LAND, EDGE_FLAG_MOUNTAIN, EDGE_FLAG_SEA, LoadedMap,
    MIN_PROVINCE_PIXELS, MapDefinitionsFile, MapEdge, MapHeader, ProvinceDef, decode_png_bytes,
    encode_png_bytes, load_map_from_vfs,
};
pub use schema::{
    EffectTemplateSpec, EntityKind, EntitySchemaSpec, FieldKind, FieldSpec, SchemaRegistry,
};
pub use sim_bridge::{
    INITIAL_GOOD_STOCKPILE, build_initial_pops, build_sim_rules, configure_world_from_catalog,
};
pub use vfs::{VfsChecksums, VfsEntry, VfsRoot, normalize_rel_path};