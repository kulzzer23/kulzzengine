# Активная задача: Этап 2.1 — Минимальный графический клиент (`render_client` + `editor_ui`)

**Цель:** Запустить живое окно на `wgpu 30` + `winit 0.30.13` + `egui-wgpu 0.38.1`, подключённое к `WorldState` и `VfsRoot`, с процедурной 3D-картой 100×100, picking провинций и инспектором `editor_ui` за фичей `editor`.

## Чек-лист
- [x] `crates/render_client/src/session.rs`: `EngineSession` (`VfsRoot`, `VfsChecksums`, `WorldState`, пауза/скорость, выбор и перекраска провинций).
- [x] `crates/render_client/src/camera.rs`: стратегическая камера на `glam` (`WASD`, зум, СКМ/ПКМ, raycast на `y = 0`).
- [x] `crates/render_client/src/map_gpu.rs` и `src/shaders/map.wgsl`: меш террейна 100×100, текстура `ProvinceId` (`R16Uint`), `ProvinceDataBuffer`, границы провинций/владельцев, `hovered`/`selected`.
- [x] `crates/editor_ui/src/lib.rs`: `InspectorSnapshot`, `InspectorActions`, `draw_inspector` (русский интерфейс).
- [x] `crates/render_client/src/app.rs` + `lib.rs` + `main.rs`: `winit 0.30.13` `ApplicationHandler`, `wgpu 30`, `egui-wgpu` / `egui-winit` строго под `#[cfg(feature = "editor")]`, CLI `--project <path>`.
- [x] Юнит-тесты в `render_client` (`ProvinceDataGpu` выравнивание, `world_to_province_id`, `EngineSession`).
- [x] Прогнать `just verify`, `cargo tree -d -p render_client`, `cargo check -p render_client --no-default-features`, `cargo build -p render_client`.
- [x] Устранить предупреждение `unused_variables` для `window` при `--no-default-features` и разделить внутренние/межгосударственные границы в `map.wgsl`.
- [x] Обновить `docs/STATUS.md` и `docs/tasks/active_task.md`.

## Критерии приёмки
1. `just verify` и `cargo build -p render_client` проходят с нулём ошибок.
2. `cargo check --workspace --no-default-features` собирается без `editor_ui` и `egui*`.
3. В `core_sim` и `vfs_parser` нет графических зависимостей.