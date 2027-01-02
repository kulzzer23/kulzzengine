use crate::*;
use std::collections::BTreeMap;

const DEFAULT_COMBAT_WIDTH: usize = 4;

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[derive(Default)]
struct Formation {
    left: Option<usize>,
    right: Option<usize>,
    center: Vec<usize>,
    second_line: Vec<usize>,
    reserve: Vec<usize>,
}

impl Formation {
    fn frontline(&self) -> impl Iterator<Item = usize> + '_ {
        self.left
            .into_iter()
            .chain(self.center.iter().copied())
            .chain(self.right)
    }

    fn has_active_front(&self) -> bool {
        self.left.is_some() || self.right.is_some() || !self.center.is_empty()
    }
}

impl WorldState {
    fn form(&self, a: &Army) -> Formation {
        let mut f = Formation::default();
        for (i, r) in a.regiments.iter().enumerate() {
            if r.morale <= Fixed64::ZERO || r.manpower <= Fixed64::ZERO {
                continue;
            }
            match self.unit(r.unit_type).map(|u| u.category) {
                Some(UnitCategory::Flank) if f.left.is_none() => f.left = Some(i),
                Some(UnitCategory::Flank) if f.right.is_none() => f.right = Some(i),
                Some(UnitCategory::Frontline) if f.center.len() < DEFAULT_COMBAT_WIDTH => {
                    f.center.push(i);
                }
                Some(UnitCategory::Support) if f.second_line.len() < DEFAULT_COMBAT_WIDTH => {
                    f.second_line.push(i);
                }
                _ => f.reserve.push(i),
            }
        }
        // Ввод резервов в пустые слоты первой линии.
        let mut idx = 0;
        while f.center.len() < DEFAULT_COMBAT_WIDTH && idx < f.reserve.len() {
            let reg_idx = f.reserve[idx];
            let is_support = self
                .unit(a.regiments[reg_idx].unit_type)
                .is_some_and(|u| u.category == UnitCategory::Support);
            if !is_support {
                f.center.push(reg_idx);
                f.reserve.remove(idx);
            } else {
                idx += 1;
            }
        }
        // Крайний случай: если первая линия пуста, вторая линия прикрывает фронт.
        while !f.has_active_front() && !f.second_line.is_empty() {
            f.center.push(f.second_line.remove(0));
        }
        while !f.has_active_front() && !f.reserve.is_empty() {
            f.center.push(f.reserve.remove(0));
        }
        f
    }

    fn pick_tactic(&self, phase: CombatPhase, roll: u64) -> Option<&TacticRule> {
        let mut candidates: Vec<&TacticRule> = self
            .rules
            .tactics
            .iter()
            .filter(|t| t.phase == phase)
            .collect();
        if candidates.is_empty() {
            return None;
        }
        candidates.sort_by_key(|t| t.id);
        let idx = (roll as usize) % candidates.len();
        Some(candidates[idx])
    }

    fn strike(
        &self,
        a: &Army,
        f: &Formation,
        phase: CombatPhase,
        roll: u64,
    ) -> (i128, i128, i128, Option<TacticId>) {
        let mut atk = 0i128;
        let mut morale = 0i128;
        let mut def = 0i128;

        for i in f.frontline() {
            let r = &a.regiments[i];
            if let Some(u) = self.unit(r.unit_type) {
                let ratio =
                    i128::from(r.manpower.raw()) * 10_000 / i128::from(u.max_manpower.raw().max(1));
                atk += i128::from(u.attack.raw().max(0)) * ratio / 10_000;
                morale += i128::from(u.morale_damage.raw().max(0)) * ratio / 10_000;
                def += i128::from(u.defense.raw().max(0)) * ratio / 10_000;
            }
        }
        // Вторая линия (Support) ведёт огонь с 50% эффективностью.
        for &i in &f.second_line {
            let r = &a.regiments[i];
            if let Some(u) = self.unit(r.unit_type) {
                let ratio =
                    i128::from(r.manpower.raw()) * 10_000 / i128::from(u.max_manpower.raw().max(1));
                atk += i128::from(u.attack.raw().max(0)) * ratio / 20_000;
                morale += i128::from(u.morale_damage.raw().max(0)) * ratio / 20_000;
            }
        }

        // Вариация броска [0.8500 ..= 1.1500] через splitmix64.
        let variance = 8_500 + i128::from(roll % 3_001);
        atk = atk.saturating_mul(variance) / 10_000;
        morale = morale.saturating_mul(variance) / 10_000;

        let tactic = self.pick_tactic(phase, roll);
        let scale = |v: i128, m: Fixed64| v.saturating_mul(i128::from(m.raw().max(0))) / 10_000;
        if let Some(t) = tactic {
            (
                scale(atk, t.damage),
                scale(morale, t.morale),
                scale(def, t.defense),
                Some(t.id),
            )
        } else {
            (atk, morale, def, None)
        }
    }

    fn retreat(&mut self, loser: ArmyId) {
        let Some(a) = self.core.military.armies.get(&loser) else {
            return;
        };
        let owner = a.owner;
        let loc = a.location;
        let has_men = a.regiments.iter().any(|r| r.manpower > Fixed64::ZERO);
        let dest = self
            .graph
            .neighbors_of(loc)
            .iter()
            .copied()
            .filter(|&p| {
                self.controller(p) == Some(owner)
                    && !self.core.military.sea.contains(&p)
                    && !self
                        .military
                        .armies
                        .values()
                        .any(|e| e.location == p && self.core.military.at_war(owner, e.owner))
            })
            .min();
        if let Some(p) = dest
            && has_men
        {
            if let Some(a_mut) = self.core.military.armies.get_mut(&loser) {
                a_mut.location = p;
                a_mut.path.clear();
                a_mut.move_progress = Fixed64::ZERO;
                a_mut.entered_from = None;
                a_mut.in_combat = None;
                a_mut.retreating_to = Some(p);
            }
        } else {
            self.core
                .signal_queue
                .push(crate::sdk::GameSignal::ArmyDisbanded {
                    army_id: loser,
                    owner,
                    home_prov: loc,
                });
            self.core.military.armies.remove(&loser);
        }
    }

    /// Дневной тик боёв, восстановления морали и отступлений.
    pub(crate) fn combat_day(&mut self) {
        // 1. Восстановление морали вне боя и сброс флага отступления.
        let rules = self.core.rules.clone();
        for a in self.core.military.armies.values_mut() {
            let was_retreating = a.retreating_to.take().is_some();
            if !was_retreating && a.in_combat.is_none() && a.supply_days > Fixed64::ZERO {
                for r in &mut a.regiments {
                    if r.manpower > Fixed64::ZERO
                        && let Some(rule) = rules.unit_type_rule(r.unit_type)
                    {
                        r.morale = Fixed64(
                            r.morale
                                .raw()
                                .saturating_add(2_500)
                                .min(rule.max_morale.raw()),
                        );
                    }
                }
            }
        }

        // 2. Автозапуск боёв при встрече враждебных армий в одной провинции.
        let mut places = BTreeMap::<ProvinceId, Vec<ArmyId>>::new();
        for (&id, a) in &self.core.military.armies {
            if a.in_combat.is_none()
                && a.retreating_to.is_none()
                && a.regiments
                    .iter()
                    .any(|r| r.manpower > Fixed64::ZERO && r.morale > Fixed64::ZERO)
            {
                places.entry(a.location).or_default().push(id);
            }
        }

        for (&loc, group) in &places {
            for (i, &id) in group.iter().enumerate() {
                let Some(a) = self.core.military.armies.get(&id) else {
                    continue;
                };
                if a.in_combat.is_some() {
                    continue;
                }
                let a_owner = a.owner;
                if let Some(&enemy) = group[i + 1..].iter().find(|other| {
                    self.core.military.armies.get(other).is_some_and(|b| {
                        b.in_combat.is_none() && self.core.military.at_war(a_owner, b.owner)
                    })
                }) {
                    let cid = CombatId(self.core.military.next_combat);
                    let Some(next) = self.core.military.next_combat.checked_add(1) else {
                        continue;
                    };
                    self.core.military.next_combat = next;
                    self.core.military.combats.insert(
                        cid,
                        Combat {
                            province_id: loc,
                            attacker: id,
                            defender: enemy,
                            phase: CombatPhase::Skirmish,
                            attacker_tactic: None,
                            defender_tactic: None,
                        },
                    );
                    for k in [id, enemy] {
                        if let Some(arm) = self.core.military.armies.get_mut(&k) {
                            arm.in_combat = Some(cid);
                            arm.path.clear();
                            arm.move_progress = Fixed64::ZERO;
                        }
                    }
                }
            }
        }

        // 3. Ежедневный расчёт активных боёв.
        for cid in self
            .core
            .military
            .combats
            .keys()
            .copied()
            .collect::<Vec<_>>()
        {
            let Some(fight) = self.core.military.combats.get(&cid).cloned() else {
                continue;
            };
            let ids = [fight.attacker, fight.defender];
            let Some(a0) = self.core.military.armies.get(&ids[0]) else {
                self.core.military.combats.remove(&cid);
                continue;
            };
            let Some(a1) = self.core.military.armies.get(&ids[1]) else {
                self.core.military.combats.remove(&cid);
                continue;
            };

            let phase = fight.phase;
            let base_seed =
                self.core.military.combat_seed ^ self.core.day ^ (u64::from(cid.0) << 32);
            let roll0 = splitmix64(base_seed);
            let roll1 = splitmix64(base_seed ^ 0xA5A5_5A5A_1234_5678);

            let lines = [self.form(a0), self.form(a1)];
            let stats = [
                self.strike(a0, &lines[0], phase, roll0),
                self.strike(a1, &lines[1], phase, roll1),
            ];

            for j in 0..2 {
                let hits = lines[j].frontline().count().max(1) as i128;
                let loss = (stats[1 - j].0.saturating_mul(10_000) / (10_000 + stats[j].2) / hits)
                    .clamp(1, i64::MAX as i128) as i64;
                let shock = (stats[1 - j].1 / hits).clamp(1, i64::MAX as i128) as i64;
                if let Some(a) = self.core.military.armies.get_mut(&ids[j]) {
                    for idx in lines[j].frontline() {
                        let r = &mut a.regiments[idx];
                        r.manpower = Fixed64(r.manpower.raw().saturating_sub(loss).max(0));
                        r.morale = Fixed64(r.morale.raw().saturating_sub(shock).max(0));
                    }
                }
            }

            let broken = [
                self.core
                    .military
                    .armies
                    .get(&ids[0])
                    .is_none_or(|a| !self.form(a).has_active_front()),
                self.core
                    .military
                    .armies
                    .get(&ids[1])
                    .is_none_or(|a| !self.form(a).has_active_front()),
            ];

            if broken[0] || broken[1] {
                self.core.military.combats.remove(&cid);
                let winner_idx = if broken[0] { 1 } else { 0 };
                let loser_idx = 1 - winner_idx;
                if let (Some(winner), Some(loser)) = (
                    self.core.military.armies.get(&ids[winner_idx]),
                    self.core.military.armies.get(&ids[loser_idx]),
                ) {
                    self.core
                        .signal_queue
                        .push(crate::sdk::GameSignal::BattleFinished {
                            prov: fight.province_id,
                            winner: winner.owner,
                            loser: loser.owner,
                        });
                }
                for j in 0..2 {
                    if broken[j] {
                        self.retreat(ids[j]);
                    } else if let Some(a) = self.core.military.armies.get_mut(&ids[j]) {
                        a.in_combat = None;
                    }
                }
            } else if let Some(c) = self.core.military.combats.get_mut(&cid) {
                c.attacker_tactic = stats[0].3;
                c.defender_tactic = stats[1].3;
                c.phase = match phase {
                    CombatPhase::Skirmish => CombatPhase::Shock,
                    CombatPhase::Shock => CombatPhase::Pursuit,
                    CombatPhase::Pursuit => CombatPhase::Skirmish,
                };
            }
        }
    }

    /// Дневной расчёт осад и захвата провинций.
    pub(crate) fn siege_day(&mut self) {
        if self.core.military.armies.is_empty() {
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
            let Some(a) = self.core.military.armies.get(&id) else {
                continue;
            };
            let p = a.location;
            let owner = a.owner;
            if a.in_combat.is_some()
                || a.retreating_to.is_some()
                || !self
                    .controller(p)
                    .is_some_and(|c| self.core.military.at_war(owner, c))
            {
                continue;
            }
            let power = a
                .regiments
                .iter()
                .filter(|r| r.manpower > Fixed64::ZERO)
                .filter_map(|r| self.unit(r.unit_type))
                .map(|u| i128::from(u.siege_power.raw().max(0)))
                .sum::<i128>();

            let new_occupier =
                (self.core.owners.get(p as usize) != Some(&owner.0)).then_some(owner);
            let prior_controller = self.controller(p);
            if let Some(f) = self.core.military.forts.get_mut(&p) {
                if f.fort_level > 0 {
                    let damage =
                        (power / i128::from(f.fort_level)).min(i128::from(i64::MAX)) as i64;
                    f.wall_integrity =
                        Fixed64(f.wall_integrity.raw().saturating_sub(damage).max(0));
                    f.fort_supply = Fixed64(f.fort_supply.raw().saturating_sub(10_000).max(0));
                    if f.wall_integrity == Fixed64::ZERO || f.fort_supply == Fixed64::ZERO {
                        let from = prior_controller.unwrap_or(owner);
                        f.occupier = new_occupier;
                        if from != owner {
                            self.core
                                .signal_queue
                                .push(crate::sdk::GameSignal::ProvinceCaptured {
                                    prov: p,
                                    by: owner,
                                    from,
                                });
                        }
                        self.core.military.invalidate();
                    }
                } else {
                    if new_occupier.is_none() {
                        self.core.military.forts.remove(&p);
                    } else {
                        let from = prior_controller.unwrap_or(owner);
                        f.occupier = new_occupier;
                        if from != owner {
                            self.core
                                .signal_queue
                                .push(crate::sdk::GameSignal::ProvinceCaptured {
                                    prov: p,
                                    by: owner,
                                    from,
                                });
                        }
                    }
                    self.core.military.invalidate();
                }
            } else if let Some(occ) = new_occupier {
                let from = prior_controller.unwrap_or(occ);
                self.core.military.forts.insert(
                    p,
                    Fort {
                        fort_level: 0,
                        wall_integrity: Fixed64::ZERO,
                        fort_supply: Fixed64::ZERO,
                        garrison: Fixed64::ZERO,
                        occupier: Some(occ),
                    },
                );
                if from != occ {
                    self.core
                        .signal_queue
                        .push(crate::sdk::GameSignal::ProvinceCaptured {
                            prov: p,
                            by: occ,
                            from,
                        });
                }
                self.core.military.invalidate();
            }
        }
    }
}
