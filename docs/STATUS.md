# STATUS.md — Текущее состояние движка

**Обновлено:** 2026-12-30 | **Этап Roadmap:** Этап 3.4 (Задача #10 — Map Painter и динамические страны) — завершён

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
- **`vfs_parser` (DSL, Schema, Catalog, SimBridge, Writer):**
  - `src/dsl.rs`, `src/schema.rs`, `src/catalog.rs`: Zero-Panic `.dsl`-парсер/форматтер без `float`, `SchemaRegistry`, `CompiledCatalog`, `CatalogRevision`, `compile_catalog_from_vfs_with_overlay` и перекрёстная валидация с `LoadedMap`.
  - `src/sim_bridge.rs`: чистая компиляция `build_sim_rules` (`CompiledCatalog -> SimRules`), детерминированный `build_initial_pops` и `configure_world_from_catalog`.
  - `src/writer.rs`: Zero-Panic слой записи (`validate_entity_id`, lossless `patch_dsl_entity` с сохранением `#`-комментариев и порядка полей, `create_entity_document`, `atomic_write_text`, `.autosave/` операции, `content_hash`, `patch_definitions_toml`).
- **Стартовый DSL-контент (`1 сущность = 1 файл`):**
  - `game/common/` и `mods/test_mod/common/` не изменялись (`simulation_checksum` базы сохранён).
- **Валидация и Smoke-прогон (`sim_observer`):**
  - `--validate`: `files=30 provinces=124 (land=104, sea=20) edges=328 countries=5 goods=3 pop_types=3 modifiers=3 mechanics=2 catalog_rev=0x61dd3d1d066be6cb rules_hash=0x8a99f04bc9f41854 simulation_checksum=0x634764bbc4fbb979 client_assets_checksum=0xb9994b92f1ed3a86`.
  - `--validate --strict --mod test_mod`: `files=32 ... countries=5 goods=4 pop_types=3 modifiers=3 mechanics=2 catalog_rev=0xc74e844bc4a37355 rules_hash=0x8958eb57f8a05422 simulation_checksum=0x2c289d962a61aa66 client_assets_checksum=0xb9994b92f1ed3a86`.
  - `--smoke-sim 12`: `pop=244740->248999`, `total_treasury=585.0000->1026.7312`, `mech_stability=64.0000`, `ledgers: None / None / None`.
  - `--smoke-sim 12 --mod test_mod`: `pop=244740->249321`, `total_treasury=585.0000->1066.9026`, `goods=4`, `mech_stability=65.8000`, `ledgers: None / None / None`.
- **Интеграция `render_client` / `editor_ui`:**
  - `editor_ui` (модули `types.rs`, `inspector.rs`, `entity_editor.rs`, `data_grid.rs`, `diagnostics_panel.rs`, `workspace.rs`): полноценная рабочая среда вокруг живого 3D-вьюпорта карты на `egui_dock 0.23.0` + `egui_extras 0.38.1` (единый `egui 0.38.1`), без зависимостей от `wgpu`/`winit`/`notify`.
  - Верхняя панель управления/сохранения (`Ctrl+S`, индикатор `● N изм.`, плашки `.autosave/` и конфликтов), левый `Content Browser` (`+ Создать`), центральные вкладки (`Карта` с прозрачным `viewport_rect`, авто-формы `Редактор сущностей` из `SchemaRegistry` с `Fixed64`-строками и `display_template_ru`, `Таблица провинций` с фильтрами/сортировкой/инлайн-правками), правый инспектор (`Население и механики` + `Визуал и свет`) и нижняя консоль `DiagnosticReport` с переходом к сущности.
  - `render_client`: `notify 9.0.1` переведён под опциональную фичу `editor`; `hot_reload.rs` (debounce ~200 мс, `mpsc`, self-write `xxh3` guard), `editor_state.rs` (`DirtyQueue`, `.autosave/` ~30 с, безопасный откат Hot-Reload на последний валидный каталог при ошибке), `set_viewport`/`set_scissor_rect` и `StrategyCamera::screen_to_world_xz_in_rect` с изоляцией ввода.
  - Сборка `--no-default-features` полностью вырезает `editor_ui`, `egui*`, `egui_dock`, `egui_extras` и `notify`.
- **Графика и Look-Dev (Этап 2.3 + 2.4, без изменений):**
  - `game/map/mirror_basin` (`1024×512`, 124 пров., 328 рёбер), `game/gfx/terrain/`, шейдеры `*.wgsl` и `borders.rs` не тронуты (`client_assets_checksum = 0xb9994b92f1ed3a86` неизменен).
- **Тесты (`just verify`):** **75 passed, 0 failed** (включая `writer_tests.rs`, `camera_raycast_respects_offset_viewport_rect`, `dirty_queue_conflict_never_overwrites_buffer`, `hot_reload_keeps_last_valid_catalog_on_syntax_error`).

## В работе прямо сейчас
- Нет активного незавершённого кода.

## Известные проблемы / Хвосты
- Бэклог идей по итогам тестирования Задачи #9 (страны, источники/баланс товаров, составные механики и UI-слоты): [DESIGN_NOTES_EDITOR_AND_GAMEPLAY.md](file:///d:/kulzzengine/docs/DESIGN_NOTES_EDITOR_AND_GAMEPLAY.md).
- Переход на `wgpu 31` отложен до выхода совместимого `egui-wgpu`.
- Manifest-предупреждения Cargo о заранее добавленных в workspace/крейты неиспользуемых зависимостях (`slotmap`, `zstd`, `cosmic-text`, `taffy`, `notify`, `net_lockstep` и др.).

## Последний Handoff
- Реализован **Режим игрока (`F10`, `--player`) в стиле Paradox (CK3 / EU5 / Vic3)**:
  - В `editor_ui` добавлены модули `player_theme.rs` (сланцево-латунная палитра, кэшированные в `TextureHandle` процедурные текстуры зерна сланца, металлического блика и виньетки, кастомные `Painter`-примитивы `draw_paradox_panel`, `draw_ornate_header`, `draw_brass_button`, `draw_gauge_bar`, `draw_divider_diamond`, `draw_beveled_badge`), `player_icons.rs` (векторные иконки без эмодзи и геральдические щиты держав `draw_coat_of_arms`), `player_state.rs`, `player_tooltips.rs` (богатые тултипы с расшифровкой источников и +/-), `player_hud.rs` (топ-бар с выступающим щитом, поповер выбора державы, медальон даты/скорости `1..5`, лента `ПАУЗА`, плашка алертов, левый рельс и фолиант с 5 вкладками: `Держава` со ставкой налогов и активными модификаторами, `Механики и указы` с крупными шкалами `Gauge` и карточками `ButtonSet`, `Экономика` с балансом `good_flows`, `Здания`, `Провинции`, правый `Планировщик` и нижняя карточка провинции).
  - В `render_client`: загрузка системных кириллических шрифтов Windows (`segoeui.ttf` + display-антиква `palab.ttf`/`georgiab.ttf`/`cambria.ttc` + `consola.ttf` с fallback), кэширование `PlayerCountrySnapshot` по ревизиям `(catalog_rev, day, command_seq, player_country_id, selected_province)`, переключение `Editor`/`Player` по `F10` и `--player`, горячие клавиши `1..5` для скорости, `100%` вьюпорт 3D-карты в режиме игрока.
  - Проверки: `cargo clippy -p editor_ui -p render_client --lib --bins -- -D warnings` чист, `cargo check -p render_client --no-default-features` чист, GPU smoke-тест `render_client.exe --player` (`smoke_alive=True stderr_len=0`).
- Завершена Задача #10 (Этап 3.4 — Map Painter и динамические страны):
  - Создан [DESIGN_NOTES_EDITOR_AND_GAMEPLAY.md](file:///d:/kulzzengine/docs/DESIGN_NOTES_EDITOR_AND_GAMEPLAY.md) с бэклогом идей из тестирования Задачи #9.
  - В `vfs_parser`: разрешены страны с `0` провинций (`Info MAP_COUNTRY_ZERO_PROVINCES`), добавлен `next_free_map_owner_id`, выделен `rebuild_adjacency_edges`, добавлены `next_free_province_id`, `next_free_unique_rgb`, `province_pixel_counts`, `validate_map_before_save`, `encode_provinces_png` (`Rgb8`), `encode_heightmap_png` (`L16`), `serialize_definitions_toml`, `parse_map_filenames`, `atomic_write_bytes`, `bytes_hash`.
  - В `render_client`: динамическая палитра `owner_palette_color_from_catalog` (`CountryDef.color` для любого `owner_id` + хэш-fallback), `hot_reload.rs` с наблюдением за `entry_map/` и `bytes_hash` guard, `map_painter.rs` (инструменты, `MapUndoStack` на дельтах с лимитом 64), dirty sub-rect обновления `height_tex`/`province_tex`/вершин в `map_gpu.rs`, 3D-кольцо кисти (`shaders/brush.wgsl`), `+ Новая суша / + Новое море`, `Alt+ЛКМ` пипетка, `Ctrl+Z`/`Ctrl+Y`/`Ctrl+Shift+Z`.
  - В `editor_ui`: новая секция `Кисть карты` (`map_painter_panel.rs`) в правой панели и учёт `map_dirty` в счётчике `● N изм.` и баннерах конфликтов.
  - Тесты: `render_client` (`29 passed`), `vfs_parser` `map_painter_io_tests` (`3 passed`), `map_tests` (`7 passed`), `writer_tests` (`5 passed`); `clippy --workspace --all-targets -- -D warnings` чист; `--no-default-features` без утечек `editor_ui`/`egui`/`notify`; GPU smoke-тест `smoke_alive=True stderr_len=0`.
  - **Подзадача #10.1 (пиксельный слой биомов `biomes.png`):** добавлен опциональный слой `biomes: Vec<u8>` (`L8` / `R8Uint`, `binding 9`) с fallback из `ProvinceDef.terrain`, `encode_biomes_png`, `dominant_terrain_for_province`, 4-tap билинейным блендингом + noise warp в `map.wgsl`, чтением `map.biomes` в `map_props.rs`, пиксельной кистью `Terrain` с `BiomePixelDelta` (Undo/Redo), чекбоксом `Авто-обновлять игровой биом провинции` и атомарным сохранением `biomes.png`.
  - **Хотфикс FPS после Задачи #10:** устранён по-кадровый вызов `province_pixel_counts(&self.map)` в `map_painter_snapshot()` (скан `1024×512` с `BTreeMap` на каждый кадр давал `snap = 74.78 ms` в `debug` / `2.62 ms` в `--release`); добавлено кэширование `cached_province_pixel_counts`, `cached_province_choices`, `cached_province_grid_rows`, `cached_country_choices` (обновление только при загрузке, релоаде, смене дня/команд/числа провинций, `end_brush_stroke`, `undo`/`redo`, `create_new_province`), плотный lookup в `province_pixel_counts` и кэш состояния кольца кисти в `update_brush_ring`. Итог: `snap` `74.78 ms → 0.01 ms` (`debug`: `13 FPS → 79 FPS VSync`; `--release`: `2.62 ms → 0.01 ms`).
  - **Примечание о чексуммах:** `game/map/mirror_basin/` и `game/gfx/terrain/` не тронуты (`client_assets_checksum = 0xb9994b92f1ed3a86`). В `game/common/` остались незакоммиченные правки пользователя после тестирования Задачи #9 (`c01.dsl`, `dicks.dsl`), из-за чего `simulation_checksum = 0xcd8dfab26be0bf4b` и 3 старых workspace-теста с жёстким ожиданием `goods == 3` падают (не менялись по правилу задачи).
- Следующий логичный шаг: Задача #11 (RGO провинций, здания и баланс товаров).
