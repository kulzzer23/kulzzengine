# STATUS.md — Справочное состояние движка

> ТОЛЬКО ФАКТЫ. Этот файл НЕ содержит задач к выполнению и НЕ является ТЗ.

**Стек:** MSRV `1.95`, `wgpu 30.0.2`, `naga 30.0.2`, `winit 0.30.13`, `egui 0.38.1`, `egui_dock 0.23.0`, `egui_extras 0.38.1`, `taffy 0.17.0`, `cosmic-text 0.19.0`, `notify 9.0.1`, `glam 0.34.4`, `resvg 0.51.0` (`default-features = false`).

## Workspace (7 крейтов)
- `core_sim` — 0 зависимостей от GPU/окна/сети/FS. Fixed64, ID, `Command`, `SimRules` (`Gauge` + `ButtonSet`), `PopStore` (SoA), `ActiveMechanics`, `step_month_with_pops` / `step_month_legacy`, `EconLedger`, `SubsystemHashes`, `WorldCore` + `ModuleHost`, SDK модулей и живой модуль `war_exhaustion`. Бенчмарк `sim_3650_days_10k_provinces`: `213.90 ms` по центру выборки (время изменилось относительно предыдущей критерий-базы).
- `vfs_parser` — DSL-парсер/форматтер, `SchemaRegistry`, `CompiledCatalog`, `sim_bridge`, lossless `writer` + `.autosave/`, `map_painter` IO (`provinces.png`, `heightmap.png`, `biomes.png`, `definitions.toml`).
- `net_lockstep` — каркас (пока не подключён в `render_client` / `sim_observer`).
- `game_ui` — 0 зависимостей от `resvg`/`wgpu`/`winit`/`egui`/`notify`. `taffy` + `cosmic-text`, `.gui`-DSL, `StyleBox`/`NinePatch` (`axis_stretch`, `expand_margin`, `inner_vignette`, `grain`), `clip_children: false`, `attachments`, SVG-ссылки и инлайн `svg <name> = """..."""`.
- `editor_ui` — `egui_dock` + `egui_extras`, только за флагом `default = ["editor"]` (`Content Browser`, `Entity Editor`, `Data Grid`, `Map Painter`, консоль диагностики, legacy `player_*`).
- `render_client` — `wgpu` карта (`mirror_basin` `1024×512`, `124` пров.: `104` суша / `20` море, `328` рёбер), `ui_gpu` + `shaders/ui.wgsl` (без слова `meta`), `svg_cache.rs` (`resvg`, mipmaps, Hot-Reload), `hot_reload.rs` (`.gui`, `.svg`, `entry_map/`), стол картографа (7 RGBA PNG + 6 Sobel normal maps, GPU-слои `512×512`, 10 mips), загрузчик GLB 2.0, лиственные деревья из `tools/blender/trees.py` (Blender `5.3.1`, 3 GLB по `4272` треугольника).
- `sim_observer` — `--validate [--strict] [--mod ...]`, `--smoke-sim N`.

## Базовый контент (`game/` и `mods/test_mod/`)
- `game/`: `5` стран, `3` товара, `3` типа попов, `3` модификатора, `2` механики (`Gauge` + `ButtonSet`), `game/gfx/ui/svg/` (`STYLE.md` + 5 тестовых SVG).
- `mods/test_mod/`: добавляет 4-й товар (`goods=4`).

## Последние зафиксированные проверки и размеры
- Последний handoff: Шаг 2A Micro-Godot v2 (`WorldCore`/`ModuleHost`/SDK/`war_exhaustion`) завершён; `just verify` — успешен.
- `cargo test -p core_sim`: 43 тестовых сценария прошли (unit + integration в модуле).
- `cargo clippy --workspace --all-targets -- -D warnings`: успешен.
- `cargo test -p vfs_parser`: 40 тестов прошли.
- `cargo test -p render_client --lib`: 54 теста прошли.
- `cargo check -p render_client --no-default-features`: успешен.
- `cargo run -p sim_observer -- --validate`: `catalog_rev=0xc22fecefeeeb7947`, `rules_hash=0x6fba55a6eee82195`, `simulation_checksum=0x520e40096edae2f5`, `client_assets_checksum=0x96d5f412eb06e34a`.
- `cargo test -p game_ui`: `8 passed`
- `cargo test -p render_client svg_cache`: `2 passed` (ранее весь `render_client`: `32 passed`)
- `cargo test -p editor_ui`: `0 passed`
- `cargo check -p render_client --no-default-features`: чист (`editor_ui`, `egui*`, `notify` вырезаются)
- `build_release.bat --no-pause`: `KulzzEngine.exe` `21 280 768` Б (~21.3 МБ), `KulzzEngine-win64.zip` `93 560 410` Б (~93.6 МБ)

## Известные факты (не трогать без явного ТЗ)
- `game/common/goods/dicks.dsl` удалён локально; `game/common/countries/c01.dsl` имеет локальные правки. После удаления `dicks.dsl` полный `just verify` ещё не перезаписывался (до удаления падал `dsl_catalog_tests.rs:398`: `4` vs `3` товара).
- В `core_sim::tests::pops_mechanics_tests` ранее отмечалось расхождение поля `PopTypeRule::needs`.
- Cargo выдаёт предупреждения о заранее объявленных неиспользуемых зависимостях (`slotmap`, `zstd`, `tracing`, `core_sim`, `postcard`, `net_lockstep`, `tracing-subscriber`).
- `wgpu 31` отложен до выхода совместимого `egui-wgpu`.
- Производительность большого леса из GLB-деревьев не профилировалась.
- `KulzzEngine-win64.zip` (~93.6 МБ) включает тяжёлые PNG в `game/gfx/ui/` и `game/gfx/table/`.