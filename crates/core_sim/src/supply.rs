use crate::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

impl WorldState {
    /// Лимит снабжения провинции с учётом контроля, форта и модификатора местности.
    pub fn supply_limit(&self, p: ProvinceId, c: CountryId) -> Fixed64 {
        let friendly = self.controller(p) == Some(c);
        let base = Fixed64::from_int(if friendly { 12 } else { 6 });
        let fort = if friendly {
            self.military
                .forts
                .get(&p)
                .map_or(0, |f| i64::from(f.fort_level))
        } else {
            0
        };
        Fixed64(
            base.raw()
                .saturating_add(Fixed64::from_int(fort).raw())
                .saturating_add(
                    self.military
                        .terrain_supply
                        .get(&p)
                        .copied()
                        .unwrap_or_default()
                        .raw(),
                )
                .max(0),
        )
    }

    /// Мульти-источниковый Flow-Field снабжения от дружественных узлов и своих неоккупированных провинций.
    fn supply_field(&self, c: CountryId) -> BTreeSet<ProvinceId> {
        let mut seen = BTreeSet::new();
        let mut queue = VecDeque::new();
        for (i, &owner) in self.owners.iter().enumerate() {
            let p = i as ProvinceId;
            if !self.military.sea.contains(&p)
                && self.controller(p) == Some(c)
                && (owner == c.0
                    || self
                        .military
                        .forts
                        .get(&p)
                        .is_some_and(|f| f.fort_level > 0))
            {
                queue.push_back((p, 0u8));
                seen.insert(p);
            }
        }
        while let Some((p, d)) = queue.pop_front() {
            if d >= 3 {
                continue;
            }
            for &n in self.graph.neighbors_of(p) {
                if self.passable(c, n) && seen.insert(n) {
                    queue.push_back((n, d + 1));
                }
            }
        }
        seen
    }

    /// Дневной расчёт снабжения и истощения армий.
    pub(crate) fn supply_day(&mut self) {
        if self.military.armies.is_empty() {
            return;
        }
        let mut loads = BTreeMap::<ProvinceId, i128>::new();
        let mut fields = BTreeMap::<CountryId, BTreeSet<ProvinceId>>::new();
        for army in self.military.armies.values() {
            fields
                .entry(army.owner)
                .or_insert_with(|| self.supply_field(army.owner));
            let army_load: i128 = army
                .regiments
                .iter()
                .filter_map(|r| self.unit(r.unit_type))
                .map(|r| i128::from(r.supply_weight.raw().max(0)))
                .sum();
            *loads.entry(army.location).or_default() += army_load;
        }

        let mut dead_armies = Vec::new();
        for id in self.military.armies.keys().copied().collect::<Vec<_>>() {
            let Some(a) = self.military.armies.get(&id) else {
                continue;
            };
            let fed = fields
                .get(&a.owner)
                .is_some_and(|f| f.contains(&a.location))
                && loads.get(&a.location).copied().unwrap_or(0)
                    <= i128::from(self.supply_limit(a.location, a.owner).raw());
            let in_combat = a.in_combat.is_some();

            if let Some(a_mut) = self.military.armies.get_mut(&id) {
                let delta = if fed { Fixed64::SCALE } else { -Fixed64::SCALE };
                a_mut.supply_days = Fixed64(
                    a_mut
                        .supply_days
                        .raw()
                        .saturating_add(delta)
                        .clamp(0, 5 * Fixed64::SCALE),
                );
                if a_mut.supply_days == Fixed64::ZERO {
                    for r in &mut a_mut.regiments {
                        let loss = 1.max(r.manpower.raw() / 100);
                        r.manpower = Fixed64(r.manpower.raw().saturating_sub(loss).max(0));
                        r.morale = Fixed64(r.morale.raw().saturating_sub(1_000).max(0));
                    }
                    if !in_combat && !a_mut.regiments.iter().any(|r| r.manpower > Fixed64::ZERO) {
                        dead_armies.push(id);
                    }
                }
            }
        }
        for id in dead_armies {
            self.military.armies.remove(&id);
        }
    }
}
