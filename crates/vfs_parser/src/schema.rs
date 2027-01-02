//! Декларативная схема данных `SchemaRegistry` (Single Source of Truth).
//!
//! Без зависимостей от `egui`/`wgpu`: описывает сущности, поля, диапазоны и шаблоны эффектов
//! для валидатора, `--dump-schema` и будущего авто-генератора форм в `editor_ui`.

use crate::diagnostics::DiagnosticReport;
use crate::dsl::{DslDecl, DslField, DslValue, format_fixed64};
use core_sim::Fixed64;
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::Path;

/// Тип DSL-сущности верхнего уровня.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Defines,
    Country,
    Good,
    PopType,
    Modifier,
    Mechanic,
    Building,
}

impl EntityKind {
    pub const ALL: &'static [EntityKind] = &[
        Self::Defines,
        Self::Country,
        Self::Good,
        Self::PopType,
        Self::Modifier,
        Self::Mechanic,
        Self::Building,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Defines => "defines",
            Self::Country => "country",
            Self::Good => "good",
            Self::PopType => "pop_type",
            Self::Modifier => "modifier",
            Self::Mechanic => "mechanic",
            Self::Building => "building",
        }
    }

    pub fn parse_kind(raw: &str) -> Option<Self> {
        match raw {
            "defines" => Some(Self::Defines),
            "country" => Some(Self::Country),
            "good" => Some(Self::Good),
            "pop_type" => Some(Self::PopType),
            "modifier" => Some(Self::Modifier),
            "mechanic" => Some(Self::Mechanic),
            "building" => Some(Self::Building),
            _ => None,
        }
    }

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::Defines => "Параметры симуляции",
            Self::Country => "Держава",
            Self::Good => "Товар",
            Self::PopType => "Тип населения",
            Self::Modifier => "Модификатор",
            Self::Mechanic => "Механика",
            Self::Building => "Здание",
        }
    }

    pub const fn is_singleton(self) -> bool {
        matches!(self, Self::Defines)
    }
}

/// Декларативный тип поля схемы.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", content = "params", rename_all = "snake_case")]
pub enum FieldKind {
    String,
    LocKey,
    Int {
        min: Option<i64>,
        max: Option<i64>,
    },
    Fixed {
        min_raw: Option<i64>,
        max_raw: Option<i64>,
    },
    Bool,
    ColorRgb,
    Enum(&'static [&'static str]),
    Ref(EntityKind),
    RefList(EntityKind),
    MapRefToFixed {
        target: EntityKind,
        allow_builtin: &'static [&'static str],
    },
    NestedBlock,
}

/// Описание одного поля сущности или параметра эффекта.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct FieldSpec {
    pub key: &'static str,
    pub label_ru: &'static str,
    pub description_ru: &'static str,
    pub kind: FieldKind,
    pub required: bool,
    pub default_hint: &'static str,
}

/// Описание схемы конкретной сущности верхнего уровня.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct EntitySchemaSpec {
    pub kind: EntityKind,
    pub keyword: &'static str,
    pub label_ru: &'static str,
    pub description_ru: &'static str,
    pub singleton: bool,
    pub fields: &'static [FieldSpec],
}

/// Шаблон декларативного эффекта для `ButtonSet` / `Gauge` и конструктора фраз `ContentCreator`.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct EffectTemplateSpec {
    pub key: &'static str,
    pub label_ru: &'static str,
    pub description_ru: &'static str,
    pub display_template_ru: &'static str,
    pub params: &'static [FieldSpec],
}

/// Единый реестр схем сущностей и шаблонов эффектов.
#[derive(Clone, Debug, Serialize)]
pub struct SchemaRegistry {
    pub schema_version: u32,
    pub entities: &'static [EntitySchemaSpec],
    pub effects: &'static [EffectTemplateSpec],
}

const GOOD_CATEGORIES: &[&str] = &["basic", "industrial", "special"];
const POP_STRATA: &[&str] = &["lower", "middle", "upper"];
const MECHANIC_ARCHETYPES: &[&str] = &["gauge", "button_set", "pool", "council", "situation"];
const NO_BUILTINS: &[&str] = &[];

const DEFINES_FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: "days_per_month",
        label_ru: "Дней в месяце",
        description_ru: "Количество дневных тиков в одном расчётном месяце.",
        kind: FieldKind::Int {
            min: Some(1),
            max: Some(365),
        },
        required: true,
        default_hint: "30",
    },
    FieldSpec {
        key: "default_tax_rate",
        label_ru: "Налоговая ставка по умолчанию",
        description_ru: "Базовая ставка сбора налогов для новых держав (0.0..=1.0).",
        kind: FieldKind::Fixed {
            min_raw: Some(0),
            max_raw: Some(Fixed64::SCALE),
        },
        required: true,
        default_hint: "0.25",
    },
    FieldSpec {
        key: "max_tax_rate",
        label_ru: "Максимальная налоговая ставка",
        description_ru: "Верхний предел налоговой ставки (0.0..=1.0).",
        kind: FieldKind::Fixed {
            min_raw: Some(0),
            max_raw: Some(Fixed64::SCALE),
        },
        required: true,
        default_hint: "1.0",
    },
    FieldSpec {
        key: "starting_treasury",
        label_ru: "Стартовая казна по умолчанию",
        description_ru: "Запас средств для держав без явно заданной казны.",
        kind: FieldKind::Fixed {
            min_raw: Some(0),
            max_raw: None,
        },
        required: true,
        default_hint: "100.0",
    },
];

const COUNTRY_FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: "map_owner_id",
        label_ru: "ID владельца на карте",
        description_ru: "Числовой owner_id из definitions.toml (1..=65534).",
        kind: FieldKind::Int {
            min: Some(1),
            max: Some(65_534),
        },
        required: true,
        default_hint: "1",
    },
    FieldSpec {
        key: "name_ru",
        label_ru: "Название (RU)",
        description_ru: "Отображаемое имя державы.",
        kind: FieldKind::String,
        required: true,
        default_hint: "Держава",
    },
    FieldSpec {
        key: "color",
        label_ru: "Цвет RGB",
        description_ru: "Цвет державы на карте [r, g, b], 0..=255.",
        kind: FieldKind::ColorRgb,
        required: true,
        default_hint: "[120, 120, 120]",
    },
    FieldSpec {
        key: "starting_treasury",
        label_ru: "Стартовая казна",
        description_ru: "Начальный баланс казны державы (>= 0).",
        kind: FieldKind::Fixed {
            min_raw: Some(0),
            max_raw: None,
        },
        required: true,
        default_hint: "100.0",
    },
    FieldSpec {
        key: "tax_rate",
        label_ru: "Налоговая ставка",
        description_ru: "Стартовая ставка сбора налогов (0.0..=1.0).",
        kind: FieldKind::Fixed {
            min_raw: Some(0),
            max_raw: Some(Fixed64::SCALE),
        },
        required: true,
        default_hint: "1.0",
    },
];

const GOOD_FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: "name_ru",
        label_ru: "Название (RU)",
        description_ru: "Отображаемое название товара.",
        kind: FieldKind::String,
        required: true,
        default_hint: "Товар",
    },
    FieldSpec {
        key: "category",
        label_ru: "Категория",
        description_ru: "Группа товара: basic, industrial или special.",
        kind: FieldKind::Enum(GOOD_CATEGORIES),
        required: true,
        default_hint: "basic",
    },
    FieldSpec {
        key: "base_price",
        label_ru: "Базовая цена",
        description_ru: "Базовая расчётная стоимость единицы товара (> 0).",
        kind: FieldKind::Fixed {
            min_raw: Some(1),
            max_raw: None,
        },
        required: true,
        default_hint: "1.0",
    },
    FieldSpec {
        key: "depletable",
        label_ru: "Истощаемый ресурс",
        description_ru: "Указывает, могут ли запасы товара истощаться.",
        kind: FieldKind::Bool,
        required: false,
        default_hint: "false",
    },
];

const POP_TYPE_FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: "name_ru",
        label_ru: "Название (RU)",
        description_ru: "Отображаемое название типа населения.",
        kind: FieldKind::String,
        required: true,
        default_hint: "Группа населения",
    },
    FieldSpec {
        key: "strata",
        label_ru: "Страта",
        description_ru: "Социальный слой: lower, middle или upper.",
        kind: FieldKind::Enum(POP_STRATA),
        required: true,
        default_hint: "lower",
    },
    FieldSpec {
        key: "color",
        label_ru: "Цвет RGB",
        description_ru: "Цвет группы на диаграммах [r, g, b], 0..=255.",
        kind: FieldKind::ColorRgb,
        required: true,
        default_hint: "[100, 140, 180]",
    },
    FieldSpec {
        key: "political_weight",
        label_ru: "Политический вес",
        description_ru: "Влияние одного Попа на решения (>= 0).",
        kind: FieldKind::Fixed {
            min_raw: Some(0),
            max_raw: None,
        },
        required: true,
        default_hint: "1.0",
    },
    FieldSpec {
        key: "literacy_base",
        label_ru: "Базовая грамотность",
        description_ru: "Стартовая доля грамотности (0.0..=1.0).",
        kind: FieldKind::Fixed {
            min_raw: Some(0),
            max_raw: Some(Fixed64::SCALE),
        },
        required: true,
        default_hint: "0.2",
    },
    FieldSpec {
        key: "tax_efficiency",
        label_ru: "Налоговая эффективность",
        description_ru: "Множитель налоговой отдачи (>= 0).",
        kind: FieldKind::Fixed {
            min_raw: Some(0),
            max_raw: None,
        },
        required: true,
        default_hint: "1.0",
    },
    FieldSpec {
        key: "needs",
        label_ru: "Потребности",
        description_ru: "Таблица товар -> объём потребления (Fixed64).",
        kind: FieldKind::MapRefToFixed {
            target: EntityKind::Good,
            allow_builtin: NO_BUILTINS,
        },
        required: false,
        default_hint: "{}",
    },
    FieldSpec {
        key: "can_promote_to",
        label_ru: "Переходы (promotion)",
        description_ru: "Список целевых pop_type ID для социального лифта.",
        kind: FieldKind::RefList(EntityKind::PopType),
        required: false,
        default_hint: "[]",
    },
    FieldSpec {
        key: "modifier_when_happy",
        label_ru: "Модификатор при довольстве",
        description_ru: "Ссылка на modifier при высоком уровне довольства.",
        kind: FieldKind::Ref(EntityKind::Modifier),
        required: false,
        default_hint: "",
    },
];

const MODIFIER_FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: "name_ru",
        label_ru: "Название (RU)",
        description_ru: "Отображаемое название модификатора.",
        kind: FieldKind::String,
        required: true,
        default_hint: "Модификатор",
    },
    FieldSpec {
        key: "effects",
        label_ru: "Эффекты",
        description_ru: "Набор числовых ключей модификатора (ключ = Fixed64).",
        kind: FieldKind::MapRefToFixed {
            target: EntityKind::Modifier,
            allow_builtin: NO_BUILTINS,
        },
        required: true,
        default_hint: "{ tax_income_mult = 0.05 }",
    },
];

const MECHANIC_FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: "archetype",
        label_ru: "Архетип",
        description_ru: "Тип механики: gauge, button_set, pool, council или situation.",
        kind: FieldKind::Enum(MECHANIC_ARCHETYPES),
        required: true,
        default_hint: "gauge",
    },
    FieldSpec {
        key: "name_ru",
        label_ru: "Название (RU)",
        description_ru: "Отображаемое название механики.",
        kind: FieldKind::String,
        required: true,
        default_hint: "Механика",
    },
    FieldSpec {
        key: "enabled_for",
        label_ru: "Доступна для держав",
        description_ru: "Строка \"all\" или список тегов стран.",
        kind: FieldKind::RefList(EntityKind::Country),
        required: true,
        default_hint: "\"all\"",
    },
    FieldSpec {
        key: "ui_slot",
        label_ru: "Слот интерфейса",
        description_ru: "Точка встраивания в клиенте, например country.mechanics_tab.",
        kind: FieldKind::String,
        required: true,
        default_hint: "country.mechanics_tab",
    },
    FieldSpec {
        key: "min",
        label_ru: "Минимум шкалы",
        description_ru: "Нижняя граница для archetype = \"gauge\", \"pool\" или \"situation\".",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: false,
        default_hint: "0.0",
    },
    FieldSpec {
        key: "max",
        label_ru: "Максимум шкалы",
        description_ru: "Верхняя граница для archetype = \"gauge\", \"pool\" или \"situation\" (strictly > min).",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: false,
        default_hint: "100.0",
    },
    FieldSpec {
        key: "initial",
        label_ru: "Начальное значение",
        description_ru: "Стартовое значение в пределах [min..=max] для gauge/pool/situation.",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: false,
        default_hint: "50.0",
    },
    FieldSpec {
        key: "monthly_drift",
        label_ru: "Месячный дрейф",
        description_ru: "Изменение за месяц: для archetype = \"gauge\" и \"situation\".",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: false,
        default_hint: "0.0",
    },
    FieldSpec {
        key: "monthly_income",
        label_ru: "Месячный доход",
        description_ru: "Месячное начисление накопленного ресурса (archetype = \"pool\").",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: false,
        default_hint: "0.0",
    },
    FieldSpec {
        key: "thresholds",
        label_ru: "Пороги шкалы",
        description_ru: "Список непересекающихся порогов с модификаторами.",
        kind: FieldKind::NestedBlock,
        required: false,
        default_hint: "[]",
    },
    FieldSpec {
        key: "seats",
        label_ru: "Места совета",
        description_ru: "Список мест совета (архетип council) с влиянием и лояльностью.",
        kind: FieldKind::NestedBlock,
        required: false,
        default_hint: "[]",
    },
    FieldSpec {
        key: "phases",
        label_ru: "Фазы кризиса",
        description_ru: "Список фаз (архетип situation) с диапазоном range = [lo, hi].",
        kind: FieldKind::NestedBlock,
        required: false,
        default_hint: "[]",
    },
    FieldSpec {
        key: "initial_influence",
        label_ru: "Начальное влияние",
        description_ru: "Влияние по умолчанию для мест совета (archetype = \"council\").",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: false,
        default_hint: "0.0",
    },
    FieldSpec {
        key: "initial_loyalty",
        label_ru: "Начальная лояльность",
        description_ru: "Лояльность по умолчанию для мест совета (archetype = \"council\").",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: false,
        default_hint: "0.0",
    },
    FieldSpec {
        key: "auto_complete",
        label_ru: "Авто-завершение",
        description_ru: "Для archetype = \"situation\": завершает кризис при auto_complete_at (или max).",
        kind: FieldKind::Bool,
        required: false,
        default_hint: "false",
    },
    FieldSpec {
        key: "auto_complete_at",
        label_ru: "Порог авто-завершения",
        description_ru: "Для archetype = \"situation\": значение, при котором кризис становится неактивным.",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: false,
        default_hint: "100.0",
    },
    FieldSpec {
        key: "actions",
        label_ru: "Действия / указы",
        description_ru: "Список кнопок с ценой, кулдауном и декларативными эффектами.",
        kind: FieldKind::NestedBlock,
        required: false,
        default_hint: "[]",
    },
];

const ENTITY_SCHEMAS: &[EntitySchemaSpec] = &[
    EntitySchemaSpec {
        kind: EntityKind::Defines,
        keyword: "defines",
        label_ru: "Параметры симуляции",
        description_ru: "Глобальные константы и стартовые параметры мира.",
        singleton: true,
        fields: DEFINES_FIELDS,
    },
    EntitySchemaSpec {
        kind: EntityKind::Country,
        keyword: "country",
        label_ru: "Держава",
        description_ru: "Описание игровой державы и её связи с map_owner_id.",
        singleton: false,
        fields: COUNTRY_FIELDS,
    },
    EntitySchemaSpec {
        kind: EntityKind::Good,
        keyword: "good",
        label_ru: "Товар",
        description_ru: "Базовый, промышленный или особый ресурс экономики.",
        singleton: false,
        fields: GOOD_FIELDS,
    },
    EntitySchemaSpec {
        kind: EntityKind::PopType,
        keyword: "pop_type",
        label_ru: "Тип населения",
        description_ru: "Data-driven группа Попов с потребностями и переходами.",
        singleton: false,
        fields: POP_TYPE_FIELDS,
    },
    EntitySchemaSpec {
        kind: EntityKind::Modifier,
        keyword: "modifier",
        label_ru: "Модификатор",
        description_ru: "Именованный набор числовых множителей и сдвигов.",
        singleton: false,
        fields: MODIFIER_FIELDS,
    },
    EntitySchemaSpec {
        kind: EntityKind::Mechanic,
        keyword: "mechanic",
        label_ru: "Механика",
        description_ru: "Механика на базе архетипов gauge, button_set, pool, council или situation.",
        singleton: false,
        fields: MECHANIC_FIELDS,
    },
    EntitySchemaSpec {
        kind: EntityKind::Building,
        keyword: "building",
        label_ru: "Здание",
        description_ru: "Провинциальная постройка с затратами, сырьём и выпуском товаров.",
        singleton: false,
        fields: BUILDING_FIELDS,
    },
];

const BUILDING_CATEGORIES: &[&str] = &["extraction", "industry", "civic", "military"];

const BUILDING_FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: "name_ru",
        label_ru: "Название (RU)",
        description_ru: "Отображаемое название здания.",
        kind: FieldKind::String,
        required: true,
        default_hint: "Новое здание",
    },
    FieldSpec {
        key: "category",
        label_ru: "Категория",
        description_ru: "Назначение здания: extraction, industry, civic или military.",
        kind: FieldKind::Enum(BUILDING_CATEGORIES),
        required: true,
        default_hint: "extraction",
    },
    FieldSpec {
        key: "build_cost_treasury",
        label_ru: "Стоимость (казна)",
        description_ru: "Денежная стоимость постройки или улучшения одного уровня (>= 0).",
        kind: FieldKind::Fixed {
            min_raw: Some(0),
            max_raw: None,
        },
        required: true,
        default_hint: "20.0",
    },
    FieldSpec {
        key: "build_cost_goods",
        label_ru: "Стоимость (товары)",
        description_ru: "Расход товаров на постройку/улучшение одного уровня.",
        kind: FieldKind::MapRefToFixed {
            target: EntityKind::Good,
            allow_builtin: NO_BUILTINS,
        },
        required: false,
        default_hint: "{}",
    },
    FieldSpec {
        key: "inputs",
        label_ru: "Сырьё (в месяц)",
        description_ru: "Потребляемые товары на один уровень здания за месяц.",
        kind: FieldKind::MapRefToFixed {
            target: EntityKind::Good,
            allow_builtin: NO_BUILTINS,
        },
        required: false,
        default_hint: "{}",
    },
    FieldSpec {
        key: "outputs",
        label_ru: "Выпуск (в месяц)",
        description_ru: "Производимые товары на один уровень здания за месяц.",
        kind: FieldKind::MapRefToFixed {
            target: EntityKind::Good,
            allow_builtin: NO_BUILTINS,
        },
        required: false,
        default_hint: "{}",
    },
    FieldSpec {
        key: "upkeep_treasury",
        label_ru: "Содержание (казна/мес)",
        description_ru: "Ежемесячное денежное содержание одного уровня (>= 0).",
        kind: FieldKind::Fixed {
            min_raw: Some(0),
            max_raw: None,
        },
        required: false,
        default_hint: "0.0",
    },
    FieldSpec {
        key: "max_level",
        label_ru: "Макс. уровень",
        description_ru: "Максимальный уровень здания в одной провинции (1..=50).",
        kind: FieldKind::Int {
            min: Some(1),
            max: Some(50),
        },
        required: true,
        default_hint: "5",
    },
];

const EFFECT_ADD_TREASURY_PARAMS: &[FieldSpec] = &[FieldSpec {
    key: "amount",
    label_ru: "Сумма",
    description_ru: "Изменение казны державы (может быть положительным или отрицательным).",
    kind: FieldKind::Fixed {
        min_raw: None,
        max_raw: None,
    },
    required: true,
    default_hint: "10.0",
}];

const EFFECT_ADD_MECHANIC_PARAMS: &[FieldSpec] = &[
    FieldSpec {
        key: "target",
        label_ru: "Целевая шкала",
        description_ru: "Идентификатор механики с архетипом gauge.",
        kind: FieldKind::Ref(EntityKind::Mechanic),
        required: true,
        default_hint: "stability_gauge",
    },
    FieldSpec {
        key: "amount",
        label_ru: "Сдвиг",
        description_ru: "Величина изменения значения шкалы.",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: true,
        default_hint: "10.0",
    },
];

const EFFECT_ADD_MODIFIER_PARAMS: &[FieldSpec] = &[
    FieldSpec {
        key: "modifier",
        label_ru: "Модификатор",
        description_ru: "Идентификатор модификатора из справочника modifiers.",
        kind: FieldKind::Ref(EntityKind::Modifier),
        required: true,
        default_hint: "mod_productivity",
    },
    FieldSpec {
        key: "days",
        label_ru: "Длительность (дней)",
        description_ru: "Срок действия модификатора в днях (>= 1).",
        kind: FieldKind::Int {
            min: Some(1),
            max: Some(36_500),
        },
        required: true,
        default_hint: "180",
    },
];

const EFFECT_VAR_PARAMS: &[FieldSpec] = &[
    FieldSpec {
        key: "var",
        label_ru: "Переменная",
        description_ru: "Идентификатор dynamic_vars.",
        kind: FieldKind::String,
        required: true,
        default_hint: "scrap",
    },
    FieldSpec {
        key: "amount",
        label_ru: "Изменение",
        description_ru: "Прибавка к значению переменной.",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: true,
        default_hint: "1.0",
    },
];

const EFFECT_SET_VAR_PARAMS: &[FieldSpec] = &[
    FieldSpec {
        key: "var",
        label_ru: "Переменная",
        description_ru: "Идентификатор dynamic_vars.",
        kind: FieldKind::String,
        required: true,
        default_hint: "scrap",
    },
    FieldSpec {
        key: "value",
        label_ru: "Новое значение",
        description_ru: "Значение, устанавливаемое переменной.",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: true,
        default_hint: "5.0",
    },
];

const EFFECT_COUNCIL_PARAMS: &[FieldSpec] = &[
    FieldSpec {
        key: "target",
        label_ru: "Совет",
        description_ru: "Идентификатор механики с archetype = \"council\".",
        kind: FieldKind::Ref(EntityKind::Mechanic),
        required: true,
        default_hint: "council_main",
    },
    FieldSpec {
        key: "seat",
        label_ru: "Место совета",
        description_ru: "Необязательный id места; если не задан — применяется ко всем местам.",
        kind: FieldKind::String,
        required: false,
        default_hint: "nobles",
    },
    FieldSpec {
        key: "influence",
        label_ru: "Изменение влияния",
        description_ru: "Прибавка к влиянию места (может быть отрицательной).",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: false,
        default_hint: "1.0",
    },
    FieldSpec {
        key: "loyalty",
        label_ru: "Изменение лояльности",
        description_ru: "Прибавка к лояльности места (может быть отрицательной).",
        kind: FieldKind::Fixed {
            min_raw: None,
            max_raw: None,
        },
        required: false,
        default_hint: "0.05",
    },
];

const EFFECT_TEMPLATES: &[EffectTemplateSpec] = &[
    EffectTemplateSpec {
        key: "add_treasury",
        label_ru: "Изменить казну",
        description_ru: "Прибавляет или списывает средства из казны страны.",
        display_template_ru: "Изменить казну на {amount}",
        params: EFFECT_ADD_TREASURY_PARAMS,
    },
    EffectTemplateSpec {
        key: "add_mechanic_value",
        label_ru: "Изменить шкалу механики",
        description_ru: "Сдвигает значение механики с архетипом gauge.",
        display_template_ru: "Изменить шкалу «{target}» на {amount}",
        params: EFFECT_ADD_MECHANIC_PARAMS,
    },
    EffectTemplateSpec {
        key: "add_modifier",
        label_ru: "Применить модификатор",
        description_ru: "Выдаёт временный модификатор стране на указанное число дней.",
        display_template_ru: "Применить модификатор «{modifier}» на {days} дн.",
        params: EFFECT_ADD_MODIFIER_PARAMS,
    },
    EffectTemplateSpec {
        key: "add_var",
        label_ru: "Изменить dynamic_var",
        description_ru: "Прибавляет значение к динамической переменной.",
        display_template_ru: "Изменить переменную «{var}» на {amount}",
        params: EFFECT_VAR_PARAMS,
    },
    EffectTemplateSpec {
        key: "set_var",
        label_ru: "Задать dynamic_var",
        description_ru: "Устанавливает значение динамической переменной.",
        display_template_ru: "Задать переменной «{var}» значение {value}",
        params: EFFECT_SET_VAR_PARAMS,
    },
    EffectTemplateSpec {
        key: "add_pool",
        label_ru: "Изменить Pool",
        description_ru: "Сдвигает накопленный спецресурс Pool.",
        display_template_ru: "Изменить пул «{target}» на {amount}",
        params: EFFECT_ADD_MECHANIC_PARAMS,
    },
    EffectTemplateSpec {
        key: "add_situation",
        label_ru: "Изменить Situation",
        description_ru: "Сдвигает значение многофазной ситуации.",
        display_template_ru: "Изменить ситуацию «{target}» на {amount}",
        params: EFFECT_ADD_MECHANIC_PARAMS,
    },
    EffectTemplateSpec {
        key: "add_council",
        label_ru: "Изменить Council",
        description_ru: "Сдвигает влияние и/или лояльность мест совета.",
        display_template_ru: "Изменить совет «{target}»",
        params: EFFECT_COUNCIL_PARAMS,
    },
    EffectTemplateSpec {
        key: "add_council_influence",
        label_ru: "Изменить влияние совета",
        description_ru: "Прибавляет влияние месту (или всем местам) совета.",
        display_template_ru: "Изменить влияние совета «{target}» на {amount}",
        params: EFFECT_ADD_MECHANIC_PARAMS,
    },
    EffectTemplateSpec {
        key: "add_council_loyalty",
        label_ru: "Изменить лояльность совета",
        description_ru: "Прибавляет лояльность месту (или всем местам) совета.",
        display_template_ru: "Изменить лояльность совета «{target}» на {amount}",
        params: EFFECT_ADD_MECHANIC_PARAMS,
    },
];

impl SchemaRegistry {
    /// Возвращает встроенную схему движка (Single Source of Truth).
    pub fn builtin() -> Self {
        Self {
            schema_version: 1,
            entities: ENTITY_SCHEMAS,
            effects: EFFECT_TEMPLATES,
        }
    }

    pub fn entity_schema(&self, kind: EntityKind) -> Option<&'static EntitySchemaSpec> {
        self.entities.iter().find(|s| s.kind == kind)
    }

    pub fn effect_template(&self, key: &str) -> Option<&'static EffectTemplateSpec> {
        self.effects.iter().find(|e| e.key == key)
    }

    /// Проверяет AST-объявление по схеме: обязательные поля, неизвестные поля, типы и диапазоны.
    pub fn validate_decl(
        &self,
        decl: &DslDecl,
        path: Option<&Path>,
        report: &mut DiagnosticReport,
    ) -> Option<EntityKind> {
        let path_buf = path.map(Path::to_path_buf);
        let Some(kind) = EntityKind::parse_kind(&decl.kind) else {
            report.push_error_at(
                "DSL_UNKNOWN_KIND",
                format!("Неизвестный тип сущности '{}'", decl.kind),
                path_buf,
                Some(decl.span.line),
                Some(decl.span.column),
                Some(
                    "Допустимы: defines, country, good, pop_type, modifier, mechanic, building."
                        .to_string(),
                ),
            );
            return None;
        };

        let spec = self.entity_schema(kind)?;

        if spec.singleton && decl.id.is_some() {
            report.push_warning_at(
                "DSL_UNEXPECTED_ID",
                format!("Синглтон-блок '{}' не требует идентификатора", spec.keyword),
                path_buf.clone(),
                Some(decl.span.line),
                Some(decl.span.column),
                Some("Используйте синтаксис defines { ... }.".to_string()),
            );
        } else if !spec.singleton {
            match &decl.id {
                Some(id) if !id.trim().is_empty() => {}
                _ => {
                    report.push_error_at(
                        "DSL_MISSING_ID",
                        format!("Для '{}' требуется непустой строковый id", spec.keyword),
                        path_buf.clone(),
                        Some(decl.span.line),
                        Some(decl.span.column),
                        Some(format!("Формат: {} \"my_id\" {{ ... }}.", spec.keyword)),
                    );
                }
            }
        }

        let mut seen_keys: BTreeSet<&str> = BTreeSet::new();
        for field in &decl.fields {
            if let Some(field_spec) = spec.fields.iter().find(|f| f.key == field.key) {
                seen_keys.insert(field_spec.key);
                validate_field_value(field, field_spec, path_buf.clone(), report);
            } else {
                report.push_warning_at(
                    "DSL_UNKNOWN_FIELD",
                    format!(
                        "Неизвестное поле '{}' в '{}' ({})",
                        field.key,
                        spec.keyword,
                        decl.id.as_deref().unwrap_or("singleton")
                    ),
                    path_buf.clone(),
                    Some(field.span.line),
                    Some(field.span.column),
                    Some("Проверьте опечатку в имени поля по схеме (--dump-schema).".to_string()),
                );
            }
        }

        for field_spec in spec.fields {
            if field_spec.required && !seen_keys.contains(field_spec.key) {
                report.push_error_at(
                    "DSL_MISSING_REQUIRED",
                    format!(
                        "В '{}' ({}) пропущено обязательное поле '{}' ({})",
                        spec.keyword,
                        decl.id.as_deref().unwrap_or("singleton"),
                        field_spec.key,
                        field_spec.label_ru
                    ),
                    path_buf.clone(),
                    Some(decl.span.line),
                    Some(decl.span.column),
                    Some(format!(
                        "Добавьте поле: {} = {}",
                        field_spec.key, field_spec.default_hint
                    )),
                );
            }
        }

        Some(kind)
    }
}

/// Конвертирует `DslValue::Fixed` или `DslValue::Int` в `Fixed64` с проверкой переполнения.
pub(crate) fn value_as_fixed(val: &DslValue) -> Result<Fixed64, &'static str> {
    match val {
        DslValue::Fixed(f) => Ok(*f),
        DslValue::Int(i) => (*i as i128)
            .checked_mul(Fixed64::SCALE as i128)
            .and_then(|raw| i64::try_from(raw).ok())
            .map(Fixed64::from_raw)
            .ok_or("значение выходит за диапазон Fixed64"),
        _ => Err("ожидалось число (int или Fixed64)"),
    }
}

fn validate_field_value(
    field: &DslField,
    spec: &FieldSpec,
    path: Option<std::path::PathBuf>,
    report: &mut DiagnosticReport,
) {
    match spec.kind {
        FieldKind::String | FieldKind::LocKey | FieldKind::Ref(_) => {
            if !matches!(field.value, DslValue::String(_)) {
                push_type_mismatch(field, spec, "строка", path, report);
            }
        }
        FieldKind::Bool => {
            if !matches!(field.value, DslValue::Bool(_)) {
                push_type_mismatch(field, spec, "bool (true/false)", path, report);
            }
        }
        FieldKind::Int { min, max } => {
            let DslValue::Int(v) = field.value else {
                push_type_mismatch(field, spec, "целое число", path, report);
                return;
            };
            if let Some(lo) = min
                && v < lo
            {
                report.push_error_at(
                    "DSL_VALUE_OUT_OF_RANGE",
                    format!("Поле '{}' = {} меньше минимума {}", field.key, v, lo),
                    path,
                    Some(field.span.line),
                    Some(field.span.column),
                    Some(format!("Укажите целое число >= {}.", lo)),
                );
            } else if let Some(hi) = max
                && v > hi
            {
                report.push_error_at(
                    "DSL_VALUE_OUT_OF_RANGE",
                    format!("Поле '{}' = {} больше максимума {}", field.key, v, hi),
                    path,
                    Some(field.span.line),
                    Some(field.span.column),
                    Some(format!("Укажите целое число <= {}.", hi)),
                );
            }
        }
        FieldKind::Fixed { min_raw, max_raw } => match value_as_fixed(&field.value) {
            Ok(val) => {
                if let Some(lo) = min_raw
                    && val.raw() < lo
                {
                    report.push_error_at(
                        "DSL_VALUE_OUT_OF_RANGE",
                        format!(
                            "Поле '{}' = {} меньше минимума {}",
                            field.key,
                            format_fixed64(val),
                            format_fixed64(Fixed64::from_raw(lo))
                        ),
                        path,
                        Some(field.span.line),
                        Some(field.span.column),
                        Some(format!(
                            "Укажите значение >= {}.",
                            format_fixed64(Fixed64::from_raw(lo))
                        )),
                    );
                } else if let Some(hi) = max_raw
                    && val.raw() > hi
                {
                    report.push_error_at(
                        "DSL_VALUE_OUT_OF_RANGE",
                        format!(
                            "Поле '{}' = {} больше максимума {}",
                            field.key,
                            format_fixed64(val),
                            format_fixed64(Fixed64::from_raw(hi))
                        ),
                        path,
                        Some(field.span.line),
                        Some(field.span.column),
                        Some(format!(
                            "Укажите значение <= {}.",
                            format_fixed64(Fixed64::from_raw(hi))
                        )),
                    );
                }
            }
            Err(reason) => {
                report.push_error_at(
                    "DSL_TYPE_MISMATCH",
                    format!(
                        "Поле '{}' ({}): {} (получено: {})",
                        field.key,
                        spec.label_ru,
                        reason,
                        field.value.type_name_ru()
                    ),
                    path,
                    Some(field.span.line),
                    Some(field.span.column),
                    Some(format!("Пример значения: {}", spec.default_hint)),
                );
            }
        },
        FieldKind::ColorRgb => match &field.value {
            DslValue::List(items) if items.len() == 3 => {
                for item in items {
                    match item {
                        DslValue::Int(c) if (0..=255).contains(c) => {}
                        DslValue::Int(c) => {
                            report.push_error_at(
                                "DSL_VALUE_OUT_OF_RANGE",
                                format!("Компонента цвета {} вне диапазона 0..=255", c),
                                path.clone(),
                                Some(field.span.line),
                                Some(field.span.column),
                                Some("Каждый канал RGB должен быть от 0 до 255.".to_string()),
                            );
                        }
                        other => {
                            report.push_error_at(
                                "DSL_TYPE_MISMATCH",
                                format!(
                                    "Компонента RGB должна быть целым числом (получено: {})",
                                    other.type_name_ru()
                                ),
                                path.clone(),
                                Some(field.span.line),
                                Some(field.span.column),
                                Some("Пример цвета: [70, 145, 220].".to_string()),
                            );
                        }
                    }
                }
            }
            _ => push_type_mismatch(
                field,
                spec,
                "список из 3 целых чисел [r, g, b]",
                path,
                report,
            ),
        },
        FieldKind::Enum(allowed) => match &field.value {
            DslValue::String(s) => {
                if !allowed.contains(&s.as_str()) {
                    report.push_error_at(
                        "DSL_VALUE_OUT_OF_RANGE",
                        format!(
                            "Недопустимое значение '{}' для поля '{}' (допустимы: {})",
                            s,
                            field.key,
                            allowed.join(", ")
                        ),
                        path,
                        Some(field.span.line),
                        Some(field.span.column),
                        Some(format!("Выберите одно из: {}.", allowed.join(" | "))),
                    );
                }
            }
            _ => push_type_mismatch(field, spec, "строка из перечисления", path, report),
        },
        FieldKind::RefList(target) => match &field.value {
            DslValue::String(s) if field.key == "enabled_for" && s == "all" => {}
            DslValue::List(items) => {
                for item in items {
                    if !matches!(item, DslValue::String(_)) {
                        report.push_error_at(
                            "DSL_TYPE_MISMATCH",
                            format!(
                                "Элемент списка '{}' (ссылка на {}) должен быть строкой",
                                field.key,
                                target.as_str()
                            ),
                            path.clone(),
                            Some(field.span.line),
                            Some(field.span.column),
                            Some("Пример: [\"id_1\", \"id_2\"].".to_string()),
                        );
                    }
                }
            }
            _ => {
                let expected = if field.key == "enabled_for" {
                    "\"all\" или список строковых тегов"
                } else {
                    "список строковых ID"
                };
                push_type_mismatch(field, spec, expected, path, report);
            }
        },
        FieldKind::MapRefToFixed { .. } => match &field.value {
            DslValue::Block(entries) => {
                for entry in entries {
                    if let Err(reason) = value_as_fixed(&entry.value) {
                        report.push_error_at(
                            "DSL_TYPE_MISMATCH",
                            format!(
                                "В таблице '{}' ключ '{}': {} (получено: {})",
                                field.key,
                                entry.key,
                                reason,
                                entry.value.type_name_ru()
                            ),
                            path.clone(),
                            Some(entry.span.line),
                            Some(entry.span.column),
                            Some("Используйте формат ключ = 1.0.".to_string()),
                        );
                    }
                }
            }
            _ => push_type_mismatch(field, spec, "блок { ключ = число }", path, report),
        },
        FieldKind::NestedBlock => match &field.value {
            DslValue::Block(_) => {}
            DslValue::List(items) => {
                for item in items {
                    if !matches!(item, DslValue::Block(_)) {
                        report.push_error_at(
                            "DSL_TYPE_MISMATCH",
                            format!(
                                "Элемент поля '{}' должен быть вложенным блоком {{ ... }}",
                                field.key
                            ),
                            path.clone(),
                            Some(field.span.line),
                            Some(field.span.column),
                            Some("Формат: [{ ... }, { ... }].".to_string()),
                        );
                    }
                }
            }
            _ => push_type_mismatch(
                field,
                spec,
                "блок { ... } или список блоков [{ ... }]",
                path,
                report,
            ),
        },
    }
}

fn push_type_mismatch(
    field: &DslField,
    spec: &FieldSpec,
    expected: &str,
    path: Option<std::path::PathBuf>,
    report: &mut DiagnosticReport,
) {
    report.push_error_at(
        "DSL_TYPE_MISMATCH",
        format!(
            "Поле '{}' ({}): ожидалось {}, получено {}",
            field.key,
            spec.label_ru,
            expected,
            field.value.type_name_ru()
        ),
        path,
        Some(field.span.line),
        Some(field.span.column),
        Some(format!("Пример значения: {}", spec.default_hint)),
    );
}
