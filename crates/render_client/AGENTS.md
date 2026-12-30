# crates/render_client/AGENTS.md — Локальные правила рендера

## Зависимости и границы
- Поддерживать единую мажорную связку без дублей (`cargo tree -d -p render_client`): `wgpu 30.0.2`, `naga 30.0.2`, `winit 0.30.13`, `egui 0.38.1`, `glam 0.34.4`.
- `editor_ui` и все крейты `egui*` подключаются строго за фичей `default = ["editor"]` и полностью исключаются при `--no-default-features`.
- Перенос на `wgpu 31` отложен до выхода совместимого `egui-wgpu`.

## Нюансы `wgpu 30.0.2`
- Создавать `Instance` через `wgpu::InstanceDescriptor::new_without_display_handle()`.
- В `wgpu::SurfaceConfiguration` обязательно задавать `color_space: wgpu::SurfaceColorSpace::default()`.
- Предпочитать non-sRGB формат swapchain (`!f.is_srgb()`, т. е. `Bgra8Unorm`/`Rgba8Unorm`), чтобы `egui_wgpu` использовал `fs_main_gamma_framebuffer` без предупреждений.
- `surface.get_current_texture()` возвращает `wgpu::CurrentSurfaceTexture` (`Success`/`Suboptimal`/`Lost`/`Outdated`/`Timeout`/`Occluded`/`Validation`).
- В `DepthStencilState`: `depth_write_enabled: Some(true)` и `depth_compare: Some(wgpu::CompareFunction::Less)`.
- В `RenderPipelineDescriptor` и `RenderPassDescriptor` указывать `multiview_mask: None`; в `PipelineLayoutDescriptor` — `immediate_size: 0`.
- Все WGSL-буферы (`CameraUniform`, `ProvinceDataGpu`) — `#[repr(C)]`, размер кратен 16 байтам, `bytemuck::{Pod, Zeroable}`.
- В WGSL избегать зарезервированных слов (`meta` запрещено в `naga 30` — использовать `info`).

## Нюансы `egui 0.38.1` / `egui-wgpu 0.38.1`
- У `egui = "0.38.1"` `default = []`; в `Cargo.toml` обязательно включена фича `default_fonts`.
- Каждый кадр вызывается `ctx.run_ui(raw_input, |ui| ...)` вместо старого `ctx.run`.
- В `full_output.textures_delta.set` хранится список дельт на `TextureId`: вызывать `egui_renderer.update_texture` по каждой дельте, а в конце кадра обязательно `full_output.textures_delta.clear()` (иначе `Drop` паникует).
- В `editor_ui` использовать `egui::Window` (вместо `SidePanel`).
- В `render_frame` биндинг `window` ограничивать `#[cfg(feature = "editor")]`, без `#[allow(unused_variables)]`.

## Камера, координаты и picking
- `glam 0.34.4`, правосторонняя система координат, глубина проекции `0..1` (WebGPU/WGSL).
- Ось `X` — запад→восток (`0..map_width`), ось `Z` — север→юг (`0..map_height`), `row 0` PNG соответствует `z = 0`.
- Picking работает за `O(1)` по CPU-копии `R16Uint` (`province_ids[pz * width + px]`), где `0` зарезервирован под пустоту/границы.
- Перекраска владельца обновляет только `ProvinceDataBuffer` через `queue.write_buffer` без пересборки меша и текстуры `R16Uint`.
