# Активная задача: Задача #10 (Этап 3.4) — Map Painter, динамические страны и проектные заметки

**Цель:** Реализовать интерактивную кисть рисования прямо по 3D-карте (`Владелец`, `Биом`, `Рельеф heightmap`, `Границы provinces.png` + создание новых провинций) с компактным дельта-стеком Undo/Redo (`MapUndoStack`), атомарным сохранением в `definitions.toml` / `provinces.png` / `heightmap.png` и пересборкой `CsrGraph` / `borders.rs` / `map_props.rs`, исправить авто-`map_owner_id` и динамические цвета стран (включая `owner_id > 5` и страны с 0 провинций), а также зафиксировать проектные заметки в `docs/DESIGN_NOTES_EDITOR_AND_GAMEPLAY.md`.

## Чек-лист
- [x] Шаг 0: Cold-Start и аудит `AGENTS.md`, `render_client/AGENTS.md`, `STATUS.md`, `DECISIONS.md`, `vfs_parser`, `render_client`, `editor_ui`, `core_sim`.
- [x] Шаг 1: Обновить `docs/tasks/active_task.md`, создать `docs/DESIGN_NOTES_EDITOR_AND_GAMEPLAY.md`, добавить ссылку в `docs/STATUS.md`.
- [x] Шаг 2: Разрешить страны с 0 провинций в `catalog.rs` (без `Error`/`Warning`), авто-подбор минимального свободного `map_owner_id` (`>= 1`), динамическая палитра `CountryDef.color` в `map_gpu.rs` для любого `owner_id` с детерминированным fallback.
- [x] Шаг 3 (`vfs_parser`): `atomic_write_bytes`, `rebuild_adjacency_edges`, `next_free_province_id`, `next_free_unique_rgb`, `encode_provinces_png` (`Rgb8`), `encode_heightmap_png` (`L16`), `serialize_definitions_toml`.
- [x] Шаг 4 (`render_client`): расширить `hot_reload.rs` наблюдением за картой и `xxh3` self-write guard (плюс защита при `map_dirty`); создать `map_painter.rs` (инструменты, настройки, `MapUndoStack` на дельтах); интегрировать в `session.rs` / `map_gpu.rs` / `app.rs` (dirty sub-rect, пересборка границ/пропов/CsrGraph на `mouse_up`, `+ Новая провинция`, 3D-кольцо кисти, `Ctrl+S` / откат, `Alt+ЛКМ` пипетка, `Ctrl+Z`/`Ctrl+Y`).
- [x] Шаг 5 (`editor_ui`): компактный блок **Кисть карты** в правой панели (инструменты, Undo/Redo, контекстные настройки, `+ Новая провинция`), общий счётчик несохранённых изменений с учётом `map_dirty`.
- [x] Шаг 6: Юнит- и интеграционные тесты (`vfs_parser/tests/map_painter_io_tests.rs`, `render_client`), `clippy`, `validate`, `validate-mod`, `cargo tree -d -p render_client`, `cargo check --no-default-features`, `cargo build -p render_client`, GPU smoke-тест, обновление `DECISIONS.md`, `STATUS.md`, `active_task.md`.

## Критерии приёмки
1. Новые внешние зависимости в `Cargo.toml` не добавляются.
2. `core_sim` без `f32`/`f64`, `HashMap`/`HashSet`, FS, сети, окна, `wgpu`, `.unwrap()` вне тестов (и не меняется без крайней необходимости).
3. `vfs_parser` — строго Zero-Panic, детерминированные коллекции, без `wgpu`/`winit`/`egui`/`f32`/`f64`.
4. `editor_ui` — без `wgpu`/`winit`/`notify`.
5. `render_client --no-default-features` полностью исключает `editor_ui`, `egui*`, `egui_dock`, `egui_extras`, `notify`.
6. Файлы `game/map/mirror_basin/`, `game/common/`, `game/gfx/terrain/` не изменяются во время разработки и тестов.
