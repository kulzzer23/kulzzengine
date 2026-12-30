# STATUS.md — Текущее состояние движка

**Обновлено:** 2026-12-30 | **Этап Roadmap:** Этап 3.1 (Задача #7 — Фундамент контента и мутаций) — завершён

## Работает и покрыто тестами
- Развёрнут 6-крейтовый Cargo workspace (`core_sim`, `vfs_parser`, `net_lockstep`, `editor_ui`, `render_client`, `sim_observer`) с MSRV `1.95` и единой связкой `wgpu 30.0.2` + `egui 0.38.1` + `winit 0.30.13` + `glam 0.34.4`.
- Нейтральные плейсхолдеры **`4X Sandbox`** (`project.toml`, заголовок окна, инспектор `editor_ui`, `Держава 1..5`, `Провинция #N`, `Море #N`, `good_*`, `pop_*`, `mod_*`, `mech_*`).
- **`core_sim` (мутации и ID):**
  - `src/ids.rs`: `#[repr(transparent)]` ID (`CountryId`, `GoodId`, `PopTypeId`, `ModifierId`, `MechanicId`, `VarKeyId`).
  - `src/command.rs`: Lockstep-ready `Command` (`SetProvinceOwner`, `SetProvinceTaxBase`, `SetCountryTaxRate`, `AdjustCountryTreasury`), `CommandEnvelope`, `CommandError`, `CommandOutcome` (без `String`).
  - `WorldState`: `country_tax_rates` (применяется 1 раз на страну в `step_month`, по умолчанию `1.0000`), `command_seq`, атомарный `apply_command`. Оба поля включены в `SubsystemHashes`.
  - Бенчмарк `sim_3650_days_10k_provinces`: **`201.72 ms`** (`[200.35 ms 201.72 ms 202.06 ms]`, без значимой регрессии: `p = 0.07`).
- **`vfs_parser` (DSL, Schema, Catalog):**
  - `src/vfs.rs`: добавлены `layer_order` и `layer_rank` для разрешения переопределений сущностей по слоям модов.
  - `src/dsl.rs`: Zero-Panic рекурсивный парсер и форматтер `.dsl` с `leading_comments`, `trailing_comments`, `Span { line, column }` и строгим строковым `parse_fixed64` / `format_fixed64` (без `f32`/`f64`).
  - `src/schema.rs`: `SchemaRegistry` (`Single Source of Truth`), `EffectTemplateSpec` (`add_treasury`, `add_mechanic_value`, `add_modifier`) с `display_template_ru`, валидатор полей и выгрузка JSON через `sim_observer --dump-schema`.
  - `src/catalog.rs`: `CompiledCatalog` (`DefinesDef`, `CountryDef`, `GoodDef`, `PopTypeDef`, `ModifierDef`, `MechanicDef` с `Gauge` и `ButtonSet`), `CategoryChecksums`, `CatalogChanged`, `CatalogRevision`, разрешение дублей (`DSL_DUPLICATE_ID` / `DSL_ID_OVERRIDDEN`), строгая перекрёстная валидация ссылок и покрытия `LoadedMap.owner_id ↔ CountryDef.map_owner_id`, хелпер `to_country_init_arrays`.
- **Стартовый DSL-контент (`1 сущность = 1 файл`):**
  - `game/common/`: `defines.dsl`, `countries/c01..c05.dsl`, `goods/` (3), `pop_types/` (3), `modifiers/` (3), `mechanics/` (`mech_stability` `Gauge`, `mech_policy_decrees` `ButtonSet`).
  - `mods/test_mod/common/`: `defines.dsl` (перекрытие по пути), `goods/test_commodity.dsl` (новый товар), `modifiers/test_override_stability.dsl` (переопределение `mod_stability_high` через другой файл).
- **Валидация (`sim_observer`):**
  - `--validate`: `files=30 provinces=124 (land=104, sea=20) edges=328 countries=5 goods=3 pop_types=3 modifiers=3 mechanics=2 catalog_rev=0x61dd3d1d066be6cb simulation_checksum=0x634764bbc4fbb979 client_assets_checksum=0xb9994b92f1ed3a86`.
  - `--validate --strict --mod test_mod`: `files=32 ... countries=5 goods=4 pop_types=3 modifiers=3 mechanics=2 catalog_rev=0xc74e844bc4a37355 simulation_checksum=0x2c289d962a61aa66 client_assets_checksum=0xb9994b92f1ed3a86` (`[INFO][DSL_ID_OVERRIDDEN]`).
- **Интеграция `render_client` (`session.rs`):**
  - `EngineSession` загружает `CompiledCatalog` (без паники при ошибках каталога) и берёт имена держав из каталога с fallback на `country_name`.
  - `cycle_selected_owner` переведён на `self.world.apply_command(&Command::SetProvinceOwner { ... })`.
- **Графика и Look-Dev (Этап 2.3 + 2.4, без изменений в Задаче #7):**
  - `game/map/mirror_basin` (`1024×512`, 124 пров., 328 рёбер) и `game/gfx/terrain/` не тронуты (`client_assets_checksum = 0xb9994b92f1ed3a86` неизменен).
  - `shaders/backdrop.wgsl`, `map.wgsl`, `water.wgsl`, `border.wgsl`, `props.wgsl` + секция `Визуал и свет` в `editor_ui`.
- **Тесты (`just verify`):** **61 passed, 0 failed** (`core_sim`: 19, `vfs_parser`: 21, `render_client`: 21).

## В работе прямо сейчас
- Нет активного незавершённого кода.

## Известные проблемы / Хвосты
- Переход на `wgpu 31` отложен до выхода совместимого `egui-wgpu`.
- Manifest-предупреждения Cargo о заранее добавленных в workspace/крейты неиспользуемых зависимостях (`slotmap`, `zstd`, `cosmic-text`, `taffy`, `notify`, `net_lockstep` и др.).

## Последний Handoff
- Завершена Задача #7 (Этап 3.1): типизированные `Command` и `country_tax_rates` в `core_sim`, Zero-Panic `.dsl`-парсер/форматтер без `float`, `SchemaRegistry`, `CompiledCatalog` с `CatalogRevision` и перекрёстной валидацией с `LoadedMap`, стартовый нейтральный DSL-контент (`1 сущность = 1 файл`), расширенный `mods/test_mod`, интеграция в `sim_observer` (`--validate` / `--dump-schema`) и `render_client/src/session.rs`.
- Графика, шейдеры, `game/gfx/terrain/` и файлы `game/map/mirror_basin/` не затронуты (`client_assets_checksum = 0xb9994b92f1ed3a86` сохранён).
- Следующий логичный шаг: Этап 3.2 (Задача #8 — рантайм `ActiveMechanics` / модификаторов / команд действий механик).
