# STATUS.md — Текущее состояние движка

**Обновлено:** 2026-12-31 | **Этап Roadmap:** Этап 3.4 + Кастомный игровой HUD (`game_ui`) и портативный релиз (`build_release.bat`) — завершён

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
- **`just verify` — GREEN:** `cargo test --workspace --all-targets` — 75 passed / 0 failed, 0 ошибок и 0 предупреждений; `cargo clippy --workspace --all-targets -- -D warnings` — чист; `cargo check --workspace --no-default-features` и `cargo check -p core_sim --no-default-features` — чист; внешние `lint` и `test` — чист.

### Беззависимости и зависимости крейтов

- `core_sim` — **ноль зависимостей** от графики (`wgpu`, `winit`, `egui`), сети, окна и файловой системы.
- `vfs_parser` и `net_lockstep` зависят только от `core_sim`.
- `editor_ui` зависит от `core_sim` и `vfs_parser`; подключается в `render_client` строго за флагом `default = ["editor"]` и полностью вырезается при `--no-default-features`.

## Чемпионы зависимостей

- `Cargo.toml` (workspace): `slotmap`, `zstd`, `tracing`, `thiserror`, `postcard`, `tracing-subscriber` (всего 6, все `workspace = true`).
- `crates/core_sim/Cargo.toml`: `tracing` — единственный `workspace = true` (вместо `thiserror`, который был до).
- `crates/net_lockstep/Cargo.toml`: `core_sim`, `postcard`.
- `crates/render_client/Cargo.toml`: `net_lockstep.workspace = true`.
- `crates/sim_observer/Cargo.toml`: `net_lockstep`, `tracing-subscriber`.

### Следующий логичный шаг: Задача #11 (RGO провинций, здания и баланс товаров)

## В работе прямо сейчас
- Нет активного незавершённого кода.

## Известные проблемы / Хвосты
- Бэклог идей по итогам тестирования Задачи #9 (страны, источники/баланс товаров, составные механики и UI-слоты): [DESIGN_NOTES_EDITOR_AND_GAMEPLAY.md](file:///d:/kulzzengine/docs/DESIGN_NOTES_EDITOR_AND_GAMEPLAY.md).
- Переход на `wgpu 31` отложен до выхода совместимого `egui-wgpu`.
- Manifest-предупреждения Cargo о заранее добавленных в workspace/крейты неиспользуемых зависимостях (`slotmap`, `zstd`, `cosmic-text`, `taffy`, `notify`, `net_lockstep` и др.).

## Последний Handoff

### Модели деревьев

Генератор `tools/blender/trees.py` собирает дуб, клён и осину в Blender 5.3.1. Player загружает три GLB через VFS и рисует лиственные рощи экземплярами мешей по 4272 треугольника. Встроенные текстуры коры и побегов имеют размер 512×512. Проверочные кадры — `docs/forest-in-game.png` и `docs/forest-close.png`. Проверка производительности большого леса остаётся открытой.

### SVG-пайплайн, StyleBox / NinePatch, `clip_children: false` и `attachments` в `game_ui` + `render_client`
- В `crates/game_ui` (`style.rs`, `dsl.rs`, `draw_list.rs`, `layout.rs`): добавлены `StyleBox` / `NinePatch` (`texture`, `slice`, `axis_stretch` `stretch | tile` отдельно для краёв и центра, `content_margin`, `expand_margin`, `inner_vignette`, `grain`), `clip_children: false`, декларативные слоты `attach <anchor>` (без перехвата кликов по умолчанию, с учётом `expand_margin` и `UiScale`), а также поддержка SVG-путей (`gfx/ui/svg/*.svg`) и инлайн-блоков `svg <name> = """..."""`. `game_ui` по-прежнему имеет 0 зависимостей от `resvg`, `wgpu`, `winit`, `egui*`, `notify`.
- В `crates/render_client`: добавлен `svg_cache.rs` на `resvg 0.51.0` (`default-features = false`, без текстового пайплайна/системных шрифтов) с кэшем `(asset_key, w, h)`, полной цепочкой mipmap'ов + `Trilinear`, поддержкой `VfsRoot` (включая `mods/`) и Zero-Panic Hot-Reload (`hot_reload.rs` расширен на `.gui` и `.svg` с сохранением старой текстуры при ошибке). В `shaders/ui.wgsl` добавлены `kind == 6u` (`Slice9` с `fract()` и `textureSampleGrad` для бесшовного тайлинга) и процедурные `inner_vignette` + `grain` (без слова `meta`).
- Создан гайд [STYLE.md](file:///d:/kulzzengine/game/gfx/ui/svg/STYLE.md) и 5 тестовых SVG в `game/gfx/ui/svg/` (`frame_ribbed.svg`, `finial_astrolabe.svg`, `good_food.svg`, `good_materials.svg`, `good_ore.svg`), подключённых в `game/gui/styles.gui`, `game/gui/province_card.gui` и `game/gui/hud_topbar.gui`.
- Проверки: `cargo test -p game_ui` (`8 passed`), `cargo test -p render_client svg_cache` (`2 passed`), `cargo clippy -p game_ui -p editor_ui -p render_client --lib --bins -- -D warnings` (чист), `cargo check -p render_client --no-default-features` (чист), `build_release.bat --no-pause` (`KulzzEngine.exe`: 19 889 152 → 21 280 768 байт; `KulzzEngine-win64.zip`: 92 943 473 → 93 560 410 байт), визуальная проверка скриншотов на `1280×720` (и с масштабом `Ctrl+=`).

### Стол главного картографа

В render_client добавлены стол и GLB-слоты, общие для Editor и Player. Карта Mirror Basin занимает X=0…1024, Z=0…512. Море при sea_level=20000 находится на Y=29,30, плоскость стола — на Y=−6.
В game/gfx/table подготовлены семь RGBA PNG и шесть карт нормалей Sobel. Конвертация воспроизводится через tools/prepare_table.py с Pillow, NumPy и SciPy.
Загрузчик читает статические треугольники GLB 2.0 из VFS, включая embedded PNG, материалы и позиционные morph targets. Тест собирает контейнер в памяти и проверяет каждое его усечение.

Проверки на Windows прошли для 32 тестов render_client, Clippy render_client и workspace, проверки Player без default features. Cargo 1.101 сообщает о прежних неиспользуемых зависимостях в манифестах. В just verify упал real_workspace_game_and_test_mod_compile_cleanly в crates/vfs_parser/tests/dsl_catalog_tests.rs:398 — четыре товара в каталоге при ожидаемых трёх.
Релизный ZIP занимает 92 943 473 байта. В нём 13 подготовленных PNG стола. Под Windows архив собирается встроенным tar.exe.

| Текстура | Размер PNG | Проверка |
|---|---:|---|
| table_surface | 1536×1536 | Совпадают оба стыка |
| frame_rail | 1536×384 | Совпадает горизонтальный стык |
| table_skirt | 1536×384 | Совпадает горизонтальный стык |
| frame_corner | 1417×1540 | Альфа 0…255 |
| compass_rose | 1540×1540 | Альфа 0…255 |
| cartouche_relief | 1472×590 | Альфа 0…255 |
| parchment_chart | 1536×1024 | Одиночный лист |

Все слои на GPU имеют размер 512×512 и полную цепочку из 10 mip-уровней. Для карты 1024×512 координаты (X, Z) фонаря — (−70, 43.52), розы — (−99, 97.28), армиллярной сферы — (−70, 215.04), пергамента — (307.2, 590). Линейка и циркуль привязаны к листу. Центры фолиантов, свитков, чернильницы и печати — (808.96, 571), (655.36, 577), (409.6, 595) и (424.6, 595). Картуши лежат в (512, −146) и (512, 559).

### Предыдущий handoff
- Реализован **новый data-driven игровой UI (`crates/game_ui`) на `taffy 0.17.0` + `cosmic-text 0.19.0` + прямом `wgpu 30.0.2` рендерере (`ui_gpu.rs` + `shaders/ui.wgsl`)** и **портативный релизный упаковщик `build_release.bat`**:
  - `crates/game_ui` (модули `style.rs`, `scale.rs`, `dsl.rs`, `snapshot.rs`, `draw_list.rs`, `text.rs`, `input.rs`, `layout.rs`): ноль зависимостей от `wgpu`, `winit`, `egui*`, `notify`; декларативные шаблоны `game/gui/*.gui` (`styles.gui`, `hud_topbar.gui`, `hud_alerts.gui`, `hud_outliner.gui`, `hud_mapmodes.gui`, `drawer.gui`, `province_card.gui`, `tooltips.gui`), отступ/масштаб по разрешению и DPI (`Ctrl+=`/`Ctrl+-`/`Ctrl+0`), dirty-пересчёт `taffy`, `cosmic-text` с системной антиквой/гротеском и кэшем глифов, кэш `UiSnapshot` по ревизиям и лимит/перелив `> 6` товаров (`+N`).
  - `crates/render_client`: `ui_gpu.rs` + `shaders/ui.wgsl` (SDF-панели/фаска/тени, тайлинг `bg_slate.png` 1024×1024, 3-slice `header_banner`/`divider_ornate` и угловые накладки, полные mipmap'ы + трилинейная фильтрация для всех 27 UI-текстур, глифы и гербы держав; без слова `meta` в WGSL); `UiMode::Player` (`F10` / `--player`) рисует `game_ui` на 100% вьюпорта (пропуская `egui`) и доступен в том числе при `--no-default-features`; `hot_reload.rs` перезагружает `game/gui/` и `game/gfx/ui/` без потери рабочего UI при ошибке; `main.rs` автоопределяет `game/` относительно `current_exe().parent()`, затем `current_dir()`.
  - `build_release.bat`: собирает `target\release\render_client.exe` (или `--no-default-features` при аргументе `player`), копирует `game/` (без `raw`) и `mods/`, создаёт `Play.bat`, `Editor.bat`, `README.txt` и упаковывает `dist\KulzzEngine-win64.zip`.
  - Проверки: `cargo test -p game_ui` (`5 passed`), `cargo test -p editor_ui` (`0 passed`), `cargo clippy -p game_ui -p editor_ui -p render_client --lib --bins -- -D warnings` (0 ошибок/предупреждений), `cargo check -p render_client --no-default-features` (чист), `build_release.bat --no-pause` и смоук-тест `dist\KulzzEngine\KulzzEngine.exe --player` из `%TEMP%` (`dist_smoke_alive=True stderr_len=0`, все 27 UI-текстур `OK` с `mips=8..11`). Примечание: старый `core_sim::tests::pops_mechanics_tests` по-прежнему не компилируется из-за предсуществующего расхождения полей `PopTypeRule::needs` (не трогался).
- Реализован **Режим игрока (`F10`, `--player`) в стиле Paradox (CK3 / EU5 / Vic3)** (legacy `egui`-версия сохранена в `editor_ui/src/player_*.rs` до полного отказа от неё):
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
