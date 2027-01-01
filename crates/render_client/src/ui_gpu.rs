//! Прямой `wgpu`-рендерер для `game_ui` (работает даже при `--no-default-features`).

use crate::svg_cache::{GpuUiTexture, SvgCache, SvgGpuCtx, probe_svg_size};
use bytemuck::{Pod, Zeroable};
use game_ui::{PrimitiveKind, UiDrawList, UiPrimitive, UiTextEngine};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use vfs_parser::VfsRoot;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct UiUniform {
    screen_size: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct UiInstanceGpu {
    rect: [f32; 4],
    uv: [f32; 4],
    color_top: [f32; 4],
    color_bot: [f32; 4],
    border_color: [f32; 4],
    params: [f32; 4],
    extra: [f32; 4],
}

pub struct UiGpuRenderer {
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    tex_bgl: wgpu::BindGroupLayout,
    sampler_clamp: wgpu::Sampler,
    sampler_repeat: wgpu::Sampler,
    textures: BTreeMap<String, GpuUiTexture>,
    svg_cache: SvgCache,
    fallback_tex: GpuUiTexture,
    glyph_tex: wgpu::Texture,
    glyph_bg: wgpu::BindGroup,
    glyph_atlas_version: u64,
    instance_buf: wgpu::Buffer,
    instance_cap: usize,
}

impl UiGpuRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        project_dir: &Path,
        text_engine: &UiTextEngine,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui_wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/ui.wgsl").into()),
        });

        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui_uniform_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui_tex_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui_pipeline_layout"),
            bind_group_layouts: &[Some(&uniform_bgl), Some(&tex_bgl)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<UiInstanceGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 0,
                            shader_location: 0,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 16,
                            shader_location: 1,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 32,
                            shader_location: 2,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 48,
                            shader_location: 3,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 64,
                            shader_location: 4,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 80,
                            shader_location: 5,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 96,
                            shader_location: 6,
                        },
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui_uniform_buf"),
            size: std::mem::size_of::<UiUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_uniform_bg"),
            layout: &uniform_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        let sampler_clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ui_trilinear_clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let sampler_repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ui_trilinear_repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let fallback_tex = create_rgba_mip_texture(
            device,
            queue,
            &tex_bgl,
            &sampler_clamp,
            "ui_fallback",
            &[255, 255, 255, 255],
            1,
            1,
        );

        let glyph_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui_glyph_atlas"),
            size: wgpu::Extent3d {
                width: text_engine.atlas_width,
                height: text_engine.atlas_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let glyph_view = glyph_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let glyph_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_glyph_bg"),
            layout: &tex_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&glyph_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler_clamp),
                },
            ],
        });

        let instance_cap = 4096;
        let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui_instance_buf"),
            size: (instance_cap * std::mem::size_of::<UiInstanceGpu>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut renderer = Self {
            pipeline,
            uniform_buf,
            uniform_bg,
            tex_bgl,
            sampler_clamp,
            sampler_repeat,
            textures: BTreeMap::new(),
            svg_cache: SvgCache::new(),
            fallback_tex,
            glyph_tex,
            glyph_bg,
            glyph_atlas_version: 0,
            instance_buf,
            instance_cap,
        };
        renderer.reload_disk_textures(device, queue, project_dir);
        renderer
    }

    pub fn reload_disk_textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        project_dir: &Path,
    ) {
        self.textures.clear();
        self.svg_cache.invalidate_for_hot_reload();
        let game_dir = project_dir.join("game");
        let keys: &[(&str, bool)] = &[
            ("gfx/ui/bg_slate.png", true),
            ("gfx/ui/frame_ribbed_proc.png", false),
            ("gfx/ui/frames/header_banner.png", false),
            ("gfx/ui/frames/divider_ornate.png", false),
            ("gfx/ui/frames/corner_tl.png", false),
            ("gfx/ui/frames/corner_tr.png", false),
            ("gfx/ui/frames/corner_bl.png", false),
            ("gfx/ui/frames/corner_br.png", false),
            ("gfx/ui/frames/border_vert_a.png", true),
            ("gfx/ui/frames/border_vert_b.png", true),
            ("gfx/ui/frames/medallion_frame.png", false),
            ("gfx/ui/frames/ribbon_crest.png", false),
            ("gfx/ui/icons/crown.png", false),
            ("gfx/ui/icons/treasury.png", false),
            ("gfx/ui/icons/guild.png", false),
            ("gfx/ui/icons/population.png", false),
            ("gfx/ui/icons/astrolabe.png", false),
            ("gfx/ui/icons/seal.png", false),
            ("gfx/ui/icons/book.png", false),
            ("gfx/ui/icons/caliper.png", false),
            ("gfx/ui/icons/good_food.png", false),
            ("gfx/ui/icons/good_materials.png", false),
            ("gfx/ui/icons/good_ore.png", false),
            ("gfx/ui/icons/good_anvil.png", false),
            ("gfx/ui/icons/good_tools.png", false),
            ("gfx/ui/icons/good_cloth.png", false),
            ("gfx/ui/icons/good_military.png", false),
            ("gfx/ui/icons/good_anchor.png", false),
        ];

        println!("=== game_ui GPU Texture & Mipmap Diagnostic ===");
        for &(rel, repeat) in keys {
            let full = game_dir.join(rel);
            match std::fs::read(&full) {
                Ok(bytes) => match image::load_from_memory(&bytes) {
                    Ok(mut img) => {
                        if rel == "gfx/ui/bg_slate.png" && img.width() > 1024 {
                            img = img.resize(1024, 1024, image::imageops::FilterType::Lanczos3);
                        }
                        let rgba = img.to_rgba8();
                        let w = rgba.width();
                        let h = rgba.height();
                        let mips = mip_count_for(w, h);
                        let sampler = if repeat {
                            &self.sampler_repeat
                        } else {
                            &self.sampler_clamp
                        };
                        let gpu_tex = create_rgba_mip_texture(
                            device,
                            queue,
                            &self.tex_bgl,
                            sampler,
                            rel,
                            rgba.as_raw(),
                            w,
                            h,
                        );
                        self.textures.insert(rel.to_string(), gpu_tex);
                        println!("  [GPU UI TEX] {rel:<36} : OK {w}x{h} (mips={mips})");
                    }
                    Err(e) => {
                        println!("  [GPU UI TEX] {rel:<36} : DECODE_ERR ({e})");
                    }
                },
                Err(_) => {
                    println!("  [GPU UI TEX] {rel:<36} : MISSING ({})", full.display());
                }
            }
        }
        println!("===============================================");
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_and_render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        screen_size: [u32; 2],
        vfs: &VfsRoot,
        (draw_list, text_engine): (&UiDrawList, &UiTextEngine),
    ) {
        let [width, height] = screen_size;
        if self.glyph_atlas_version != draw_list.atlas_version {
            self.glyph_atlas_version = draw_list.atlas_version;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.glyph_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &text_engine.atlas_pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(text_engine.atlas_width),
                    rows_per_image: Some(text_engine.atlas_height),
                },
                wgpu::Extent3d {
                    width: text_engine.atlas_width,
                    height: text_engine.atlas_height,
                    depth_or_array_layers: 1,
                },
            );
        }

        queue.write_buffer(
            &self.uniform_buf,
            0,
            bytemuck::bytes_of(&UiUniform {
                screen_size: [width.max(1) as f32, height.max(1) as f32],
                _pad: [0.0; 2],
            }),
        );

        let total_prims: usize = draw_list.batches.iter().map(|b| b.primitives.len()).sum();
        if total_prims == 0 {
            return;
        }
        if total_prims > self.instance_cap {
            self.instance_cap = total_prims.next_power_of_two();
            self.instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_instance_buf"),
                size: (self.instance_cap * std::mem::size_of::<UiInstanceGpu>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }

        let mut instances = Vec::with_capacity(total_prims);
        let mut resolved_svgs: Vec<Option<Arc<GpuUiTexture>>> = Vec::with_capacity(total_prims);
        for b in &draw_list.batches {
            for p in &b.primitives {
                instances.push(to_gpu_instance(p));
                let svg_tex = if let Some(key) = p.texture_key.as_deref()
                    && is_svg_asset_key(key)
                {
                    let (tw, th) = if p.kind == PrimitiveKind::Slice9 {
                        let scale = p.extra[0].max(0.5);
                        let natural = draw_list
                            .inline_svgs
                            .get(key)
                            .and_then(|s| probe_svg_size(s.as_bytes()))
                            .or_else(|| vfs.read_bytes(key).ok().and_then(|b| probe_svg_size(&b)))
                            .unwrap_or((96, 96));
                        (
                            ((natural.0 as f32) * scale).round().max(1.0) as u32,
                            ((natural.1 as f32) * scale).round().max(1.0) as u32,
                        )
                    } else {
                        (
                            p.rect.w.round().max(1.0) as u32,
                            p.rect.h.round().max(1.0) as u32,
                        )
                    };
                    let svg_ctx = SvgGpuCtx {
                        device,
                        queue,
                        bgl: &self.tex_bgl,
                        sampler: &self.sampler_clamp,
                    };
                    self.svg_cache.get_or_rasterize(
                        &svg_ctx,
                        vfs,
                        key,
                        &draw_list.inline_svgs,
                        (tw, th),
                        create_rgba_mip_texture,
                    )
                } else {
                    if let Some(key) = p.texture_key.as_deref()
                        && !self.textures.contains_key(key)
                        && let Ok(bytes) = vfs.read_bytes(key)
                        && let Ok(img) = image::load_from_memory(&bytes)
                    {
                        let rgba = img.to_rgba8();
                        let (w, h) = (rgba.width(), rgba.height());
                        let mips = mip_count_for(w, h);
                        let gpu_tex = create_rgba_mip_texture(
                            device,
                            queue,
                            &self.tex_bgl,
                            &self.sampler_clamp,
                            key,
                            rgba.as_raw(),
                            w,
                            h,
                        );
                        self.textures.insert(key.to_string(), gpu_tex);
                        println!("  [GPU UI TEX] {key:<36} : OK {w}x{h} (mips={mips})");
                    }
                    None
                };
                resolved_svgs.push(svg_tex);
            }
        }
        queue.write_buffer(&self.instance_buf, 0, bytemuck::cast_slice(&instances));

        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("game_ui_render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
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
        rpass.set_pipeline(&self.pipeline);
        rpass.set_bind_group(0, &self.uniform_bg, &[]);
        rpass.set_vertex_buffer(0, self.instance_buf.slice(..));

        let mut offset = 0u32;
        for b in &draw_list.batches {
            if let Some([sx, sy, sw, sh]) = b.scissor {
                let x = sx.min(width.saturating_sub(1));
                let y = sy.min(height.saturating_sub(1));
                let w = sw.min(width.saturating_sub(x)).max(1);
                let h = sh.min(height.saturating_sub(y)).max(1);
                rpass.set_scissor_rect(x, y, w, h);
            } else {
                rpass.set_scissor_rect(0, 0, width.max(1), height.max(1));
            }

            // Группируем подряд идущие примитивы с одинаковым bind_group (текстурой).
            let mut idx = 0usize;
            while idx < b.primitives.len() {
                let p0 = &b.primitives[idx];
                let key0 = tex_key_for(p0);
                let svg0 = resolved_svgs[offset as usize].as_ref();
                let mut run_len = 1usize;
                while idx + run_len < b.primitives.len()
                    && tex_key_for(&b.primitives[idx + run_len]) == key0
                    && same_opt_arc(svg0, resolved_svgs[offset as usize + run_len].as_ref())
                {
                    run_len += 1;
                }

                let bg = if p0.kind == PrimitiveKind::Glyph {
                    &self.glyph_bg
                } else if let Some(svg_tex) = svg0 {
                    &svg_tex.bind_group
                } else if let Some(k) = key0 {
                    &self
                        .textures
                        .get(k)
                        .unwrap_or(&self.fallback_tex)
                        .bind_group
                } else {
                    &self.fallback_tex.bind_group
                };
                rpass.set_bind_group(1, bg, &[]);
                rpass.draw(0..6, offset..(offset + run_len as u32));
                offset += run_len as u32;
                idx += run_len;
            }
        }
    }
}

fn is_svg_asset_key(key: &str) -> bool {
    key.ends_with(".svg") || key.starts_with("svg:") || key.starts_with("inline_svg:")
}

fn same_opt_arc<T>(a: Option<&Arc<T>>, b: Option<&Arc<T>>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => Arc::ptr_eq(x, y),
        (None, None) => true,
        _ => false,
    }
}

fn tex_key_for(p: &UiPrimitive) -> Option<&str> {
    if p.kind == PrimitiveKind::Glyph {
        Some("__glyph__")
    } else {
        p.texture_key.as_deref()
    }
}

fn to_gpu_instance(p: &UiPrimitive) -> UiInstanceGpu {
    let mut extra = p.extra;
    extra[3] = (p.kind as u32) as f32;
    UiInstanceGpu {
        rect: [p.rect.x, p.rect.y, p.rect.w, p.rect.h],
        uv: p.uv,
        color_top: p.color_top.to_array(),
        color_bot: p.color_bot.to_array(),
        border_color: p.border_color.to_array(),
        params: p.params,
        extra,
    }
}

fn mip_count_for(w: u32, h: u32) -> u32 {
    (w.max(h).max(1) as f32).log2().floor() as u32 + 1
}

#[allow(clippy::too_many_arguments)]
fn create_rgba_mip_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    label: &str,
    rgba_bytes: &[u8],
    width: u32,
    height: u32,
) -> GpuUiTexture {
    let mips = mip_count_for(width, height);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    let mut cur_w = width.max(1);
    let mut cur_h = height.max(1);
    let mut cur_data = rgba_bytes.to_vec();

    for level in 0..mips {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &cur_data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(cur_w * 4),
                rows_per_image: Some(cur_h),
            },
            wgpu::Extent3d {
                width: cur_w,
                height: cur_h,
                depth_or_array_layers: 1,
            },
        );
        if level + 1 < mips {
            let next_w = (cur_w / 2).max(1);
            let next_h = (cur_h / 2).max(1);
            cur_data = downsample_box_2x2(&cur_data, cur_w, cur_h, next_w, next_h);
            cur_w = next_w;
            cur_h = next_h;
        }
    }

    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    GpuUiTexture {
        _tex: tex,
        bind_group,
    }
}

fn downsample_box_2x2(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut dst = vec![0u8; (dw * dh * 4) as usize];
    for y in 0..dh {
        let sy0 = (y * 2).min(sh.saturating_sub(1));
        let sy1 = (sy0 + 1).min(sh.saturating_sub(1));
        for x in 0..dw {
            let sx0 = (x * 2).min(sw.saturating_sub(1));
            let sx1 = (sx0 + 1).min(sw.saturating_sub(1));
            let coords = [(sx0, sy0), (sx1, sy0), (sx0, sy1), (sx1, sy1)];
            let mut sum = [0u32; 4];
            for (cx, cy) in coords {
                let idx = ((cy * sw + cx) * 4) as usize;
                for (c, slot) in sum.iter_mut().enumerate() {
                    *slot += src.get(idx + c).copied().unwrap_or(0) as u32;
                }
            }
            let out_idx = ((y * dw + x) * 4) as usize;
            for (c, &val) in sum.iter().enumerate() {
                dst[out_idx + c] = (val / 4) as u8;
            }
        }
    }
    dst
}
