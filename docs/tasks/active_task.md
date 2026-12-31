# Активная задача — Задача #11 (Этап 3.5: Источники и баланс товаров)

Цель: заменить заглушечное производство товаров в `step_month_with_pops` на цепочку **RGO провинций + здания (`common/buildings/*.dsl`) + потребление Попов (`PopTypeDef.needs`)**, добавить команды строительства/сноса/смены RGO, кисть `RGO` в Map Painter, столбцы RGO в `Data Grid` и разбивку прихода/расхода каждого товара в `editor_ui`.

## Чек-лист
- [x] **Шаг 0:** Cold-Start и инспекция `core_sim`, `vfs_parser`, `render_client`, `editor_ui`, `game/common/`
- [x] **Шаг 1:** Обновление `docs/tasks/active_task.md`
- [x] **Шаг 2:** `vfs_parser` — `EntityKind::Building`, `BuildingDef`, перекрёстная валидация, RGO в `ProvinceDef` / `definitions.toml`, `sim_bridge`
- [x] **Шаг 3:** `core_sim` — `BuildingId`, `ReasonCode::{BuildingConstruction, BuildingUpkeep}`, `BuildingRule`, `PopTypeRule.needs`, `economy.rs` (`BuildingStore`, `GoodFlowEntry`, `GoodFlowTable`), 3 новые команды и 3-шаговый `step_month_with_pops` (RGO → здания → потребление Попов)
- [x] **Шаг 4:** Стартовый нейтральный контент — `game/common/buildings/{farm,quarry,workshop}.dsl` и стартовые RGO в `game/map/mirror_basin/definitions.toml`
- [x] **Шаг 5:** Интеграция в `sim_observer` (`--validate`, `--smoke-sim`) и `editor_ui` (`entity_editor.rs` — поддержка `EntityKind::Building`)
- [x] **Шаг 6:** Тесты (`economy_tests.rs`), проверки (`--no-default-features`, `cargo check --workspace`, `test_mod`), Handoff в `DECISIONS.md`
