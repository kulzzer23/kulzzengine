#![cfg_attr(
    not(test),
    deny(
        clippy::float_arithmetic,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic
    )
)]

pub mod distribution;
pub mod fixed;
pub mod ledger;
pub mod map_graph;
pub mod rng;
pub mod world;

pub use distribution::{allocate_largest_remainder, allocate_largest_remainder_with_scratch};
pub use fixed::Fixed64;
pub use ledger::{EconError, EconLedger, LedgerMismatch, MonthAudit, ReasonCode};
pub use map_graph::{CsrGraph, ProvinceId};
pub use rng::SimRng;
pub use world::{SubsystemHashes, WorldState};