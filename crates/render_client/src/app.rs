use crate::camera::{StrategyCamera, ViewportRect};
use crate::map_gpu::MapGpu;
use crate::session::EngineSession;
use crate::ui_gpu::UiGpuRenderer;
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
    ui_gpu: UiGpuRenderer,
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
    last_drag_instant: Instant,
    pan_up: bool,
    pan_down: bool,
    pan_left: bool,
    pan_right: bool,
    rmb_down_pos: Option<Vec2>,
    last_frame_instant: Instant,
    displayed_paper: Option<f32>,
    start_instant: Instant,
    /// Активный прямоугольник 3D-вьюпорта в **физических** пикселях surface.
    viewport_px: Option<ViewportRect>,
    is_player_mode: bool,
    game_ui: game_ui::GameUiEngine,
    ctrl_held: bool,
    #[cfg(feature = "editor")]
    editor_workspace: editor_ui::EditorWorkspace,
    #[cfg(feature = "editor")]
    shift_held: bool,
    #[cfg(feature = "editor")]
    alt_held: bool,
    #[cfg(feature = "editor")]
    lmb_painting: bool,
    #[cfg(feature = "editor")]
    last_pixels_per_point: f32,
}

impl App {
    pub fn new(session: EngineSession) -> Self {
        Self::new_with_options(session, false)
    }

    pub fn new_with_options(session: EngineSession, start_in_player_mode: bool) -> Self {
        let map_w = session.map.width;
        let map_h = session.map.height;
        let now = Instant::now();
        let docs = match session.load_gui_documents() {
            Ok(d) => d,
            Err(err) => {
                tracing::error!("GUI parse error on startup: {err}");
                game_ui::GuiDocumentSet::default()
            }
        };
        let sys_fonts = load_system_fonts_for_game_ui();
        let font_refs: Vec<(&str, Vec<u8>)> = sys_fonts
            .iter()
            .map(|(n, b)| (n.as_str(), b.clone()))
            .collect();
        let game_ui = game_ui::GameUiEngine::new(docs, &font_refs);

        #[cfg(feature = "editor")]
        let is_player_mode = start_in_player_mode;
        #[cfg(not(feature = "editor"))]
        let is_player_mode = {
            let _ = start_in_player_mode;
            true
        };

        #[cfg(feature = "editor")]
        let editor_workspace = editor_ui::EditorWorkspace::new();
        Self {
            session,
            camera: StrategyCamera::new(16.0 / 9.0, map_w, map_h),
            window: None,
            gpu: None,
            cursor_pos: Vec2::ZERO,
            dragging_pan: false,
            last_drag_pos: Vec2::ZERO,
            last_drag_instant: now,
            pan_up: false,
            pan_down: false,
            pan_left: false,
            pan_right: false,
            rmb_down_pos: None,
            last_frame_instant: now,
            displayed_paper: None,
            start_instant: now,
            viewport_px: None,
            is_player_mode,
            game_ui,
            ctrl_held: false,
            #[cfg(feature = "editor")]
            editor_workspace,
            #[cfg(feature = "editor")]
            shift_held: false,
            #[cfg(feature = "editor")]
            alt_held: false,
            #[cfg(feature = "editor")]
            lmb_painting: false,
            #[cfg(feature = "editor")]
            last_pixels_per_point: 1.0,
        }
    }

    fn camera_input_dir(&self) -> Vec2 {
        let mut dir = Vec2::ZERO;
        if self.pan_left {
            dir.x -= 1.0;
        }
        if self.pan_right {
            dir.x += 1.0;
        }
        if self.pan_up {
            dir.y -= 1.0;
        }
        if self.pan_down {
            dir.y += 1.0;
        }
        dir
    }

    fn clear_pan_keys(&mut self) {
        self.pan_up = false;
        self.pan_down = false;
        self.pan_left = false;
        self.pan_right = false;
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
            &self.session.catalog,
            self.session.style,
        );
        self.session.style_dirty = false;
        self.camera.aspect = config.width as f32 / config.height.max(1) as f32;

        let ui_gpu = UiGpuRenderer::new(
            &device,
            &queue,
            format,
            &self.session.project_dir,
            &self.game_ui.text,
        );

        #[cfg(feature = "editor")]
        let (egui_state, egui_renderer) = {
            let ctx = egui::Context::default();
            configure_paradox_fonts(&ctx);
            load_player_disk_assets(&ctx, &self.session.project_dir);
            let state = egui_winit::State::new(
                ctx,
                egui::ViewportId::ROOT,
                &window,
                Some(window.scale_factor() as f32),
                None,
                None,
            );
            let renderer =
                egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
            (state, renderer)
        };

        self.gpu = Some(GpuState {
            surface,
            device,
            queue,
            config,
            depth_view,
            map_gpu,
            ui_gpu,
            #[cfg(feature = "editor")]
            egui_state,
            #[cfg(feature = "editor")]
            egui_renderer,
        });
        Ok(())
    }

    fn render_frame(&mut self) {
        let now = Instant::now();
        let dt = now
            .saturating_duration_since(self.last_frame_instant)
            .as_secs_f32()
            .clamp(0.0, 0.05);
        self.last_frame_instant = now;

        self.session.update_simulation();
        self.session
            .update_army_render_progress(std::time::Duration::from_secs_f32(dt));
        #[cfg(feature = "editor")]
        self.session.poll_editor_background();

        if self.session.gui_dirty {
            self.session.gui_dirty = false;
            match self.session.load_gui_documents() {
                Ok(docs) => {
                    self.game_ui.set_documents(docs);
                    tracing::info!("GUI hot-reloaded cleanly");
                }
                Err(err) => {
                    tracing::error!("GUI hot-reload syntax error (keeping previous UI): {err}");
                }
            }
        }
        if self.session.ui_textures_dirty {
            self.session.ui_textures_dirty = false;
            if let Some(gpu) = self.gpu.as_mut() {
                gpu.ui_gpu
                    .reload_disk_textures(&gpu.device, &gpu.queue, &self.session.project_dir);
            }
        }

        // Плавное инертное обновление камеры (WASD/стрелки + зум + остаточная скорость СКМ).
        #[cfg(feature = "editor")]
        let kb_blocked = !self.is_player_mode
            && self
                .gpu
                .as_ref()
                .is_some_and(|gpu| gpu.egui_state.egui_ctx().text_edit_focused());
        #[cfg(not(feature = "editor"))]
        let kb_blocked = false;
        let input_dir = if !kb_blocked && self.viewport_px.is_some() {
            self.camera_input_dir()
        } else {
            Vec2::ZERO
        };
        self.camera.update(input_dir, self.dragging_pan, dt);

        #[cfg(feature = "editor")]
        let (Some(window), Some(gpu)) = (self.window.as_ref(), self.gpu.as_mut()) else {
            return;
        };
        #[cfg(not(feature = "editor"))]
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };

        #[cfg(feature = "editor")]
        let mut egui_output_opt: Option<egui::FullOutput> = None;
        let mut game_ui_draw_list: Option<game_ui::UiDrawList> = None;
        let vp_opt: Option<ViewportRect>;

        if self.is_player_mode {
            vp_opt = if gpu.config.width >= 1 && gpu.config.height >= 1 {
                Some(ViewportRect::full(
                    gpu.config.width as f32,
                    gpu.config.height as f32,
                ))
            } else {
                None
            };
            #[cfg(feature = "editor")]
            let os_scale = window.scale_factor() as f32;
            #[cfg(not(feature = "editor"))]
            let os_scale = self
                .window
                .as_ref()
                .map(|w| w.scale_factor() as f32)
                .unwrap_or(1.0);

            let (draw_list, ui_actions) = {
                let _ = self.session.game_ui_snapshot();
                self.session.project_military_overlays(
                    &self.camera,
                    gpu.config.width as f32,
                    gpu.config.height as f32,
                );
                let snap = self.session.game_ui_snapshot();
                self.game_ui.update_and_draw(
                    gpu.config.width,
                    gpu.config.height,
                    os_scale,
                    snap,
                    dt,
                )
            };
            let (focus_opt, switch_to_editor) = self.session.apply_game_ui_actions(ui_actions);
            if let Some((cx, cz)) = focus_opt {
                self.camera.focus_on(cx, cz);
            }
            #[cfg(feature = "editor")]
            if switch_to_editor {
                self.is_player_mode = false;
            }
            #[cfg(not(feature = "editor"))]
            let _ = switch_to_editor;
            game_ui_draw_list = Some(draw_list);
        } else {
            #[cfg(feature = "editor")]
            {
                let raw_input = gpu.egui_state.take_egui_input(window);
                let snapshot = self.session.snapshot();
                self.session.refresh_ui_caches_if_needed();
                let provinces = self.session.cached_province_grid_rows();
                let countries = self.session.cached_country_choices();
                let dirty_entries = self.session.dirty_summary_rows();
                let map_painter = self.session.map_painter_snapshot();
                let player_country = self.session.cached_player_country();
                let mut editor_out = editor_ui::EditorOutput::default();
                let full_output = gpu.egui_state.egui_ctx().run_ui(raw_input, |ui| {
                    let data = editor_ui::EditorFrameData {
                        inspector: &snapshot,
                        catalog: &self.session.catalog,
                        diagnostics: &self.session.diagnostics,
                        catalog_revision: self.session.catalog.revision.0,
                        provinces,
                        countries,
                        dirty_entries: &dirty_entries,
                        pending_autosaves: &self.session.pending_autosaves,
                        status_banner: self.session.status_banner.as_deref(),
                        map_painter: &map_painter,
                        player_country,
                    };
                    editor_out = self.editor_workspace.draw(ui, &data);
                });
                if self.editor_workspace.ui_mode == editor_ui::UiMode::Player {
                    self.is_player_mode = true;
                    self.editor_workspace.ui_mode = editor_ui::UiMode::Editor;
                }
                if let Some((cx, cz)) = self.session.apply_editor_actions(editor_out.actions) {
                    self.camera.focus_on(cx, cz);
                }
                let ppp = full_output.pixels_per_point.max(0.5);
                self.last_pixels_per_point = ppp;
                vp_opt = editor_out
                    .viewport_rect
                    .and_then(|r| clamp_viewport_rect(r, ppp, gpu.config.width, gpu.config.height));
                egui_output_opt = Some(full_output);
            }
            #[cfg(not(feature = "editor"))]
            {
                vp_opt = None;
            }
        }

        self.viewport_px = vp_opt;
        if let Some(vp) = vp_opt {
            self.camera.aspect = vp.aspect();
        }

        #[cfg(feature = "editor")]
        if self.session.definitions_dirty {
            gpu.map_gpu.ensure_province_buffer_capacity(
                &gpu.device,
                &gpu.queue,
                &self.session.map,
                &self.session.world,
                &self.session.catalog,
            );
            self.session.definitions_dirty = false;
            self.session.province_dirty = false;
        }
        #[cfg(feature = "editor")]
        if let Some(rect) = self.session.province_pixels_dirty_rect.take() {
            gpu.map_gpu
                .upload_province_pixels_dirty_rect(&gpu.queue, &self.session.map, rect);
        }
        #[cfg(feature = "editor")]
        if let Some(rect) = self.session.height_dirty_rect.take() {
            gpu.map_gpu
                .upload_height_dirty_rect(&gpu.queue, &self.session.map, rect);
        }
        #[cfg(feature = "editor")]
        if let Some(rect) = self.session.biomes_dirty_rect.take() {
            gpu.map_gpu
                .upload_biomes_dirty_rect(&gpu.queue, &self.session.map.biomes, rect);
        }
        if self.session.province_dirty {
            gpu.map_gpu.update_province_buffer(
                &gpu.queue,
                &self.session.map,
                &self.session.world,
                &self.session.catalog,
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
        #[cfg(feature = "editor")]
        if self.session.props_dirty {
            gpu.map_gpu.rebuild_props(&gpu.device, &self.session.map);
            self.session.props_dirty = false;
        }
        let mut style = self.session.style;
        let target = if style.paper_map_blend_override >= 0.0 {
            style.paper_map_blend_override
        } else {
            let t = ((self.camera.distance - style.paper_map_start_dist)
                / (style.paper_map_full_dist - style.paper_map_start_dist).max(0.001))
            .clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let current = self.displayed_paper.unwrap_or(target);
        let next = if (current - target).abs() < 0.001 {
            target
        } else {
            current + (target - current) * (1.0 - (-8.0 * dt).exp())
        };
        if self.session.style_dirty || self.displayed_paper != Some(next) {
            style.paper_map_blend_override = next;
            gpu.map_gpu.update_style_buffer(&gpu.queue, style);
            self.displayed_paper = Some(next);
            self.session.style_dirty = false;
        }
        #[cfg(feature = "editor")]
        {
            let ring_color = match self.session.brush.tool {
                crate::map_painter::PaintTool::Owner => [1.0, 0.85, 0.25, 0.90],
                crate::map_painter::PaintTool::Terrain => [0.35, 0.95, 0.45, 0.90],
                crate::map_painter::PaintTool::Height => [0.40, 0.80, 1.0, 0.90],
                crate::map_painter::PaintTool::ProvincePixels => [1.0, 0.45, 0.35, 0.92],
                crate::map_painter::PaintTool::Select => [0.0, 0.0, 0.0, 0.0],
            };
            let center = if !self.is_player_mode && self.session.brush.tool.is_brush() {
                self.session.brush_world_pos
            } else {
                None
            };
            let is_square = matches!(
                self.session.brush.shape,
                crate::map_painter::BrushShape::Square
            );
            gpu.map_gpu.update_brush_ring(
                &gpu.queue,
                center,
                self.session.brush.radius_px,
                is_square,
                ring_color,
            );
        }

        gpu.map_gpu.update_army_arrows(
            &gpu.device,
            &gpu.queue,
            &self.session.map,
            self.session.province_centers_read(),
            &self.session.world,
            self.session.selected_army.map(core_sim::ArmyId),
            self.session.army_render_progress_read(),
        );
        gpu.map_gpu.update_camera(
            &gpu.queue,
            self.camera.view_proj(),
            self.camera.eye(),
            self.camera.distance,
            if self.session.paused {
                0.0
            } else {
                self.start_instant.elapsed().as_secs_f32()
            },
            self.session.hovered_province,
            self.session.selected_province,
        );

        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                #[cfg(feature = "editor")]
                if let Some(mut full_output) = egui_output_opt.take() {
                    full_output.textures_delta.clear();
                }
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => {
                #[cfg(feature = "editor")]
                if let Some(mut full_output) = egui_output_opt.take() {
                    full_output.textures_delta.clear();
                }
                return;
            }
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
            if let Some(vp) = vp_opt {
                rpass.set_viewport(vp.x, vp.y, vp.width, vp.height, 0.0, 1.0);
                rpass.set_scissor_rect(
                    vp.x as u32,
                    vp.y as u32,
                    vp.width.max(1.0) as u32,
                    vp.height.max(1.0) as u32,
                );

                // 1. Атмосферный фон (fullscreen triangle без записи глубины).
                rpass.set_bind_group(0, &gpu.map_gpu.bind_group, &[]);
                rpass.set_pipeline(&gpu.map_gpu.backdrop_pipeline);
                rpass.draw(0..3, 0..1);
                gpu.map_gpu.table.draw(&mut rpass);
                rpass.set_bind_group(0, &gpu.map_gpu.bind_group, &[]);

                // 2. Рельеф + матовая юбка диорамы.
                rpass.set_pipeline(&gpu.map_gpu.terrain_pipeline);
                rpass.set_vertex_buffer(0, gpu.map_gpu.vertex_buffer.slice(..));
                rpass.set_index_buffer(
                    gpu.map_gpu.index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                rpass.draw_indexed(0..gpu.map_gpu.index_count, 0, 0..1);
                if self.session.style.night_factor + self.session.style.twilight_factor > 0.01 {
                    gpu.map_gpu
                        .table
                        .light_terrain(&mut rpass, &gpu.map_gpu.vertex_buffer);
                }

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
                            rpass.set_vertex_buffer(
                                1,
                                gpu.map_gpu.spruces.instance_buffer.slice(..),
                            );
                            rpass.draw_indexed(0..6, 0, 0..gpu.map_gpu.spruces.instance_count);
                        }
                        if gpu.map_gpu.pines.instance_count > 0 {
                            rpass.set_vertex_buffer(1, gpu.map_gpu.pines.instance_buffer.slice(..));
                            rpass.draw_indexed(0..6, 0, 0..gpu.map_gpu.pines.instance_count);
                        }
                        for tree in &gpu.map_gpu.deciduous {
                            rpass.set_vertex_buffer(1, tree.instance_buffer.slice(..));
                            rpass.draw_indexed(0..6, 0, 0..tree.instance_count);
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
                            rpass.set_vertex_buffer(
                                1,
                                gpu.map_gpu.spruces.instance_buffer.slice(..),
                            );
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
                        for tree in &gpu.map_gpu.deciduous {
                            rpass.set_vertex_buffer(0, tree.vertex_buffer.slice(..));
                            rpass.set_vertex_buffer(1, tree.instance_buffer.slice(..));
                            rpass.set_index_buffer(
                                tree.index_buffer.slice(..),
                                wgpu::IndexFormat::Uint32,
                            );
                            rpass.draw_indexed(0..tree.index_count, 0, 0..tree.instance_count);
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

                // 5b. 3D стрелки перемещения армий драпированы по рельефу.
                if gpu.map_gpu.army_arrow_vertex_count > 0 {
                    rpass.set_pipeline(&gpu.map_gpu.army_arrow_pipeline);
                    rpass.set_vertex_buffer(0, gpu.map_gpu.army_arrow_vertex_buffer.slice(..));
                    rpass.draw(0..gpu.map_gpu.army_arrow_vertex_count, 0..1);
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

                // 7. 3D-кольцо индикатора кисти Map Painter.
                #[cfg(feature = "editor")]
                if gpu.map_gpu.brush_vertex_count > 0 {
                    rpass.set_pipeline(&gpu.map_gpu.brush_pipeline);
                    rpass.set_vertex_buffer(0, gpu.map_gpu.brush_vertex_buffer.slice(..));
                    rpass.draw(0..gpu.map_gpu.brush_vertex_count, 0..1);
                }
            }
        }

        if let Some(draw_list) = game_ui_draw_list.as_ref() {
            gpu.ui_gpu.prepare_and_render(
                &gpu.device,
                &gpu.queue,
                &mut encoder,
                &view,
                [gpu.config.width, gpu.config.height],
                &self.session.vfs,
                (draw_list, &self.game_ui.text),
            );
        }

        #[cfg(feature = "editor")]
        if let Some(mut full_output) = egui_output_opt {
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
        let (overlay_blocks_ptr, egui_text_focused) = if self.is_player_mode {
            (
                self.game_ui
                    .input
                    .hit_test(self.cursor_pos.x, self.cursor_pos.y),
                false,
            )
        } else if let (Some(win), Some(gpu)) = (self.window.as_ref(), self.gpu.as_mut()) {
            let _ = gpu.egui_state.on_window_event(win, &event);
            let ctx = gpu.egui_state.egui_ctx();
            let logical_pos = egui::pos2(
                self.cursor_pos.x / self.last_pixels_per_point,
                self.cursor_pos.y / self.last_pixels_per_point,
            );
            let over_overlay_layer = ctx.layer_id_at(logical_pos).is_some_and(|layer| {
                matches!(
                    layer.order,
                    egui::Order::Middle
                        | egui::Order::Foreground
                        | egui::Order::Tooltip
                        | egui::Order::Debug
                )
            });
            let using_ptr = ctx.egui_is_using_pointer();
            let text_focused = ctx.text_edit_focused();
            (using_ptr || over_overlay_layer, text_focused)
        } else {
            (false, false)
        };
        #[cfg(not(feature = "editor"))]
        let (overlay_blocks_ptr, egui_text_focused) = (
            self.game_ui
                .input
                .hit_test(self.cursor_pos.x, self.cursor_pos.y),
            false,
        );

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Focused(false) => {
                self.dragging_pan = false;
                #[cfg(feature = "editor")]
                if self.lmb_painting {
                    self.lmb_painting = false;
                    self.session.end_brush_stroke();
                }
                self.clear_pan_keys();
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.ctrl_held = mods.state().control_key();
                #[cfg(feature = "editor")]
                {
                    self.shift_held = mods.state().shift_key();
                    self.alt_held = mods.state().alt_key();
                }
            }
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
                if self.is_player_mode {
                    self.game_ui.input.cursor_x = pos.x;
                    self.game_ui.input.cursor_y = pos.y;
                }
                let in_vp = self.viewport_px.is_some_and(|vp| vp.contains(pos));

                // Если перетаскивание СКМ/ПКМ уже началось на карте, не прерываем его!
                if self.dragging_pan {
                    let now = Instant::now();
                    let drag_dt = now
                        .saturating_duration_since(self.last_drag_instant)
                        .as_secs_f32();
                    self.last_drag_instant = now;
                    let delta = pos - self.last_drag_pos;
                    let vh = self.viewport_px.map(|vp| vp.height).unwrap_or(720.0);
                    self.camera.drag_pan_pixels(delta, vh, drag_dt);
                }
                self.last_drag_pos = pos;
                self.cursor_pos = pos;

                if let (Some(gpu), Some(vp)) = (self.gpu.as_ref(), self.viewport_px) {
                    if in_vp && !overlay_blocks_ptr && !self.dragging_pan {
                        let hit_xz =
                            self.camera
                                .screen_to_world_xz_in_rect(pos, vp, gpu.map_gpu.sea_y);
                        self.session.hovered_province =
                            hit_xz.and_then(|xz| gpu.map_gpu.world_to_province_id(xz.x, xz.y));
                        #[cfg(feature = "editor")]
                        {
                            self.session.brush_world_pos = hit_xz.map(|xz| (xz.x, xz.y));
                            if self.lmb_painting
                                && let Some(xz) = hit_xz
                            {
                                self.session.continue_brush_stroke(xz.x, xz.y);
                            }
                        }
                    } else if !self.dragging_pan {
                        self.session.hovered_province = None;
                        #[cfg(feature = "editor")]
                        {
                            self.session.brush_world_pos = None;
                        }
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let in_vp = self
                    .viewport_px
                    .is_some_and(|vp| vp.contains(self.cursor_pos));
                match button {
                    MouseButton::Middle | MouseButton::Right => {
                        if state == ElementState::Released {
                            self.dragging_pan = false;
                            if button == MouseButton::Right
                                && let Some(down_pos) = self.rmb_down_pos.take()
                                && self.is_player_mode
                                && in_vp
                                && !overlay_blocks_ptr
                                && down_pos.distance(self.cursor_pos) < 5.0
                                && self.session.selected_army.is_some()
                                && let (Some(gpu), Some(vp)) = (self.gpu.as_ref(), self.viewport_px)
                                && let Some(xz) = self.camera.screen_to_world_xz_in_rect(
                                    self.cursor_pos,
                                    vp,
                                    gpu.map_gpu.sea_y,
                                )
                                && let Some(pid) = gpu.map_gpu.world_to_province_id(xz.x, xz.y)
                            {
                                self.session.move_selected_army_to(pid);
                            }
                        } else if in_vp && !overlay_blocks_ptr {
                            self.dragging_pan = true;
                            self.last_drag_pos = self.cursor_pos;
                            self.last_drag_instant = Instant::now();
                            self.camera.pan_velocity = Vec2::ZERO;
                            if button == MouseButton::Right {
                                self.rmb_down_pos = Some(self.cursor_pos);
                            }
                        }
                    }
                    MouseButton::Left => {
                        if self.is_player_mode {
                            if state == ElementState::Pressed {
                                self.game_ui.input.mouse_down = true;
                                self.game_ui.input.mouse_just_pressed = true;
                            } else {
                                self.game_ui.input.mouse_down = false;
                                self.game_ui.input.mouse_just_released = true;
                            }
                        }
                        #[cfg(feature = "editor")]
                        if state == ElementState::Released {
                            if self.lmb_painting {
                                self.lmb_painting = false;
                                self.session.end_brush_stroke();
                            }
                            return;
                        }
                        if state == ElementState::Pressed
                            && in_vp
                            && !overlay_blocks_ptr
                            && let (Some(gpu), Some(vp)) = (self.gpu.as_ref(), self.viewport_px)
                        {
                            let hit_xz = self.camera.screen_to_world_xz_in_rect(
                                self.cursor_pos,
                                vp,
                                gpu.map_gpu.sea_y,
                            );
                            #[cfg(feature = "editor")]
                            if !self.is_player_mode {
                                if self.alt_held {
                                    if let Some(xz) = hit_xz {
                                        self.session.apply_eyedropper(xz.x, xz.y);
                                    }
                                    return;
                                }
                                if self.session.brush.tool.is_brush() {
                                    if let Some(xz) = hit_xz {
                                        self.lmb_painting = true;
                                        self.session.begin_brush_stroke(xz.x, xz.y);
                                    }
                                    return;
                                }
                            }
                            self.session.selected_province =
                                hit_xz.and_then(|xz| gpu.map_gpu.world_to_province_id(xz.x, xz.y));
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.05,
                };
                if self.is_player_mode && overlay_blocks_ptr {
                    self.game_ui.input.scroll_delta_y += y;
                    return;
                }
                let in_vp = self
                    .viewport_px
                    .is_some_and(|vp| vp.contains(self.cursor_pos));
                if in_vp && !overlay_blocks_ptr {
                    self.camera.zoom(y);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                if let PhysicalKey::Code(code) = event.physical_key {
                    #[cfg(feature = "editor")]
                    if pressed && code == KeyCode::KeyS && self.ctrl_held {
                        self.session.save_all();
                        return;
                    }
                    #[cfg(feature = "editor")]
                    if pressed && !egui_text_focused && self.ctrl_held && code == KeyCode::KeyZ {
                        if self.shift_held {
                            self.session.redo_map_stroke();
                        } else {
                            self.session.undo_map_stroke();
                        }
                        return;
                    }
                    #[cfg(feature = "editor")]
                    if pressed && !egui_text_focused && self.ctrl_held && code == KeyCode::KeyY {
                        self.session.redo_map_stroke();
                        return;
                    }
                    if pressed && self.is_player_mode && self.ctrl_held {
                        match code {
                            KeyCode::Equal | KeyCode::NumpadAdd => {
                                self.game_ui.adjust_user_scale(0.10);
                                return;
                            }
                            KeyCode::Minus | KeyCode::NumpadSubtract => {
                                self.game_ui.adjust_user_scale(-0.10);
                                return;
                            }
                            KeyCode::Digit0 | KeyCode::Numpad0 => {
                                self.game_ui.reset_user_scale();
                                return;
                            }
                            _ => {}
                        }
                    }
                    #[cfg(feature = "editor")]
                    if pressed && code == KeyCode::F10 && !event.repeat {
                        self.is_player_mode = !self.is_player_mode;
                        if self.lmb_painting {
                            self.lmb_painting = false;
                            self.session.end_brush_stroke();
                        }
                        return;
                    }
                    #[cfg(feature = "editor")]
                    if pressed && code == KeyCode::F9 && !event.repeat {
                        self.editor_workspace.toggle_zen_map();
                        return;
                    }
                    if !pressed {
                        match code {
                            KeyCode::KeyW | KeyCode::ArrowUp => self.pan_up = false,
                            KeyCode::KeyS | KeyCode::ArrowDown => self.pan_down = false,
                            KeyCode::KeyA | KeyCode::ArrowLeft => self.pan_left = false,
                            KeyCode::KeyD | KeyCode::ArrowRight => self.pan_right = false,
                            _ => {}
                        }
                        return;
                    }
                    if egui_text_focused {
                        self.clear_pan_keys();
                        return;
                    }
                    if handle_army_menu_shortcut(
                        &mut self.game_ui,
                        self.is_player_mode,
                        code,
                        event.repeat,
                    ) {
                        return;
                    }
                    match code {
                        KeyCode::KeyW | KeyCode::ArrowUp => self.pan_up = true,
                        KeyCode::KeyS | KeyCode::ArrowDown => self.pan_down = true,
                        KeyCode::KeyA | KeyCode::ArrowLeft => self.pan_left = true,
                        KeyCode::KeyD | KeyCode::ArrowRight => self.pan_right = true,
                        KeyCode::Space if !event.repeat => self.session.toggle_pause(),
                        KeyCode::Digit1 if !event.repeat => self.session.set_speed(1),
                        KeyCode::Digit2 if !event.repeat => self.session.set_speed(2),
                        KeyCode::Digit3 if !event.repeat => self.session.set_speed(3),
                        KeyCode::Digit4 if !event.repeat => self.session.set_speed(4),
                        KeyCode::Digit5 if !event.repeat => self.session.set_speed(5),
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

fn handle_army_menu_shortcut(
    game_ui: &mut game_ui::GameUiEngine,
    is_player_mode: bool,
    code: KeyCode,
    repeat: bool,
) -> bool {
    if !is_player_mode || repeat {
        return false;
    }
    match code {
        KeyCode::KeyG => {
            game_ui.toggle_army_menu();
            true
        }
        KeyCode::Escape => game_ui.close_army_menu(),
        _ => false,
    }
}

#[cfg(feature = "editor")]
fn configure_paradox_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let load_first = |candidates: &[&str]| -> Option<Vec<u8>> {
        for path in candidates {
            if let Ok(bytes) = std::fs::read(path) {
                return Some(bytes);
            }
        }
        None
    };

    if let Some(bytes) = load_first(&[
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\calibri.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]) {
        fonts.font_data.insert(
            "win_sans".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            family.insert(0, "win_sans".to_owned());
        }
    }

    let mut display_chain = Vec::new();
    if let Some(bytes) = load_first(&[
        r"C:\Windows\Fonts\palab.ttf",
        r"C:\Windows\Fonts\pala.ttf",
        r"C:\Windows\Fonts\georgiab.ttf",
        r"C:\Windows\Fonts\georgia.ttf",
        r"C:\Windows\Fonts\cambria.ttc",
        r"C:\Windows\Fonts\timesbd.ttf",
        r"C:\Windows\Fonts\times.ttf",
    ]) {
        fonts.font_data.insert(
            "win_display".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        display_chain.push("win_display".to_owned());
    }
    if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional) {
        for f in prop {
            if !display_chain.contains(f) {
                display_chain.push(f.clone());
            }
        }
    }
    fonts
        .families
        .insert(egui::FontFamily::Name("display".into()), display_chain);

    if let Some(bytes) = load_first(&[
        r"C:\Windows\Fonts\consola.ttf",
        r"C:\Windows\Fonts\lucon.ttf",
    ]) {
        fonts.font_data.insert(
            "win_mono".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            family.insert(0, "win_mono".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

#[cfg(feature = "editor")]
fn load_player_disk_assets(ctx: &egui::Context, project_dir: &std::path::Path) {
    let ui_dir = project_dir.join("game").join("gfx").join("ui");
    let frames_dir = ui_dir.join("frames");
    let gui_dir = project_dir.join("game").join("gfx").join("gui");

    println!("=== Player UI Asset Diagnostic ===");
    let load_tex = |label: &str,
                    tex_id: &str,
                    candidates: &[std::path::PathBuf],
                    opts: egui::TextureOptions,
                    max_w: u32,
                    max_h: u32|
     -> Option<egui::TextureHandle> {
        let mut last_err = String::from("file not found");
        for p in candidates {
            match std::fs::read(p) {
                Ok(bytes) => match image::load_from_memory(&bytes) {
                    Ok(mut img) => {
                        let orig_w = img.width();
                        let orig_h = img.height();
                        if orig_w > max_w || orig_h > max_h {
                            img = img.resize(max_w, max_h, image::imageops::FilterType::Triangle);
                        }
                        let rgba = img.to_rgba8();
                        let size = [rgba.width() as usize, rgba.height() as usize];
                        let color_img =
                            egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                        println!(
                            "  [UI ASSET] {label:<22} : OK ({orig_w}x{orig_h} -> {}x{}) [{}]",
                            size[0],
                            size[1],
                            p.display()
                        );
                        return Some(ctx.load_texture(tex_id, color_img, opts));
                    }
                    Err(e) => {
                        last_err = format!("decode error ({}): {e}", p.display());
                    }
                },
                Err(e) => {
                    last_err = format!("read error ({}): {e}", p.display());
                }
            }
        }
        println!("  [UI ASSET] {label:<22} : FAIL/MISSING ({last_err})");
        None
    };

    let slate = load_tex(
        "bg_slate.png",
        "gui_slate",
        &[ui_dir.join("bg_slate.png")],
        egui::TextureOptions::LINEAR_REPEAT,
        1024,
        1024,
    );

    let slice_4x2_tight = |atlas_label: &str,
                           prefix: &str,
                           names: [&str; 8],
                           candidates: &[std::path::PathBuf]|
     -> [Option<egui::TextureHandle>; 8] {
        let mut out: [Option<egui::TextureHandle>; 8] = Default::default();
        let mut loaded_img = None;
        let mut last_err = String::from("file not found");
        for p in candidates {
            match std::fs::read(p) {
                Ok(bytes) => match image::load_from_memory(&bytes) {
                    Ok(img) => {
                        println!(
                            "  [UI ATLAS] {atlas_label:<22} : OK ({}x{}) [{}]",
                            img.width(),
                            img.height(),
                            p.display()
                        );
                        loaded_img = Some(img.to_rgba8());
                        break;
                    }
                    Err(e) => last_err = format!("decode error: {e}"),
                },
                Err(e) => last_err = format!("read error: {e}"),
            }
        }
        let Some(rgba) = loaded_img else {
            println!("  [UI ATLAS] {atlas_label:<22} : FAIL/MISSING ({last_err})");
            return out;
        };

        let cell_w = rgba.width() / 4;
        let cell_h = rgba.height() / 2;
        for (idx, icon_name) in names.iter().enumerate() {
            let col = (idx % 4) as u32;
            let row = (idx / 4) as u32;
            let x0 = col * cell_w;
            let y0 = row * cell_h;
            let x1 = x0 + cell_w;
            let y1 = y0 + cell_h;

            let mut bx0 = x1;
            let mut by0 = y1;
            let mut bx1 = x0;
            let mut by1 = y0;
            for y in y0..y1 {
                for x in x0..x1 {
                    let px = rgba.get_pixel(x, y);
                    if px[3] > 16 {
                        bx0 = bx0.min(x);
                        by0 = by0.min(y);
                        bx1 = bx1.max(x);
                        by1 = by1.max(y);
                    }
                }
            }
            if bx1 < bx0 || by1 < by0 {
                println!("    [ICON] {prefix}/{icon_name:<14} : EMPTY");
                continue;
            }
            let raw_w = bx1 - bx0 + 1;
            let raw_h = by1 - by0 + 1;
            let pad = ((raw_w.max(raw_h) as f32) * 0.025).round() as u32;
            let cx0 = bx0.saturating_sub(pad).max(x0);
            let cy0 = by0.saturating_sub(pad).max(y0);
            let cx1 = (bx1 + 1 + pad).min(x1);
            let cy1 = (by1 + 1 + pad).min(y1);
            let trim_w = cx1 - cx0;
            let trim_h = cy1 - cy0;

            let cropped = image::imageops::crop_imm(&rgba, cx0, cy0, trim_w, trim_h).to_image();
            let dyn_crop = image::DynamicImage::ImageRgba8(cropped);
            let scale = 124.0 / (trim_w.max(trim_h) as f32);
            let dst_w = ((trim_w as f32 * scale).round() as u32).clamp(1, 128);
            let dst_h = ((trim_h as f32 * scale).round() as u32).clamp(1, 128);
            let resized =
                dyn_crop.resize_exact(dst_w, dst_h, image::imageops::FilterType::Lanczos3);
            let mut canvas = image::RgbaImage::new(128, 128);
            let ox = (128 - dst_w) / 2;
            let oy = (128 - dst_h) / 2;
            image::imageops::overlay(&mut canvas, &resized.to_rgba8(), ox as i64, oy as i64);

            let fill_ratio = (dst_w.max(dst_h) as f32) / 128.0;
            println!(
                "    [ICON] {prefix}/{icon_name:<14} : raw_bbox=({cx0},{cy0} {trim_w}x{trim_h}) -> 128x128 (dst={dst_w}x{dst_h}, fill_ratio={fill_ratio:.2})"
            );

            let color_img = egui::ColorImage::from_rgba_unmultiplied([128, 128], canvas.as_raw());
            let opts = egui::TextureOptions {
                magnification: egui::TextureFilter::Linear,
                minification: egui::TextureFilter::Linear,
                wrap_mode: egui::TextureWrapMode::ClampToEdge,
                ..Default::default()
            };
            out[idx] = Some(ctx.load_texture(format!("gui_{prefix}_{icon_name}"), color_img, opts));
        }
        out
    };

    let main_icons = slice_4x2_tight(
        "D5mhrcz1tN.png",
        "main",
        [
            "crown",
            "treasury",
            "guild",
            "population",
            "astrolabe",
            "seal",
            "book",
            "caliper",
        ],
        &[
            ui_dir.join("D5mhrcz1tN.png"),
            gui_dir.join("D5mhrcz1tN.png.png"),
        ],
    );
    let resource_icons = slice_4x2_tight(
        "ZWnnf3BsIv4yY4Wo.png",
        "res",
        [
            "wheat", "logs", "ore", "anvil", "tools", "cloth", "military", "anchor",
        ],
        &[
            ui_dir.join("ZWnnf3BsIv4yY4Wo.png"),
            gui_dir.join("ZWnnf3BsIv4yY4Wo.png"),
        ],
    );

    let load_frame = |name: &str, max_w: u32, max_h: u32| {
        load_tex(
            &format!("frames/{name}.png"),
            &format!("gui_frame_{name}"),
            &[frames_dir.join(format!("{name}.png"))],
            egui::TextureOptions::LINEAR,
            max_w,
            max_h,
        )
    };

    let header_banner = load_frame("header_banner", 1024, 512);
    let divider_ornate = load_frame("divider_ornate", 1024, 256);
    let corner_tl = load_frame("corner_tl", 256, 256);
    let corner_tr = load_frame("corner_tr", 256, 256);
    let corner_bl = load_frame("corner_bl", 256, 256);
    let corner_br = load_frame("corner_br", 256, 256);
    let border_vert_a = load_frame("border_vert_a", 128, 512);
    let border_vert_b = load_frame("border_vert_b", 128, 512);
    let medallion_frame = load_frame("medallion_frame", 512, 512);
    let ribbon_crest = load_frame("ribbon_crest", 512, 256);
    println!("==================================");

    let assets = editor_ui::PlayerDiskTextures {
        slate,
        main_icons,
        resource_icons,
        header_banner,
        divider_ornate,
        corner_tl,
        corner_tr,
        corner_bl,
        corner_br,
        border_vert_a,
        border_vert_b,
        medallion_frame,
        ribbon_crest,
    };
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("player_ui_disk_assets_v1"), assets));
}

fn load_system_fonts_for_game_ui() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let candidates = [
        (
            "sans",
            &[
                r"C:\Windows\Fonts\segoeui.ttf",
                r"C:\Windows\Fonts\calibri.ttf",
            ][..],
        ),
        (
            "display",
            &[
                r"C:\Windows\Fonts\palab.ttf",
                r"C:\Windows\Fonts\georgiab.ttf",
                r"C:\Windows\Fonts\cambria.ttc",
                r"C:\Windows\Fonts\timesbd.ttf",
            ][..],
        ),
        (
            "mono",
            &[
                r"C:\Windows\Fonts\consola.ttf",
                r"C:\Windows\Fonts\lucon.ttf",
            ][..],
        ),
    ];
    for (tag, paths) in candidates {
        for p in paths {
            if let Ok(bytes) = std::fs::read(p) {
                out.push((tag.to_string(), bytes));
                break;
            }
        }
    }
    out
}

#[cfg(feature = "editor")]
fn clamp_viewport_rect(
    rect: egui::Rect,
    pixels_per_point: f32,
    surface_w: u32,
    surface_h: u32,
) -> Option<ViewportRect> {
    if surface_w == 0 || surface_h == 0 {
        return None;
    }
    let max_w = surface_w as f32;
    let max_h = surface_h as f32;
    let x0 = (rect.min.x * pixels_per_point).floor().clamp(0.0, max_w) as u32;
    let y0 = (rect.min.y * pixels_per_point).floor().clamp(0.0, max_h) as u32;
    let x1 = (rect.max.x * pixels_per_point).ceil().clamp(0.0, max_w) as u32;
    let y1 = (rect.max.y * pixels_per_point).ceil().clamp(0.0, max_h) as u32;
    let w = x1.saturating_sub(x0);
    let h = y1.saturating_sub(y0);
    if w == 0 || h == 0 || x0.saturating_add(w) > surface_w || y0.saturating_add(h) > surface_h {
        return None;
    }
    Some(ViewportRect {
        x: x0 as f32,
        y: y0 as f32,
        width: w as f32,
        height: h as f32,
    })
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

#[cfg(test)]
mod tests {
    use super::handle_army_menu_shortcut;

    #[test]
    fn army_menu_hotkey_and_escape_only_work_in_player_mode() {
        let mut ui = game_ui::GameUiEngine::new(game_ui::GuiDocumentSet::default(), &[]);
        assert!(!handle_army_menu_shortcut(
            &mut ui,
            false,
            winit::keyboard::KeyCode::KeyG,
            false
        ));
        assert!(!ui.is_army_menu_open());
        assert!(!handle_army_menu_shortcut(
            &mut ui,
            true,
            winit::keyboard::KeyCode::KeyG,
            true
        ));
        assert!(!ui.is_army_menu_open());
        assert!(handle_army_menu_shortcut(
            &mut ui,
            true,
            winit::keyboard::KeyCode::KeyG,
            false
        ));
        assert!(ui.is_army_menu_open());
        assert!(handle_army_menu_shortcut(
            &mut ui,
            true,
            winit::keyboard::KeyCode::Escape,
            false
        ));
        assert!(!ui.is_army_menu_open());
    }
}
