use crate::{EconError, EconLedger, Fixed64, PopTypeId};
use core::ops::Range;
use serde::{Deserialize, Serialize};

/// Описание стартовой когорты Попов для построения CSR-хранилища `PopStore`.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct PopCohortInit {
    pub province_id: u32,
    pub type_id: PopTypeId,
    pub size: i64,
    pub wealth: Fixed64,
    pub happiness: Fixed64,
    pub literacy: Fixed64,
}

/// CSR-хранилище населения (SoA) с отдельным экономическим журналом богатства Попов.
///
/// Для пустого (неинициализированного) хранилища `offsets` пуст, что позволяет
/// сохранять 100% обратную совместимость старых тестов и бенчмарка `100×100`.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct PopStore {
    /// Смещения когорт по провинциям (длина `province_count + 1` для активного хранилища).
    pub offsets: Vec<u32>,
    pub type_id: Vec<PopTypeId>,
    /// Целочисленная численность когорты (`>= 0`).
    pub size: Vec<i64>,
    /// Накопитель дробной части роста в масштабе `Fixed64::SCALE`.
    pub growth_accum: Vec<i64>,
    /// Богатство когорты (`>= 0`).
    pub wealth: Vec<Fixed64>,
    /// Удовлетворённость в диапазоне `0.0000..=1.0000`.
    pub happiness: Vec<Fixed64>,
    /// Грамотность в диапазоне `0.0000..=1.0000`.
    pub literacy: Vec<Fixed64>,
    /// Независимый журнал сохранения богатства Попов.
    pub wealth_ledger: EconLedger,
    /// Расхождение кросс-леджерного перевода налога (`pop_tax_out - treasury_tax_in`).
    pub last_cross_ledger_mismatch: Option<i128>,
}

impl Default for PopStore {
    fn default() -> Self {
        Self {
            offsets: Vec::new(),
            type_id: Vec::new(),
            size: Vec::new(),
            growth_accum: Vec::new(),
            wealth: Vec::new(),
            happiness: Vec::new(),
            literacy: Vec::new(),
            wealth_ledger: EconLedger::from_treasuries(&[]),
            last_cross_ledger_mismatch: None,
        }
    }
}

impl PopStore {
    /// Создаёт CSR-хранилище из списка стартовых когорт, сортируя по `(province_id, type_id)`.
    pub fn from_cohorts_grouped(
        province_count: usize,
        mut cohorts: Vec<PopCohortInit>,
    ) -> Result<Self, EconError> {
        if province_count >= u32::MAX as usize {
            return Err(EconError::Overflow);
        }
        for c in &cohorts {
            if (c.province_id as usize) >= province_count {
                return Err(EconError::InvalidAccount);
            }
            if c.size < 0 || c.wealth.raw() < 0 {
                return Err(EconError::NegativeAmount);
            }
        }

        cohorts.sort_by_key(|c| (c.province_id, c.type_id));

        let n = cohorts.len();
        let mut offsets = vec![0u32; province_count + 1];
        let mut type_id = Vec::with_capacity(n);
        let mut size = Vec::with_capacity(n);
        let growth_accum = vec![0i64; n];
        let mut wealth = Vec::with_capacity(n);
        let mut happiness = Vec::with_capacity(n);
        let mut literacy = Vec::with_capacity(n);

        for c in cohorts {
            let p_idx = c.province_id as usize;
            let next_count = offsets[p_idx + 1]
                .checked_add(1)
                .ok_or(EconError::Overflow)?;
            offsets[p_idx + 1] = next_count;

            type_id.push(c.type_id);
            size.push(c.size);
            wealth.push(c.wealth);
            happiness.push(Fixed64::from_raw(
                c.happiness.raw().clamp(0, Fixed64::SCALE),
            ));
            literacy.push(Fixed64::from_raw(c.literacy.raw().clamp(0, Fixed64::SCALE)));
        }

        for p in 0..province_count {
            let sum = offsets[p]
                .checked_add(offsets[p + 1])
                .ok_or(EconError::Overflow)?;
            offsets[p + 1] = sum;
        }

        let wealth_ledger = EconLedger::from_treasuries(&wealth);

        Ok(Self {
            offsets,
            type_id,
            size,
            growth_accum,
            wealth,
            happiness,
            literacy,
            wealth_ledger,
            last_cross_ledger_mismatch: None,
        })
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty()
    }

    #[inline]
    pub fn cohort_count(&self) -> usize {
        self.type_id.len()
    }

    #[inline]
    pub fn province_count(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    /// Возвращает диапазон индексов когорт для указанной провинции.
    #[inline]
    pub fn province_slice(&self, province_id: usize) -> Range<usize> {
        let (Some(&start), Some(&end)) = (
            self.offsets.get(province_id),
            self.offsets.get(province_id + 1),
        ) else {
            return 0..0;
        };
        (start as usize)..(end as usize)
    }

    /// Суммарное население провинции.
    pub fn total_population_for_province(&self, province_id: usize) -> i64 {
        let mut total: i128 = 0;
        for idx in self.province_slice(province_id) {
            total += self.size[idx] as i128;
        }
        total.clamp(0, i64::MAX as i128) as i64
    }

    /// Суммарное население всех провинций, принадлежащих `country_id`.
    pub fn total_population_for_country(&self, owners: &[u16], country_id: u16) -> i64 {
        let mut total: i128 = 0;
        for (p_idx, &owner) in owners.iter().enumerate() {
            if owner == country_id {
                for c_idx in self.province_slice(p_idx) {
                    total += self.size[c_idx] as i128;
                }
            }
        }
        total.clamp(0, i64::MAX as i128) as i64
    }

    /// Суммарное богатство всех когорт в сырых единицах `Fixed64` (`i128`).
    pub fn total_wealth(&self) -> i128 {
        let mut total: i128 = 0;
        for w in &self.wealth {
            total += w.raw() as i128;
        }
        total
    }
}
