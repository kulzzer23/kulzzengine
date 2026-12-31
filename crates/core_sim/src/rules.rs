use crate::{BuildingId, Fixed64, GoodId, MechanicId, ModifierId, PopTypeId};
use serde::{Deserialize, Serialize};
use xxhash_rust::xxh3::Xxh3;

/// Длительность модификатора по умолчанию (в днях), если не задана явно.
pub const DEFAULT_MODIFIER_DURATION_DAYS: i32 = 360;

/// Порог удовлетворённости типа Попов (`0.7000`), выше которого активируется `modifier_when_happy`.
pub const HAPPY_POP_THRESHOLD: Fixed64 = Fixed64::from_raw(7_000);

/// Базовый месячный прирост населения в единицах `Fixed64` (`0.0015` = 0.15% в месяц).
pub const BASE_MONTHLY_POP_GROWTH_RATE: Fixed64 = Fixed64::from_raw(15);

/// Глобальные числовые параметры симуляции (из `defines.dsl`).
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct SimDefines {
    pub days_per_month: u16,
    pub default_tax_rate: Fixed64,
    pub max_tax_rate: Fixed64,
    pub starting_treasury: Fixed64,
}

impl Default for SimDefines {
    fn default() -> Self {
        Self {
            days_per_month: 30,
            default_tax_rate: Fixed64::ONE,
            max_tax_rate: Fixed64::ONE,
            starting_treasury: Fixed64::ZERO,
        }
    }
}

/// Плоский набор эффектов модификаторов для одной страны.
///
/// Семантика полей:
/// - `tax_income_mult`: аддитивная дельта вокруг `0.0000`; итоговый множитель = `max(0, 1.0000 + sum_deltas)`.
/// - `pop_growth_mult`: аддитивная дельта вокруг `0.0000`; итоговый множитель = `max(0, 1.0000 + sum_deltas)`.
/// - `stability_drift`: прямое аддитивное смещение к `monthly_drift` шкал `Gauge`.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ModifierBundle {
    pub tax_income_mult: Fixed64,
    pub pop_growth_mult: Fixed64,
    pub stability_drift: Fixed64,
}

impl ModifierBundle {
    /// Безопасно прибавляет `other` в `i128` с насыщением в диапазон `i64`.
    #[inline]
    pub fn add_assign(&mut self, other: ModifierBundle) {
        self.tax_income_mult = Fixed64::from_raw(
            (self.tax_income_mult.raw() as i128 + other.tax_income_mult.raw() as i128)
                .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        );
        self.pop_growth_mult = Fixed64::from_raw(
            (self.pop_growth_mult.raw() as i128 + other.pop_growth_mult.raw() as i128)
                .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        );
        self.stability_drift = Fixed64::from_raw(
            (self.stability_drift.raw() as i128 + other.stability_drift.raw() as i128)
                .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        );
    }

    /// Преобразует аддитивную дельту мультипликатора в коэффициент `max(0, 1.0000 + delta)`.
    #[inline]
    pub fn effective_multiplier(delta: Fixed64) -> Fixed64 {
        let wide = (Fixed64::SCALE as i128) + (delta.raw() as i128);
        Fixed64::from_raw(wide.clamp(0, i64::MAX as i128) as i64)
    }

    /// Итоговый множитель налогового сбора.
    #[inline]
    pub fn tax_multiplier(&self) -> Fixed64 {
        Self::effective_multiplier(self.tax_income_mult)
    }

    /// Итоговый множитель прироста населения.
    #[inline]
    pub fn growth_multiplier(&self) -> Fixed64 {
        Self::effective_multiplier(self.pop_growth_mult)
    }
}

/// Числовое правило товара.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct GoodRule {
    pub id: GoodId,
    pub base_price: Fixed64,
    pub depletable: bool,
}

/// Числовое правило типа населения (Попа).
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct PopTypeRule {
    pub id: PopTypeId,
    pub political_weight: Fixed64,
    pub literacy_base: Fixed64,
    pub tax_efficiency: Fixed64,
    pub modifier_when_happy: Option<ModifierId>,
    /// Месячные потребности на 1000 человек населения, отсортировано по `GoodId`.
    pub needs: Vec<(GoodId, Fixed64)>,
}

/// Числовое правило здания.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct BuildingRule {
    pub id: BuildingId,
    pub build_cost_treasury: Fixed64,
    /// Отсортировано по `GoodId`.
    pub build_cost_goods: Vec<(GoodId, Fixed64)>,
    /// Отсортировано по `GoodId`.
    pub inputs: Vec<(GoodId, Fixed64)>,
    /// Отсортировано по `GoodId`.
    pub outputs: Vec<(GoodId, Fixed64)>,
    pub upkeep_treasury: Fixed64,
    pub max_level: u16,
}

/// Числовое правило модификатора.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct ModifierRule {
    pub id: ModifierId,
    pub bundle: ModifierBundle,
}

/// Порог шкалы `Gauge`.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct GaugeThresholdRule {
    pub min: Fixed64,
    pub max: Fixed64,
    pub modifier: Option<ModifierId>,
}

/// Декларативный эффект действия механики в числовой форме.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub enum EffectRule {
    AddTreasury {
        amount: Fixed64,
    },
    AddMechanicValue {
        target: MechanicId,
        delta: Fixed64,
    },
    AddModifier {
        modifier: ModifierId,
        duration_days: i32,
    },
}

/// Правило действия/указа внутри механики (`ButtonSet` или `Gauge`).
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct MechanicActionRule {
    pub cooldown_days: i32,
    pub treasury_cost: Fixed64,
    /// Отсортировано по `GoodId`.
    pub good_costs: Vec<(GoodId, Fixed64)>,
    pub effects: Vec<EffectRule>,
}

/// Вариант механики: шкала `Gauge` или набор кнопок `ButtonSet`.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub enum MechanicKindRule {
    Gauge {
        min: Fixed64,
        max: Fixed64,
        initial: Fixed64,
        monthly_drift: Fixed64,
        thresholds: Vec<GaugeThresholdRule>,
        actions: Vec<MechanicActionRule>,
    },
    ButtonSet {
        actions: Vec<MechanicActionRule>,
    },
}

/// Числовое правило шаблонной механики.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct MechanicRule {
    pub id: MechanicId,
    pub enabled_for_all: bool,
    /// Отсортированный список `map_owner_id` (используется, если `!enabled_for_all`).
    pub enabled_countries: Vec<u16>,
    pub kind: MechanicKindRule,
}

impl MechanicRule {
    /// Проверяет, доступна ли механика для страны `country_id`.
    #[inline]
    pub fn is_enabled_for(&self, country_id: u16) -> bool {
        if self.enabled_for_all {
            true
        } else {
            self.enabled_countries.binary_search(&country_id).is_ok()
        }
    }

    /// Возвращает срез действий механики независимо от архетипа.
    #[inline]
    pub fn actions(&self) -> &[MechanicActionRule] {
        match &self.kind {
            MechanicKindRule::Gauge { actions, .. } => actions,
            MechanicKindRule::ButtonSet { actions } => actions,
        }
    }

    /// Возвращает `true`, если механика имеет архетип `Gauge`.
    #[inline]
    pub fn is_gauge(&self) -> bool {
        matches!(self.kind, MechanicKindRule::Gauge { .. })
    }
}

/// Скомпилированные числовые правила симуляции без `String` и `HashMap`.
#[derive(Clone, Eq, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct SimRules {
    pub catalog_rev: u64,
    pub defines: SimDefines,
    pub goods: Vec<GoodRule>,
    pub pop_types: Vec<PopTypeRule>,
    pub modifiers: Vec<ModifierRule>,
    pub mechanics: Vec<MechanicRule>,
    pub buildings: Vec<BuildingRule>,
}

impl SimRules {
    /// Пустые правила для обратной совместимости синтетических тестов и бенчмарка 100×100.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Находит правило товара по `GoodId` (O(1) для плотных ID, с безопасным поиском для разрежённых).
    #[inline]
    pub fn good_rule(&self, id: GoodId) -> Option<&GoodRule> {
        let idx = id.0 as usize;
        if let Some(rule) = self.goods.get(idx)
            && rule.id == id
        {
            return Some(rule);
        }
        self.goods.iter().find(|r| r.id == id)
    }

    /// Возвращает индекс товара в `self.goods` (совпадает с колонкой в `ActiveMechanics::country_goods`).
    #[inline]
    pub fn good_index(&self, id: GoodId) -> Option<usize> {
        let idx = id.0 as usize;
        if let Some(rule) = self.goods.get(idx)
            && rule.id == id
        {
            return Some(idx);
        }
        self.goods.iter().position(|r| r.id == id)
    }

    /// Находит правило здания по `BuildingId`.
    #[inline]
    pub fn building_rule(&self, id: BuildingId) -> Option<&BuildingRule> {
        let idx = id.0 as usize;
        if let Some(rule) = self.buildings.get(idx)
            && rule.id == id
        {
            return Some(rule);
        }
        self.buildings.iter().find(|r| r.id == id)
    }

    /// Находит правило типа Попа по `PopTypeId`.
    #[inline]
    pub fn pop_type_rule(&self, id: PopTypeId) -> Option<&PopTypeRule> {
        let idx = id.0 as usize;
        if let Some(rule) = self.pop_types.get(idx)
            && rule.id == id
        {
            return Some(rule);
        }
        self.pop_types.iter().find(|r| r.id == id)
    }

    /// Возвращает индекс типа Попа в `self.pop_types`.
    #[inline]
    pub fn pop_type_index(&self, id: PopTypeId) -> Option<usize> {
        let idx = id.0 as usize;
        if let Some(rule) = self.pop_types.get(idx)
            && rule.id == id
        {
            return Some(idx);
        }
        self.pop_types.iter().position(|r| r.id == id)
    }

    /// Находит правило модификатора по `ModifierId`.
    #[inline]
    pub fn modifier_rule(&self, id: ModifierId) -> Option<&ModifierRule> {
        let idx = id.0 as usize;
        if let Some(rule) = self.modifiers.get(idx)
            && rule.id == id
        {
            return Some(rule);
        }
        self.modifiers.iter().find(|r| r.id == id)
    }

    /// Находит правило механики по `MechanicId`.
    #[inline]
    pub fn mechanic_rule(&self, id: MechanicId) -> Option<&MechanicRule> {
        let idx = id.0 as usize;
        if let Some(rule) = self.mechanics.get(idx)
            && rule.id == id
        {
            return Some(rule);
        }
        self.mechanics.iter().find(|r| r.id == id)
    }

    /// Детерминированный XXH3-хэш всех числовых правил для детекции рассинхрона (OOS).
    pub fn compute_hash(&self) -> u64 {
        let mut h = Xxh3::new();
        h.update(&self.catalog_rev.to_le_bytes());
        h.update(&self.defines.days_per_month.to_le_bytes());
        h.update(&self.defines.default_tax_rate.raw().to_le_bytes());
        h.update(&self.defines.max_tax_rate.raw().to_le_bytes());
        h.update(&self.defines.starting_treasury.raw().to_le_bytes());

        h.update(&(self.goods.len() as u64).to_le_bytes());
        for g in &self.goods {
            h.update(&g.id.0.to_le_bytes());
            h.update(&g.base_price.raw().to_le_bytes());
            h.update(&[u8::from(g.depletable)]);
        }

        h.update(&(self.pop_types.len() as u64).to_le_bytes());
        for p in &self.pop_types {
            h.update(&p.id.0.to_le_bytes());
            h.update(&p.political_weight.raw().to_le_bytes());
            h.update(&p.literacy_base.raw().to_le_bytes());
            h.update(&p.tax_efficiency.raw().to_le_bytes());
            match p.modifier_when_happy {
                Some(mid) => {
                    h.update(&[1]);
                    h.update(&mid.0.to_le_bytes());
                }
                None => h.update(&[0]),
            }
            h.update(&(p.needs.len() as u64).to_le_bytes());
            for &(gid, rate) in &p.needs {
                h.update(&gid.0.to_le_bytes());
                h.update(&rate.raw().to_le_bytes());
            }
        }

        h.update(&(self.modifiers.len() as u64).to_le_bytes());
        for m in &self.modifiers {
            h.update(&m.id.0.to_le_bytes());
            h.update(&m.bundle.tax_income_mult.raw().to_le_bytes());
            h.update(&m.bundle.pop_growth_mult.raw().to_le_bytes());
            h.update(&m.bundle.stability_drift.raw().to_le_bytes());
        }

        h.update(&(self.mechanics.len() as u64).to_le_bytes());
        for mech in &self.mechanics {
            h.update(&mech.id.0.to_le_bytes());
            h.update(&[u8::from(mech.enabled_for_all)]);
            h.update(&(mech.enabled_countries.len() as u64).to_le_bytes());
            for &cid in &mech.enabled_countries {
                h.update(&cid.to_le_bytes());
            }
            match &mech.kind {
                MechanicKindRule::Gauge {
                    min,
                    max,
                    initial,
                    monthly_drift,
                    thresholds,
                    actions,
                } => {
                    h.update(&[1]);
                    h.update(&min.raw().to_le_bytes());
                    h.update(&max.raw().to_le_bytes());
                    h.update(&initial.raw().to_le_bytes());
                    h.update(&monthly_drift.raw().to_le_bytes());
                    h.update(&(thresholds.len() as u64).to_le_bytes());
                    for t in thresholds {
                        h.update(&t.min.raw().to_le_bytes());
                        h.update(&t.max.raw().to_le_bytes());
                        match t.modifier {
                            Some(mid) => {
                                h.update(&[1]);
                                h.update(&mid.0.to_le_bytes());
                            }
                            None => h.update(&[0]),
                        }
                    }
                    hash_actions(&mut h, actions);
                }
                MechanicKindRule::ButtonSet { actions } => {
                    h.update(&[2]);
                    hash_actions(&mut h, actions);
                }
            }
        }

        h.update(&(self.buildings.len() as u64).to_le_bytes());
        for b in &self.buildings {
            h.update(&b.id.0.to_le_bytes());
            h.update(&b.build_cost_treasury.raw().to_le_bytes());
            h.update(&(b.build_cost_goods.len() as u64).to_le_bytes());
            for &(gid, amt) in &b.build_cost_goods {
                h.update(&gid.0.to_le_bytes());
                h.update(&amt.raw().to_le_bytes());
            }
            h.update(&(b.inputs.len() as u64).to_le_bytes());
            for &(gid, amt) in &b.inputs {
                h.update(&gid.0.to_le_bytes());
                h.update(&amt.raw().to_le_bytes());
            }
            h.update(&(b.outputs.len() as u64).to_le_bytes());
            for &(gid, amt) in &b.outputs {
                h.update(&gid.0.to_le_bytes());
                h.update(&amt.raw().to_le_bytes());
            }
            h.update(&b.upkeep_treasury.raw().to_le_bytes());
            h.update(&b.max_level.to_le_bytes());
        }

        h.digest()
    }
}

fn hash_actions(h: &mut Xxh3, actions: &[MechanicActionRule]) {
    h.update(&(actions.len() as u64).to_le_bytes());
    for a in actions {
        h.update(&a.cooldown_days.to_le_bytes());
        h.update(&a.treasury_cost.raw().to_le_bytes());
        h.update(&(a.good_costs.len() as u64).to_le_bytes());
        for &(gid, cost) in &a.good_costs {
            h.update(&gid.0.to_le_bytes());
            h.update(&cost.raw().to_le_bytes());
        }
        h.update(&(a.effects.len() as u64).to_le_bytes());
        for e in &a.effects {
            match *e {
                EffectRule::AddTreasury { amount } => {
                    h.update(&[1]);
                    h.update(&amount.raw().to_le_bytes());
                }
                EffectRule::AddMechanicValue { target, delta } => {
                    h.update(&[2]);
                    h.update(&target.0.to_le_bytes());
                    h.update(&delta.raw().to_le_bytes());
                }
                EffectRule::AddModifier {
                    modifier,
                    duration_days,
                } => {
                    h.update(&[3]);
                    h.update(&modifier.0.to_le_bytes());
                    h.update(&duration_days.to_le_bytes());
                }
            }
        }
    }
}
