# STATUS.md — Текущее состояние движка

**Обновлено:** 2026-12-30 | **Этап Roadmap:** Этап 3.2 (Задача #8 — Рантайм экономики Попов и механик) — завершён

## Работает и покрыто тестами
- Развёрнут 6-крейтовый Cargo workspace (`core_sim`, `vfs_parser`, `net_lockstep`, `editor_ui`, `render_client`, `sim_observer`) с MSRV `1.95` и единой связкой `wgpu 30.0.2` + `egui 0.38.1` + `winit 0.30.13` + `glam 0.34.4`.
- Нейтральные плейсхолдеры **`4X Sandbox`** (`project.toml`, заголовок окна, инспектор `editor_ui`, `Держава 1..5`, `Провинция #N`, `Море #N`, `good_*`, `pop_*`, `mod_*`, `mech_*`).
- **`core_sim` (мутации, Попы, механики):**
  - `src/ids.rs`, `src/command.rs`: `#[repr(transparent)]` ID и Lockstep-ready `Command` (`SetProvinceOwner`, `SetProvinceTaxBase`, `SetCountryTaxRate`, `AdjustCountryTreasury`, `TriggerMechanicAction`) с атомарными проверками и расширенным `CommandError`.
  - `src/rules.rs`: числовой `SimRules` (без `String` и `HashMap`), `SimDefines`, `ModifierBundle`, `GoodRule`, `PopTypeRule`, `ModifierRule`, `GaugeThresholdRule`, `EffectRule`, `MechanicActionRule`, `MechanicRule` (`Gauge` + `ButtonSet`), `compute_hash()`.
  - `src/pops.rs`: CSR SoA-хранилище `PopStore` (`offsets`, `type_id`, `size`, `growth_accum`, `wealth`, `happiness`, `literacy`, независимый `wealth_ledger`, `last_cross_ledger_mismatch`).
  - `src/mechanics.rs`: `ActiveMechanics` (`gauges`, `cooldowns`, `timed_modifiers`, `country_modifiers`, плоская матрица `country_goods`), `recompute_modifiers`, `tick_day`, `tick_month_gauges`.
  - `WorldState`: 3-фазный `step_month_with_pops` (с `allocate_largest_remainder_with_scratch` и двойным аудитом `EconLedger`), сохранённый быстрый путь `step_month_legacy` при пустом `PopStore`, `rules` и `mechanics` в `SubsystemHashes`.
  - Бенчмарк `sim_3650_days_10k_provinces`: **`197.38 ms`** (`[196.22 ms 197.38 ms 197.67 ms]`, без регрессии: `p = 0.07`).
- **`vfs_parser` (DSL, Schema, Catalog, SimBridge):**
  - `src/dsl.rs`, `src/schema.rs`, `src/catalog.rs`: Zero-Panic `.dsl`-парсер/форматтер без `float`, `SchemaRegistry`, `CompiledCatalog`, `CatalogRevision` и перекрёстная валидация с `LoadedMap`.
  - `src/sim_bridge.rs`: чистая компиляция `build_sim_rules` (`CompiledCatalog -> SimRules`), детерминированный `build_initial_pops` и `configure_world_from_catalog`.
- **Стартовый DSL-контент (`1 сущность = 1 файл`):**
  - `game/common/` и `mods/test_mod/common/` не изменялись (`simulation_checksum` базы сохранён).
- **Валидация и Smoke-прогон (`sim_observer`):**
  - `--validate`: `files=30 provinces=124 (land=104, sea=20) edges=328 countries=5 goods=3 pop_types=3 modifiers=3 mechanics=2 catalog_rev=0x61dd3d1d066be6cb rules_hash=0x8a99f04bc9f41854 simulation_checksum=0x634764bbc4fbb979 client_assets_checksum=0xb9994b92f1ed3a86`.
  - `--validate --strict --mod test_mod`: `files=32 ... countries=5 goods=4 pop_types=3 modifiers=3 mechanics=2 catalog_rev=0xc74e844bc4a37355 rules_hash=0x8958eb57f8a05422 simulation_checksum=0x2c289d962a61aa66 client_assets_checksum=0xb9994b92f1ed3a86`.
  - `--smoke-sim 12`: `pop=244740->248999`, `total_treasury=585.0000->1026.7312`, `mech_stability=64.0000`, `ledgers: None / None / None`.
  - `--smoke-sim 12 --mod test_mod`: `pop=244740->249321`, `total_treasury=585.0000->1066.9026`, `goods=4`, `mech_stability=65.8000`, `ledgers: None / None / None`.
- **Интеграция `render_client` / `editor_ui`:**
  - `EngineSession` компилирует `SimRules`, инициализирует `PopStore` и `ActiveMechanics`, передаёт население/товары/шкалы/кнопки/модификаторы в `InspectorSnapshot` и обрабатывает `trigger_action` через `Command::TriggerMechanicAction`.
  - В `editor_ui` добавлена сворачиваемая секция `Население и механики`; сборка `--no-default-features` полностью вырезает `editor_ui` и `egui*`.
- **Графика и Look-Dev (Этап 2.3 + 2.4, без изменений):**
  - `game/map/mirror_basin` (`1024×512`, 124 пров., 328 рёбер), `game/gfx/terrain/`, шейдеры `*.wgsl` и `borders.rs` не тронуты (`client_assets_checksum = 0xb9994b92f1ed3a86` неизменен).
- **Тесты (`just verify`):** **68 passed, 0 failed** (включая `pops_mechanics_tests.rs` и `sim_bridge_tests.rs`).

## В работе прямо сейчас
- Нет активного незавершённого кода.

## Известные проблемы / Хвосты
- Переход на `wgpu 31` отложен до выхода совместимого `egui-wgpu`.
- Manifest-предупреждения Cargo о заранее добавленных в workspace/крейты неиспользуемых зависимостях (`slotmap`, `zstd`, `cosmic-text`, `taffy`, `notify`, `net_lockstep` и др.).

## Последний Handoff
- Завершена Задача #8 (Этап 3.2): числовой `SimRules`, CSR `PopStore` (SoA) с двойным аудитом `EconLedger`, `ModifierBundle`, рантайм `ActiveMechanics` (`Gauge` + `ButtonSet` + запасы товаров), атомарный `Command::TriggerMechanicAction`, мост `vfs_parser::sim_bridge`, `sim_observer --smoke-sim <months>` и секция `Население и механики` в `render_client`/`editor_ui`.
- Графика, шейдеры, `game/gfx/terrain/`, `game/map/mirror_basin/` и `game/common/*.dsl` не затронуты (`client_assets_checksum = 0xb9994b92f1ed3a86`, `simulation_checksum = 0x634764bbc4fbb979` неизменны).
- Следующий логичный шаг: Задача #9 (полноценный интерфейс редактора на `egui_dock` и визуальное редактирование DSL/сущностей).
