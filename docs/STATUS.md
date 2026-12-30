# STATUS.md — Текущее состояние движка

**Обновлено:** 2026-12-30 | **Этап Roadmap:** Этап 2.1 — Минимальный графический клиент (завершён)

## Работает и покрыто тестами
- Развёрнут 6-крейтовый Cargo workspace (`core_sim`, `vfs_parser`, `net_lockstep`, `editor_ui`, `render_client`, `sim_observer`) с MSRV `1.95` и единой связкой `wgpu 30.0.2` + `egui 0.38.1` + `winit 0.30.13` + `glam 0.34.4` (без дублей мажорных версий `wgpu`/`naga`/`winit`/`egui`).
- В `core_sim` реализованы и покрыты тестами `Fixed64`, `SimRng` (`Xoshiro256++`), `CsrGraph` (сетка 100×100), `WorldState::step_day` (`rayon` Read → Parallel Compute → Deterministic Reduce) и `SubsystemHashes` (XXH3).
- Интеграционные тесты `det_1_vs_8_threads` (1 000 тиков), `save_reload_invariant` (`postcard`) и `econ_tests` проходят; `just verify` — 0 ошибок и 0 предупреждений кода.
- Бенчмарк `sim_3650_days_10k_provinces` (10 лет / 3 650 тиков на 10 000 провинций, с месячным аудитом `EconLedger`): **187.91 ms** (~51.5 мкс/тик).
- В `render_client` + `editor_ui` реализованы `EngineSession`, `StrategyCamera` (`glam`), `MapGpu` + `map.wgsl` (сетка 100×100, `R16Uint`, `ProvinceDataBuffer`, внутренние/межгосударственные границы по `cell_uv`, `hovered`/`selected`), русский инспектор `editor_ui::draw_inspector` строго под `#[cfg(feature = "editor")]`.

## В работе прямо сейчас
- Нет активного незавершённого кода: Задача #4 (Этап 2.1) завершена.

## Известные проблемы / Хвосты
- Переход на `wgpu 31` отложен до выхода совместимого `egui-wgpu`.
- При сборке выводятся только manifest-предупреждения Cargo о заранее добавленных в workspace/крейты неиспользуемых зависимостях (`slotmap`, `zstd`, `cosmic-text`, `taffy`, `notify`, `image`, `net_lockstep` и др.).
- В рабочей папке `d:\kulzzengine` отсутствует каталог `.git`.

## Нюансы адаптации API (`wgpu 30` / `egui 0.38.1` / `glam 0.34.4`)
- В `Cargo.toml` для `egui 0.38.1` явно включена фича `default_fonts` (`default = []`), иначе `epaint` не находит шрифты для `Proportional`/`Monospace`.
- В `editor_ui` панель инспектора переведена с `SidePanel` на `egui::Window`.
- В `app.rs` для `wgpu 30` задаётся `color_space: wgpu::SurfaceColorSpace::default()`, предпочтительный формат swapchain — non-sRGB (`!f.is_srgb()`, без предупреждения `egui_wgpu`), используется `wgpu::InstanceDescriptor::new_without_display_handle()`, `wgpu::CurrentSurfaceTexture`, `depth_write_enabled: Some(true)` / `depth_compare: Some(...)`, `multiview_mask: None`.
- В `app.rs` для `egui 0.38.1` / `egui-wgpu 0.38.1` используется `ctx.run_ui(...)`, пообъектный вызов `update_texture` по списку `deltas` из `full_output.textures_delta.set` и обязательный `full_output.textures_delta.clear()` (иначе `Drop` у `TexturesDelta` паникует).
- В `render_frame` биндинг `window` вынесен под `#[cfg(feature = "editor")]`, чтобы сборка `--no-default-features` проходила без `unused_variables` и `#[allow(...)]`.

## Последний Handoff
- Выполнена Задача #4 (Этап 2.1): `just verify` (24 теста: `core_sim` 13, `vfs_parser` 6, `render_client` 5), `cargo check -p render_client --no-default-features`, `cargo clippy -p render_client --no-default-features --all-targets -- -D warnings` и `cargo build -p render_client` зелёные.
- Следующий шаг: DSL-парсер в `vfs_parser` или CDLOD/вода/внешние границы Marching Squares в `render_client`.
- Команда проверки: `just verify` и `just run` (или `cargo run -p render_client -- --project .`).