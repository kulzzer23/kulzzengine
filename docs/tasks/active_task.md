# Активная задача: Этап 2.3 + 2.4 — Геометрия карты, нейтральные плейсхолдеры и Visual Look-Dev

**Цель:** Очистить видимые тексты от временного лора (`4X Sandbox`), улучшить тестовую карту (`1024×512`, domain-warped Voronoi, закрытые борта без торчащей воды, векторные границы `Marching Squares + Chaikin`) и настроить универсальную графику карты (свет, ACES, массив PBR-lite текстур `texture_2d_array`, живая вода `water.wgsl`, дымка, переход 3D ↔ бумажная карта и слайдеры Look-Dev в `editor_ui`).

## Чек-лист
- [x] Cold-Start: аудит правил, `STATUS.md`, `DECISIONS.md`, раздела 6 `DESIGN_DOC_FULL.md`, `vfs.rs`, `editor_ui`, `render_client` (`meta` уже зафиксировано в `crates/render_client/AGENTS.md`).
- [x] Вычистить старые сеттинговые названия → нейтральные плейсхолдеры (`4X Sandbox`, `Держава 1..5`, `Провинция #N`, `Море #N`) в `project.toml`, `editor_ui`, `render_client`, `sim_observer`, `net_lockstep`, `vfs_parser`.
- [x] Генератор карты `1024×512` (domain-warped Voronoi, сглаживание 3×3, очистка осколков `< 64 px`, 8 провинций у державы 2), перегенерация и фиксация эталонного `simulation_checksum = 0x5ae2fb721d26827d`.
- [x] Новый флаг `sim_observer --gen-terrain-textures <out_dir>`: 5 пар бесшовных `256×256` PNG (`0_plains`, `1_swamp`, `2_hills`, `3_rock`, `4_shore`) в `game/gfx/terrain/`; подтверждено, что `simulation_checksum` не изменился.
- [x] 4-сторонняя террейновая юбка (`BASE_FLOOR_Y = -2.0`) + отступ `water_quad` + `discard` воды при `h >= sea_level - 8.0`.
- [x] `crates/render_client/src/borders.rs`: `Marching Squares` + сшивание + `Chaikin` + ленточные меши, отдельный render pass, пересборка только буферов границ по `borders_dirty`.
- [x] `crates/render_client/src/terrain_textures.rs`: `texture_2d_array` (`layers = 5`, 4×4 fallback) и `RenderStyleParams` (48 байт, приглушённая картографическая палитра, учёт `is_srgb_surface`).
- [x] Переработанные шейдеры `shaders/map.wgsl` (height-based blending, triplanar rock, anti-tiling, curvature AO, Blinn-Phong, дымка, 3D ↔ бумажная карта, ACES) и отдельный `shaders/water.wgsl` (глубина, 2 волны, Fresnel, блик, пена, clip, ACES).
- [x] Сворачиваемая секция `Визуал и свет` со слайдерами Look-Dev, переключателем режима и кнопкой `Сбросить стиль` в `editor_ui`.
- [x] Юнит-тесты (`borders`, `map_gpu`, `camera`, `session`, `terrain_textures`, `vfs_parser/tests/map_tests.rs`).
- [x] ADR-009 и ADR-010 в `docs/DECISIONS.md`.
- [x] Проверки `just verify`, `just validate`, `just validate-mod`, `cargo tree -d -p render_client`, `cargo check -p render_client --no-default-features`, `cargo build -p render_client`, GPU smoke-тест (`STDERR` пуст).
- [x] Обновить `docs/STATUS.md` и `docs/tasks/active_task.md`.

## Критерии приёмки
1. `crates/core_sim` не тронут.
2. `crates/vfs_parser` без `wgpu`/`winit`/`egui`, Zero-Panic, `BTreeMap`/`BTreeSet`.
3. Ноль старых сеттинговых строк в `crates/` и `project.toml`.
4. `simulation_checksum` (`0x5ae2fb721d26827d`) не изменился после добавления `game/gfx/terrain/`; изменился только `client_assets_checksum`.
5. Все 42 теста, валидаторы, `--no-default-features`, сборка и GPU smoke-тест (`map.wgsl` + `water.wgsl` + бордеры через `naga 30`) зелёные.
