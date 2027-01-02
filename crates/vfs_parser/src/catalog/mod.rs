//! Типизированный каталог контента `CompiledCatalog`, `CatalogRevision` и перекрёстная валидация.
//!
//! Строго детерминирован (`BTreeMap`/`BTreeSet`, отсортированные `Vec`) и Zero-Panic.

// Internal modules
mod checksums;
mod defs;
mod loader;
mod loader_effects;
mod loader_entities;
mod loader_mechanics;
mod military;
mod modules;
mod validate;

// Public API — exact original re-exports
pub use defs::{
    BuildingDef, CatalogChanged, CatalogCountryInit, CatalogRevision, CategoryChecksums,
    CompiledCatalog, CouncilSeatDef, CountryDef, DeclarativeEffect, DefinesDef, DynamicVarDef,
    EnabledFor, EventDef, EventOptionDef, FortDef, GaugeThresholdDef, GoodDef, MechanicActionDef,
    MechanicArchetype, MechanicDef, ModifierDef, ModuleConfigDef, PopTypeDef, SituationPhaseDef,
    TacticDef, UnitDef,
};
pub use loader::{compile_catalog_from_vfs, compile_catalog_from_vfs_with_overlay};
