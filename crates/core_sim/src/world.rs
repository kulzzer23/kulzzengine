use crate::{
    ALL_COUNCIL_SEATS, ActiveMechanics, BASE_MONTHLY_POP_GROWTH_RATE, BuildingId,
    BuildingStallReason, BuildingStore, Command, CommandError, CommandOutcome, CsrGraph,
    EconLedger, EffectRule, EventId, Fixed64, GoodFlowTable, GoodId, HAPPY_POP_THRESHOLD,
    MechanicId, MechanicKindRule, MilitaryState, ModifierBundle, PopStore, ProvinceId, ReasonCode,
    SimRng, SimRules, allocate_largest_remainder_with_scratch,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use xxhash_rust::xxh3::Xxh3;

pub const COUNTRY_COUNT: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubsystemHashes {
    pub economy: u64,
    pub ownership: u64,
    pub rng: u64,
    pub rules: u64,
    pub mechanics: u64,
    pub military: u64,
    pub diplomacy: u64,
    pub modules: u64,
    pub combined: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldCore {
    pub day: u64,
    pub rng: SimRng,
    pub graph: CsrGraph,
    pub owners: Vec<u16>,
    pub tax_income: Vec<Fixed64>,
    pub treasury: Vec<Fixed64>,
    pub country_treasuries: Vec<Fixed64>,
    pub country_tax_rates: Vec<Fixed64>,
    pub command_seq: u64,
    pub ledger: EconLedger,
    pub rules: SimRules,
    pub pops: PopStore,
    pub mechanics: ActiveMechanics,
    pub buildings: BuildingStore,
    pub province_rgo_good: Vec<Option<GoodId>>,
    pub province_rgo_output: Vec<Fixed64>,
    pub good_flows: GoodFlowTable,
    pub military: MilitaryState,
    pub signal_queue: Vec<crate::sdk::GameSignal>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldState {
    pub core: WorldCore,
    pub modules: crate::sdk::ModuleHost,
}

impl core::ops::Deref for WorldState {
    type Target = WorldCore;

    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

impl core::ops::DerefMut for WorldState {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.core
    }
}

/// Локальный результат расчёта одной провинции в 3-фазном месячном тике.
struct ProvinceMonthDelta {
    province_idx: usize,
    cohort_start: usize,
    incomes: Vec<Fixed64>,
    taxes: Vec<Fixed64>,
    new_sizes: Vec<i64>,
    new_growth_accum: Vec<i64>,
}

#[inline]
fn add_fixed_clamped(a: Fixed64, b: Fixed64) -> Fixed64 {
    Fixed64::from_raw(
        (a.raw() as i128 + b.raw() as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64,
    )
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
        let country_tax_rates = vec![Fixed64::ONE; COUNTRY_COUNT];
        let ledger = EconLedger::from_treasuries(&country_treasuries);

        let core = WorldCore {
            day: 0,
            rng: SimRng::from_seed(seed),
            graph,
            owners,
            tax_income,
            treasury,
            country_treasuries,
            country_tax_rates,
            command_seq: 0,
            ledger,
            rules: SimRules::empty(),
            pops: PopStore::default(),
            mechanics: ActiveMechanics::default(),
            buildings: BuildingStore::default(),
            province_rgo_good: vec![None; n],
            province_rgo_output: vec![Fixed64::ZERO; n],
            good_flows: GoodFlowTable::default(),
            military: MilitaryState {
                combat_seed: seed,
                ..MilitaryState::default()
            },
            signal_queue: Vec::new(),
        };
        let mut modules = crate::sdk::ModuleHost::default();
        let _ = crate::modules::register_all_modules(&mut modules);
        Self { core, modules }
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
        let country_tax_rates = vec![Fixed64::ONE; safe_countries];
        let ledger = EconLedger::from_treasuries(&country_treasuries);

        let core = WorldCore {
            day: 0,
            rng: SimRng::from_seed(seed),
            graph,
            owners,
            tax_income,
            treasury,
            country_treasuries,
            country_tax_rates,
            command_seq: 0,
            ledger,
            rules: SimRules::empty(),
            pops: PopStore::default(),
            mechanics: ActiveMechanics::default(),
            buildings: BuildingStore::default(),
            province_rgo_good: vec![None; province_count],
            province_rgo_output: vec![Fixed64::ZERO; province_count],
            good_flows: GoodFlowTable::default(),
            military: MilitaryState {
                combat_seed: seed,
                ..MilitaryState::default()
            },
            signal_queue: Vec::new(),
        };
        let mut modules = crate::sdk::ModuleHost::default();
        let _ = crate::modules::register_all_modules(&mut modules);
        Self { core, modules }
    }

    /// Устанавливает RGO-ресурсы и их месячную выработку для всех провинций.
    pub fn set_province_rgos(
        &mut self,
        mut rgo_good: Vec<Option<GoodId>>,
        mut rgo_output: Vec<Fixed64>,
    ) {
        let n = self.owners.len();
        rgo_good.resize(n, None);
        rgo_output.resize(n, Fixed64::ZERO);
        for out in &mut rgo_output {
            if out.raw() < 0 {
                *out = Fixed64::ZERO;
            }
        }
        self.province_rgo_good = rgo_good;
        self.province_rgo_output = rgo_output;
    }

    /// Подключает скомпилированные правила `SimRules` и CSR-хранилище `PopStore`,
    /// пересоздавая `ActiveMechanics` (без изменения старых `country_tax_rates`).
    pub fn configure_simulation(&mut self, rules: SimRules, pops: PopStore) {
        let country_count = self.country_treasuries.len();
        let good_count = rules.goods.len();
        let mut mechanics = ActiveMechanics::from_rules(country_count, &rules);
        self.rules = rules;
        self.pops = pops;
        let happy_flags = self.compute_happy_pop_flags();
        let rules = self.rules.clone();
        mechanics.recompute_modifiers(&rules, &happy_flags);
        self.mechanics = mechanics;
        self.good_flows.reset_month(country_count, good_count);
    }

    /// Вычисляет плоскую матрицу `country_count * pop_type_count`: истинно, если взвешенная
    /// средняя удовлетворённость типа Попов в стране `>= HAPPY_POP_THRESHOLD` (`0.7000`).
    pub fn compute_happy_pop_flags(&self) -> Vec<bool> {
        let country_count = self.country_treasuries.len();
        let pop_type_count = self.rules.pop_types.len();
        if self.pops.is_empty() || country_count == 0 || pop_type_count == 0 {
            return Vec::new();
        }
        let cells = country_count.saturating_mul(pop_type_count);
        let mut weighted_sum = vec![0i128; cells];
        let mut pop_total = vec![0i128; cells];

        for (p_idx, &owner) in self.owners.iter().enumerate() {
            let cid = owner as usize;
            if cid >= country_count {
                continue;
            }
            for c_idx in self.pops.province_slice(p_idx) {
                let sz = self.pops.size[c_idx];
                if sz <= 0 {
                    continue;
                }
                let pt_id = self.pops.type_id[c_idx];
                let Some(pt_idx) = self.rules.pop_type_index(pt_id) else {
                    continue;
                };
                let cell = cid * pop_type_count + pt_idx;
                let hap = self.pops.happiness[c_idx].raw() as i128;
                weighted_sum[cell] += (sz as i128) * hap;
                pop_total[cell] += sz as i128;
            }
        }

        let thresh = HAPPY_POP_THRESHOLD.raw() as i128;
        let mut flags = vec![false; cells];
        for i in 0..cells {
            if pop_total[i] > 0 && weighted_sum[i] / pop_total[i] >= thresh {
                flags[i] = true;
            }
        }
        flags
    }

    /// Атомарно применяет типизированную команду к `WorldState`.
    ///
    /// Индексация стран: плотный диапазон `0..self.country_treasuries.len()`.
    /// Владелец `0` разрешён (в картовых сессиях обозначает нейтральную/морскую провинцию,
    /// в `WorldState::new_grid` — страну с индексом `0`).
    /// При возврате `Err(...)` ни одно поле `WorldState`, включая `command_seq` и `EconLedger`,
    /// не изменяется. При `NoOp` (совпадающее значение или `delta == 0`) `command_seq` не растёт.
    pub fn apply_command(&mut self, cmd: &Command) -> Result<CommandOutcome, CommandError> {
        match cmd {
            &Command::SetProvinceOwner {
                province_id,
                new_owner,
            } => {
                let idx = province_id as usize;
                let Some(owner_slot) = self.core.owners.get_mut(idx) else {
                    return Err(CommandError::InvalidProvince);
                };
                if (new_owner as usize) >= self.core.country_treasuries.len() {
                    return Err(CommandError::InvalidCountry);
                }
                if *owner_slot == new_owner {
                    return Ok(CommandOutcome::NoOp);
                }
                *owner_slot = new_owner;
                self.core.command_seq = self.core.command_seq.wrapping_add(1);
                Ok(CommandOutcome::Applied)
            }
            &Command::SetProvinceTaxBase {
                province_id,
                new_tax_base,
            } => {
                if new_tax_base.raw() < 0 {
                    return Err(CommandError::NegativeTaxBase);
                }
                let idx = province_id as usize;
                let Some(tax_slot) = self.core.tax_income.get_mut(idx) else {
                    return Err(CommandError::InvalidProvince);
                };
                if *tax_slot == new_tax_base {
                    return Ok(CommandOutcome::NoOp);
                }
                *tax_slot = new_tax_base;
                self.core.command_seq = self.core.command_seq.wrapping_add(1);
                Ok(CommandOutcome::Applied)
            }
            &Command::SetCountryTaxRate { country_id, rate } => {
                let cid = country_id as usize;
                let Some(rate_slot) = self.core.country_tax_rates.get_mut(cid) else {
                    return Err(CommandError::InvalidCountry);
                };
                if rate.raw() < 0 || rate.raw() > Fixed64::SCALE {
                    return Err(CommandError::TaxRateOutOfRange);
                }
                if *rate_slot == rate {
                    return Ok(CommandOutcome::NoOp);
                }
                *rate_slot = rate;
                self.core.command_seq = self.core.command_seq.wrapping_add(1);
                Ok(CommandOutcome::Applied)
            }
            &Command::BuildOrUpgradeBuilding {
                country_id,
                province_id,
                building_id,
            } => {
                let cid = country_id as usize;
                let pid = province_id as usize;
                if cid == 0 || cid >= self.core.country_treasuries.len() {
                    return Err(CommandError::InvalidCountry);
                }
                let Some(&owner) = self.core.owners.get(pid) else {
                    return Err(CommandError::InvalidProvince);
                };
                if owner != country_id {
                    return Err(CommandError::NotProvinceOwner);
                }
                let bid = BuildingId(building_id);
                let Some(rule) = self.core.rules.building_rule(bid) else {
                    return Err(CommandError::InvalidBuilding);
                };
                let cur_level = self.core.buildings.level_of(province_id, bid);
                if cur_level >= rule.max_level {
                    return Err(CommandError::BuildingMaxLevel);
                }
                let treasury_cost = rule.build_cost_treasury;
                if self.core.country_treasuries[cid].raw() < treasury_cost.raw() {
                    return Err(CommandError::InsufficientFunds);
                }
                for &(gid, cost) in &rule.build_cost_goods {
                    let Some(g_idx) = self.core.rules.good_index(gid) else {
                        return Err(CommandError::InvalidGood);
                    };
                    if self.core.mechanics.good_amount(cid, g_idx).raw() < cost.raw() {
                        return Err(CommandError::InsufficientGoods);
                    }
                }
                // Все проверки пройдены — атомарное применение.
                if treasury_cost.raw() > 0 {
                    self.core
                        .ledger
                        .apply_sink(
                            &mut self.core.country_treasuries,
                            cid,
                            treasury_cost,
                            ReasonCode::BuildingConstruction,
                        )
                        .map_err(CommandError::Econ)?;
                }
                for &(gid, cost) in &rule.build_cost_goods {
                    if let Some(g_idx) = self.core.rules.good_index(gid)
                        && let Some(slot) = self.core.mechanics.good_slot_mut(cid, g_idx)
                    {
                        *slot = Fixed64::from_raw(slot.raw().saturating_sub(cost.raw()).max(0));
                    }
                }
                self.core
                    .buildings
                    .set_level(province_id, bid, cur_level + 1);
                self.core.command_seq = self.core.command_seq.wrapping_add(1);
                Ok(CommandOutcome::Applied)
            }
            &Command::DemolishBuilding {
                country_id,
                province_id,
                building_id,
            } => {
                let cid = country_id as usize;
                let pid = province_id as usize;
                if cid == 0 || cid >= self.core.country_treasuries.len() {
                    return Err(CommandError::InvalidCountry);
                }
                let Some(&owner) = self.core.owners.get(pid) else {
                    return Err(CommandError::InvalidProvince);
                };
                if owner != country_id {
                    return Err(CommandError::NotProvinceOwner);
                }
                let bid = BuildingId(building_id);
                if self.core.rules.building_rule(bid).is_none() {
                    return Err(CommandError::InvalidBuilding);
                }
                if !self.core.buildings.remove_one(province_id, bid) {
                    return Err(CommandError::BuildingNotFound);
                }
                self.core.command_seq = self.core.command_seq.wrapping_add(1);
                Ok(CommandOutcome::Applied)
            }
            &Command::SetProvinceRgo {
                province_id,
                good_id,
                output,
            } => {
                let pid = province_id as usize;
                if pid >= self.core.owners.len() {
                    return Err(CommandError::InvalidProvince);
                }
                if output.raw() < 0 {
                    return Err(CommandError::NegativeAmount);
                }
                let mapped_good = match good_id {
                    Some(raw_id) => {
                        let gid = GoodId(raw_id);
                        if self.core.rules.good_index(gid).is_none() {
                            return Err(CommandError::InvalidGood);
                        }
                        Some(gid)
                    }
                    None => None,
                };
                if self.core.province_rgo_good.len() != self.core.owners.len() {
                    self.core
                        .province_rgo_good
                        .resize(self.core.owners.len(), None);
                }
                if self.core.province_rgo_output.len() != self.core.owners.len() {
                    self.core
                        .province_rgo_output
                        .resize(self.core.owners.len(), Fixed64::ZERO);
                }
                let eff_output = if mapped_good.is_some() {
                    output
                } else {
                    Fixed64::ZERO
                };
                if self.core.province_rgo_good[pid] == mapped_good
                    && self.core.province_rgo_output[pid] == eff_output
                {
                    return Ok(CommandOutcome::NoOp);
                }
                self.core.province_rgo_good[pid] = mapped_good;
                self.core.province_rgo_output[pid] = eff_output;
                self.core.command_seq = self.core.command_seq.wrapping_add(1);
                Ok(CommandOutcome::Applied)
            }
            &Command::AdjustCountryTreasury {
                country_id,
                delta,
                reason,
            } => {
                let cid = country_id as usize;
                if cid >= self.core.country_treasuries.len() {
                    return Err(CommandError::InvalidCountry);
                }
                if delta.raw() == 0 {
                    return Ok(CommandOutcome::NoOp);
                }
                if delta.raw() > 0 {
                    self.core
                        .ledger
                        .apply_source(&mut self.core.country_treasuries, cid, delta, reason)
                        .map_err(CommandError::Econ)?;
                } else {
                    let Some(abs_raw) = delta.raw().checked_neg() else {
                        return Err(CommandError::Overflow);
                    };
                    self.core
                        .ledger
                        .apply_sink(
                            &mut self.core.country_treasuries,
                            cid,
                            Fixed64::from_raw(abs_raw),
                            reason,
                        )
                        .map_err(CommandError::Econ)?;
                }
                self.core.command_seq = self.core.command_seq.wrapping_add(1);
                Ok(CommandOutcome::Applied)
            }
            &Command::TriggerMechanicAction {
                country_id,
                mechanic_id,
                action_idx,
            } => self.apply_trigger_mechanic_action(country_id, mechanic_id, action_idx),
            &Command::ResolveEvent {
                country_id,
                event_id,
                option_idx,
            } => self.apply_resolve_event(country_id, event_id, option_idx),
            Command::Module(module_cmd) => self.apply_module_command(module_cmd),
            Command::DeclareWar { .. }
            | Command::MakePeace { .. }
            | Command::RecruitArmy { .. }
            | Command::MoveArmy { .. }
            | Command::StopArmy { .. } => {
                let result = self.military_command(cmd);
                if result == Ok(CommandOutcome::Applied) {
                    self.pump_signals();
                }
                result
            }
        }
    }

    fn apply_module_command(
        &mut self,
        module_cmd: &crate::sdk::ModuleCmd,
    ) -> Result<CommandOutcome, CommandError> {
        let mut ctx = crate::sdk::WorldCtx::from_core(&mut self.core);
        let result = self.modules.handle_cmd(module_cmd, &mut ctx);
        if result == Ok(CommandOutcome::Applied) {
            self.core.command_seq = self.core.command_seq.wrapping_add(1);
        }
        self.pump_signals();
        result
    }

    fn apply_trigger_mechanic_action(
        &mut self,
        country_id: u16,
        mechanic_id: u16,
        action_idx: u16,
    ) -> Result<CommandOutcome, CommandError> {
        let cid = country_id as usize;
        if cid >= self.country_treasuries.len() {
            return Err(CommandError::InvalidCountry);
        }

        let mech_id = MechanicId(mechanic_id);
        let Some(mech_rule) = self.rules.mechanic_rule(mech_id) else {
            return Err(CommandError::InvalidMechanic);
        };
        if !mech_rule.is_enabled_for(country_id) {
            return Err(CommandError::MechanicNotEnabled);
        }
        let Some(action) = mech_rule.actions().get(action_idx as usize) else {
            return Err(CommandError::InvalidAction);
        };
        if self
            .mechanics
            .cooldown_remaining(country_id, mech_id, action_idx)
            > 0
        {
            return Err(CommandError::ActionOnCooldown);
        }

        let treasury_cost = action.treasury_cost;
        if treasury_cost.raw() < 0 {
            return Err(CommandError::InvalidAmount);
        }
        let pool_cost = action.pool_cost;
        if pool_cost.raw() < 0 {
            return Err(CommandError::InvalidAmount);
        }
        if pool_cost.raw() > 0 {
            if !matches!(mech_rule.kind, MechanicKindRule::Pool { .. }) {
                return Err(CommandError::InvalidEffectTarget);
            }
            let Some(pool_idx) = self.mechanics.pool_index(country_id, mech_id) else {
                return Err(CommandError::InvalidEffectTarget);
            };
            let available = self
                .mechanics
                .pools
                .get(pool_idx)
                .map(|p| p.value.raw())
                .unwrap_or(i64::MIN);
            if available < pool_cost.raw() {
                return Err(CommandError::InsufficientFunds);
            }
        }

        let start_treasury = self.country_treasuries[cid].raw();
        let Some(sim_treasury) = start_treasury.checked_sub(treasury_cost.raw()) else {
            return Err(CommandError::Overflow);
        };
        if sim_treasury < 0 {
            return Err(CommandError::InsufficientFunds);
        }

        // Проверяем все стоимости в товарах до любой мутации.
        for &(gid, cost) in &action.good_costs {
            if cost.raw() < 0 {
                return Err(CommandError::InvalidAmount);
            }
            let Some(good_idx) = self.rules.good_index(gid) else {
                return Err(CommandError::InsufficientGoods);
            };
            let cur_amt = self.mechanics.good_amount(cid, good_idx);
            if cur_amt.raw() < cost.raw() {
                return Err(CommandError::InsufficientGoods);
            }
        }

        // Проверяем все эффекты и возможные переполнения до любой мутации.
        self.validate_effects(country_id, sim_treasury, &action.effects)?;

        // Фаза мутации: все проверки пройдены, откат невозможен.
        let cooldown_days = action.cooldown_days;
        let good_costs = action.good_costs.clone();
        let effects = action.effects.clone();

        if treasury_cost.raw() > 0 {
            self.core
                .ledger
                .apply_sink(
                    &mut self.core.country_treasuries,
                    cid,
                    treasury_cost,
                    ReasonCode::ScriptEffect,
                )
                .map_err(CommandError::Econ)?;
        }

        for (gid, cost) in good_costs {
            if cost.raw() > 0
                && let Some(good_idx) = self.rules.good_index(gid)
                && let Some(slot) = self.mechanics.good_slot_mut(cid, good_idx)
            {
                *slot = Fixed64::from_raw(slot.raw().saturating_sub(cost.raw()));
            }
        }

        if pool_cost.raw() > 0
            && let Some(pool_idx) = self.mechanics.pool_index(country_id, mech_id)
            && let Some(pool) = self.mechanics.pools.get_mut(pool_idx)
        {
            let next = (pool.value.raw() as i128 - pool_cost.raw() as i128).max(i64::MIN as i128);
            pool.value = Fixed64::from_raw(next as i64);
        }

        self.mechanics
            .set_cooldown(country_id, mech_id, action_idx, cooldown_days);

        self.apply_effects(country_id, &effects)?;

        let happy_flags = self.compute_happy_pop_flags();
        let rules = self.core.rules.clone();
        self.core
            .mechanics
            .recompute_modifiers(&rules, &happy_flags);
        self.command_seq = self.command_seq.wrapping_add(1);
        Ok(CommandOutcome::Applied)
    }

    fn apply_resolve_event(
        &mut self,
        country_id: u16,
        event_id: u16,
        option_idx: u16,
    ) -> Result<CommandOutcome, CommandError> {
        let cid = country_id as usize;
        if cid >= self.country_treasuries.len() {
            return Err(CommandError::InvalidCountry);
        }
        let eid = EventId(event_id);
        let Some(event) = self.rules.event_rule(eid) else {
            return Err(CommandError::InvalidEvent);
        };
        if self
            .mechanics
            .pending_event_index(country_id, eid)
            .is_none()
        {
            return Err(CommandError::EventNotPending);
        }
        let Some(option) = event.options.get(option_idx as usize) else {
            return Err(CommandError::InvalidEventOption);
        };
        let effects = option.effects.clone();
        let start_treasury = self.country_treasuries[cid].raw();
        self.validate_effects(country_id, start_treasury, &effects)?;
        self.apply_effects(country_id, &effects)?;
        self.mechanics.remove_pending_event(country_id, eid);
        let happy_flags = self.compute_happy_pop_flags();
        let rules = self.rules.clone();
        self.mechanics.recompute_modifiers(&rules, &happy_flags);
        self.command_seq = self.command_seq.wrapping_add(1);
        Ok(CommandOutcome::Applied)
    }

    fn validate_effects(
        &self,
        country_id: u16,
        mut sim_treasury: i64,
        effects: &[EffectRule],
    ) -> Result<(), CommandError> {
        for eff in effects {
            match *eff {
                EffectRule::AddTreasury { amount } => {
                    if amount.raw() == i64::MIN {
                        return Err(CommandError::Overflow);
                    }
                    let Some(next) = sim_treasury.checked_add(amount.raw()) else {
                        return Err(CommandError::Overflow);
                    };
                    if next < 0 {
                        return Err(CommandError::InsufficientFunds);
                    }
                    sim_treasury = next;
                }
                EffectRule::AddMechanicValue { target, .. } => {
                    let Some(rule) = self.rules.mechanic_rule(target) else {
                        return Err(CommandError::InvalidEffectTarget);
                    };
                    match &rule.kind {
                        MechanicKindRule::Gauge { .. } => {
                            if self.mechanics.gauge_index(country_id, target).is_none() {
                                return Err(CommandError::InvalidEffectTarget);
                            }
                        }
                        MechanicKindRule::Pool { .. } => {
                            if self.mechanics.pool_index(country_id, target).is_none() {
                                return Err(CommandError::InvalidEffectTarget);
                            }
                        }
                        MechanicKindRule::Situation { .. } => {
                            if self.mechanics.situation_index(country_id, target).is_none() {
                                return Err(CommandError::InvalidEffectTarget);
                            }
                        }
                        MechanicKindRule::ButtonSet { .. } | MechanicKindRule::Council { .. } => {
                            return Err(CommandError::InvalidEffectTarget);
                        }
                    }
                }
                EffectRule::AddModifier { modifier, .. } => {
                    if self.rules.modifier_rule(modifier).is_none() {
                        return Err(CommandError::InvalidEffectTarget);
                    }
                }
                EffectRule::AddVar { var_id, .. } | EffectRule::SetVar { var_id, .. } => {
                    if self.rules.dynamic_var_rule(var_id).is_none() {
                        return Err(CommandError::InvalidEffectTarget);
                    }
                }
                EffectRule::AddPool { target, .. } => {
                    let Some(rule) = self.rules.mechanic_rule(target) else {
                        return Err(CommandError::InvalidEffectTarget);
                    };
                    if !matches!(rule.kind, MechanicKindRule::Pool { .. })
                        || self.mechanics.pool_index(country_id, target).is_none()
                    {
                        return Err(CommandError::InvalidEffectTarget);
                    }
                }
                EffectRule::AddSituation { target, .. } => {
                    let Some(rule) = self.rules.mechanic_rule(target) else {
                        return Err(CommandError::InvalidEffectTarget);
                    };
                    if !matches!(rule.kind, MechanicKindRule::Situation { .. })
                        || self.mechanics.situation_index(country_id, target).is_none()
                    {
                        return Err(CommandError::InvalidEffectTarget);
                    }
                }
                EffectRule::AddCouncil {
                    target, seat_idx, ..
                } => {
                    let Some(rule) = self.rules.mechanic_rule(target) else {
                        return Err(CommandError::InvalidEffectTarget);
                    };
                    let MechanicKindRule::Council { seats, .. } = &rule.kind else {
                        return Err(CommandError::InvalidEffectTarget);
                    };
                    if seat_idx == ALL_COUNCIL_SEATS {
                        if !seats.is_empty()
                            && self
                                .mechanics
                                .council_seat_index(country_id, target, 0)
                                .is_none()
                        {
                            return Err(CommandError::InvalidEffectTarget);
                        }
                    } else if (seat_idx as usize) >= seats.len()
                        || self
                            .mechanics
                            .council_seat_index(country_id, target, seat_idx)
                            .is_none()
                    {
                        return Err(CommandError::InvalidEffectTarget);
                    }
                }
            }
        }
        Ok(())
    }

    fn apply_effects(
        &mut self,
        country_id: u16,
        effects: &[EffectRule],
    ) -> Result<(), CommandError> {
        let cid = country_id as usize;
        // Фаза 1: все денежные эффекты применяются к копии казны и журнала.
        // При ошибке реальное состояние мира не меняется.
        let mut next_treasuries = self.country_treasuries.clone();
        let mut next_ledger = self.ledger.clone();
        for eff in effects {
            if let EffectRule::AddTreasury { amount } = *eff {
                if amount.raw() > 0 {
                    next_ledger
                        .apply_source(&mut next_treasuries, cid, amount, ReasonCode::ScriptEffect)
                        .map_err(CommandError::Econ)?;
                } else if amount.raw() < 0 {
                    let Some(abs_raw) = amount.raw().checked_neg() else {
                        return Err(CommandError::Overflow);
                    };
                    next_ledger
                        .apply_sink(
                            &mut next_treasuries,
                            cid,
                            Fixed64::from_raw(abs_raw),
                            ReasonCode::ScriptEffect,
                        )
                        .map_err(CommandError::Econ)?;
                }
            }
        }
        self.country_treasuries = next_treasuries;
        self.ledger = next_ledger;

        // Фаза 2: неденежные эффекты (после успешной проверки всех целей).
        for eff in effects {
            match *eff {
                EffectRule::AddTreasury { .. } => {}
                EffectRule::AddMechanicValue { target, delta }
                | EffectRule::AddPool { target, delta }
                | EffectRule::AddSituation { target, delta } => {
                    self.apply_mechanic_delta(country_id, target, delta);
                }
                EffectRule::AddModifier {
                    modifier,
                    duration_days,
                } => {
                    self.mechanics
                        .upsert_timed_modifier(country_id, modifier, duration_days);
                }
                EffectRule::AddVar { var_id, delta } => {
                    self.mechanics.add_country_var(country_id, var_id, delta);
                }
                EffectRule::SetVar { var_id, value } => {
                    self.mechanics.set_country_var(country_id, var_id, value);
                }
                EffectRule::AddCouncil {
                    target,
                    seat_idx,
                    influence_delta,
                    loyalty_delta,
                } => {
                    let seat_indices: Vec<usize> = if seat_idx == ALL_COUNCIL_SEATS {
                        self.mechanics
                            .council_seats
                            .iter()
                            .enumerate()
                            .filter(|(_, s)| s.country_id == country_id && s.mechanic_id == target)
                            .map(|(idx, _)| idx)
                            .collect()
                    } else {
                        self.mechanics
                            .council_seat_index(country_id, target, seat_idx)
                            .into_iter()
                            .collect()
                    };
                    for idx in seat_indices {
                        if let Some(seat) = self.mechanics.council_seats.get_mut(idx) {
                            seat.influence = add_fixed_clamped(seat.influence, influence_delta);
                            seat.loyalty = add_fixed_clamped(seat.loyalty, loyalty_delta);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn apply_mechanic_delta(&mut self, country_id: u16, target: MechanicId, delta: Fixed64) {
        let rules = self.core.rules.clone();
        let Some(rule) = rules.mechanic_rule(target) else {
            return;
        };
        match &rule.kind {
            MechanicKindRule::Gauge {
                min,
                max,
                thresholds,
                ..
            } => {
                let Some(g_idx) = self.core.mechanics.gauge_index(country_id, target) else {
                    return;
                };
                let lo = min.raw() as i128;
                let hi = (max.raw() as i128).max(lo);
                let cur = self.core.mechanics.gauges[g_idx].value.raw() as i128;
                let next_val = Fixed64::from_raw((cur + delta.raw() as i128).clamp(lo, hi) as i64);
                let old_idx = self.mechanics.gauges[g_idx].active_threshold;
                let new_idx = ActiveMechanics::find_threshold(thresholds, next_val);
                let event_id = new_idx
                    .and_then(|idx| thresholds.get(idx as usize))
                    .and_then(|t| t.on_enter_event);
                self.core.mechanics.gauges[g_idx].value = next_val;
                self.core.mechanics.gauges[g_idx].active_threshold = new_idx;
                if new_idx != old_idx
                    && let Some(event_id) = event_id
                {
                    self.core
                        .mechanics
                        .enqueue_event(country_id, event_id, self.core.day);
                }
            }
            MechanicKindRule::Pool { min, max, .. } => {
                let Some(p_idx) = self.core.mechanics.pool_index(country_id, target) else {
                    return;
                };
                let lo = min.raw() as i128;
                let hi = (max.raw() as i128).max(lo);
                let cur = self.core.mechanics.pools[p_idx].value.raw() as i128;
                let next_val = Fixed64::from_raw((cur + delta.raw() as i128).clamp(lo, hi) as i64);
                self.core.mechanics.pools[p_idx].value = next_val;
            }
            MechanicKindRule::Situation {
                min,
                max,
                phases,
                auto_complete,
                auto_complete_at,
                ..
            } => {
                let Some(s_idx) = self.core.mechanics.situation_index(country_id, target) else {
                    return;
                };
                let active = self.core.mechanics.situations[s_idx].active;
                let old_idx = self.core.mechanics.situations[s_idx].active_phase_idx;
                let cur = self.core.mechanics.situations[s_idx].value.raw() as i128;
                let lo = min.raw() as i128;
                let hi = (max.raw() as i128).max(lo);
                let next_val = Fixed64::from_raw((cur + delta.raw() as i128).clamp(lo, hi) as i64);
                let new_idx = ActiveMechanics::find_phase(phases, next_val);
                let event_id = new_idx
                    .and_then(|idx| phases.get(idx as usize))
                    .and_then(|p| p.on_enter_event);
                self.core.mechanics.situations[s_idx].value = next_val;
                self.core.mechanics.situations[s_idx].active_phase_idx = new_idx;
                if active
                    && new_idx != old_idx
                    && let Some(event_id) = event_id
                {
                    self.core
                        .mechanics
                        .enqueue_event(country_id, event_id, self.core.day);
                }
                if active && *auto_complete {
                    let threshold = auto_complete_at.unwrap_or(*max);
                    if next_val.raw() >= threshold.raw() {
                        self.core.mechanics.situations[s_idx].active = false;
                    }
                }
            }
            MechanicKindRule::ButtonSet { .. } | MechanicKindRule::Council { .. } => {}
        }
    }

    /// Advances the simulation by one day using Read -> Parallel Compute -> Deterministic Reduce.
    pub fn pump_signals(&mut self) {
        const MAX_SIGNAL_BUDGET: usize = 128;
        let mut processed = 0usize;
        while processed < MAX_SIGNAL_BUDGET && !self.core.signal_queue.is_empty() {
            let signal = self.core.signal_queue.remove(0);
            self.modules.tick(&mut self.core, &signal);
            processed += 1;
        }
    }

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

        if !self.mechanics.cooldowns.is_empty() || !self.mechanics.timed_modifiers.is_empty() {
            self.mechanics.tick_day();
        }

        self.military_day();
        self.core
            .signal_queue
            .push(crate::sdk::GameSignal::DayTick { day: self.day });
        self.pump_signals();

        self.day += 1;
        let dpm = self.rules.defines.days_per_month.max(1) as u64;
        if self.day.is_multiple_of(dpm) {
            self.step_month();
        }
    }

    /// Месячный расчёт налогов стран (и экономики Попов/механик, если `PopStore` активен)
    /// через 3-фазный `rayon` и аудит `EconLedger`.
    pub fn step_month(&mut self) {
        self.military_month();
        if self.pops.is_empty() {
            self.step_month_legacy();
        } else {
            self.step_month_with_pops();
        }
        self.core
            .signal_queue
            .push(crate::sdk::GameSignal::MonthTick { day: self.day });
        self.pump_signals();
        let read = crate::sdk::WorldRead::from_core(&self.core);
        let mut stability_by_country = Vec::with_capacity(self.core.country_treasuries.len());
        for cid in 0..self.core.country_treasuries.len() {
            let country = crate::CountryId(cid as u16);
            let sink = self.modules.contribute_modifiers(country, &read);
            let stability = sink
                .entries
                .iter()
                .filter_map(|(&(_module, slot), value)| {
                    (slot == crate::sdk::ModifierSlot::StabilityDrift).then_some(*value)
                })
                .fold(Fixed64::ZERO, |sum, value| {
                    Fixed64::from_raw(
                        (sum.raw() as i128 + value.raw() as i128)
                            .clamp(i64::MIN as i128, i64::MAX as i128)
                            as i64,
                    )
                });
            stability_by_country.push(stability);
        }
        for (cid, stability) in stability_by_country.into_iter().enumerate() {
            if stability != Fixed64::ZERO
                && let Some(bundle) = self.core.mechanics.country_modifiers.get_mut(cid)
            {
                bundle.stability_drift = Fixed64::from_raw(
                    (bundle.stability_drift.raw() as i128 + stability.raw() as i128)
                        .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                );
            }
        }
    }

    /// Совместимый быстрый путь для синтетических карт/бенчмарка без `PopStore`.
    fn step_month_legacy(&mut self) {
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
            let base_amount =
                Fixed64::from_raw(raw_tax.clamp(i64::MIN as i128, i64::MAX as i128) as i64);
            let rate = self
                .country_tax_rates
                .get(cid)
                .copied()
                .unwrap_or(Fixed64::ONE);
            let amount = base_amount * rate;
            let _ = self.core.ledger.apply_source(
                &mut self.core.country_treasuries,
                cid,
                amount,
                ReasonCode::TaxIncome,
            );
        }

        let _ = self
            .core
            .ledger
            .verify_and_close_month(&self.core.country_treasuries);

        // Тик механик также нужен для синтетических карт без PopStore.
        let rules = self.rules.clone();
        self.core.mechanics.tick_month(&rules, self.core.day);
        let happy_flags = self.compute_happy_pop_flags();
        let rules = self.rules.clone();
        self.core
            .mechanics
            .recompute_modifiers(&rules, &happy_flags);
    }

    /// Полный месячный тик с CSR-хранилищем `PopStore`, `ModifierBundle`, двойным аудитом `EconLedger`
    /// и базовым производством товаров.
    fn step_month_with_pops(&mut self) {
        // 1. Актуализируем модификаторы стран до налогового сбора.
        let happy_flags_pre = self.compute_happy_pop_flags();
        let rules = self.rules.clone();
        self.mechanics.recompute_modifiers(&rules, &happy_flags_pre);

        let province_count = self.core.owners.len();
        let country_count = self.core.country_treasuries.len();
        let owners = self.core.owners.clone();
        let tax_income = self.core.tax_income.clone();
        let tax_rates = self.core.country_tax_rates.clone();
        let pops = self.core.pops.clone();
        let rules = self.core.rules.clone();
        let country_modifiers = self.core.mechanics.country_modifiers.clone();
        let base_growth_raw = BASE_MONTHLY_POP_GROWTH_RATE.raw() as i128;
        let scale_i128 = Fixed64::SCALE as i128;

        // 2. Read -> Parallel Compute строго по провинциям (без SimRng).
        let deltas: Vec<Option<ProvinceMonthDelta>> = (0..province_count)
            .into_par_iter()
            .map(|p_idx| {
                let slice = pops.province_slice(p_idx);
                if slice.is_empty() {
                    return None;
                }
                let count = slice.len();
                let cid = owners[p_idx] as usize;
                let country_rate =
                    tax_rates.get(cid).copied().unwrap_or(Fixed64::ONE).raw() as i128;
                let bundle = country_modifiers
                    .get(cid)
                    .copied()
                    .unwrap_or_else(ModifierBundle::default);
                let tax_mult = bundle.tax_multiplier().raw() as i128;
                let growth_mult = bundle.growth_multiplier().raw() as i128;
                let eff_growth_rate = (base_growth_raw * growth_mult) / scale_i128;

                let mut weights = Vec::with_capacity(count);
                let mut total_weight: i128 = 0;
                for c_idx in slice.start..slice.end {
                    let sz = pops.size[c_idx].max(0) as i128;
                    let pol_w = rules
                        .pop_type_rule(pops.type_id[c_idx])
                        .map(|r| r.political_weight.raw().max(0) as i128)
                        .unwrap_or(scale_i128);
                    let w_raw = ((sz * pol_w) / scale_i128).clamp(0, i64::MAX as i128) as i64;
                    weights.push(Fixed64::from_raw(w_raw));
                    total_weight += w_raw as i128;
                }

                // Fallback к численности, если политические веса обнулены.
                if total_weight == 0 {
                    for (local_i, c_idx) in (slice.start..slice.end).enumerate() {
                        let sz = pops.size[c_idx].max(0);
                        weights[local_i] = Fixed64::from_raw(sz);
                        total_weight += sz as i128;
                    }
                }

                let mut incomes = Vec::with_capacity(count);
                let mut scratch = Vec::with_capacity(count);
                let prov_income = if total_weight > 0 {
                    Fixed64::from_raw(tax_income[p_idx].raw().max(0))
                } else {
                    Fixed64::ZERO
                };
                if allocate_largest_remainder_with_scratch(
                    prov_income,
                    &weights,
                    &mut incomes,
                    &mut scratch,
                )
                .is_err()
                {
                    incomes.clear();
                    incomes.resize(count, Fixed64::ZERO);
                }

                let mut taxes = Vec::with_capacity(count);
                let mut new_sizes = Vec::with_capacity(count);
                let mut new_growth_accum = Vec::with_capacity(count);

                for (local_i, c_idx) in (slice.start..slice.end).enumerate() {
                    let income_raw = incomes[local_i].raw().max(0) as i128;
                    let wealth_raw = pops.wealth[c_idx].raw().max(0) as i128;
                    let max_payable = wealth_raw.saturating_add(income_raw);

                    let tax_raw = if cid < country_count {
                        let tax_eff = rules
                            .pop_type_rule(pops.type_id[c_idx])
                            .map(|r| r.tax_efficiency.raw().max(0) as i128)
                            .unwrap_or(scale_i128);
                        // income * country_rate * tax_eff * tax_mult / SCALE^3
                        let step1 = (income_raw * country_rate) / scale_i128;
                        let step2 = (step1 * tax_eff) / scale_i128;
                        let step3 = (step2 * tax_mult) / scale_i128;
                        step3.clamp(0, max_payable.min(i64::MAX as i128)) as i64
                    } else {
                        0
                    };
                    taxes.push(Fixed64::from_raw(tax_raw));

                    let sz = pops.size[c_idx].max(0) as i128;
                    let accum = (pops.growth_accum[c_idx] as i128) + sz * eff_growth_rate;
                    let born = accum / scale_i128;
                    let rem = accum % scale_i128;
                    let updated_sz = (sz + born).clamp(0, i64::MAX as i128) as i64;
                    new_sizes.push(updated_sz);
                    new_growth_accum.push(rem.clamp(i64::MIN as i128, i64::MAX as i128) as i64);
                }

                Some(ProvinceMonthDelta {
                    province_idx: p_idx,
                    cohort_start: slice.start,
                    incomes,
                    taxes,
                    new_sizes,
                    new_growth_accum,
                })
            })
            .collect();

        // 3. Детерминированное последовательное слияние строго по `(province_id, cohort_idx)`.
        let mut sum_pop_tax_out: i128 = 0;
        let mut sum_treasury_tax_in: i128 = 0;
        let mut inhabited_by_country = vec![0i64; country_count];

        for delta in deltas.into_iter().flatten() {
            let cid = self.core.owners[delta.province_idx] as usize;
            if cid < country_count {
                inhabited_by_country[cid] = inhabited_by_country[cid].saturating_add(1);
            }

            for local_i in 0..delta.incomes.len() {
                let c_idx = delta.cohort_start + local_i;
                self.core.pops.size[c_idx] = delta.new_sizes[local_i];
                self.core.pops.growth_accum[c_idx] = delta.new_growth_accum[local_i];

                let income = delta.incomes[local_i];
                if income.raw() > 0 {
                    let _ = self.core.pops.wealth_ledger.apply_source(
                        &mut self.core.pops.wealth,
                        c_idx,
                        income,
                        ReasonCode::TaxIncome,
                    );
                }

                let tax = delta.taxes[local_i];
                if tax.raw() > 0 && cid < country_count {
                    let can_debit = self.core.pops.wealth[c_idx]
                        .raw()
                        .checked_sub(tax.raw())
                        .is_some();
                    let can_credit = self.core.country_treasuries[cid]
                        .raw()
                        .checked_add(tax.raw())
                        .is_some();
                    if can_debit && can_credit {
                        let sink_res = self.core.pops.wealth_ledger.apply_sink(
                            &mut self.core.pops.wealth,
                            c_idx,
                            tax,
                            ReasonCode::TaxIncome,
                        );
                        if sink_res.is_ok() {
                            sum_pop_tax_out += tax.raw() as i128;
                            let src_res = self.core.ledger.apply_source(
                                &mut self.core.country_treasuries,
                                cid,
                                tax,
                                ReasonCode::TaxIncome,
                            );
                            if src_res.is_ok() {
                                sum_treasury_tax_in += tax.raw() as i128;
                            }
                        }
                    }
                }
            }
        }

        self.core.pops.last_cross_ledger_mismatch = if sum_pop_tax_out == sum_treasury_tax_in {
            None
        } else {
            Some(sum_pop_tax_out - sum_treasury_tax_in)
        };

        // 4. Источники и баланс товаров: RGO → Здания → Потребление Попов.
        let good_count = self.core.mechanics.good_count;
        self.core.good_flows.reset_month(country_count, good_count);
        if good_count > 0 {
            // Шаг A — Добыча RGO на провинциях владельца (> 0).
            let rgo_len = self
                .core
                .owners
                .len()
                .min(self.core.province_rgo_good.len())
                .min(self.core.province_rgo_output.len());
            for p_idx in 0..rgo_len {
                let owner = self.core.owners[p_idx];
                if owner == 0 || (owner as usize) >= country_count {
                    continue;
                }
                let Some(gid) = self.core.province_rgo_good[p_idx] else {
                    continue;
                };
                let out = self.core.province_rgo_output[p_idx];
                if out.raw() <= 0 {
                    continue;
                }
                let Some(g_idx) = rules.good_index(gid) else {
                    continue;
                };
                let cid = owner as usize;
                if let Some(slot) = self.core.mechanics.good_slot_mut(cid, g_idx) {
                    *slot = Fixed64::from_raw(slot.raw().saturating_add(out.raw()));
                }
                if let Some(flow) = self.core.good_flows.entry_mut(cid, g_idx) {
                    flow.from_rgo =
                        Fixed64::from_raw(flow.from_rgo.raw().saturating_add(out.raw()));
                }
            }

            // Шаг B — Работа зданий (строго по порядку `(province_id, building_id)`).
            for b_idx in 0..self.core.buildings.items.len() {
                let b_prov = self.core.buildings.items[b_idx].province_id as usize;
                let b_id = self.core.buildings.items[b_idx].building_id;
                let level = self.core.buildings.items[b_idx].level;
                if level == 0 {
                    self.core.buildings.items[b_idx].active_last_month = false;
                    self.core.buildings.items[b_idx].stall_reason = BuildingStallReason::None;
                    continue;
                }
                let Some(&owner) = self.core.owners.get(b_prov) else {
                    self.core.buildings.items[b_idx].active_last_month = false;
                    self.core.buildings.items[b_idx].stall_reason = BuildingStallReason::None;
                    continue;
                };
                if owner == 0 || (owner as usize) >= country_count {
                    self.buildings.items[b_idx].active_last_month = false;
                    self.buildings.items[b_idx].stall_reason = BuildingStallReason::None;
                    continue;
                }
                let Some(rule) = rules.building_rule(b_id) else {
                    self.buildings.items[b_idx].active_last_month = false;
                    self.buildings.items[b_idx].stall_reason = BuildingStallReason::None;
                    continue;
                };
                let cid = owner as usize;
                let lvl = level as i128;

                // Проверка содержания в казне.
                let upkeep_raw =
                    ((rule.upkeep_treasury.raw() as i128) * lvl).clamp(0, i64::MAX as i128) as i64;
                let upkeep = Fixed64::from_raw(upkeep_raw);
                if upkeep.raw() > 0 && self.core.country_treasuries[cid].raw() < upkeep.raw() {
                    self.core.buildings.items[b_idx].active_last_month = false;
                    self.core.buildings.items[b_idx].stall_reason =
                        BuildingStallReason::NoTreasuryUpkeep;
                    continue;
                }

                // Проверка доступности всего сырья.
                let mut missing_good: Option<u16> = None;
                for &(gid, rate) in &rule.inputs {
                    let req = ((rate.raw() as i128) * lvl).clamp(0, i64::MAX as i128) as i64;
                    if req <= 0 {
                        continue;
                    }
                    let avail = rules
                        .good_index(gid)
                        .map(|g_idx| self.core.mechanics.good_amount(cid, g_idx).raw())
                        .unwrap_or(0);
                    if avail < req {
                        missing_good = Some(gid.0);
                        break;
                    }
                }
                if let Some(gid) = missing_good {
                    self.core.buildings.items[b_idx].active_last_month = false;
                    self.core.buildings.items[b_idx].stall_reason =
                        BuildingStallReason::MissingInput { good_id: gid };
                    continue;
                }

                // Списание содержания через EconLedger.
                if upkeep.raw() > 0
                    && self
                        .core
                        .ledger
                        .apply_sink(
                            &mut self.core.country_treasuries,
                            cid,
                            upkeep,
                            ReasonCode::BuildingUpkeep,
                        )
                        .is_err()
                {
                    self.core.buildings.items[b_idx].active_last_month = false;
                    self.core.buildings.items[b_idx].stall_reason =
                        BuildingStallReason::NoTreasuryUpkeep;
                    continue;
                }

                // Списание сырья.
                for &(gid, rate) in &rule.inputs {
                    let req = ((rate.raw() as i128) * lvl).clamp(0, i64::MAX as i128) as i64;
                    if req <= 0 {
                        continue;
                    }
                    if let Some(g_idx) = rules.good_index(gid) {
                        if let Some(slot) = self.core.mechanics.good_slot_mut(cid, g_idx) {
                            *slot = Fixed64::from_raw(slot.raw().saturating_sub(req).max(0));
                        }
                        if let Some(flow) = self.core.good_flows.entry_mut(cid, g_idx) {
                            flow.to_buildings =
                                Fixed64::from_raw(flow.to_buildings.raw().saturating_add(req));
                        }
                    }
                }

                // Начисление выпуска.
                for &(gid, rate) in &rule.outputs {
                    let out = ((rate.raw() as i128) * lvl).clamp(0, i64::MAX as i128) as i64;
                    if out <= 0 {
                        continue;
                    }
                    if let Some(g_idx) = rules.good_index(gid) {
                        if let Some(slot) = self.core.mechanics.good_slot_mut(cid, g_idx) {
                            *slot = Fixed64::from_raw(slot.raw().saturating_add(out));
                        }
                        if let Some(flow) = self.core.good_flows.entry_mut(cid, g_idx) {
                            flow.from_buildings =
                                Fixed64::from_raw(flow.from_buildings.raw().saturating_add(out));
                        }
                    }
                }

                self.core.buildings.items[b_idx].active_last_month = true;
                self.core.buildings.items[b_idx].stall_reason = BuildingStallReason::None;
            }

            // Шаг C — Потребление Попов (`demand = size * rate / 10_000` в `i128`).
            // Масштаб 1/10_000 населения даёт понятный месячный оборот для стартового населения ~245k.
            let _ = &inhabited_by_country;
            for p_idx in 0..self.core.owners.len() {
                let owner = self.core.owners[p_idx];
                if owner == 0 || (owner as usize) >= country_count {
                    continue;
                }
                let cid = owner as usize;
                let slice = self.pops.province_slice(p_idx);
                for c_idx in slice {
                    let sz = self.pops.size[c_idx].max(0) as i128;
                    if sz == 0 {
                        continue;
                    }
                    let pt_id = self.core.pops.type_id[c_idx];
                    let Some(pt_rule) = rules.pop_type_rule(pt_id) else {
                        continue;
                    };
                    if pt_rule.needs.is_empty() {
                        continue;
                    }
                    let mut total_demand: i128 = 0;
                    let mut total_filled: i128 = 0;
                    for &(gid, rate) in &pt_rule.needs {
                        let demand_raw = ((sz * (rate.raw().max(0) as i128)) / 10_000)
                            .clamp(0, i64::MAX as i128)
                            as i64;
                        if demand_raw <= 0 {
                            continue;
                        }
                        total_demand += demand_raw as i128;
                        if let Some(g_idx) = rules.good_index(gid) {
                            let avail = self.core.mechanics.good_amount(cid, g_idx).raw().max(0);
                            let consumed = avail.min(demand_raw);
                            if consumed > 0 {
                                if let Some(slot) = self.core.mechanics.good_slot_mut(cid, g_idx) {
                                    *slot = Fixed64::from_raw(
                                        slot.raw().saturating_sub(consumed).max(0),
                                    );
                                }
                                if let Some(flow) = self.core.good_flows.entry_mut(cid, g_idx) {
                                    flow.to_pops = Fixed64::from_raw(
                                        flow.to_pops.raw().saturating_add(consumed),
                                    );
                                }
                                total_filled += consumed as i128;
                            }
                        }
                    }
                    if total_demand > 0 {
                        let cur_hap = self.core.pops.happiness[c_idx].raw();
                        let delta_hap = if total_filled * 10 >= total_demand * 8 {
                            100 // +0.0100 при удовлетворении >= 80%
                        } else if total_filled * 10 >= total_demand * 4 {
                            0
                        } else {
                            -100 // -0.0100 при дефиците (< 40%)
                        };
                        self.core.pops.happiness[c_idx] = Fixed64::from_raw(
                            cur_hap.saturating_add(delta_hap).clamp(0, Fixed64::SCALE),
                        );
                    }
                }
            }

            self.good_flows.recompute_all_nets();
        }

        // 5. Аудит обоих журналов.
        let _ = self
            .core
            .pops
            .wealth_ledger
            .verify_and_close_month(&self.core.pops.wealth);
        let _ = self
            .core
            .ledger
            .verify_and_close_month(&self.core.country_treasuries);

        // 6. Тик механик (Gauge/Pool/Situation) и пересчёт модификаторов под новые пороги.
        let rules = self.rules.clone();
        self.core.mechanics.tick_month(&rules, self.core.day);
        let happy_flags_post = self.compute_happy_pop_flags();
        let rules = self.rules.clone();
        self.core
            .mechanics
            .recompute_modifiers(&rules, &happy_flags_post);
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
        for rate in &self.country_tax_rates {
            econ.update(&rate.raw().to_le_bytes());
        }
        econ.update(&self.command_seq.to_le_bytes());
        econ.update(&self.ledger.period_start_total.to_le_bytes());
        econ.update(&self.ledger.period_sources.to_le_bytes());
        econ.update(&self.ledger.period_sinks.to_le_bytes());
        if !self.pops.is_empty() {
            econ.update(&(self.pops.offsets.len() as u64).to_le_bytes());
            for &off in &self.pops.offsets {
                econ.update(&off.to_le_bytes());
            }
            for &pt in &self.pops.type_id {
                econ.update(&pt.0.to_le_bytes());
            }
            for &sz in &self.pops.size {
                econ.update(&sz.to_le_bytes());
            }
            for &acc in &self.pops.growth_accum {
                econ.update(&acc.to_le_bytes());
            }
            for &w in &self.pops.wealth {
                econ.update(&w.raw().to_le_bytes());
            }
            for &h in &self.pops.happiness {
                econ.update(&h.raw().to_le_bytes());
            }
            econ.update(&self.pops.wealth_ledger.period_start_total.to_le_bytes());
            econ.update(&self.pops.wealth_ledger.period_sources.to_le_bytes());
            econ.update(&self.pops.wealth_ledger.period_sinks.to_le_bytes());
        }
        let economy = econ.digest();

        let mut own = Xxh3::new();
        for o in &self.owners {
            own.update(&o.to_le_bytes());
        }
        let ownership = own.digest();

        let mut rng_copy = self.rng.clone();
        let rng = rng_copy.next_u64();

        let rules = self.rules.compute_hash();

        let mut mech = Xxh3::new();
        mech.update(&(self.mechanics.gauges.len() as u64).to_le_bytes());
        for g in &self.mechanics.gauges {
            mech.update(&g.country_id.to_le_bytes());
            mech.update(&g.mechanic_id.0.to_le_bytes());
            mech.update(&g.value.raw().to_le_bytes());
            match g.active_threshold {
                Some(t) => {
                    mech.update(&[1]);
                    mech.update(&t.to_le_bytes());
                }
                None => mech.update(&[0]),
            }
        }
        mech.update(&(self.mechanics.pools.len() as u64).to_le_bytes());
        for p in &self.mechanics.pools {
            mech.update(&p.country_id.to_le_bytes());
            mech.update(&p.mechanic_id.0.to_le_bytes());
            mech.update(&p.value.raw().to_le_bytes());
        }
        mech.update(&(self.mechanics.council_seats.len() as u64).to_le_bytes());
        for s in &self.mechanics.council_seats {
            mech.update(&s.country_id.to_le_bytes());
            mech.update(&s.mechanic_id.0.to_le_bytes());
            mech.update(&s.seat_idx.to_le_bytes());
            mech.update(&s.influence.raw().to_le_bytes());
            mech.update(&s.loyalty.raw().to_le_bytes());
        }
        mech.update(&(self.mechanics.situations.len() as u64).to_le_bytes());
        for s in &self.mechanics.situations {
            mech.update(&s.country_id.to_le_bytes());
            mech.update(&s.mechanic_id.0.to_le_bytes());
            mech.update(&s.value.raw().to_le_bytes());
            match s.active_phase_idx {
                Some(idx) => {
                    mech.update(&[1]);
                    mech.update(&idx.to_le_bytes());
                }
                None => mech.update(&[0]),
            }
            mech.update(&[u8::from(s.active)]);
        }
        mech.update(&(self.mechanics.country_vars.len() as u64).to_le_bytes());
        for v in &self.mechanics.country_vars {
            mech.update(&v.country_id.to_le_bytes());
            mech.update(&v.var_id.0.to_le_bytes());
            mech.update(&v.value.raw().to_le_bytes());
        }
        mech.update(&(self.mechanics.province_vars.len() as u64).to_le_bytes());
        for v in &self.mechanics.province_vars {
            mech.update(&v.province_id.to_le_bytes());
            mech.update(&v.var_id.0.to_le_bytes());
            mech.update(&v.value.raw().to_le_bytes());
        }
        mech.update(&(self.mechanics.pending_events.len() as u64).to_le_bytes());
        for e in &self.mechanics.pending_events {
            mech.update(&e.country_id.to_le_bytes());
            mech.update(&e.event_id.0.to_le_bytes());
            mech.update(&e.triggered_day.to_le_bytes());
        }
        mech.update(&(self.mechanics.cooldowns.len() as u64).to_le_bytes());
        for c in &self.mechanics.cooldowns {
            mech.update(&c.country_id.to_le_bytes());
            mech.update(&c.mechanic_id.0.to_le_bytes());
            mech.update(&c.action_idx.to_le_bytes());
            mech.update(&c.days_remaining.to_le_bytes());
        }
        mech.update(&(self.mechanics.timed_modifiers.len() as u64).to_le_bytes());
        for m in &self.mechanics.timed_modifiers {
            mech.update(&m.country_id.to_le_bytes());
            mech.update(&m.modifier_id.0.to_le_bytes());
            mech.update(&m.days_remaining.to_le_bytes());
        }
        mech.update(&(self.mechanics.good_count as u64).to_le_bytes());
        for g in &self.mechanics.country_goods {
            mech.update(&g.raw().to_le_bytes());
        }
        mech.update(&(self.buildings.items.len() as u64).to_le_bytes());
        for b in &self.buildings.items {
            mech.update(&b.province_id.to_le_bytes());
            mech.update(&b.building_id.0.to_le_bytes());
            mech.update(&b.level.to_le_bytes());
            mech.update(&[u8::from(b.active_last_month)]);
        }
        mech.update(&(self.province_rgo_good.len() as u64).to_le_bytes());
        for g in &self.province_rgo_good {
            match g {
                Some(id) => {
                    mech.update(&[1]);
                    mech.update(&id.0.to_le_bytes());
                }
                None => mech.update(&[0]),
            }
        }
        for out in &self.province_rgo_output {
            mech.update(&out.raw().to_le_bytes());
        }
        let mechanics = mech.digest();

        let mut mil = Xxh3::new();
        mil.update(&self.military.next_army.to_le_bytes());
        mil.update(&self.military.next_combat.to_le_bytes());
        mil.update(&self.military.combat_seed.to_le_bytes());
        mil.update(&(self.military.armies.len() as u64).to_le_bytes());
        for (aid, a) in &self.military.armies {
            mil.update(&aid.0.to_le_bytes());
            mil.update(&a.owner.0.to_le_bytes());
            mil.update(&a.location.to_le_bytes());
            mil.update(&a.move_progress.raw().to_le_bytes());
            mil.update(&a.supply_days.raw().to_le_bytes());
            match a.in_combat {
                Some(cid) => {
                    mil.update(&[1]);
                    mil.update(&cid.0.to_le_bytes());
                }
                None => mil.update(&[0]),
            }
            match a.retreating_to {
                Some(p) => {
                    mil.update(&[1]);
                    mil.update(&p.to_le_bytes());
                }
                None => mil.update(&[0]),
            }
            match a.entered_from {
                Some(p) => {
                    mil.update(&[1]);
                    mil.update(&p.to_le_bytes());
                }
                None => mil.update(&[0]),
            }
            mil.update(&(a.path.len() as u64).to_le_bytes());
            for &p in &a.path {
                mil.update(&p.to_le_bytes());
            }
            mil.update(&(a.regiments.len() as u64).to_le_bytes());
            for r in &a.regiments {
                mil.update(&r.unit_type.0.to_le_bytes());
                mil.update(&r.manpower.raw().to_le_bytes());
                mil.update(&r.morale.raw().to_le_bytes());
            }
        }
        mil.update(&(self.military.combats.len() as u64).to_le_bytes());
        for (cid, c) in &self.military.combats {
            mil.update(&cid.0.to_le_bytes());
            mil.update(&c.province_id.to_le_bytes());
            mil.update(&c.attacker.0.to_le_bytes());
            mil.update(&c.defender.0.to_le_bytes());
            mil.update(&[c.phase as u8]);
            match c.attacker_tactic {
                Some(t) => {
                    mil.update(&[1]);
                    mil.update(&t.0.to_le_bytes());
                }
                None => mil.update(&[0]),
            }
            match c.defender_tactic {
                Some(t) => {
                    mil.update(&[1]);
                    mil.update(&t.0.to_le_bytes());
                }
                None => mil.update(&[0]),
            }
        }
        mil.update(&(self.military.forts.len() as u64).to_le_bytes());
        for (pid, f) in &self.military.forts {
            mil.update(&pid.to_le_bytes());
            mil.update(&f.fort_level.to_le_bytes());
            mil.update(&f.wall_integrity.raw().to_le_bytes());
            mil.update(&f.fort_supply.raw().to_le_bytes());
            mil.update(&f.garrison.raw().to_le_bytes());
            match f.occupier {
                Some(o) => {
                    mil.update(&[1]);
                    mil.update(&o.0.to_le_bytes());
                }
                None => mil.update(&[0]),
            }
        }
        mil.update(&(self.military.sea.len() as u64).to_le_bytes());
        for p in &self.military.sea {
            mil.update(&p.to_le_bytes());
        }
        mil.update(&(self.military.terrain_supply.len() as u64).to_le_bytes());
        for (pid, s) in &self.military.terrain_supply {
            mil.update(&pid.to_le_bytes());
            mil.update(&s.raw().to_le_bytes());
        }
        let military = mil.digest();

        let mut dip = Xxh3::new();
        dip.update(&self.military.access_version.to_le_bytes());
        dip.update(&(self.military.war_pairs.len() as u64).to_le_bytes());
        for (a, b) in &self.military.war_pairs {
            dip.update(&a.0.to_le_bytes());
            dip.update(&b.0.to_le_bytes());
        }
        let diplomacy = dip.digest();

        let mut comb = Xxh3::new();
        comb.update(&economy.to_le_bytes());
        comb.update(&ownership.to_le_bytes());
        comb.update(&rng.to_le_bytes());
        comb.update(&rules.to_le_bytes());
        comb.update(&mechanics.to_le_bytes());
        comb.update(&military.to_le_bytes());
        comb.update(&diplomacy.to_le_bytes());
        let modules = self.modules.combined_hash();
        comb.update(&modules.to_le_bytes());
        let combined = comb.digest();

        SubsystemHashes {
            economy,
            ownership,
            rng,
            rules,
            mechanics,
            military,
            diplomacy,
            modules,
            combined,
        }
    }
}
