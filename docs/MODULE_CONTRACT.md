# Контракт модулей KulzzEngine (Micro-Godot v2)

## Не читать в сессии модуля
`docs/DESIGN_DOC.md`, `docs/STATUS.md`, `Cargo.lock`, `crates/core_sim/src/world.rs` целиком,
`crates/vfs_parser/src/catalog/`, `crates/game_ui/*`, `crates/editor_ui/*`,
`crates/render_client/src/session/`, `game/gfx/*`, чужие модули.

## Инварианты
- `core_sim`: только детерминированная математика; без FS, сети, GPU, окна и внешних зависимостей.
- Запрещены `f32`/`f64`, `HashMap`/`HashSet`, `Instant`, случайные сиды вне ядра.
- Только `Fixed64` и `i128` промежуточно; запрещены `.unwrap()`, `.expect()`, `panic!()` вне тестов.
- Экономика только через `EconLedger::apply_source/apply_sink/apply_transfer` и `ReasonCode::ModuleEffect`.
- Модули не импортируют друг друга; связь: `GameSignal`, `ModifierSink`, `dynamic_vars`.
- PowerShell 5.1: одна простая команда; не использовать `&&`, `||`, `ls -la`, `2>/dev/null`.
- Файлы: UTF-8 без BOM.

## Идентификаторы
`ModuleId(u32)`, `OpId(u16)`, FNV-1a: init `0x811c9dc5`, prime `0x01000193`.
```rust
pub const fn module_id_from_slug(slug: &str) -> u32;
```
`ModuleCmd { module: ModuleId, op: OpId, schema_ver: u16, actor: CountryId, len: u8, payload: [u8; 64] }`.
`len` ограничивается `u8::min` от заявленной длины, размера payload и 64.
Команда входит только через `Command::Module(ModuleCmd)`.

`OpSpec { op, name: &'static str, label_ru: &'static str, params: &'static [ParamSpec] }`.
`ParamSpec { name, label_ru }`.
`ModuleManifest { id, slug, version, name_ru, depends_on, priority, tick_mask }`.

## TickMask
```rust
pub struct TickMask(u8);
impl TickMask {
 pub const DAY: Self = Self(1);
 pub const MONTH: Self = Self(2);
 pub const YEAR: Self = Self(4);
 pub const SIGNALS_ONLY: Self = Self(8);
}
```
`DAY` получает только `DayTick`, `MONTH` — только `MonthTick`, `SIGNALS_ONLY` получает игровые
и `Custom` сигналы. `YEAR` зарезервирован: в `GameSignal` нет `YearTick`, пока не используйте.

## Сигналы
`DayTick { day }`, `MonthTick { day }`, `WarDeclared { a, b }`, `PeaceMade { a, b }`,
`ProvinceCaptured { prov, by, from }`, `BattleFinished { prov, winner, loser }`,
`ArmyDisbanded { army_id, owner, home_prov }`, `EventResolved { country, event_id, option_idx }`,
`Custom { source, tag, country, province, value }`.
Очередь `WorldCore::signal_queue` имеет бюджет 128 сигналов за проход.

## Модификаторы
`ModifierSlot`: `TaxEfficiency`, `StabilityDrift`, `PopGrowth`, `LevyRatio`, `ArmyMorale`, `SupplyLimit`.
Активен только `StabilityDrift`; остальные зарезервированы до подключения к реальным формулами.
`ModifierSink { country: Option<CountryId>, entries: BTreeMap<(ModuleId, ModifierSlot), Fixed64> }`.

## Мир
`WorldRead` содержит `day`, `countries`, `provinces`, `pops`, `wars`, `forts`, `armies`,
`dynamic_vars`, `rules`; методы `war_flags`, `read_var`.
`WorldCtx` содержит `&mut WorldCore`; прямого мутабельного treasury нет.
```rust
pub fn treasury(&self, country: CountryId) -> Fixed64;
pub fn credit_treasury(&mut self, country: CountryId, amount: Fixed64)
    -> Result<(), EconError>;
pub fn debit_treasury(&mut self, country: CountryId, amount: Fixed64)
    -> Result<(), EconError>;
pub fn add_var(&mut self, country: CountryId, var_id: VarKeyId, delta: Fixed64);
pub fn set_var(&mut self, country: CountryId, var_id: VarKeyId, value: Fixed64);
pub fn enqueue_event(&mut self, country: CountryId, event_id: EventId) -> bool;
pub fn emit_signal(&mut self, signal: GameSignal);
```

## Кодек
LE числа: `u8/u16/u32/u64/i64`, `bool`, `Fixed64`, `CountryId`, `ProvinceId`, `&str`.
`BinWriter::write_str` обрезает до границы UTF-8 в пределах `u16::MAX`.
`BinReader` границобезопасен и возвращает `Option`.
Save host: magic `0x4d4f_4453`, version `1`, count; чанки `slug_len/slug/saved_id/saved_ver/payload_len/payload`.
Неизвестные чанки лежат в `BTreeMap<String,(u32,u16,Vec<u8>)>` `(saved_id,saved_ver,payload)`.
Полная загрузка сначала собирает opaque в временную карту и коммитит карту только при успехе.

## Конфигурация и UI
`FieldKind::Bool { default: bool }`, `Int { min,max,default }`, `Fixed { min,max,default }`,
`Text { default }`, `Enum { variants,default }`.
UI живые строки: `String`; кнопка хранит `Vec<String>` подсказок.
`UiModulePanel { module_id, slug, title_ru, subtitle_ru: String, items }`.
`UiModuleItem`: `Text`, `Stat`, `Progress`, `Button`, `Divider`.
`ModuleDiag { ok, messages: Vec<String> }`.
`UiTone`: `Positive`, `Neutral`, `Warning`, `Danger`.
`UiModuleItem::Text { text }`, `Stat { label,value,delta,tone }`,
`Progress { label,value,max,tone }`, `Button { label,cmd,enabled,cost_text,tooltip_lines }`.
`ModuleMapObject::Province { prov,tag }` или `Relation { a,b,t }`.

## Полный trait
```rust
pub trait SimModule: Send + Sync {
 fn manifest(&self) -> ModuleManifest;
 fn ops(&self) -> &'static [OpSpec];
 fn config_schema(&self) -> &'static [FieldSpec];
 fn apply_config(&mut self, values: &[ConfigValue]) -> bool { true }
 fn contribute_modifiers(&self, country: CountryId, read: &WorldRead<'_>, sink: &mut ModifierSink) {}
 fn on_signal(&mut self, signal: &GameSignal, ctx: &mut WorldCtx<'_>) {}
 fn handle_cmd(&mut self, cmd: &ModuleCmd, ctx: &mut WorldCtx<'_>)
  -> Result<CommandOutcome, CommandError>;
 fn state_hash(&self) -> u64;
 fn save_state(&self, out: &mut BinWriter);
 fn load_state(&mut self, input: &mut BinReader<'_>, saved_ver: u16,
  remap: &IdRemapView<'_>) -> Result<(), ModuleLoadError>;
 fn export_panel(&self, viewer: CountryId, read: &WorldRead<'_>) -> UiModulePanel;
 fn map_objects(&self, read: &WorldRead<'_>) -> Vec<ModuleMapObject> { Vec::new() }
 fn validate(&self, read: &WorldRead<'_>) -> ModuleDiag;
}
```

## Список хозяйства
`WorldCtx::debit_treasury` для списания:
```rust
match ctx.debit_treasury(CountryId(0), Fixed64::from_int(10)) {
 Ok(()) => Ok(CommandOutcome::Applied),
 Err(crate::EconError::InsufficientFunds) => Err(CommandError::InsufficientFunds),
 Err(err) => Err(CommandError::Econ(err)),
}
```
Начисление: `credit_treasury(..., ReasonCode::ModuleEffect)` внутри SDK автоматически.

## ModuleHost
Проверяет уникальные slug/id и топологию зависимостей; сортировка `(priority, slug)`.
Ошибки: `UnknownDependency`, `DependencyCycle`, `DuplicateSlug`, `DuplicateModuleId`.
Геттеры: `manifests()`, `config_schema_by_slug()`, `ops_by_slug()`,
`manifest_by_slug()`, `map_objects_all()`, `module_hashes()`, `combined_hash()`.
Сейвы: `save_all_bytes/load_all_bytes`.
`ModuleHost: Clone` сохраняет state через `save_all_bytes` и восстанавливает в новом хосте через
`register_all_modules`/`load_all_bytes`; `PartialEq` сравнивает `combined_hash` и opaque chunks.

## Ошибки и идентификация
`ModuleLoadError`: `Truncated`, `BadMagic`, `BadVersion`, `UnknownEncoding`.
`ModuleInitError`: `DuplicateSlug`, `DuplicateModuleId`, `UnknownDependency`, `DependencyCycle`.
`CommandOutcome`: `Applied`, `NoOp`.
Основные `CommandError`: `InvalidCountry`, `InvalidMechanic`, `InsufficientFunds`,
`ActionOnCooldown`, `Econ(EconError)`, `Overflow`.

## Добавление модуля
`common/modules/<slug>.dsl`:
```text
module "<slug>" {
    field_name = value
}
```
Ключи проверяются по `config_schema_by_slug`; неизвестные поля — ошибка, типы и enum — строгие,
`Int`/`Fixed` обязаны попадать в `min..=max`, отсутствующие поля получают default из схемы.
Файл отсутствует — модуль остаётся на defaults.

1. `python tools/new_module.py <slug>`; не редактируйте `_template.rs` ради шаблонного поведения.
2. В `modules/mod.rs` добавьте `mod` и регистрацию в `register_all_modules`.
3. Проверьте: `cargo test -p core_sim --test module_contract_tests`, `cargo test -p core_sim`,
`cargo clippy -p core_sim --all-targets -- -D warnings`.
