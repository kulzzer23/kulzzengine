# STATUS.md — Текущее состояние движка

**Обновлено:** 2026-12-30 | **Этап Roadmap:** Этап 2.2 — Растровый пайплайн карты `map/mirror_basin` (завершён)

## Работает и покрыто тестами
- Развёрнут 6-крейтовый Cargo workspace (`core_sim`, `vfs_parser`, `net_lockstep`, `editor_ui`, `render_client`, `sim_observer`) с MSRV `1.95` и единой связкой `wgpu 30.0.2` + `egui 0.38.1` + `winit 0.30.13` + `glam 0.34.4` (без дублей мажорных версий `wgpu`/`naga`/`winit`/`egui`).
- В `core_sim` реализованы и покрыты тестами `Fixed64`, `SimRng` (`Xoshiro256++`), `CsrGraph` (`generate_grid` и `from_edges`), `WorldState` (`new_grid` и `from_map_data`), `EconLedger` и `SubsystemHashes` (XXH3).
- В `vfs_parser::map_data` реализована Zero-Panic загрузка и валидация растровых карт (`definitions.toml`, `provinces.png`, `heightmap.png`) через `VfsRoot` и `image` (`png` only) с построением отсортированных `adjacency_edges` (на `BTreeMap`/`BTreeSet`).
- Сгенерирована стартовая карта `game/map/mirror_basin` (`512×256`, **114 провинций**: 96 суши / 18 моря, `sea_level = 20000`, **308 рёбер** графа, 5 держав, Зеркальное Море и 2 центральных острова пролива); `sim_observer --validate` и `--validate --strict --mod test_mod` проходят без ошибок и предупреждений.
- В `render_client` + `editor_ui` работают `EngineSession` (загрузка реальной `map/mirror_basin`), `StrategyCamera` под `512×256`, меш рельефа из `heightmap.png` (`R16Uint`), полупрозрачная плоскость воды на `sea_level`, попиксельные границы (`owner_id` / берег / внутренние) в `map.wgsl` и русский инспектор (название, ландшафт, владелец, перекраска суши).
- Тесты (`just verify`): **31 passed, 0 failed** (`core_sim`: 14, `vfs_parser`: 12, `render_client`: 5).
- Бенчмарк `sim_3650_days_10k_provinces`: база **187.91 ms** (~51.5 мкс/тик); прогон после Этапа 2.2 (Criterion `--quick` при параллельной нагрузке): `[215.38 ms 215.77 ms 217.36 ms]`, `p = 0.10 > 0.05` (no change in performance detected).

## В работе прямо сейчас
- Нет активного незавершённого кода: Задача #5 (Этап 2.2) завершена.

## Известные проблемы / Хвосты
- Переход на `wgpu 31` отложен до выхода совместимого `egui-wgpu`.
- При сборке выводятся только manifest-предупреждения Cargo о заранее добавленных в workspace/крейты неиспользуемых зависимостях (`slotmap`, `zstd`, `cosmic-text`, `taffy`, `notify`, `image`, `net_lockstep` и др.).

## Нюансы адаптации API (`wgpu 30` / `egui 0.38.1` / `glam 0.34.4`)
Подробно зафиксированы в `crates/render_client/AGENTS.md`:
- `egui 0.38.1`: фича `default_fonts`, `ctx.run_ui(...)`, `update_texture` по каждой дельте, `full_output.textures_delta.clear()`, `egui::Window` вместо `SidePanel`.
- `wgpu 30.0.2`: `InstanceDescriptor::new_without_display_handle()`, `SurfaceConfiguration.color_space`, non-sRGB swapchain (`!f.is_srgb()`), `CurrentSurfaceTexture`, `depth_write_enabled: Some(...)`, `multiview_mask: None`.
- `naga 30`: слово `meta` зарезервировано в WGSL (используется `info`).

## Последний Handoff
- Выполнена Задача #5 (Этап 2.2): реальный растровый пайплайн `map/mirror_basin` подключён end-to-end (`vfs_parser` → `core_sim` → `render_client` + вода + попиксельные границы + `crates/render_client/AGENTS.md` + ADR-008).
- Все проверки зелёные: `just verify` (31 тест), `just validate`, `just validate-mod`, `cargo tree -d -p render_client`, `cargo check -p render_client --no-default-features`, `cargo build -p render_client` и GPU smoke-тест (`STDERR` пуст).
- Следующий шаг: DSL-парсер в `vfs_parser` (сущности/события/решения), либо CDLOD / сглаженные границы Marching Squares / подписи провинций на карте.
- Команда запуска: `cargo run -p render_client -- --project .` (или `just run`).