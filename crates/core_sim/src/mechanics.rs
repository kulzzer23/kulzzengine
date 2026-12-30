use crate::{Fixed64, GaugeThresholdRule, MechanicId, MechanicKindRule, ModifierBundle, ModifierId, SimRules};
use serde::{Deserialize, Serialize};

/// Состояние одной шкалы `Gauge` для конкретной державы.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct GaugeState {
    pub country_id: u16,
    pub mechanic_id: MechanicId,
    pub value: Fixed64,
    pub active_threshold: Option<u16>,
}

/// Активный кулдаун действия/указа механики.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct ActionCooldown {
    pub country_id: u16,
    pub mechanic_id: MechanicId,
    pub action_idx: u16,
    pub days_remaining: i32,
}

/// Временный модификатор, наложенный на державу.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct ActiveModifier {
    pub country_id: u16,
    pub modifier_id: ModifierId,
    pub days_remaining: i32,
}

/// Детерминированное рантайм-хранилище механик, кулдаунов, временных модификаторов и запасов товаров.
#[derive(Clone, Eq, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ActiveMechanics {
    /// Отсортировано по `(country_id, mechanic_id)`.
    pub gauges: Vec<GaugeState>,
    /// Отсортировано по `(country_id, mechanic_id, action_idx)`.
    pub cooldowns: Vec<ActionCooldown>,
    /// Отсортировано по `(country_id, modifier_id)`.
    pub timed_modifiers: Vec<ActiveModifier>,
    /// Кэш суммарных модификаторов на страну (длина `country_count`).
    pub country_modifiers: Vec<ModifierBundle>,
    /// Плоская матрица запасов товаров `country_count * good_count` (row-major).
    pub country_goods: Vec<Fixed64>,
    pub good_count: usize,
}

impl ActiveMechanics {
    /// Инициализирует `ActiveMechanics` из `SimRules` для `country_count` держав.
    pub fn from_rules(country_count: usize, rules: &SimRules) -> Self {
        let mut gauges = Vec::new();
        for cid in 0..country_count {
            let country_id = cid as u16;
            for mech in &rules.mechanics {
                if !mech.is_enabled_for(country_id) {
                    continue;
                }
                if let MechanicKindRule::Gauge {
                    min,
                    max,
                    initial,
                    thresholds,
                    ..
                } = &mech.kind
                {
                    let lo = min.raw();
                    let hi = max.raw().max(lo);
                    let value = Fixed64::from_raw(initial.raw().clamp(lo, hi));
                    let active_threshold = find_threshold_idx(thresholds, value);
                    gauges.push(GaugeState {
                        country_id,
                        mechanic_id: mech.id,
                        value,
                        active_threshold,
                    });
                }
            }
        }
        gauges.sort_by_key(|g| (g.country_id, g.mechanic_id));

        let good_count = rules.goods.len();
        let country_goods = vec![Fixed64::ZERO; country_count.saturating_mul(good_count)];
        let country_modifiers = vec![ModifierBundle::default(); country_count];

        let mut out = Self {
            gauges,
            cooldowns: Vec::new(),
            timed_modifiers: Vec::new(),
            country_modifiers,
            country_goods,
            good_count,
        };
        out.recompute_modifiers(rules, &[]);
        out
    }

    /// Возвращает текущий запас товара у страны.
    #[inline]
    pub fn good_amount(&self, country_id: usize, good_idx: usize) -> Fixed64 {
        if good_idx >= self.good_count {
            return Fixed64::ZERO;
        }
        let idx = country_id.saturating_mul(self.good_count).saturating_add(good_idx);
        self.country_goods.get(idx).copied().unwrap_or(Fixed64::ZERO)
    }

    /// Изменяемый доступ к ячейке запаса товара.
    #[inline]
    pub fn good_slot_mut(&mut self, country_id: usize, good_idx: usize) -> Option<&mut Fixed64> {
        if good_idx >= self.good_count {
            return None;
        }
        let idx = country_id.checked_mul(self.good_count)?.checked_add(good_idx)?;
        self.country_goods.get_mut(idx)
    }

    /// Находит индекс `GaugeState` в `self.gauges`.
    #[inline]
    pub fn gauge_index(&self, country_id: u16, mechanic_id: MechanicId) -> Option<usize> {
        self.gauges
            .binary_search_by_key(&(country_id, mechanic_id), |g| {
                (g.country_id, g.mechanic_id)
            })
            .ok()
    }

    /// Возвращает оставшиеся дни кулдауна действия (0 если готово).
    #[inline]
    pub fn cooldown_remaining(&self, country_id: u16, mechanic_id: MechanicId, action_idx: u16) -> i32 {
        match self.cooldowns.binary_search_by_key(
            &(country_id, mechanic_id, action_idx),
            |c| (c.country_id, c.mechanic_id, c.action_idx),
        ) {
            Ok(idx) => self.cooldowns[idx].days_remaining,
            Err(_) => 0,
        }
    }

    /// Устанавливает или обновляет кулдаун действия (сохраняет сортировку).
    pub fn set_cooldown(
        &mut self,
        country_id: u16,
        mechanic_id: MechanicId,
        action_idx: u16,
        days: i32,
    ) {
        if days <= 0 {
            return;
        }
        match self.cooldowns.binary_search_by_key(
            &(country_id, mechanic_id, action_idx),
            |c| (c.country_id, c.mechanic_id, c.action_idx),
        ) {
            Ok(idx) => {
                self.cooldowns[idx].days_remaining = days;
            }
            Err(idx) => {
                self.cooldowns.insert(
                    idx,
                    ActionCooldown {
                        country_id,
                        mechanic_id,
                        action_idx,
                        days_remaining: days,
                    },
                );
            }
        }
    }

    /// Добавляет или продлевает временный модификатор (`days_remaining = max(old, new)`).
    pub fn upsert_timed_modifier(
        &mut self,
        country_id: u16,
        modifier_id: ModifierId,
        duration_days: i32,
    ) {
        if duration_days <= 0 {
            return;
        }
        match self
            .timed_modifiers
            .binary_search_by_key(&(country_id, modifier_id), |m| {
                (m.country_id, m.modifier_id)
            }) {
            Ok(idx) => {
                let prev = self.timed_modifiers[idx].days_remaining;
                self.timed_modifiers[idx].days_remaining = prev.max(duration_days);
            }
            Err(idx) => {
                self.timed_modifiers.insert(
                    idx,
                    ActiveModifier {
                        country_id,
                        modifier_id,
                        days_remaining: duration_days,
                    },
                );
            }
        }
    }

    /// Детерминированно пересчитывает `country_modifiers` из порогов `Gauge`,
    /// временных модификаторов и флагов `modifier_when_happy` типов Попов.
    ///
    /// `happy_pop_flags` — плоская матрица `country_count * rules.pop_types.len()` (row-major).
    pub fn recompute_modifiers(&mut self, rules: &SimRules, happy_pop_flags: &[bool]) {
        let country_count = self.country_modifiers.len();
        for bundle in &mut self.country_modifiers {
            *bundle = ModifierBundle::default();
        }

        // (a) Активные пороги шкал Gauge.
        for g in &self.gauges {
            let cid = g.country_id as usize;
            let Some(bundle) = self.country_modifiers.get_mut(cid) else {
                continue;
            };
            let Some(t_idx) = g.active_threshold else {
                continue;
            };
            let Some(mech) = rules.mechanic_rule(g.mechanic_id) else {
                continue;
            };
            if let MechanicKindRule::Gauge { thresholds, .. } = &mech.kind
                && let Some(threshold) = thresholds.get(t_idx as usize)
                && let Some(mod_id) = threshold.modifier
                && let Some(mod_rule) = rules.modifier_rule(mod_id)
            {
                bundle.add_assign(mod_rule.bundle);
            }
        }

        // (b) Временные модификаторы.
        for m in &self.timed_modifiers {
            let cid = m.country_id as usize;
            let Some(bundle) = self.country_modifiers.get_mut(cid) else {
                continue;
            };
            if let Some(mod_rule) = rules.modifier_rule(m.modifier_id) {
                bundle.add_assign(mod_rule.bundle);
            }
        }

        // (c) Модификаторы от довольных типов Попов (`avg_happiness >= 0.7000`).
        let pop_type_count = rules.pop_types.len();
        if pop_type_count > 0 && happy_pop_flags.len() >= country_count.saturating_mul(pop_type_count)
        {
            for (cid, bundle) in self
                .country_modifiers
                .iter_mut()
                .enumerate()
                .take(country_count)
            {
                let row_start = cid * pop_type_count;
                for (pt_idx, pt_rule) in rules.pop_types.iter().enumerate() {
                    if happy_pop_flags[row_start + pt_idx]
                        && let Some(mod_id) = pt_rule.modifier_when_happy
                        && let Some(mod_rule) = rules.modifier_rule(mod_id)
                    {
                        bundle.add_assign(mod_rule.bundle);
                    }
                }
            }
        }
    }

    /// Ежедневный тик: уменьшает оставшиеся дни кулдаунов и временных модификаторов.
    pub fn tick_day(&mut self) {
        for c in &mut self.cooldowns {
            c.days_remaining = c.days_remaining.saturating_sub(1);
        }
        self.cooldowns.retain(|c| c.days_remaining > 0);

        for m in &mut self.timed_modifiers {
            m.days_remaining = m.days_remaining.saturating_sub(1);
        }
        self.timed_modifiers.retain(|m| m.days_remaining > 0);
    }

    /// Ежемесячный тик всех шкал `Gauge`: `monthly_drift + stability_drift`, кламп `[min, max]` и пороги.
    pub fn tick_month_gauges(&mut self, rules: &SimRules) {
        for g in &mut self.gauges {
            let Some(mech) = rules.mechanic_rule(g.mechanic_id) else {
                continue;
            };
            if let MechanicKindRule::Gauge {
                min,
                max,
                monthly_drift,
                thresholds,
                ..
            } = &mech.kind
            {
                let stability_drift = self
                    .country_modifiers
                    .get(g.country_id as usize)
                    .map(|b| b.stability_drift)
                    .unwrap_or(Fixed64::ZERO);
                let lo = min.raw() as i128;
                let hi = (max.raw() as i128).max(lo);
                let next_wide = (g.value.raw() as i128)
                    + (monthly_drift.raw() as i128)
                    + (stability_drift.raw() as i128);
                g.value = Fixed64::from_raw(next_wide.clamp(lo, hi) as i64);
                g.active_threshold = find_threshold_idx(thresholds, g.value);
            }
        }
    }

    /// Вычисляет индекс активного порога (первый порог, включающий `value`).
    #[inline]
    pub fn find_threshold(thresholds: &[GaugeThresholdRule], value: Fixed64) -> Option<u16> {
        find_threshold_idx(thresholds, value)
    }
}

#[inline]
fn find_threshold_idx(thresholds: &[GaugeThresholdRule], value: Fixed64) -> Option<u16> {
    for (idx, t) in thresholds.iter().enumerate() {
        if value.raw() >= t.min.raw() && value.raw() <= t.max.raw() {
            return Some(idx as u16);
        }
    }
    None
}
