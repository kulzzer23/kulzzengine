use crate::Fixed64;
use core::fmt;
use serde::{Deserialize, Serialize};

/// Категория экономической транзакции для аудита и статистики.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ReasonCode {
    InitialTreasury = 0,
    TaxIncome = 1,
    TradeTariff = 2,
    ProvinceMaintenance = 3,
    ArmyUpkeep = 4,
    ConstructionCost = 5,
    EstateTransfer = 6,
    Subsidy = 7,
    WarReparations = 8,
    ScriptEffect = 9,
    BuildingConstruction = 10,
    BuildingUpkeep = 11,
    ModuleEffect = 12,
}

impl ReasonCode {
    pub const COUNT: usize = 13;

    #[inline]
    pub const fn as_index(self) -> usize {
        self as usize
    }
}

/// Ошибка экономической операции или распределения.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EconError {
    NegativeAmount,
    InvalidAccount,
    Overflow,
    InsufficientFunds,
    ZeroTotalWeight,
    EmptyWeights,
}

impl fmt::Display for EconError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NegativeAmount => write!(f, "amount or weight must be non-negative"),
            Self::InvalidAccount => write!(f, "account index out of bounds"),
            Self::Overflow => write!(f, "Fixed64 i64 overflow"),
            Self::InsufficientFunds => write!(f, "insufficient treasury funds"),
            Self::ZeroTotalWeight => write!(f, "total weight is zero for non-zero distribution"),
            Self::EmptyWeights => write!(f, "weights slice is empty for non-zero distribution"),
        }
    }
}

impl std::error::Error for EconError {}

/// Результат успешного аудита закона сохранения за месяц.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonthAudit {
    pub expected: i128,
    pub actual: i128,
    pub sources: i128,
    pub sinks: i128,
    pub transfers: i128,
}

/// Зафиксированное расхождение закона сохранения массы.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerMismatch {
    pub expected: i128,
    pub actual: i128,
    pub delta: i128,
}

/// Экономический журнал с проверкой закона сохранения массы в `i128`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconLedger {
    pub period_start_total: i128,
    pub period_sources: i128,
    pub period_sinks: i128,
    pub period_transfers: i128,
    pub sources_by_reason: [i128; ReasonCode::COUNT],
    pub sinks_by_reason: [i128; ReasonCode::COUNT],
    pub transfers_by_reason: [i128; ReasonCode::COUNT],
    pub last_mismatch: Option<LedgerMismatch>,
}

impl EconLedger {
    /// Создаёт журнал, фиксируя начальную сумму всех казначейств.
    pub fn from_treasuries(treasuries: &[Fixed64]) -> Self {
        let mut total: i128 = 0;
        for t in treasuries {
            total += t.raw() as i128;
        }
        Self {
            period_start_total: total,
            period_sources: 0,
            period_sinks: 0,
            period_transfers: 0,
            sources_by_reason: [0; ReasonCode::COUNT],
            sinks_by_reason: [0; ReasonCode::COUNT],
            transfers_by_reason: [0; ReasonCode::COUNT],
            last_mismatch: None,
        }
    }

    /// Атомарно начисляет средства из внешнего источника на счёт `to`.
    pub fn apply_source(
        &mut self,
        treasuries: &mut [Fixed64],
        to: usize,
        amount: Fixed64,
        reason: ReasonCode,
    ) -> Result<(), EconError> {
        if amount.raw() < 0 {
            return Err(EconError::NegativeAmount);
        }
        let Some(acc) = treasuries.get_mut(to) else {
            return Err(EconError::InvalidAccount);
        };
        let Some(new_val) = acc.raw().checked_add(amount.raw()) else {
            return Err(EconError::Overflow);
        };
        *acc = Fixed64::from_raw(new_val);
        let raw = amount.raw() as i128;
        self.period_sources += raw;
        self.sources_by_reason[reason.as_index()] += raw;
        Ok(())
    }

    /// Атомарно списывает средства со счёта `from` во внешний сток.
    pub fn apply_sink(
        &mut self,
        treasuries: &mut [Fixed64],
        from: usize,
        amount: Fixed64,
        reason: ReasonCode,
    ) -> Result<(), EconError> {
        if amount.raw() < 0 {
            return Err(EconError::NegativeAmount);
        }
        let Some(acc) = treasuries.get_mut(from) else {
            return Err(EconError::InvalidAccount);
        };
        let Some(new_val) = acc.raw().checked_sub(amount.raw()) else {
            return Err(EconError::Overflow);
        };
        *acc = Fixed64::from_raw(new_val);
        let raw = amount.raw() as i128;
        self.period_sinks += raw;
        self.sinks_by_reason[reason.as_index()] += raw;
        Ok(())
    }

    /// Атомарно переводит средства со счёта `from` на счёт `to`.
    pub fn apply_transfer(
        &mut self,
        treasuries: &mut [Fixed64],
        from: usize,
        to: usize,
        amount: Fixed64,
        reason: ReasonCode,
    ) -> Result<(), EconError> {
        if amount.raw() < 0 {
            return Err(EconError::NegativeAmount);
        }
        if from >= treasuries.len() || to >= treasuries.len() {
            return Err(EconError::InvalidAccount);
        }
        if from == to {
            let raw = amount.raw() as i128;
            self.period_transfers += raw;
            self.transfers_by_reason[reason.as_index()] += raw;
            return Ok(());
        }
        let Some(new_from) = treasuries[from].raw().checked_sub(amount.raw()) else {
            return Err(EconError::Overflow);
        };
        let Some(new_to) = treasuries[to].raw().checked_add(amount.raw()) else {
            return Err(EconError::Overflow);
        };
        treasuries[from] = Fixed64::from_raw(new_from);
        treasuries[to] = Fixed64::from_raw(new_to);
        let raw = amount.raw() as i128;
        self.period_transfers += raw;
        self.transfers_by_reason[reason.as_index()] += raw;
        Ok(())
    }

    /// Проверяет закон сохранения: `actual == period_start_total + period_sources - period_sinks`.
    pub fn check_conservation(&self, treasuries: &[Fixed64]) -> Result<MonthAudit, LedgerMismatch> {
        let mut actual: i128 = 0;
        for t in treasuries {
            actual += t.raw() as i128;
        }
        let expected = self.period_start_total + self.period_sources - self.period_sinks;
        if actual == expected {
            Ok(MonthAudit {
                expected,
                actual,
                sources: self.period_sources,
                sinks: self.period_sinks,
                transfers: self.period_transfers,
            })
        } else {
            Err(LedgerMismatch {
                expected,
                actual,
                delta: actual - expected,
            })
        }
    }

    /// Проверяет закон сохранения, фиксирует возможное расхождение и закрывает месяц.
    pub fn verify_and_close_month(
        &mut self,
        treasuries: &[Fixed64],
    ) -> Result<MonthAudit, LedgerMismatch> {
        let res = self.check_conservation(treasuries);
        let actual = match &res {
            Ok(audit) => {
                self.last_mismatch = None;
                audit.actual
            }
            Err(mismatch) => {
                self.last_mismatch = Some(*mismatch);
                debug_assert!(
                    false,
                    "EconLedger conservation mismatch: expected {}, actual {}, delta {}",
                    mismatch.expected, mismatch.actual, mismatch.delta
                );
                mismatch.actual
            }
        };

        self.period_start_total = actual;
        self.period_sources = 0;
        self.period_sinks = 0;
        self.period_transfers = 0;
        self.sources_by_reason = [0; ReasonCode::COUNT];
        self.sinks_by_reason = [0; ReasonCode::COUNT];
        self.transfers_by_reason = [0; ReasonCode::COUNT];
        res
    }
}
