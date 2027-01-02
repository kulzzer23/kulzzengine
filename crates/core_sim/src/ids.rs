use serde::{Deserialize, Serialize};

/// Идентификатор страны (индекс державы в каталоге/симуляции).
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct CountryId(pub u16);

/// Идентификатор товара в скомпилированном каталоге.
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct GoodId(pub u16);

/// Идентификатор типа населения (Попа) в скомпилированном каталоге.
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct PopTypeId(pub u16);

/// Идентификатор модификатора в скомпилированном каталоге.
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct ModifierId(pub u16);

/// Идентификатор шаблонной механики в скомпилированном каталоге.
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct MechanicId(pub u16);

/// Идентификатор здания в скомпилированном каталоге.
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct BuildingId(pub u16);

/// Идентификатор динамической переменной (`dynamic_vars`).
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct VarKeyId(pub u32);

/// Идентификатор события по порогам (`events/*.dsl`).
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct EventId(pub u16);

/// Идентификатор типа юнита в скомпилированном каталоге.
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct UnitTypeId(pub u16);

/// Идентификатор армии в симуляции.
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct ArmyId(pub u32);

/// Идентификатор активного боя.
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct CombatId(pub u32);

/// Идентификатор тактики боя в скомпилированном каталоге.
#[repr(transparent)]
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct TacticId(pub u16);
