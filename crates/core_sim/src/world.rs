use crate::{CsrGraph, EconLedger, Fixed64, ProvinceId, ReasonCode, SimRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use xxhash_rust::xxh3::Xxh3;

pub const COUNTRY_COUNT: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubsystemHashes {
    pub economy: u64,
    pub ownership: u64,
    pub rng: u64,
    pub combined: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldState {
    pub day: u64,
    pub rng: SimRng,
    pub graph: CsrGraph,
    pub owners: Vec<u16>,
    pub tax_income: Vec<Fixed64>,
    pub treasury: Vec<Fixed64>,
    pub country_treasuries: Vec<Fixed64>,
    pub ledger: EconLedger,
}

impl WorldState {
    pub fn new_grid(width: u32, height: u32, seed: u64) -> Self {
        let graph = CsrGraph::generate_grid(width, height);
        let n = graph.province_count();
        let mut owners = Vec::with_capacity(n);
        let mut tax_income = Vec::with_capacity(n);
        let mut treasury = Vec::with_capacity(n);

        for i in 0..n {
            owners.push((i % COUNTRY_COUNT) as u16);
            tax_income.push(Fixed64::from_raw(10_000 + ((i as i64) % 5_000)));
            treasury.push(Fixed64::ZERO);
        }

        let country_treasuries = vec![Fixed64::ZERO; COUNTRY_COUNT];
        let ledger = EconLedger::from_treasuries(&country_treasuries);

        Self {
            day: 0,
            rng: SimRng::from_seed(seed),
            graph,
            owners,
            tax_income,
            treasury,
            country_treasuries,
            ledger,
        }
    }

    /// Constructs a `WorldState` from external map data (`CsrGraph`, owners, base taxes)
    /// without coupling `core_sim` to files or image decoding.
    pub fn from_map_data(
        province_count: usize,
        country_count: usize,
        mut owners: Vec<u16>,
        mut tax_income: Vec<Fixed64>,
        graph: CsrGraph,
        seed: u64,
    ) -> Self {
        let safe_countries = country_count.max(1);
        owners.resize(province_count, 0);
        for owner in &mut owners {
            if (*owner as usize) >= safe_countries {
                *owner = 0;
            }
        }
        tax_income.resize(province_count, Fixed64::ZERO);
        let treasury = vec![Fixed64::ZERO; province_count];
        let country_treasuries = vec![Fixed64::ZERO; safe_countries];
        let ledger = EconLedger::from_treasuries(&country_treasuries);

        Self {
            day: 0,
            rng: SimRng::from_seed(seed),
            graph,
            owners,
            tax_income,
            treasury,
            country_treasuries,
            ledger,
        }
    }

    /// Advances the simulation by one day using Read -> Parallel Compute -> Deterministic Reduce.
    pub fn step_day(&mut self) {
        let n = self.graph.province_count();
        let day_bonus = Fixed64::from_raw(((self.rng.next_u64() % 100) as i64) * 10);

        // Phase 1 & 2: Read frozen state and compute per-province deltas in parallel.
        let mut deltas = vec![Fixed64::ZERO; n];
        let owners = &self.owners;
        let tax_income = &self.tax_income;
        let graph = &self.graph;

        deltas
            .par_iter_mut()
            .enumerate()
            .for_each(|(idx, delta_out)| {
                let id = idx as ProvinceId;
                let owner = owners[idx];
                let mut same_owner_neighbors: i64 = 0;
                for &nbr in graph.neighbors_of(id) {
                    if owners[nbr as usize] == owner {
                        same_owner_neighbors += 1;
                    }
                }
                let synergy = Fixed64::from_raw(same_owner_neighbors * 250);
                *delta_out = tax_income[idx] + synergy + day_bonus;
            });

        // Phase 3: Deterministic sequential merge strictly in ascending ProvinceId order.
        for (idx, delta) in deltas.into_iter().enumerate() {
            self.treasury[idx] = self.treasury[idx] + delta;
        }

        self.day += 1;
        if self.day.is_multiple_of(30) {
            self.step_month();
        }
    }

    /// Месячный расчёт налогов стран через 3-фазный `rayon` и аудит `EconLedger`.
    pub fn step_month(&mut self) {
        let country_count = self.country_treasuries.len();
        let owners = &self.owners;
        let tax_income = &self.tax_income;

        let country_taxes: Vec<i128> = (0..country_count)
            .into_par_iter()
            .map(|cid| {
                let mut sum: i128 = 0;
                let cid_u16 = cid as u16;
                for (idx, &owner) in owners.iter().enumerate() {
                    if owner == cid_u16 {
                        sum += tax_income[idx].raw() as i128;
                    }
                }
                sum
            })
            .collect();

        for (cid, raw_tax) in country_taxes.into_iter().enumerate() {
            let amount = Fixed64::from_raw(raw_tax.clamp(i64::MIN as i128, i64::MAX as i128) as i64);
            let _ = self.ledger.apply_source(
                &mut self.country_treasuries,
                cid,
                amount,
                ReasonCode::TaxIncome,
            );
        }

        let _ = self.ledger.verify_and_close_month(&self.country_treasuries);
    }

    pub fn hashes(&self) -> SubsystemHashes {
        let mut econ = Xxh3::new();
        econ.update(&self.day.to_le_bytes());
        for t in &self.treasury {
            econ.update(&t.raw().to_le_bytes());
        }
        for ct in &self.country_treasuries {
            econ.update(&ct.raw().to_le_bytes());
        }
        econ.update(&self.ledger.period_start_total.to_le_bytes());
        econ.update(&self.ledger.period_sources.to_le_bytes());
        econ.update(&self.ledger.period_sinks.to_le_bytes());
        let economy = econ.digest();

        let mut own = Xxh3::new();
        for o in &self.owners {
            own.update(&o.to_le_bytes());
        }
        let ownership = own.digest();

        let mut rng_copy = self.rng.clone();
        let rng = rng_copy.next_u64();

        let mut comb = Xxh3::new();
        comb.update(&economy.to_le_bytes());
        comb.update(&ownership.to_le_bytes());
        comb.update(&rng.to_le_bytes());
        let combined = comb.digest();

        SubsystemHashes {
            economy,
            ownership,
            rng,
            combined,
        }
    }
}