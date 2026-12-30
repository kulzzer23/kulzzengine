use crate::{EconError, Fixed64, ReasonCode};
use core::fmt;
use serde::{Deserialize, Serialize};

/// Типизированная детерминированная команда мутации `WorldState` (Lockstep-ready, без `String`).
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub enum Command {
    /// Меняет владельца провинции по плотному индексу `province_id` (`0..owners.len()`).
    /// Значение `new_owner = 0` допустимо и обозначает нейтральную/морскую принадлежность
    /// (в `WorldState::new_grid` используется 0-based индексация всех стран `0..country_count`).
    SetProvinceOwner { province_id: u32, new_owner: u16 },
    /// Меняет базовый дневной налог провинции (`>= 0`).
    SetProvinceTaxBase {
        province_id: u32,
        new_tax_base: Fixed64,
    },
    /// Меняет ставку сбора налогов страны в диапазоне `0.0000..=1.0000`.
    SetCountryTaxRate { country_id: u16, rate: Fixed64 },
    /// Корректирует казну страны строго через `EconLedger::apply_source` / `apply_sink`.
    AdjustCountryTreasury {
        country_id: u16,
        delta: Fixed64,
        reason: ReasonCode,
    },
    /// Активирует действие/указ внутри механики (`Gauge` или `ButtonSet`).
    TriggerMechanicAction {
        country_id: u16,
        mechanic_id: u16,
        action_idx: u16,
    },
}

/// Конверт команды для будущего Lockstep-транспорта и `FlightRecorder`.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct CommandEnvelope {
    pub tick: u64,
    pub issuer_peer: u16,
    pub country_id: u16,
    pub seq: u32,
    pub payload: Command,
}

/// Результат успешной обработки команды.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum CommandOutcome {
    /// Состояние изменено и `command_seq` увеличен.
    Applied,
    /// Значение уже совпадало или `delta == 0`; состояние и `command_seq` не менялись.
    NoOp,
}

/// Ошибка валидации или применения команды без частичной мутации мира.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum CommandError {
    InvalidProvince,
    InvalidCountry,
    NegativeTaxBase,
    TaxRateOutOfRange,
    InvalidAmount,
    Overflow,
    Econ(EconError),
    InvalidMechanic,
    InvalidAction,
    MechanicNotEnabled,
    ActionOnCooldown,
    InsufficientFunds,
    InsufficientGoods,
    InvalidEffectTarget,
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProvince => write!(f, "province index out of bounds"),
            Self::InvalidCountry => write!(f, "country index out of bounds"),
            Self::NegativeTaxBase => write!(f, "province tax base must be non-negative"),
            Self::TaxRateOutOfRange => write!(f, "country tax rate must be within 0.0000..=1.0000"),
            Self::InvalidAmount => write!(f, "command amount is invalid"),
            Self::Overflow => write!(f, "numeric overflow while applying command"),
            Self::Econ(err) => write!(f, "ledger error: {}", err),
            Self::InvalidMechanic => write!(f, "mechanic id not found"),
            Self::InvalidAction => write!(f, "mechanic action index out of bounds"),
            Self::MechanicNotEnabled => write!(f, "mechanic is not enabled for this country"),
            Self::ActionOnCooldown => write!(f, "mechanic action is on cooldown"),
            Self::InsufficientFunds => write!(f, "insufficient treasury funds for action"),
            Self::InsufficientGoods => write!(f, "insufficient goods stockpile for action"),
            Self::InvalidEffectTarget => write!(f, "mechanic effect target is invalid"),
        }
    }
}

impl std::error::Error for CommandError {}
