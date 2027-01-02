//! Virtual filesystem, manifest loader, DSL parser, schema, catalog, and diagnostics for 4X Sandbox.

pub mod catalog;
pub mod client_config;
pub mod diagnostics;
pub mod dsl;
pub mod manifest;
pub mod map_data;
pub mod schema;
pub mod sim_bridge;
pub mod vfs;
pub mod writer;

pub use catalog::{
    CatalogChanged, CatalogCountryInit, CatalogRevision, CategoryChecksums, CompiledCatalog,
    CouncilSeatDef, CountryDef, DeclarativeEffect, DefinesDef, DynamicVarDef, EnabledFor, EventDef,
    EventOptionDef, FortDef, GaugeThresholdDef, GoodDef, MechanicActionDef, MechanicArchetype,
    MechanicDef, ModifierDef, PopTypeDef, SituationPhaseDef, TacticDef, UnitDef,
    compile_catalog_from_vfs, compile_catalog_from_vfs_with_overlay,
};
pub use client_config::{
    CLIENT_TIME_SETTINGS_REL_PATH, ClientTimeSettings, DAYS_PER_YEAR, DEFAULT_DAYS_PER_SECOND,
    DEFAULT_FIXED_TIME_OF_DAY, DEFAULT_MAX_DT_SEC, DEFAULT_MAX_STEPS_PER_FRAME,
    DEFAULT_MAX_VISUAL_CYCLES_PER_SEC, DEFAULT_SIM_DAYS_PER_CYCLE, DayNightMode,
    MAX_DAYS_PER_SECOND, MAX_MAX_DT_SEC, MAX_MAX_STEPS_PER_FRAME, MAX_SIM_DAYS_PER_CYCLE,
    MAX_VISUAL_CYCLES_PER_SEC, MIN_DAYS_PER_SECOND, MIN_MAX_DT_SEC, MIN_MAX_STEPS_PER_FRAME,
    MIN_SIM_DAYS_PER_CYCLE, MIN_VISUAL_CYCLES_PER_SEC, client_time_settings_path,
};
pub use diagnostics::{Diagnostic, DiagnosticReport, Severity};
pub use dsl::{
    DslDecl, DslDocument, DslField, DslValue, FixedParseError, Span, format_dsl_document,
    format_fixed64, parse_dsl_document, parse_fixed64,
};
pub use manifest::{ModManifest, ProjectManifest};
pub use map_data::{
    BIOME_HILLS, BIOME_MOUNTAINS, BIOME_PLAINS, BIOME_SEA, BIOME_SWAMP, EDGE_FLAG_COASTAL,
    EDGE_FLAG_LAND, EDGE_FLAG_MOUNTAIN, EDGE_FLAG_SEA, LoadedMap, MIN_PROVINCE_PIXELS,
    MapDefinitionsFile, MapEdge, MapHeader, ProvinceDef, biome_code_to_terrain_name,
    build_biomes_from_definitions, decode_png_bytes, dominant_terrain_for_province,
    encode_biomes_png, encode_heightmap_png, encode_png_bytes, encode_provinces_png,
    is_valid_biome_code, load_map_from_vfs, next_free_province_id, next_free_unique_rgb,
    parse_map_biomes_filename, parse_map_filenames, province_pixel_counts, rebuild_adjacency_edges,
    serialize_definitions_toml, serialize_definitions_toml_with_biomes,
    terrain_name_to_biome_code, validate_map_before_save,
};
pub use schema::{
    EffectTemplateSpec, EntityKind, EntitySchemaSpec, FieldKind, FieldSpec, SchemaRegistry,
};
pub use sim_bridge::{
    INITIAL_GOOD_STOCKPILE, build_initial_pops, build_sim_rules, configure_world_from_catalog,
};
pub use vfs::{VfsChecksums, VfsEntry, VfsRoot, normalize_rel_path};
pub use writer::{
    AUTOSAVE_DIR_NAME, AutosaveEntry, atomic_write_bytes, atomic_write_text, bytes_hash,
    clear_all_autosaves, clear_autosave, content_hash, create_entity_document,
    default_fields_for_entity, entity_default_folder, entity_default_rel_path, list_autosaves,
    patch_definitions_toml, patch_dsl_entity, validate_entity_id, write_autosave,
};
