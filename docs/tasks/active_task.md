# Активная задача: Задача #8 (Этап 3.2) — Рантайм экономики Попов и механик

**Цель:** Скомпилировать `CompiledCatalog` в числовой `SimRules` (без `String` и `HashMap` в `core_sim`), внедрить CSR-хранилище `PopStore` (SoA) с двойным аудитом `EconLedger`, `ModifierBundle` и рантайм `ActiveMechanics` (`Gauge` + `ButtonSet`), расширить `Command` атомарным `TriggerMechanicAction` и подключить живой вывод/кнопки в `sim_observer`, `render_client` и `editor_ui`.

## Чек-лист
- [x] Шаг 0: Cold-Start, проверка `STATUS.md`, `DECISIONS.md`, `git log`, всех `.dsl`-файлов `game/common/` и `mods/test_mod/common/`, а также `core_sim`, `vfs_parser`, `sim_observer`, `session.rs`, `editor_ui`.
- [x] Шаг 1: Обновить `docs/tasks/active_task.md` (текущий файл).
- [x] Шаг 2 (`core_sim`): `src/rules.rs`, `src/pops.rs`, `src/mechanics.rs`, расширение `Command`/`CommandError` и интеграция в `WorldState` (`step_day`, `step_month`, `apply_command`, `SubsystemHashes`).
- [x] Шаг 3 (`vfs_parser`): `build_sim_rules` (`CompiledCatalog -> SimRules`) и детерминированный генератор стартовых когорт `build_initial_pops` из `LoadedMap + CompiledCatalog`.
- [x] Шаг 4: `sim_observer` (`--validate` + `--smoke-sim <months>`), `render_client/src/session.rs` и сворачиваемая секция `Население и механики` в `editor_ui/src/lib.rs`.
- [x] Шаг 5: Тесты `core_sim/tests/pops_mechanics_tests.rs`, тест `CompiledCatalog -> SimRules` (база + `test_mod`), прогон `just verify`, `just validate`, `just validate-mod`, `sim_observer --smoke-sim 12`, `--no-default-features`, `cargo build -p render_client`, бенчмарк `sim_tick`, статический аудит.
- [x] Обновить `docs/DECISIONS.md`, `docs/STATUS.md`, `docs/tasks/active_task.md`.

## Критерии приёмки
1. В `core_sim`: ноль `f32`/`f64`, `HashMap`/`HashSet`, `String`, FS, сети, окна, `wgpu`, `.unwrap()`/`.expect()`/`panic!()` вне тестов, `#[allow(clippy::...)]`, `Rc`/`RefCell`/`Arc`/`Mutex`, `.clone()` в горячих циклах и `#[cfg(debug_assertions)]` в полях.
2. В `vfs_parser`: строго Zero-Panic, `BTreeMap`/`BTreeSet`/отсортированные `Vec`, ноль `wgpu`/`winit`/`egui`, ноль `f32`/`f64`.
3. `game/map/mirror_basin/`, `game/gfx/terrain/`, шейдеры `*.wgsl`, `borders.rs` не тронуты (`client_assets_checksum = 0xb9994b92f1ed3a86`, `simulation_checksum` базового проекта неизменен).
4. Все тесты, валидаторы, smoke-прогон 12 месяцев (с 0 расхождений леджеров), `--no-default-features` и `cargo build -p render_client` проходят без ошибок.
