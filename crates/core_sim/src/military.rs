use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Категория боевого юнита.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum UnitCategory {
    Frontline = 0,
    Flank = 1,
    Support = 2,
}

/// Фаза боя.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CombatPhase {
    Skirmish = 0,
    Shock = 1,
    Pursuit = 2,
}

/// Числовое правило типа юнита.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnitTypeRule {
    pub id: UnitTypeId,
    pub category: UnitCategory,
    pub cost_treasury: Fixed64,
    pub monthly_upkeep: Fixed64,
    pub max_manpower: Fixed64,
    pub attack: Fixed64,
    pub defense: Fixed64,
    pub morale_damage: Fixed64,
    pub max_morale: Fixed64,
    pub speed: Fixed64,
    pub supply_weight: Fixed64,
    pub siege_power: Fixed64,
}

/// Числовое правило боевой тактики.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TacticRule {
    pub id: TacticId,
    pub phase: CombatPhase,
    pub damage: Fixed64,
    pub defense: Fixed64,
    pub morale: Fixed64,
}

/// Полк в составе армии.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Regiment {
    pub unit_type: UnitTypeId,
    pub manpower: Fixed64,
    pub morale: Fixed64,
}

/// Полевая армия.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Army {
    pub owner: CountryId,
    pub location: ProvinceId,
    pub regiments: Vec<Regiment>,
    pub path: Vec<ProvinceId>,
    pub move_progress: Fixed64,
    pub supply_days: Fixed64,
    pub in_combat: Option<CombatId>,
    pub retreating_to: Option<ProvinceId>,
    pub entered_from: Option<ProvinceId>,
}

/// Укрепление и статус оккупации провинции.
#[derive(Default, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Fort {
    pub fort_level: u16,
    pub wall_integrity: Fixed64,
    pub fort_supply: Fixed64,
    pub garrison: Fixed64,
    pub occupier: Option<CountryId>,
}

/// Активный бой между двумя армиями.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Combat {
    pub province_id: ProvinceId,
    pub attacker: ArmyId,
    pub defender: ArmyId,
    pub phase: CombatPhase,
    pub attacker_tactic: Option<TacticId>,
    pub defender_tactic: Option<TacticId>,
}

/// Военное и дипломатическое состояние мира.
#[derive(Default, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MilitaryState {
    pub armies: BTreeMap<ArmyId, Army>,
    pub combats: BTreeMap<CombatId, Combat>,
    pub forts: BTreeMap<ProvinceId, Fort>,
    pub sea: BTreeSet<ProvinceId>,
    pub terrain_supply: BTreeMap<ProvinceId, Fixed64>,
    pub war_pairs: BTreeSet<(CountryId, CountryId)>,
    pub access_version: u64,
    pub(crate) next_army: u32,
    pub(crate) next_combat: u32,
    pub(crate) combat_seed: u64,
    #[serde(skip)]
    pub(crate) routes: BTreeMap<crate::pathfinding::RouteKey, Vec<ProvinceId>>,
    #[serde(skip)]
    pub(crate) routes_version: u64,
}

#[inline]
pub(crate) fn pair(a: CountryId, b: CountryId) -> (CountryId, CountryId) {
    (a.min(b), a.max(b))
}

impl MilitaryState {
    /// Проверяет, находятся ли две державы в состоянии войны.
    #[inline]
    pub fn at_war(&self, a: CountryId, b: CountryId) -> bool {
        a != b && self.war_pairs.contains(&pair(a, b))
    }

    /// Инвалидирует кэш маршрутов при изменении доступа или оккупации.
    pub(crate) fn invalidate(&mut self) {
        self.access_version = self.access_version.wrapping_add(1);
        self.routes.clear();
        self.routes_version = self.access_version;
    }

    /// Задаёт укрепление провинции и при изменении инвалидирует маршруты.
    pub fn set_fort(&mut self, p: ProvinceId, fort: Fort) {
        if self.forts.get(&p) != Some(&fort) {
            self.forts.insert(p, fort);
            self.invalidate();
        }
    }
}

impl WorldState {
    /// Текущий контроллер провинции: оккупант или законный владелец.
    #[inline]
    pub(crate) fn controller(&self, p: ProvinceId) -> Option<CountryId> {
        self.core
            .military
            .forts
            .get(&p)
            .and_then(|f| f.occupier)
            .or_else(|| self.core.owners.get(p as usize).copied().map(CountryId))
    }

    #[inline]
    pub(crate) fn unit(&self, id: UnitTypeId) -> Option<&UnitTypeRule> {
        self.rules.unit_type_rule(id)
    }

    /// Атомарная обработка военных и дипломатических команд.
    pub(crate) fn military_command(
        &mut self,
        cmd: &Command,
    ) -> Result<CommandOutcome, CommandError> {
        use CommandError::*;
        match cmd {
            Command::DeclareWar { attacker, defender } => {
                let a = *attacker;
                let b = *defender;
                if a == b || usize::from(a.0.max(b.0)) >= self.core.country_treasuries.len() {
                    return Err(InvalidCountry);
                }
                let key = pair(a, b);
                if !self.core.military.war_pairs.insert(key) {
                    return Ok(CommandOutcome::NoOp);
                }
                self.core.military.invalidate();
                self.core
                    .signal_queue
                    .push(crate::sdk::GameSignal::WarDeclared { a, b });
            }
            Command::MakePeace { a, b } => {
                let a = *a;
                let b = *b;
                if a == b || usize::from(a.0.max(b.0)) >= self.core.country_treasuries.len() {
                    return Err(InvalidCountry);
                }
                let key = pair(a, b);
                if !self.core.military.war_pairs.remove(&key) {
                    return Ok(CommandOutcome::NoOp);
                }
                self.core
                    .signal_queue
                    .push(crate::sdk::GameSignal::PeaceMade { a, b });

                // Правило оккупации при MakePeace: белый мир (status quo ante bellum) —
                // снимается оккупация между сторонами мира; нулевые форты очищаются.
                let mut empty_forts = Vec::new();
                for (&p, f) in &mut self.core.military.forts {
                    if let Some(occ) = f.occupier
                        && self
                            .core
                            .owners
                            .get(p as usize)
                            .is_some_and(|&owner| pair(CountryId(owner), occ) == key)
                    {
                        f.occupier = None;
                        if f.fort_level == 0 {
                            empty_forts.push(p);
                        }
                    }
                }
                for p in empty_forts {
                    self.core.military.forts.remove(&p);
                }

                let armies = &mut self.core.military.armies;
                self.core.military.combats.retain(|_, fight| {
                    let Some(first) = armies.get(&fight.attacker) else {
                        return false;
                    };
                    let Some(second) = armies.get(&fight.defender) else {
                        return false;
                    };
                    if pair(first.owner, second.owner) != key {
                        return true;
                    }
                    for id in [fight.attacker, fight.defender] {
                        if let Some(army) = armies.get_mut(&id) {
                            army.in_combat = None;
                        }
                    }
                    false
                });

                let owners = self.core.owners.clone();
                let sea = self.core.military.sea.clone();
                let forts = self.core.military.forts.clone();
                for army in armies.values_mut().filter(|x| x.owner == a || x.owner == b) {
                    army.path.clear();
                    army.retreating_to = None;
                    army.move_progress = Fixed64::ZERO;
                    let former_enemy = if army.owner == a { b } else { a };
                    if owners.get(army.location as usize) == Some(&former_enemy.0)
                        && let Some(home) = owners.iter().enumerate().position(|(i, &o)| {
                            let pid = i as u32;
                            o == army.owner.0
                                && !sea.contains(&pid)
                                && forts.get(&pid).is_none_or(|f| f.occupier.is_none())
                        })
                    {
                        army.location = home as u32;
                        army.entered_from = None;
                    }
                }
                self.core.military.invalidate();
            }
            Command::RecruitArmy {
                country_id,
                province_id,
                composition,
            } => {
                let country_id = *country_id;
                let province_id = *province_id;
                if (country_id.0 as usize) >= self.core.country_treasuries.len() {
                    return Err(InvalidCountry);
                }
                if (province_id as usize) >= self.core.owners.len() {
                    return Err(InvalidProvince);
                }
                if self.core.military.sea.contains(&province_id) {
                    return Err(SeaProvince);
                }
                if self.core.owners[province_id as usize] != country_id.0
                    || self.controller(province_id) != Some(country_id)
                {
                    return Err(NotProvinceOwner);
                }

                let mut regiments = Vec::new();
                let mut cost = 0i128;
                for &(kind, count) in composition {
                    if count == 0 {
                        continue;
                    }
                    let rule = self.unit(kind).ok_or(InvalidUnit)?;
                    if rule.cost_treasury < Fixed64::ZERO
                        || rule.monthly_upkeep < Fixed64::ZERO
                        || rule.max_manpower <= Fixed64::ZERO
                        || rule.max_morale <= Fixed64::ZERO
                        || rule.speed <= Fixed64::ZERO
                    {
                        return Err(InvalidUnit);
                    }
                    cost = cost
                        .checked_add(i128::from(rule.cost_treasury.raw()) * i128::from(count))
                        .ok_or(Overflow)?;
                    regiments.extend(std::iter::repeat_n(
                        Regiment {
                            unit_type: kind,
                            manpower: rule.max_manpower,
                            morale: rule.max_morale,
                        },
                        count.into(),
                    ));
                }
                if regiments.is_empty() {
                    return Err(InvalidUnit);
                }
                let cost = Fixed64(i64::try_from(cost).map_err(|_| Overflow)?);
                let next = self
                    .core
                    .military
                    .next_army
                    .checked_add(1)
                    .ok_or(Overflow)?;
                if self.core.country_treasuries[country_id.0 as usize] < cost {
                    return Err(InsufficientFunds);
                }
                if cost.raw() > 0 {
                    self.core
                        .ledger
                        .apply_sink(
                            &mut self.core.country_treasuries,
                            country_id.0 as usize,
                            cost,
                            ReasonCode::ArmyUpkeep,
                        )
                        .map_err(Econ)?;
                }
                self.core.military.armies.insert(
                    ArmyId(self.core.military.next_army),
                    Army {
                        owner: country_id,
                        location: province_id,
                        regiments,
                        path: Vec::new(),
                        move_progress: Fixed64::ZERO,
                        supply_days: Fixed64::from_int(5),
                        in_combat: None,
                        retreating_to: None,
                        entered_from: None,
                    },
                );
                self.core.military.next_army = next;
            }
            Command::MoveArmy { army_id, target } => {
                let target = *target;
                if (target as usize) >= self.graph.province_count() {
                    return Err(InvalidProvince);
                }
                let army = self.core.military.armies.get(army_id).ok_or(InvalidArmy)?;
                if army.in_combat.is_some() || army.retreating_to.is_some() {
                    return Err(ArmyBusy);
                }
                if army.location == target {
                    if army.path.is_empty() && army.move_progress == Fixed64::ZERO {
                        return Ok(CommandOutcome::NoOp);
                    }
                    let army_mut = self
                        .core
                        .military
                        .armies
                        .get_mut(army_id)
                        .ok_or(InvalidArmy)?;
                    army_mut.path.clear();
                    army_mut.move_progress = Fixed64::ZERO;
                    self.command_seq = self.command_seq.wrapping_add(1);
                    return Ok(CommandOutcome::Applied);
                }
                let path = self
                    .route(army.owner, army.location, army.entered_from, target)
                    .ok_or(NoRoute)?;
                let army_mut = self
                    .core
                    .military
                    .armies
                    .get_mut(army_id)
                    .ok_or(InvalidArmy)?;
                army_mut.path = path;
                army_mut.move_progress = Fixed64::ZERO;
            }
            Command::StopArmy { army_id } => {
                let army = self.core.military.armies.get(army_id).ok_or(InvalidArmy)?;
                if army.in_combat.is_some() || army.retreating_to.is_some() {
                    return Err(ArmyBusy);
                }
                if army.path.is_empty() && army.move_progress == Fixed64::ZERO {
                    return Ok(CommandOutcome::NoOp);
                }
                let army_mut = self
                    .core
                    .military
                    .armies
                    .get_mut(army_id)
                    .ok_or(InvalidArmy)?;
                army_mut.path.clear();
                army_mut.move_progress = Fixed64::ZERO;
            }
            _ => return Err(InvalidArmy),
        }
        self.command_seq = self.command_seq.wrapping_add(1);
        Ok(CommandOutcome::Applied)
    }

    /// Дневной военный тик с быстрым выходом в мирное время.
    pub(crate) fn military_day(&mut self) {
        if self.core.military.armies.is_empty() && self.core.military.combats.is_empty() {
            return;
        }
        for id in self
            .core
            .military
            .armies
            .keys()
            .copied()
            .collect::<Vec<_>>()
        {
            let Some(army) = self.core.military.armies.get(&id) else {
                continue;
            };
            if army.in_combat.is_some() || army.retreating_to.is_some() {
                continue;
            }
            let Some(&next) = army.path.first() else {
                continue;
            };
            let allowed = self.legal_step(army.owner, army.entered_from, army.location, next);
            let speed = army
                .regiments
                .iter()
                .filter_map(|r| self.unit(r.unit_type))
                .map(|r| r.speed)
                .min()
                .unwrap_or_default();
            let cost = self.edge_cost(army.location, next);
            if let Some(a) = self.core.military.armies.get_mut(&id) {
                if !allowed || speed <= Fixed64::ZERO {
                    a.path.clear();
                    a.move_progress = Fixed64::ZERO;
                    continue;
                }
                a.move_progress = Fixed64(a.move_progress.raw().saturating_add(speed.raw()));
                if a.move_progress >= cost {
                    a.entered_from = Some(a.location);
                    a.location = next;
                    a.path.remove(0);
                    a.move_progress = Fixed64::ZERO;
                }
            }
        }
        self.supply_day();
        self.combat_day();
        self.siege_day();
    }

    /// Месячное содержание армий через `EconLedger` с быстрым выходом без армий.
    pub(crate) fn military_month(&mut self) {
        if self.core.military.armies.is_empty() {
            return;
        }
        for a in self.core.military.armies.values_mut() {
            let cost = a
                .regiments
                .iter()
                .filter_map(|r| self.core.rules.unit_type_rule(r.unit_type))
                .map(|r| i128::from(r.monthly_upkeep.raw().max(0)))
                .sum::<i128>();
            if cost <= 0 {
                continue;
            }
            let cid = a.owner.0 as usize;
            if let Some(balance) = self.core.country_treasuries.get(cid) {
                let paid = cost.min(i128::from(balance.raw().max(0))) as i64;
                if paid > 0 {
                    let _ = self.core.ledger.apply_sink(
                        &mut self.core.country_treasuries,
                        cid,
                        Fixed64(paid),
                        ReasonCode::ArmyUpkeep,
                    );
                }
                if i128::from(paid) < cost {
                    a.supply_days = Fixed64::ZERO;
                }
            }
        }
    }
}
