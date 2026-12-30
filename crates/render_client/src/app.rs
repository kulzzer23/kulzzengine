use crate::camera::StrategyCamera;
use crate::map_gpu::MapGpu;
use crate::session::EngineSession;
use glam::Vec2;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

struct GpuState {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,
    map_gpu: MapGpu,
    #[cfg(feature = "editor")]
    egui_state: egui_winit::State,
    #[cfg(feature = "editor")]
    egui_renderer: egui_wgpu::Renderer,
}

pub struct App {
    session: EngineSession,
    camera: StrategyCamera,
    window: Option<Arc<Window>>,
    gpu: Option<GpuState>,
    cursor_pos: Vec2,
    dragging_pan: bool,
    last_drag_pos: Vec2,
    start_instant: Instant,
}

impl App {
    pub fn new(session: EngineSession) -> Self {
        let map_w = session.map.width;
        let map_h = session.map.height;
        Self {
            session,
            camera: StrategyCamera::new(16.0 / 9.0, map_w, map_h),
            window: None,
            gpu: None,
            cursor_pos: Vec2::ZERO,
            dragging_pan: false,
            last_drag_pos: Vec2::ZERO,
            start_instant: Instant::now(),
        }
    }

    fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth_texture"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        tex.create_view(&wgpu::TextureViewDescriptor::default())
    }

    fn init_gpu(&mut self, window: Arc<Window>) -> Result<(), String> {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("create_surface failed: {e}"))?;

        let adapter = pollster_block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("request_adapter failed: {e}"))?;

        let (device, queue) =
            pollster_block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| format!("request_device failed: {e}"))?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::default(),
        };
        surface.configure(&device, &config);

        self.session.style = self.session.style.with_surface_srgb(format.is_srgb());
        let depth_view = Self::create_depth_view(&device, config.width, config.height);
        let map_gpu = MapGpu::new(
            &device,
            &queue,
            format,
            &self.session.vfs,
            &self.session.map,
            &self.session.world,
            self.session.style,
        );
        self.session.style_dirty = false;
        self.camera.aspect = config.width as f32 / config.height.max(1) as f32;

        #[cfg(feature = "editor")]
        let (egui_state, egui_renderer) = {
            let ctx = egui::Context::default();
            let state = egui_winit::State::new(
                ctx,
                egui::ViewportId::ROOT,
                &window,
                Some(window.scale_factor() as f32),
                None,
                None,
            );
            let renderer = egui_wgpu::Renderer::new(
                &device,
                format,
                egui_wgpu::RendererOptions::default(),
            );
            (state, renderer)
        };

        self.gpu = Some(GpuState {
            surface,
            device,
            queue,
            config,
            depth_view,
            map_gpu,
            #[cfg(feature = "editor")]
            egui_state,
            #[cfg(feature = "editor")]
            egui_renderer,
        });
        Ok(())
    }

    fn render_frame(&mut self) {
        self.session.update_simulation();

        #[cfg(feature = "editor")]
        let (Some(window), Some(gpu)) = (self.window.as_ref(), self.gpu.as_mut()) else {
            return;
        };
        #[cfg(not(feature = "editor"))]
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };

        if self.session.province_dirty {
            gpu.map_gpu.update_province_buffer(
                &gpu.queue,
                &self.session.map,
                &self.session.world,
            );
            self.session.province_dirty = false;
        }
        if self.session.borders_dirty {
            gpu.map_gpu.rebuild_borders(
                &gpu.device,
                &gpu.queue,
                &self.session.map,
                &self.session.world,
            );
            self.session.borders_dirty = false;
        }
        if self.session.style_dirty {
            gpu.map_gpu.update_style_buffer(&gpu.queue, self.session.style);
            self.session.style_dirty = false;
        }

        gpu.map_gpu.update_camera(
            &gpu.queue,
            self.camera.view_proj(),
            self.camera.eye(),
            self.camera.distance,
            self.start_instant.elapsed().as_secs_f32(),
            self.session.hovered_province,
            self.session.selected_province,
        );

        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return,
            wgpu::CurrentSurfaceTexture::Validation => return,
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame_encoder"),
            });

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("map_render_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.08,
                            g: 0.10,
                            b: 0.14,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gpu.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            // 1. Атмосферный фон (fullscreen triangle без записи глубины).
            rpass.set_bind_group(0, &gpu.map_gpu.bind_group, &[]);
            rpass.set_pipeline(&gpu.map_gpu.backdrop_pipeline);
            rpass.draw(0..3, 0..1);

            // 2. Рельеф + матовая юбка диорамы.
            rpass.set_pipeline(&gpu.map_gpu.terrain_pipeline);
            rpass.set_vertex_buffer(0, gpu.map_gpu.vertex_buffer.slice(..));
            rpass.set_index_buffer(gpu.map_gpu.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            rpass.draw_indexed(0..gpu.map_gpu.index_count, 0, 0..1);

            // 3. Живая вода без сетки.
            rpass.set_pipeline(&gpu.map_gpu.water_pipeline);
            rpass.set_vertex_buffer(0, gpu.map_gpu.water_vertex_buffer.slice(..));
            rpass.set_index_buffer(
                gpu.map_gpu.water_index_buffer.slice(..),
                wgpu::IndexFormat::Uint32,
            );
            rpass.draw_indexed(0..6, 0, 0..1);

            // 4. Процедурная природа: сначала контактные тени под кронами/валунами, затем меши.
            if self.session.show_forests || self.session.show_rocks {
                rpass.set_pipeline(&gpu.map_gpu.shadow_pipeline);
                rpass.set_vertex_buffer(0, gpu.map_gpu.shadow_quad_vb.slice(..));
                rpass.set_index_buffer(
                    gpu.map_gpu.shadow_quad_ib.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                if self.session.show_forests {
                    if gpu.map_gpu.spruces.instance_count > 0 {
                        rpass.set_vertex_buffer(1, gpu.map_gpu.spruces.instance_buffer.slice(..));
                        rpass.draw_indexed(0..6, 0, 0..gpu.map_gpu.spruces.instance_count);
                    }
                    if gpu.map_gpu.pines.instance_count > 0 {
                        rpass.set_vertex_buffer(1, gpu.map_gpu.pines.instance_buffer.slice(..));
                        rpass.draw_indexed(0..6, 0, 0..gpu.map_gpu.pines.instance_count);
                    }
                    if gpu.map_gpu.deciduous.instance_count > 0 {
                        rpass.set_vertex_buffer(1, gpu.map_gpu.deciduous.instance_buffer.slice(..));
                        rpass.draw_indexed(0..6, 0, 0..gpu.map_gpu.deciduous.instance_count);
                    }
                }
                if self.session.show_rocks && gpu.map_gpu.boulders.instance_count > 0 {
                    rpass.set_vertex_buffer(1, gpu.map_gpu.boulders.instance_buffer.slice(..));
                    rpass.draw_indexed(0..6, 0, 0..gpu.map_gpu.boulders.instance_count);
                }

                rpass.set_pipeline(&gpu.map_gpu.prop_pipeline);
                if self.session.show_forests {
                    if gpu.map_gpu.spruces.instance_count > 0 {
                        rpass.set_vertex_buffer(0, gpu.map_gpu.spruces.vertex_buffer.slice(..));
                        rpass.set_vertex_buffer(1, gpu.map_gpu.spruces.instance_buffer.slice(..));
                        rpass.set_index_buffer(
                            gpu.map_gpu.spruces.index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        rpass.draw_indexed(
                            0..gpu.map_gpu.spruces.index_count,
                            0,
                            0..gpu.map_gpu.spruces.instance_count,
                        );
                    }
                    if gpu.map_gpu.pines.instance_count > 0 {
                        rpass.set_vertex_buffer(0, gpu.map_gpu.pines.vertex_buffer.slice(..));
                        rpass.set_vertex_buffer(1, gpu.map_gpu.pines.instance_buffer.slice(..));
                        rpass.set_index_buffer(
                            gpu.map_gpu.pines.index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        rpass.draw_indexed(
                            0..gpu.map_gpu.pines.index_count,
                            0,
                            0..gpu.map_gpu.pines.instance_count,
                        );
                    }
                    if gpu.map_gpu.deciduous.instance_count > 0 {
                        rpass.set_vertex_buffer(0, gpu.map_gpu.deciduous.vertex_buffer.slice(..));
                        rpass.set_vertex_buffer(1, gpu.map_gpu.deciduous.instance_buffer.slice(..));
                        rpass.set_index_buffer(
                            gpu.map_gpu.deciduous.index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        rpass.draw_indexed(
                            0..gpu.map_gpu.deciduous.index_count,
                            0,
                            0..gpu.map_gpu.deciduous.instance_count,
                        );
                    }
                }
                if self.session.show_rocks && gpu.map_gpu.boulders.instance_count > 0 {
                    rpass.set_vertex_buffer(0, gpu.map_gpu.boulders.vertex_buffer.slice(..));
                    rpass.set_vertex_buffer(1, gpu.map_gpu.boulders.instance_buffer.slice(..));
                    rpass.set_index_buffer(
                        gpu.map_gpu.boulders.index_buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    rpass.draw_indexed(
                        0..gpu.map_gpu.boulders.index_count,
                        0,
                        0..gpu.map_gpu.boulders.instance_count,
                    );
                }
            }

            // 5. Антиалиаснутые векторные границы держав.
            if gpu.map_gpu.border_index_count > 0 {
                rpass.set_pipeline(&gpu.map_gpu.border_pipeline);
                rpass.set_vertex_buffer(0, gpu.map_gpu.border_vertex_buffer.slice(..));
                rpass.set_index_buffer(
                    gpu.map_gpu.border_index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                rpass.draw_indexed(0..gpu.map_gpu.border_index_count, 0, 0..1);
            }

            // 6. Маркеры центров сухопутных провинций.
            if self.session.show_markers && gpu.map_gpu.markers.instance_count > 0 {
                rpass.set_pipeline(&gpu.map_gpu.marker_pipeline);
                rpass.set_vertex_buffer(0, gpu.map_gpu.markers.vertex_buffer.slice(..));
                rpass.set_vertex_buffer(1, gpu.map_gpu.markers.instance_buffer.slice(..));
                rpass.set_index_buffer(
                    gpu.map_gpu.markers.index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                rpass.draw_indexed(
                    0..gpu.map_gpu.markers.index_count,
                    0,
                    0..gpu.map_gpu.markers.instance_count,
                );
            }
        }

        #[cfg(feature = "editor")]
        {
            let raw_input = gpu.egui_state.take_egui_input(window);
            let snapshot = self.session.snapshot();
            let mut actions = editor_ui::InspectorActions::default();
            let mut full_output = gpu.egui_state.egui_ctx().run_ui(raw_input, |ui| {
                actions = editor_ui::draw_inspector(ui.ctx(), &snapshot);
            });
            self.session.apply_actions(actions);

            gpu.egui_state
                .handle_platform_output(window, full_output.platform_output);
            let tris = gpu
                .egui_state
                .egui_ctx()
                .tessellate(full_output.shapes, full_output.pixels_per_point);
            for (id, deltas) in &full_output.textures_delta.set {
                for delta in deltas {
                    gpu.egui_renderer
                        .update_texture(&gpu.device, &gpu.queue, *id, delta);
                }
            }
            let screen_desc = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [gpu.config.width, gpu.config.height],
                pixels_per_point: full_output.pixels_per_point,
            };
            gpu.egui_renderer.update_buffers(
                &gpu.device,
                &gpu.queue,
                &mut encoder,
                &tris,
                &screen_desc,
            );
            {
                let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui_render_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: None,
                    occlusion_query_set: None,
                    timestamp_writes: None,
                    multiview_mask: None,
                });
                let mut rpass_static = rpass.forget_lifetime();
                gpu.egui_renderer
                    .render(&mut rpass_static, &tris, &screen_desc);
            }
            for id in &full_output.textures_delta.free {
                gpu.egui_renderer.free_texture(id);
            }
            full_output.textures_delta.clear();
        }

        gpu.queue.submit(Some(encoder.finish()));
        gpu.queue.present(frame);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("4X Sandbox | WASD/колесо/СКМ — камера, ЛКМ — провинция, Space — пауза");
        match event_loop.create_window(attrs) {
            Ok(win) => {
                let win = Arc::new(win);
                self.window = Some(win.clone());
                if let Err(err) = self.init_gpu(win) {
                    tracing::error!("{err}");
                    event_loop.exit();
                }
            }
            Err(err) => {
                tracing::error!("create_window failed: {err}");
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        #[cfg(feature = "editor")]
        if let (Some(win), Some(gpu)) = (self.window.as_ref(), self.gpu.as_mut()) {
            let resp = gpu.egui_state.on_window_event(win, &event);
            if resp.consumed {
                return;
            }
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.config.width = new_size.width.max(1);
                    gpu.config.height = new_size.height.max(1);
                    gpu.surface.configure(&gpu.device, &gpu.config);
                    gpu.depth_view =
                        Self::create_depth_view(&gpu.device, gpu.config.width, gpu.config.height);
                    self.camera.aspect = gpu.config.width as f32 / gpu.config.height.max(1) as f32;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let pos = Vec2::new(position.x as f32, position.y as f32);
                if self.dragging_pan {
                    let delta = pos - self.last_drag_pos;
                    self.camera.pan(-delta.x * 0.12, -delta.y * 0.12);
                }
                self.last_drag_pos = pos;
                self.cursor_pos = pos;

                if let Some(gpu) = self.gpu.as_ref() {
                    let vp = Vec2::new(gpu.config.width as f32, gpu.config.height as f32);
                    self.session.hovered_province = self
                        .camera
                        .screen_to_world_xz_at_y(pos, vp, gpu.map_gpu.sea_y)
                        .and_then(|xz| gpu.map_gpu.world_to_province_id(xz.x, xz.y));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => match button {
                MouseButton::Middle | MouseButton::Right => {
                    self.dragging_pan = state == ElementState::Pressed;
                    self.last_drag_pos = self.cursor_pos;
                }
                MouseButton::Left if state == ElementState::Pressed => {
                    if let Some(gpu) = self.gpu.as_ref() {
                        let vp = Vec2::new(gpu.config.width as f32, gpu.config.height as f32);
                        self.session.selected_province = self
                            .camera
                            .screen_to_world_xz_at_y(self.cursor_pos, vp, gpu.map_gpu.sea_y)
                            .and_then(|xz| gpu.map_gpu.world_to_province_id(xz.x, xz.y));
                    }
                }
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.05,
                };
                self.camera.zoom(y);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match code {
                        KeyCode::KeyW | KeyCode::ArrowUp => self.camera.pan(0.0, -2.0),
                        KeyCode::KeyS | KeyCode::ArrowDown => self.camera.pan(0.0, 2.0),
                        KeyCode::KeyA | KeyCode::ArrowLeft => self.camera.pan(-2.0, 0.0),
                        KeyCode::KeyD | KeyCode::ArrowRight => self.camera.pan(2.0, 0.0),
                        KeyCode::Space => self.session.toggle_pause(),
                        _ => {}
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(win) = self.window.as_ref() {
            win.request_redraw();
        }
    }
}

fn pollster_block_on<F: std::future::Future>(fut: F) -> F::Output {
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
    fn dummy_raw_waker() -> RawWaker {
        fn no_op(_: *const ()) {}
        fn clone(_: *const ()) -> RawWaker {
            dummy_raw_waker()
        }
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, no_op, no_op, no_op);
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    let waker = unsafe { Waker::from_raw(dummy_raw_waker()) };
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(res) => return res,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}