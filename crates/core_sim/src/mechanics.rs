use crate::{
    EventId, Fixed64, GaugeThresholdRule, MechanicId, MechanicKindRule, ModifierBundle, ModifierId,
    SimRules, SituationPhaseRule, VarKeyId,
};
use serde::{Deserialize, Serialize};

/// Состояние одной шкалы `Gauge` для конкретной державы.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct GaugeState {
    pub country_id: u16,
    pub mechanic_id: MechanicId,
    pub value: Fixed64,
    pub active_threshold: Option<u16>,
}

/// Состояние накопленного спецресурса `Pool`.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct PoolState {
    pub country_id: u16,
    pub mechanic_id: MechanicId,
    pub value: Fixed64,
}

/// Состояние одного места совета `Council`.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct CouncilSeatState {
    pub country_id: u16,
    pub mechanic_id: MechanicId,
    pub seat_idx: u16,
    pub influence: Fixed64,
    pub loyalty: Fixed64,
}

/// Состояние многофазного кризиса `Situation`.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct SituationState {
    pub country_id: u16,
    pub mechanic_id: MechanicId,
    pub value: Fixed64,
    pub active_phase_idx: Option<u16>,
    pub active: bool,
}

/// Значение динамической переменной в country-скоупе.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct CountryVarState {
    pub country_id: u16,
    pub var_id: VarKeyId,
    pub value: Fixed64,
}

/// Значение динамической переменной в province-скоупе.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct ProvinceVarState {
    pub province_id: u32,
    pub var_id: VarKeyId,
    pub value: Fixed64,
}

/// Событие, ожидающее решения игрока/бота в очереди державы.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct PendingEvent {
    pub country_id: u16,
    pub event_id: EventId,
    pub triggered_day: u64,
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
    /// Отсортировано по `(country_id, mechanic_id)`.
    pub pools: Vec<PoolState>,
    /// Отсортировано по `(country_id, mechanic_id, seat_idx)`.
    pub council_seats: Vec<CouncilSeatState>,
    /// Отсортировано по `(country_id, mechanic_id)`.
    pub situations: Vec<SituationState>,
    /// Отсортировано по `(country_id, var_id)`.
    pub country_vars: Vec<CountryVarState>,
    /// Отсортировано по `(province_id, var_id)`.
    pub province_vars: Vec<ProvinceVarState>,
    /// Отсортировано по `(country_id, event_id, triggered_day)`.
    pub pending_events: Vec<PendingEvent>,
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
        let mut pools = Vec::new();
        let mut council_seats = Vec::new();
        let mut situations = Vec::new();
        let mut country_vars = Vec::new();

        for cid in 0..country_count {
            let country_id = cid as u16;
            for mech in &rules.mechanics {
                if !mech.is_enabled_for(country_id) {
                    continue;
                }
                match &mech.kind {
                    MechanicKindRule::Gauge {
                        min,
                        max,
                        initial,
                        thresholds,
                        ..
                    } => {
                        let value = clamp_to_range(*initial, *min, *max);
                        let active_threshold = find_threshold_idx(thresholds, value);
                        gauges.push(GaugeState {
                            country_id,
                            mechanic_id: mech.id,
                            value,
                            active_threshold,
                        });
                    }
                    MechanicKindRule::Pool {
                        min,
                        max,
                        initial,
                        ..
                    } => {
                        pools.push(PoolState {
                            country_id,
                            mechanic_id: mech.id,
                            value: clamp_to_range(*initial, *min, *max),
                        });
                    }
                    MechanicKindRule::Council {
                        seats,
                        ..
                    } => {
                        for (seat_idx, seat) in seats.iter().enumerate() {
                            council_seats.push(CouncilSeatState {
                                country_id,
                                mechanic_id: mech.id,
                                seat_idx: seat_idx as u16,
                                influence: seat.initial_influence,
                                loyalty: seat.initial_loyalty,
                            });
                        }
                    }
                    MechanicKindRule::Situation {
                        min,
                        max,
                        initial,
                        phases,
                        ..
                    } => {
                        let value = clamp_to_range(*initial, *min, *max);
                        let active_phase_idx = find_phase_idx(phases, value);
                        situations.push(SituationState {
                            country_id,
                            mechanic_id: mech.id,
                            value,
                            active_phase_idx,
                            active: true,
                        });
                    }
                    MechanicKindRule::ButtonSet { .. } => {}
                }
            }
            for var in &rules.dynamic_vars {
                country_vars.push(CountryVarState {
                    country_id,
                    var_id: var.id,
                    value: var.default_value,
                });
            }
        }

        gauges.sort_by_key(|g| (g.country_id, g.mechanic_id));
        pools.sort_by_key(|p| (p.country_id, p.mechanic_id));
        council_seats.sort_by_key(|s| (s.country_id, s.mechanic_id, s.seat_idx));
        situations.sort_by_key(|s| (s.country_id, s.mechanic_id));
        country_vars.sort_by_key(|v| (v.country_id, v.var_id));

        let good_count = rules.goods.len();
        let country_goods = vec![Fixed64::ZERO; country_count.saturating_mul(good_count)];
        let country_modifiers = vec![ModifierBundle::default(); country_count];

        let mut out = Self {
            gauges,
            pools,
            council_seats,
            situations,
            country_vars,
            province_vars: Vec::new(),
            pending_events: Vec::new(),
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

    /// Находит индекс `PoolState` в `self.pools`.
    #[inline]
    pub fn pool_index(&self, country_id: u16, mechanic_id: MechanicId) -> Option<usize> {
        self.pools
            .binary_search_by_key(&(country_id, mechanic_id), |p| {
                (p.country_id, p.mechanic_id)
            })
            .ok()
    }

    /// Значение `Pool` для державы (если механика активна).
    #[inline]
    pub fn pool_value(&self, country_id: u16, mechanic_id: MechanicId) -> Option<Fixed64> {
        self.pool_index(country_id, mechanic_id)
            .and_then(|idx| self.pools.get(idx))
            .map(|p| p.value)
    }

    /// Находит индекс `SituationState` в `self.situations`.
    #[inline]
    pub fn situation_index(&self, country_id: u16, mechanic_id: MechanicId) -> Option<usize> {
        self.situations
            .binary_search_by_key(&(country_id, mechanic_id), |s| {
                (s.country_id, s.mechanic_id)
            })
            .ok()
    }

    /// Находит индекс места совета в `self.council_seats`.
    #[inline]
    pub fn council_seat_index(
        &self,
        country_id: u16,
        mechanic_id: MechanicId,
        seat_idx: u16,
    ) -> Option<usize> {
        self.council_seats
            .binary_search_by_key(&(country_id, mechanic_id, seat_idx), |s| {
                (s.country_id, s.mechanic_id, s.seat_idx)
            })
            .ok()
    }

    /// Находит индекс country-переменной.
    #[inline]
    pub fn country_var_index(&self, country_id: u16, var_id: VarKeyId) -> Option<usize> {
        self.country_vars
            .binary_search_by_key(&(country_id, var_id), |v| (v.country_id, v.var_id))
            .ok()
    }

    /// Значение country-переменной (`0`, если переменная ещё не инициализирована).
    #[inline]
    pub fn country_var_value(&self, country_id: u16, var_id: VarKeyId) -> Fixed64 {
        self.country_var_index(country_id, var_id)
            .and_then(|idx| self.country_vars.get(idx))
            .map(|v| v.value)
            .unwrap_or(Fixed64::ZERO)
    }

    /// Устанавливает значение country-переменной, сохраняя детерминированную сортировку.
    pub fn set_country_var(&mut self, country_id: u16, var_id: VarKeyId, value: Fixed64) {
        match self
            .country_vars
            .binary_search_by_key(&(country_id, var_id), |v| (v.country_id, v.var_id))
        {
            Ok(idx) => {
                self.country_vars[idx].value = value;
            }
            Err(idx) => {
                self.country_vars.insert(
                    idx,
                    CountryVarState {
                        country_id,
                        var_id,
                        value,
                    },
                );
            }
        }
    }

    /// Прибавляет `delta` к country-переменной с насыщением в `i64` через `i128`.
    pub fn add_country_var(&mut self, country_id: u16, var_id: VarKeyId, delta: Fixed64) {
        let current = self.country_var_value(country_id, var_id);
        let next = Fixed64::from_raw(
            (current.raw() as i128 + delta.raw() as i128)
                .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        );
        self.set_country_var(country_id, var_id, next);
    }

    /// Находит индекс province-переменной.
    #[inline]
    pub fn province_var_index(&self, province_id: u32, var_id: VarKeyId) -> Option<usize> {
        self.province_vars
            .binary_search_by_key(&(province_id, var_id), |v| (v.province_id, v.var_id))
            .ok()
    }

    /// Значение province-переменной (`0`, если переменная ещё не инициализирована).
    #[inline]
    pub fn province_var_value(&self, province_id: u32, var_id: VarKeyId) -> Fixed64 {
        self.province_var_index(province_id, var_id)
            .and_then(|idx| self.province_vars.get(idx))
            .map(|v| v.value)
            .unwrap_or(Fixed64::ZERO)
    }

    /// Устанавливает значение province-переменной.
    pub fn set_province_var(&mut self, province_id: u32, var_id: VarKeyId, value: Fixed64) {
        match self
            .province_vars
            .binary_search_by_key(&(province_id, var_id), |v| (v.province_id, v.var_id))
        {
            Ok(idx) => {
                self.province_vars[idx].value = value;
            }
            Err(idx) => {
                self.province_vars.insert(
                    idx,
                    ProvinceVarState {
                        province_id,
                        var_id,
                        value,
                    },
                );
            }
        }
    }

    /// Прибавляет `delta` к province-переменной с насыщением в `i64` через `i128`.
    pub fn add_province_var(&mut self, province_id: u32, var_id: VarKeyId, delta: Fixed64) {
        let current = self.province_var_value(province_id, var_id);
        let next = Fixed64::from_raw(
            (current.raw() as i128 + delta.raw() as i128)
                .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        );
        self.set_province_var(province_id, var_id, next);
    }

    /// Находит индекс ожидающего события по `(country_id, event_id)`.
    #[inline]
    pub fn pending_event_index(&self, country_id: u16, event_id: EventId) -> Option<usize> {
        self.pending_events
            .binary_search_by_key(&(country_id, event_id), |p| {
                (p.country_id, p.event_id)
            })
            .ok()
    }

    /// Ставит событие в очередь державы; повторное ожидающее событие не дублируется.
    pub fn enqueue_event(&mut self, country_id: u16, event_id: EventId, day: u64) -> bool {
        match self
            .pending_events
            .binary_search_by_key(&(country_id, event_id), |p| (p.country_id, p.event_id))
        {
            Ok(_) => false,
            Err(idx) => {
                self.pending_events.insert(
                    idx,
                    PendingEvent {
                        country_id,
                        event_id,
                        triggered_day: day,
                    },
                );
                true
            }
        }
    }

    /// Удаляет ожидающее событие державы из очереди.
    pub fn remove_pending_event(
        &mut self,
        country_id: u16,
        event_id: EventId,
    ) -> Option<PendingEvent> {
        let idx = self.pending_event_index(country_id, event_id)?;
        Some(self.pending_events.remove(idx))
    }

    /// Возвращает оставшиеся дни кулдауна действия (0 если готово).
    #[inline]
    pub fn cooldown_remaining(
        &self,
        country_id: u16,
        mechanic_id: MechanicId,
        action_idx: u16,
    ) -> i32 {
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
    /// фаз `Situation`, лояльности `Council`, временных модификаторов и флагов Попов.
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

        // (b) Пассивные модификаторы мест совета Council.
        for seat_state in &self.council_seats {
            let cid = seat_state.country_id as usize;
            let Some(mech) = rules.mechanic_rule(seat_state.mechanic_id) else {
                continue;
            };
            let MechanicKindRule::Council { seats, .. } = &mech.kind else {
                continue;
            };
            let Some(seat_rule) = seats.get(seat_state.seat_idx as usize) else {
                continue;
            };
            let mod_id = if seat_state.loyalty.raw() >= seat_rule.high_loyalty_threshold.raw() {
                seat_rule.high_loyalty_modifier
            } else if seat_state.loyalty.raw() <= seat_rule.low_loyalty_threshold.raw() {
                seat_rule.low_loyalty_modifier
            } else {
                None
            };
            if let Some(mod_id) = mod_id
                && let Some(bundle) = self.country_modifiers.get_mut(cid)
                && let Some(mod_rule) = rules.modifier_rule(mod_id)
            {
                bundle.add_assign(mod_rule.bundle);
            }
        }

        // (c) Модификатор активной фазы Situation.
        for sit in &self.situations {
            if !sit.active {
                continue;
            }
            let cid = sit.country_id as usize;
            let Some(p_idx) = sit.active_phase_idx else {
                continue;
            };
            let Some(mech) = rules.mechanic_rule(sit.mechanic_id) else {
                continue;
            };
            let MechanicKindRule::Situation { phases, .. } = &mech.kind else {
                continue;
            };
            let Some(phase) = phases.get(p_idx as usize) else {
                continue;
            };
            if let Some(mod_id) = phase.modifier
                && let Some(bundle) = self.country_modifiers.get_mut(cid)
                && let Some(mod_rule) = rules.modifier_rule(mod_id)
            {
                bundle.add_assign(mod_rule.bundle);
            }
        }

        // (d) Временные модификаторы.
        for m in &self.timed_modifiers {
            let cid = m.country_id as usize;
            let Some(bundle) = self.country_modifiers.get_mut(cid) else {
                continue;
            };
            if let Some(mod_rule) = rules.modifier_rule(m.modifier_id) {
                bundle.add_assign(mod_rule.bundle);
            }
        }

        // (e) Модификаторы от довольных типов Попов (`avg_happiness >= 0.7000`).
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

    /// Ежемесячный тик `Gauge`, `Pool`, `Situation` с постановкой событий на входе
    /// в новый порог/фазу. `day` записывается в `triggered_day` ожидающих событий.
    pub fn tick_month(&mut self, rules: &SimRules, day: u64) {
        let mut triggered: Vec<(u16, EventId)> = Vec::new();

        for p in &mut self.pools {
            let Some(mech) = rules.mechanic_rule(p.mechanic_id) else {
                continue;
            };
            if let MechanicKindRule::Pool {
                min,
                max,
                monthly_income,
                ..
            } = &mech.kind
            {
                let next = p.value.raw() as i128 + monthly_income.raw() as i128;
                let lo = min.raw() as i128;
                let hi = (max.raw() as i128).max(lo);
                p.value = Fixed64::from_raw(next.clamp(lo, hi) as i64);
            }
        }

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
                let next_val = Fixed64::from_raw(next_wide.clamp(lo, hi) as i64);
                g.value = next_val;
                let new_idx = find_threshold_idx(thresholds, next_val);
                if new_idx != g.active_threshold {
                    if let Some(idx) = new_idx
                        && let Some(threshold) = thresholds.get(idx as usize)
                        && let Some(event_id) = threshold.on_enter_event
                    {
                        triggered.push((g.country_id, event_id));
                    }
                    g.active_threshold = new_idx;
                }
            }
        }

        for s in &mut self.situations {
            if !s.active {
                continue;
            }
            let Some(mech) = rules.mechanic_rule(s.mechanic_id) else {
                continue;
            };
            if let MechanicKindRule::Situation {
                min,
                max,
                monthly_drift,
                phases,
                auto_complete,
                auto_complete_at,
                ..
            } = &mech.kind
            {
                let lo = min.raw() as i128;
                let hi = (max.raw() as i128).max(lo);
                let next_wide = (s.value.raw() as i128) + (monthly_drift.raw() as i128);
                let next_val = Fixed64::from_raw(next_wide.clamp(lo, hi) as i64);
                s.value = next_val;
                let new_idx = find_phase_idx(phases, next_val);
                if new_idx != s.active_phase_idx {
                    if let Some(idx) = new_idx
                        && let Some(phase) = phases.get(idx as usize)
                        && let Some(event_id) = phase.on_enter_event
                    {
                        triggered.push((s.country_id, event_id));
                    }
                    s.active_phase_idx = new_idx;
                }
                if *auto_complete {
                    let threshold = auto_complete_at.unwrap_or(*max);
                    if next_val.raw() >= threshold.raw() {
                        s.active = false;
                    }
                }
            }
        }

        for (country_id, event_id) in triggered {
            self.enqueue_event(country_id, event_id, day);
        }
    }

    /// Совместимая обёртка месячного тика (без привязки к дню мира).
    pub fn tick_month_gauges(&mut self, rules: &SimRules) {
        self.tick_month(rules, 0);
    }

    /// Вычисляет индекс активного порога (первый порог, включающий `value`).
    #[inline]
    pub fn find_threshold(thresholds: &[GaugeThresholdRule], value: Fixed64) -> Option<u16> {
        find_threshold_idx(thresholds, value)
    }

    /// Вычисляет индекс активной фазы `Situation` (первая фаза, включающая `value`).
    #[inline]
    pub fn find_phase(phases: &[SituationPhaseRule], value: Fixed64) -> Option<u16> {
        find_phase_idx(phases, value)
    }
}

#[inline]
fn clamp_to_range(value: Fixed64, min: Fixed64, max: Fixed64) -> Fixed64 {
    let lo = min.raw() as i128;
    let hi = (max.raw() as i128).max(lo);
    Fixed64::from_raw((value.raw() as i128).clamp(lo, hi) as i64)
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

#[inline]
fn find_phase_idx(phases: &[SituationPhaseRule], value: Fixed64) -> Option<u16> {
    for (idx, p) in phases.iter().enumerate() {
        if value.raw() >= p.range[0].raw() && value.raw() <= p.range[1].raw() {
            return Some(idx as u16);
        }
    }
    None
}
