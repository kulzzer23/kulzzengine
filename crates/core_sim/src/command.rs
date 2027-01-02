use crate::{ArmyId, CountryId, EconError, Fixed64, ProvinceId, ReasonCode, UnitTypeId};
use core::fmt;
use serde::{Deserialize, Serialize};

/// Типизированная детерминированная команда мутации `WorldState` (Lockstep-ready, без `String`).
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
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
    /// Разрешает ожидающее событие из очереди державы, применяя выбранный вариант.
    ResolveEvent {
        country_id: u16,
        event_id: u16,
        option_idx: u16,
    },
    /// Строит (если нет) или улучшает на 1 уровень здание в провинции.
    BuildOrUpgradeBuilding {
        country_id: u16,
        province_id: u32,
        building_id: u16,
    },
    /// Сносит 1 уровень здания в провинции (удаляет запись, если уровень стал 0).
    DemolishBuilding {
        country_id: u16,
        province_id: u32,
        building_id: u16,
    },
    /// Задаёт или снимает RGO-ресурс провинции и его месячную выработку.
    SetProvinceRgo {
        province_id: u32,
        good_id: Option<u16>,
        output: Fixed64,
    },
    /// Объявлять войну между двумя державами.
    DeclareWar {
        attacker: CountryId,
        defender: CountryId,
    },
    /// Заключает мир между двумя державами.
    MakePeace { a: CountryId, b: CountryId },
    /// Нанимает армию в принадлежащей и контролируемой сухопутной провинции.
    RecruitArmy {
        country_id: CountryId,
        province_id: ProvinceId,
        composition: Vec<(UnitTypeId, u16)>,
    },
    /// Назначает армии маршрут до целевой провинции.
    MoveArmy {
        army_id: ArmyId,
        target: ProvinceId,
    },
    /// Останавливает движение армии.
    StopArmy { army_id: ArmyId },
    /// Универсальная бинарная команда для зарегистрированного SimModule.
    Module(crate::sdk::ModuleCmd),
}

/// Конверт команды для будущего Lockstep-транспорта и `FlightRecorder`.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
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
    InvalidEvent,
    EventNotPending,
    InvalidEventOption,
    MechanicNotEnabled,
    ActionOnCooldown,
    InsufficientFunds,
    InsufficientGoods,
    InvalidEffectTarget,
    InvalidBuilding,
    InvalidGood,
    BuildingMaxLevel,
    BuildingNotFound,
    NotProvinceOwner,
    NegativeAmount,
    InvalidUnit,
    InvalidArmy,
    ArmyBusy,
    NoRoute,
    SeaProvince,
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
            Self::InvalidEvent => write!(f, "event id not found"),
            Self::EventNotPending => write!(f, "event is not pending for this country"),
            Self::InvalidEventOption => write!(f, "event option index out of bounds"),
            Self::MechanicNotEnabled => write!(f, "mechanic is not enabled for this country"),
            Self::ActionOnCooldown => write!(f, "mechanic action is on cooldown"),
            Self::InsufficientFunds => write!(f, "insufficient treasury funds for action"),
            Self::InsufficientGoods => write!(f, "insufficient goods stockpile for action"),
            Self::InvalidEffectTarget => write!(f, "mechanic effect target is invalid"),
            Self::InvalidBuilding => write!(f, "building id not found"),
            Self::InvalidGood => write!(f, "good id not found"),
            Self::BuildingMaxLevel => write!(f, "building already at max level"),
            Self::BuildingNotFound => write!(f, "building not found in province"),
            Self::NotProvinceOwner => write!(f, "country does not own this province"),
            Self::NegativeAmount => write!(f, "amount must be non-negative"),
            Self::InvalidUnit => write!(f, "unit type id not found or invalid"),
            Self::InvalidArmy => write!(f, "army id not found"),
            Self::ArmyBusy => write!(f, "army is currently in combat or retreating"),
            Self::NoRoute => write!(f, "no valid route to target province"),
            Self::SeaProvince => write!(f, "cannot perform action in a sea province"),
        }
    }
}

impl std::error::Error for CommandError {}
