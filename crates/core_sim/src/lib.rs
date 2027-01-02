#![cfg_attr(
    not(test),
    deny(
        clippy::float_arithmetic,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic
    )
)]

pub mod combat;
pub mod command;
pub mod distribution;
pub mod economy;
pub mod fixed;
pub mod ids;
pub mod ledger;
pub mod map_graph;
pub mod mechanics;
pub mod military;
pub mod modules;
pub mod pathfinding;
pub mod pops;
pub mod rng;
pub mod rules;
pub mod sdk;
pub mod supply;
pub mod world;

pub use command::{Command, CommandEnvelope, CommandError, CommandOutcome};
pub use distribution::{allocate_largest_remainder, allocate_largest_remainder_with_scratch};
pub use economy::{
    BuildingStallReason, BuildingStore, GoodFlowEntry, GoodFlowTable, ProvinceBuilding,
};
pub use fixed::Fixed64;
pub use ids::{
    ArmyId, BuildingId, CombatId, CountryId, EventId, GoodId, MechanicId, ModifierId, PopTypeId,
    TacticId, UnitTypeId, VarKeyId,
};
pub use ledger::{EconError, EconLedger, LedgerMismatch, MonthAudit, ReasonCode};
pub use map_graph::{CsrGraph, ProvinceId};
pub use mechanics::{
    ActionCooldown, ActiveMechanics, ActiveModifier, CouncilSeatState, CountryVarState, GaugeState,
    PendingEvent, PoolState, ProvinceVarState, SituationState,
};
pub use military::{
    Army, Combat, CombatPhase, Fort, MilitaryState, Regiment, TacticRule, UnitCategory,
    UnitTypeRule,
};
pub use pops::{PopCohortInit, PopStore};
pub use rng::SimRng;
pub use rules::{
    ALL_COUNCIL_SEATS, BASE_MONTHLY_POP_GROWTH_RATE, BuildingRule, CouncilSeatRule,
    DEFAULT_MODIFIER_DURATION_DAYS, DynamicVarRule, EffectRule, EventOptionRule, EventRule,
    GaugeThresholdRule, GoodRule, HAPPY_POP_THRESHOLD, MechanicActionRule, MechanicKindRule,
    MechanicRule, ModifierBundle, ModifierRule, PopTypeRule, SimDefines, SimRules,
    SituationPhaseRule,
};
pub use world::{SubsystemHashes, WorldCore, WorldState};
