# DECISIONS.md — Журнал архитектурных решений (ADR)

### ADR-001: Нативный Rust + ручной SoA вместо универсального ECS
- **Решение:** Хранить горячие сущности в плоских SoA-массивах и CSR-графах вместо `bevy_ecs`.
- **Почему:** Жёсткий контроль порядка обхода по `EntityId` для детерминированного Lockstep и максимальная кэш-локальность.

### ADR-002: Десятичный `Fixed64` (`i64`, масштаб `10_000`) с расчётами в `i128`
- **Решение:** Полный запрет `f32`/`f64` внутри `core_sim` через `clippy::float_arithmetic`.
- **Почему:** Гарантия побитового совпадения хэшей между платформами и сборками `debug`/`release`.

### ADR-003: Ациклический граф крейтов с изолированным `core_sim`
- **Решение:** `core_sim` не зависит от FS, сети, окна и GPU.
- **Почему:** Мгновенные headless-тесты, CI на детерминизм и `sim_observer` без графического контекста.

### ADR-004: `wgpu 30` (целевая ветка `wgpu 31`) + WGSL + двухслойная карта
- **Решение:** 16-битный `heightmap` + CDLOD, `ProvinceId` (`R16Uint`), Marching Squares, Indirect Instancing + `lot_rank`.
- **Почему:** Кроссплатформенность без сырого `unsafe` Vulkan, дешёвая перекраска карты и отсутствие перестройки буферов при росте городов.
- **Примечание по старту:** Стартуем на `wgpu = "30"` из-за совместимости с опубликованным `egui-wgpu 0.38.1` (переход на `wgpu 31` запланирован после выхода совместимого релиза `egui-wgpu`).

### ADR-005: Встроенный редактор (`--features editor`) и мультипроектность
- **Решение:** Отдельный крейт `editor_ui` поверх VFS и текстовых DSL, отделение движка от `projects/<id>/project.toml`, `EngineSession`, Export Templates и `engine_updater`.
- **Почему:** Нет двойных форматов данных; удобное обновление движка и работа контент-мейкера без компилятора Rust.

### ADR-006: Формат `mod.toml` и разделение чексумм `simulation` / `client_assets`
- **Решение:** Манифест мода `mods/<id>/mod.toml` хранит `id`, `name`, `version`, `dependencies` и `replace_path`. В `VfsRoot` хэш `simulation` считается детерминированно по отсортированным файлам из `common/`, `events/`, `history/`, `map/`, а `client_assets` — по остальным (`localization/`, `ui/`, графика).
- **Почему:** Смена перевода или UI-ассетов на клиенте не должна вызывать рассинхрон (OOS) в мультиплеере.

### ADR-007: `i128`-леджер и отказ от `#[cfg(debug_assertions)]` в `WorldState`
- **Решение:** Счётчики `EconLedger` ведутся в сырых единицах `i128`, а структура `WorldState` и `EconLedger` идентична в `debug` и `release` сборках.
- **Почему:** Исключается переполнение при агрегации по тысячам провинций и гарантируется побитовая совместимость `postcard`-сейвов и `SubsystemHashes` между `debug` и `release`.

### ADR-008: Растровый формат карты (`definitions.toml` + `provinces.png` + `heightmap.png`)
- **Решение:** Карта хранится в `entry_map` как `definitions.toml` (метаданные и `[[provinces]]` с `id` `1..=65534`, `rgb`, `is_sea`, `owner_id`, `terrain`, `base_tax`), `provinces.png` (24-bit RGB без сглаживания) и `heightmap.png` (16-bit grayscale `L16`). Загрузка и строгая валидация выполняются в `vfs_parser::map_data` через `VfsRoot` и `image` (`png` only); `id = 0` зарезервирован под невалидный/пустой пиксель, а в `CsrGraph`/`WorldState` провинции индексируются плотно `0..N` (при отсортированных `definitions`).
- **Почему:** Единый, прозрачный для моддеров формат без привязки `core_sim` к файловой системе и декодеру PNG; все файлы в `map/` автоматически участвуют в `simulation_checksum`.

### ADR-009: Карта `1024×512`, террейновая юбка и векторные границы `Marching Squares + Chaikin`
- **Решение:** Стартовая карта `map/mirror_basin` поднята до `1024×512` с multi-octave domain-warped Voronoi, сглаживанием `heightmap` 3×3 и очисткой осколков `< 64` px. Торчащая вода по краям устранена 4-сторонней террейновой юбкой (`BASE_FLOOR_Y = -2.0`), отступом water quad и `discard` в `fs_water` при `h >= sea_level`. Внешние границы держав перенесены из пиксельной проверки в `map.wgsl` в отдельный CPU-модуль `render_client::borders` (`Marching Squares` с дедупликацией в `BTreeMap` → сшивание с фиксацией узлов стыков 3 держав → сглаживание `Chaikin` → ленточные меши над рельефом) с пересборкой только буферов границ при смене владельца (`borders_dirty`).
- **Почему:** Чёткие сглаженные границы держав без пиксельных «лесенок» и разрывов на стыках, естественная береговая линия и мгновенная перекраска без пересборки меша террейна и `R16Uint`.

### ADR-010: Нейтральный Look-Dev (`4X Sandbox`), `game/gfx/terrain/`, `texture_2d_array`, ACES и `water.wgsl`
- **Решение:** Видимые названия в движке и тестовом проекте заменены на нейтральные (`4X Sandbox`, `Держава 1..5`, `Провинция #N`, `Море #N`). 5 пар бесшовных `256×256` PBR-lite текстур биомов генерируются через `sim_observer --gen-terrain-textures` строго в `game/gfx/terrain/` (участвуют только в `client_assets_checksum`, не затрагивая `simulation_checksum`) и загружаются через `VfsRoot` в `Rgba8Unorm` `texture_2d_array` (`A` = линейная высота; встроенный 4×4 fallback). Освещение террейна (`map.wgsl`: height-based blending, triplanar rock, anti-tiling, curvature AO, Blinn-Phong, дымка, переход 3D ↔ бумажная карта) и воды (`water.wgsl`: две скроллящиеся волны, Fresnel, анимированная пена, `discard` вне моря) выполняется в линейном пространстве с ACES Filmic tone mapping и однократным sRGB-кодированием по флагу `is_srgb_surface`. Параметры стиля вынесены в `RenderStyleParams` (48 байт) и живую секцию `Визуал и свет` в `editor_ui`.
- **Почему:** Изоляция движка от временного лора, чистая детерминированная чексумма симуляции, современный картографический рендер без двойной гаммы и мгновенная настройка света/материалов в рантайме.

### ADR-011: Типизированные `Command` без лога в `WorldState` и `country_tax_rates`
- **Решение:** В `core_sim` добавлены компактные `#[repr(transparent)]` ID (`CountryId`, `GoodId`, `PopTypeId`, `ModifierId`, `MechanicId`, `VarKeyId`) и Lockstep-ready команды `Command` + `CommandEnvelope` (без `String`). В `WorldState` хранятся только `country_tax_rates: Vec<Fixed64>` (умножаются 1 раз на страну в `step_month`, по умолчанию `1.0000`) и `command_seq: u64` — без `Vec<Command>` внутри мира. `apply_command` строго атомарен: при любой ошибке (включая `i64::MIN` и переполнение `EconLedger`) ни одно поле не меняется; `NoOp` не растит `command_seq`.
- **Почему:** Гарантия нулевого раздувания памяти в долгих soak-тестах, полная совместимость с `postcard`/Lockstep и защита закона сохранения `EconLedger`.

### ADR-012: Свой `.dsl`-парсер без `float`, `SchemaRegistry` и привязка `country ↔ map_owner_id`
- **Решение:** В `vfs_parser` реализован Zero-Panic рекурсивный `.dsl`-парсер и форматтер (`src/dsl.rs`) с сохранением `#`-комментариев, порядка полей, `Span { line, column }` и собственным строковым `parse_fixed64` в `i128` (ошибка при `>4` знаках после точки). Декларативная `SchemaRegistry` (с `label_ru`/`description_ru`/`display_template_ru` и выгрузкой `--dump-schema`) служит единым источником истины для валидатора и будущего редактора. `CompiledCatalog` разрешает дубли ID по `layer_order` (`VfsRoot::layer_rank`), считает `CategoryChecksums`/`CatalogRevision` по семантике и строго проверяет покрытие каждого ненулевого `owner_id` из `LoadedMap` уникальным `CountryDef.map_owner_id`.
- **Почему:** Никаких новых зависимостей и потерь точности `float`, чистые Git-диффы (`1 сущность = 1 файл`), честный моддинг через разные файлы и готовый фундамент для Канала B.

### ADR-013: Числовой `SimRules`, CSR `PopStore` с двойным аудитом и атомарный `TriggerMechanicAction`
- **Решение:** `core_sim` расширен числовым `SimRules` (без `String` и `HashMap`, с XXH3-хэшем в `SubsystemHashes`), CSR SoA-хранилищем `PopStore` (с отдельным `wealth_ledger` и кросс-леджерной проверкой `pop_tax_out == treasury_tax_in`), плоским `ModifierBundle` (аддитивные дельты к `1.0000` для `tax_income_mult`/`pop_growth_mult`, прямое сложение для `stability_drift`; `modifier_when_happy` суммируется для каждого довольного типа с `avg_happiness >= 0.7000`), `ActiveMechanics` (`Gauge`, `ButtonSet`, кулдауны, временные модификаторы с `max(old, new)` и плоская матрица `country_goods`). Компиляция `CompiledCatalog -> SimRules` и генерация стартовых когорт размещены в `vfs_parser::sim_bridge`. `Command::TriggerMechanicAction` проверяет все предусловия, стоимости и цели эффектов строго до первой мутации. Пустой `PopStore` сохраняет быстрый путь `step_month_legacy` без потери скорости на 10k-бенчмарке.
- **Почему:** Полный детерминизм и изоляция `core_sim`, сохранение закона массы между богатством Попов и казной, нулевой риск частичной мутации при ошибке указа и мгновенная совместимость с модами (`test_mod`).

### ADR-014: Рабочая среда редактора на `egui_dock 0.23.0` + `egui_extras 0.38.1`, lossless-запись, `DirtyQueue` и `notify` Hot-Reload
- **Решение:** `egui_dock 0.23.0` и `egui_extras 0.38.1` совместимы с единственным `egui 0.38.1` (подтверждено `cargo tree -d -p render_client`), поэтому рабочая среда `editor_ui` построена поверх `egui::Panel` + `DockArea` (`Карта`, `Редактор сущностей`, `Таблица провинций` на `TableBuilder`) с передачей `viewport_rect` в `wgpu` (`set_viewport`/`set_scissor_rect`) и `StrategyCamera::screen_to_world_xz_in_rect` до 3D-прохода (ноль лага в 1 кадр). `notify 9.0.1` переведён в опциональную фичу `editor` в `render_client` (debounce ~200 мс, `mpsc`, self-write `xxh3` guard, конфликт без перезаписи буфера пользователя). Правки контента идут через `vfs_parser::writer` (`patch_dsl_entity` с сохранением `#`-комментариев, `atomic_write_text`, `.autosave/`), `DirtyQueue` с in-memory проверкой `compile_catalog_from_vfs_with_overlay` и безопасным откатом Hot-Reload на последний валидный `CompiledCatalog`/`WorldState` при любой ошибке.
- **Почему:** Полноценный редактор вокруг живого 3D-вьюпорта без дубликатов зависимостей, безопасное сохранение без потери комментариев и полная изоляция `--no-default-features`.

### ADR-015: Map Painter на дельта-стеке `MapUndoStack`, атомарный экспорт `Rgb8`/`L16`/`L8` и страны с 0 провинций
- **Решение:** Интерактивная кисть рисования (`Владелец`, `Биом`, `Рельеф`, `Границы` + `+ Новая провинция`) хранит историю в компактном дельта-стеке `MapUndoStack` (лимит 64 мазка, дедупликация по `prov_id`/`idx` внутри мазка через `BTreeMap` без копирования всего 1024×512 растра). Во время драга обновляются только `dirty_rect` текстуры/вершин террейна или `ProvinceDataBuffer`; тяжёлая пересборка `rebuild_adjacency_edges`/`CsrGraph`, `borders.rs` и `map_props.rs` отложена на `mouse_up`. Экспорт карты идёт атомарно через `vfs_parser` (`encode_provinces_png` строго `Rgb8`, `encode_heightmap_png` строго `L16`, опциональный `encode_biomes_png` строго `L8`, `serialize_definitions_toml_with_biomes`, `atomic_write_bytes`) с `xxh3`-защитой от self-trigger в `notify`. Пиксельный слой `biomes.png` (`R8Uint`, `binding 9`) сэмплируется в `map.wgsl` 4-tap (2×2) билинейным смешиванием с лёгким `noise warp` и питает рассадку пропов `map_props.rs`; `ProvinceDef.terrain` сохраняется как игровой биом и опционально авто-обновляется по доминирующему биому задетых провинций на `mouse_up`. В `catalog.rs` разрешены страны с `0` провинций (диагностика `Info`), авто-подбор `next_free_map_owner_id >= 1`, а `map_gpu.rs` берёт цвет из `CountryDef.color` для любого `owner_id` (с детерминированным хэш-fallback).
- **Почему:** Плавный FPS при лепке рельефа и покрасе границ/биомов, настоящая пиксельная покраска биомов без перекраски целых провинций, побитово точный round-trip PNG/TOML без новых зависимостей и удобный рабочий поток создания держав до раздачи им земель.

### ADR-016: Цепочка товаров (RGO → здания → потребление Попов) и `GoodFlowTable`
- **Решение:** Заглушечное производство товаров в `step_month_with_pops` заменено на 3 детерминированных шага: добыча RGO (`province_rgo_good`/`province_rgo_output`), работа зданий (`BuildingStore`, атомарная проверка `upkeep_treasury` через `EconLedger::BuildingUpkeep` и всех `inputs`, статусы `NoTreasuryUpkeep`/`MissingInput`) и потребление Попов (`PopTypeRule.needs` в масштабе `size * rate / 10_000` в `i128` с плавным сдвигом `happiness` при удовлетворении ≥80% / <40%). Потоки за месяц пишутся в плоскую `GoodFlowTable` (`from_rgo`, `from_buildings`, `to_buildings`, `to_pops`, `net_delta`). В `vfs_parser` добавлены `EntityKind::Building`, `BuildingDef`, опциональные поля `rgo_good`/`rgo_output` в `ProvinceDef` (с `skip_serializing_if`) и `build_province_rgos`.
- **Почему:** Прозрачный и детерминированный оборот товаров без новых зависимостей, с полным сохранением законов леджеров (`treasury_mismatch`, `pop_wealth_mismatch`, `cross_mismatch` = `None`) и без регрессии `--no-default-features`.

### ADR-017: Собственный data-driven игровой UI (`crates/game_ui`) на `taffy` + `cosmic-text` + `wgpu` и портативный `build_release.bat`
- **Решение:** Игровой HUD (`UiMode::Player`, `F10` / `--player`) вынесен в отдельный чистый крейт `crates/game_ui` (`taffy 0.17.0` + `cosmic-text 0.19.0`, без зависимостей от `wgpu`, `winit`, `egui*`, `notify`) с декларативным парсером `.gui`-шаблонов (`game/gui/*.gui`) из `VfsRoot`, единым DPI/разрешением масштабированием (`scale.rs`), кэшированием `UiSnapshot` по ревизиям и переливом `> 6` товаров в `+N`. Рендеринг перенесён в `render_client` (`ui_gpu.rs` + `shaders/ui.wgsl` с SDF-фаской/тенями, тайлингом `bg_slate.png` 1024×1024, 3-slice баннерами/разделителями, полными mipmap'ами и трилинейной фильтрацией); `egui` остаётся только в `editor_ui` за фичей `editor`, поэтому игровой UI работает и при `--no-default-features`. Для дистрибуции добавлен автопоиск `game/` от `current_exe().parent()` в `main.rs` и `build_release.bat`, собирающий `dist\KulzzEngine-win64.zip`.
- **Почему:** Полный контроль над визуальным языком Grand Strategy, резкость текста и 1px-граней на любом DPI, горячая перезагрузка `.gui` без перекомпиляции Rust, исключение `egui` из финальных игровых сборок и готовность к портативному запуску двойным кликом.
### ADR-018. Стол картографа и статические GLB
Стол использует общий depth-буфер и uniform-буферы карты. Геометрия и mip-цепочки создаются при загрузке проекта.
Для статических моделей используется GLB 2.0 с JSON/BIN через существующий serde_json. Слоты предметов разрешаются через VfsRoot.
Позиционные morph targets доступны загрузчику как данные. Сцена стола использует базовую статическую геометрию.

### ADR-019: Нативный SVG-пайплайн (`resvg` в `render_client`), `StyleBox` / `NinePatch` и `attachments`
- **Решение:** Расширен `crates/game_ui` декларативными `StyleBox` (`slice`, `axis_stretch` `stretch | tile` для краёв/центра, `content_margin`, `expand_margin`, `inner_vignette`, `grain`), `clip_children: false`, слотами `attach <anchor>` и инлайн-SVG, оставляя `game_ui` полностью свободным от `resvg`/`wgpu`. Растеризация SVG перенесена в `render_client::svg_cache` на `resvg 0.51.0` (`default-features = false`, без шрифтов/текста) через `VfsRoot` с кэшем `(asset_key, w, h)`, полной цепочкой mipmap'ов и Zero-Panic Hot-Reload; контракт стиля зафиксирован в `game/gfx/ui/svg/STYLE.md`.
- **Почему:** Позволяет добавлять контрастные `16–28 px` иконки, тайловые 9-slice рамки и выступающие угловые навершия текстом в `.svg` + `.gui` без перекомпиляции Rust, сохраняет поддержку модов и `--no-default-features`, и не дублирует текстовый стек (`cosmic-text`).

### Лиственные рощи на карте
- Клиент загружает геометрию деревьев и материалы из GLB через VFS. PNG рядом с моделью служит для визуальной проверки.
- Экземпляры одной породы используют общий меш. Материалы хранятся в массиве GPU-текстур с mip-уровнями.
- Для проектов без моделей сохраняется встроенное процедурное дерево.

### Единое время календаря и освещения
В режиме SimDay дробная часть текущего суточного шага задаёт часы HUD и фазу освещения. Ограничение темпа применяется к календарю целиком.
Пауза и смена скорости сохраняют долю пройденных суток. Экономика получает один дискретный тик при завершении дня.
