# Активная задача: Задача #7 (Этап 3.1) — Фундамент контента и мутаций

**Цель:** Внедрить типизированные Lockstep-ready команды `Command` в `core_sim` с атомарным `apply_command` и страновыми налоговыми ставками, собственный Zero-Panic `.dsl`-парсер и форматтер (без `float`, со спанами и комментариями) в `vfs_parser`, декларативную `SchemaRegistry`, `CompiledCatalog` (`countries`, `goods`, `pop_types`, `modifiers`, `mechanics` `Gauge` + `ButtonSet`), `CatalogRevision` и перекрёстную валидацию с `LoadedMap`.

## Чек-лист
- [x] Шаг 0: Cold-Start, проверка `STATUS.md`, `DECISIONS.md`, `git log`, `core_sim`, `vfs_parser`, `sim_observer`, `session.rs`.
- [x] Шаг 1: Обновить `docs/tasks/active_task.md` без добавления новых внешних зависимостей.
- [x] Шаг 2 (`core_sim`): `src/ids.rs` (`GoodId`, `PopTypeId`, `ModifierId`, `MechanicId`, `VarKeyId`, `CountryId`), `src/command.rs` (`Command`, `CommandEnvelope`, `CommandError`, `CommandOutcome`), поля `country_tax_rates` и `command_seq` в `WorldState`, хук налогов в `step_month`, атомарный `apply_command`.
- [x] Шаг 3 (`vfs_parser`): `layer_order` в `VfsRoot`, `src/dsl.rs` (`parse_fixed64`, парсер и lossless-форматтер со спанами и комментариями), `src/schema.rs` (`SchemaRegistry`, `EffectTemplateSpec`, валидатор полей), `src/catalog.rs` (`CompiledCatalog`, разрешение слоёв/дублей, `CategoryChecksums`, `CatalogRevision`, перекрёстная валидация ссылок и `LoadedMap`).
- [x] Шаг 4: Нейтральный стартовый DSL-контент в `game/common/` (`1 сущность = 1 файл`: `defines`, `c01..c05`, 3 товара, 3 типа Попов, 3 модификатора, 1 `Gauge`, 1 `ButtonSet`) и расширение `mods/test_mod/` (новый товар + переопределение модификатора через другой путь).
- [x] Шаг 5: Интеграция в `sim_observer` (`--validate` + `--dump-schema`) и `render_client/src/session.rs` (`cycle_selected_owner` через `Command::SetProvinceOwner`, загрузка `CompiledCatalog`).
- [x] Шаг 6: Тесты `core_sim/tests/command_tests.rs`, `vfs_parser/tests/dsl_catalog_tests.rs`, проверки `just verify`, `just validate`, `just validate-mod`, `cargo check -p render_client --no-default-features`, `cargo build -p render_client`, `sim_tick` бенчмарк, аудит инвариантов.
- [x] Обновить `docs/DECISIONS.md`, `docs/STATUS.md`, `docs/tasks/active_task.md`.

## Критерии приёмки
1. В `core_sim`: ноль `f32`/`f64`, `HashMap`/`HashSet`, FS, сети, окна, `wgpu`, `.unwrap()`/`.expect()`/`panic!()` вне тестов, `#[allow(clippy::...)]`, `String` в `WorldState`/`Command`, `#[cfg(debug_assertions)]` в полях `WorldState`/`EconLedger`.
2. В `vfs_parser`: строго Zero-Panic, `BTreeMap`/`BTreeSet`/отсортированные `Vec`, ноль `wgpu`/`winit`/`egui`, ноль `f32`/`f64` в `parse_fixed64`.
3. Графика, шейдеры, `game/gfx/terrain/` и PNG/TOML в `game/map/mirror_basin/` не изменены (`client_assets_checksum = 0xb9994b92f1ed3a86` неизменен).
4. Все новые и существующие тесты (61/61), валидаторы, `--dump-schema`, `--no-default-features` и сборка `render_client` проходят без ошибок.
