use crate::borders::{BorderMeshOptions, BorderVertex, build_border_mesh_for_map};
use crate::height::{
    BASE_FLOOR_Y, HEIGHT_SCALE, sample_visual_height_y, sample_world_normal, sea_level_y,
    smooth_heights_for_render,
};
#[cfg(feature = "editor")]
use crate::map_painter::DirtyRect;
use crate::map_props::{
    PropInstance, PropVertex, build_boulder_mesh, build_deciduous_mesh, build_marker_mesh,
    build_pine_mesh, build_shadow_quad_mesh, build_spruce_mesh, generate_map_props,
};
use crate::terrain_textures::{RenderStyleParams, TerrainTexturesGpu};
use bytemuck::{Pod, Zeroable};
use core_sim::WorldState;
use std::collections::VecDeque;
use vfs_parser::{CompiledCatalog, LoadedMap, VfsRoot};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct MapVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    /// `xyz = eye`, `w = camera distance`.
    pub camera_pos: [f32; 4],
    pub hovered_id: u32,
    pub selected_id: u32,
    pub map_width: u32,
    pub map_height: u32,
    pub sea_level: u32,
    pub height_scale: f32,
    pub elapsed_secs: f32,
    pub _pad: u32,
}

/// GPU-запись провинции, индексируемая напрямую по растровому `R16Uint` ID.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ProvinceDataGpu {
    pub color: [f32; 4],
    /// `x = owner_id`, `y = is_sea (0/1)`, `z = terrain_code`, `w = 0`.
    pub info: [u32; 4],
}

pub struct InstancedPropMesh {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
    pub instance_buffer: wgpu::Buffer,
    pub instance_count: u32,
}

#[cfg(feature = "editor")]
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct BrushVertex {
    pos: [f32; 3],
    color: [f32; 4],
}

#[cfg(feature = "editor")]
const BRUSH_RING_SEGMENTS: usize = 64;
#[cfg(feature = "editor")]
const BRUSH_RING_VERTICES: usize = BRUSH_RING_SEGMENTS * 6;

#[cfg(feature = "editor")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BrushRingKey {
    center_bits: Option<(u32, u32)>,
    radius_bits: u32,
    is_square: bool,
    color_bits: [u32; 4],
}

pub struct MapGpu {
    pub table: crate::table_scene::TableScene,
    pub backdrop_pipeline: wgpu::RenderPipeline,
    pub terrain_pipeline: wgpu::RenderPipeline,
    pub water_pipeline: wgpu::RenderPipeline,
    pub border_pipeline: wgpu::RenderPipeline,
    pub shadow_pipeline: wgpu::RenderPipeline,
    pub prop_pipeline: wgpu::RenderPipeline,
    pub marker_pipeline: wgpu::RenderPipeline,
    pub army_arrow_pipeline: wgpu::RenderPipeline,
    pub army_arrow_vertex_buffer: wgpu::Buffer,
    pub army_arrow_vertex_count: u32,
    #[cfg(feature = "editor")]
    pub brush_pipeline: wgpu::RenderPipeline,
    #[cfg(feature = "editor")]
    pub brush_vertex_buffer: wgpu::Buffer,
    #[cfg(feature = "editor")]
    pub brush_vertex_count: u32,
    #[cfg(feature = "editor")]
    last_brush_ring_state: Option<BrushRingKey>,
    #[cfg(feature = "editor")]
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub bind_group: wgpu::BindGroup,
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
    pub water_vertex_buffer: wgpu::Buffer,
    pub water_index_buffer: wgpu::Buffer,
    pub border_vertex_buffer: wgpu::Buffer,
    pub border_index_buffer: wgpu::Buffer,
    pub border_index_count: u32,
    pub border_vertex_count: u32,
    pub border_segment_count: usize,
    pub border_dist_tex: wgpu::Texture,
    #[cfg(feature = "editor")]
    border_dist_view: wgpu::TextureView,
    #[cfg(feature = "editor")]
    province_tex: wgpu::Texture,
    #[cfg(feature = "editor")]
    province_tex_view: wgpu::TextureView,
    #[cfg(feature = "editor")]
    height_tex: wgpu::Texture,
    #[cfg(feature = "editor")]
    height_tex_view: wgpu::TextureView,
    #[cfg(feature = "editor")]
    biomes_tex: wgpu::Texture,
    #[cfg(feature = "editor")]
    biomes_tex_view: wgpu::TextureView,
    #[cfg(feature = "editor")]
    terrain_textures: TerrainTexturesGpu,
    #[cfg(feature = "editor")]
    forest: ForestModels,
    pub shadow_quad_vb: wgpu::Buffer,
    pub shadow_quad_ib: wgpu::Buffer,
    pub spruces: InstancedPropMesh,
    pub pines: InstancedPropMesh,
    pub deciduous: Vec<InstancedPropMesh>,
    pub boulders: InstancedPropMesh,
    pub markers: InstancedPropMesh,
    pub camera_buffer: wgpu::Buffer,
    pub style_buffer: wgpu::Buffer,
    pub province_buffer: wgpu::Buffer,
    pub textures_used_fallback: bool,
    pub max_province_id: u16,
    pub map_width: u32,
    pub map_height: u32,
    pub sea_level: u16,
    pub sea_y: f32,
    pub cpu_province_ids: Vec<u16>,
    pub smoothed_heights: Vec<u16>,
    #[cfg(feature = "editor")]
    terrain_vertices: Vec<MapVertex>,
    #[cfg(feature = "editor")]
    terrain_step: u32,
    #[cfg(feature = "editor")]
    terrain_cols: u32,
    #[cfg(feature = "editor")]
    terrain_rows: u32,
}

impl MapGpu {
    #[allow(clippy::too_many_arguments)]
    pub fn update_army_arrows(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        map: &LoadedMap,
        centers: &[(f32, f32)],
        world: &WorldState,
        selected: Option<core_sim::ArmyId>,
        render_progress: &std::collections::BTreeMap<core_sim::ArmyId, f32>,
    ) {
        let vertices = crate::army_arrows::build_army_arrow_mesh(
            map,
            &self.smoothed_heights,
            centers,
            &world.military.armies,
            selected,
            render_progress,
        );
        self.army_arrow_vertex_count = vertices.len().min(u32::MAX as usize) as u32;
        if vertices.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice::<crate::army_arrows::ArmyArrowVertex, u8>(&vertices);
        self.army_arrow_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("army_arrow_vertex_buffer_dynamic"),
            size: bytes.len().max(16) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&self.army_arrow_vertex_buffer, 0, bytes);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        vfs: &VfsRoot,
        map: &LoadedMap,
        world: &WorldState,
        catalog: &CompiledCatalog,
        style: RenderStyleParams,
    ) -> Self {
        let map_width = map.width;
        let map_height = map.height;
        let sea_level = map.sea_level;
        let sea_y = sea_level_y(sea_level);
        let max_province_id = map.definitions.iter().map(|d| d.id).max().unwrap_or(0);

        // Сглаженная клиентская копия heightmap (убирает 1px обрыв берега без изменения PNG/SimHash).
        let smoothed_heights =
            smooth_heights_for_render(&map.heights, map_width, map_height, sea_level);

        #[cfg(feature = "editor")]
        let terrain_step: u32 = if map_width > 1024 { 2 } else { 1 };
        #[cfg(feature = "editor")]
        let terrain_cols = map_width.div_ceil(terrain_step) + 1;
        #[cfg(feature = "editor")]
        let terrain_rows = map_height.div_ceil(terrain_step) + 1;

        let (vertices, indices) = build_terrain_mesh(map, &smoothed_heights);
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("map_vertex_buffer"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("map_index_buffer"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let (water_verts, water_inds) =
            build_water_quad(map_width as f32, map_height as f32, sea_y);
        let water_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water_vertex_buffer"),
            contents: bytemuck::cast_slice(&water_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let water_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water_index_buffer"),
            contents: bytemuck::cast_slice(&water_inds),
            usage: wgpu::BufferUsages::INDEX,
        });

        let (
            border_vertex_buffer,
            border_index_buffer,
            border_index_count,
            border_vertex_count,
            border_segment_count,
        ) = create_border_buffers(device, map, &smoothed_heights, world, sea_y);

        let border_dist_data = compute_owner_border_band_mask(map, &world.owners, 26);
        let border_dist_tex = create_r8unorm_texture(
            device,
            queue,
            "owner_border_dist_texture",
            map_width,
            map_height,
            &border_dist_data,
        );
        let border_dist_view = border_dist_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let (sv, si) = build_shadow_quad_mesh();
        let shadow_quad_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("contact_shadow_vb"),
            contents: bytemuck::cast_slice(&sv),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let shadow_quad_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("contact_shadow_ib"),
            contents: bytemuck::cast_slice(&si),
            usage: wgpu::BufferUsages::INDEX,
        });

        let mut map_for_props = map.clone();
        map_for_props.heights = smoothed_heights.clone();
        let props_data = generate_map_props(&map_for_props);
        let (sv_mesh, si_mesh) = build_spruce_mesh();
        let spruces =
            create_instanced_prop_mesh(device, "spruces", &sv_mesh, &si_mesh, &props_data.spruces);
        let (pv_mesh, pi_mesh) = build_pine_mesh();
        let pines =
            create_instanced_prop_mesh(device, "pines", &pv_mesh, &pi_mesh, &props_data.pines);
        let terrain_textures = TerrainTexturesGpu::new(device, queue, vfs);
        let forest = ForestModels::load(device, queue, vfs);
        let deciduous = forest.instances(device, &props_data.deciduous);
        let (bv, bi) = build_boulder_mesh();
        let boulders =
            create_instanced_prop_mesh(device, "boulders", &bv, &bi, &props_data.boulders);
        let (mv, mi) = build_marker_mesh();
        let markers = create_instanced_prop_mesh(device, "markers", &mv, &mi, &props_data.markers);

        let province_tex = create_r16uint_texture(
            device,
            queue,
            "province_id_texture",
            map_width,
            map_height,
            &map.province_ids,
        );
        let province_tex_view = province_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let height_tex = create_r16uint_texture(
            device,
            queue,
            "heightmap_texture",
            map_width,
            map_height,
            &smoothed_heights,
        );
        let height_tex_view = height_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let biomes_tex = create_r8uint_texture(
            device,
            queue,
            "biomes_texture",
            map_width,
            map_height,
            &map.biomes,
        );
        let biomes_tex_view = biomes_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let initial_data = build_province_gpu_data(map, world, catalog, max_province_id);
        let province_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("province_data_buffer"),
            contents: bytemuck::cast_slice(&initial_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let style_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("render_style_buffer"),
            contents: bytemuck::bytes_of(&style),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let camera_uniform = CameraUniform {
            view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0, 500.0, 500.0, 700.0],
            hovered_id: u32::MAX,
            selected_id: u32::MAX,
            map_width,
            map_height,
            sea_level: sea_level as u32,
            height_scale: HEIGHT_SCALE,
            elapsed_secs: 0.0,
            _pad: 0,
        };
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera_uniform_buffer"),
            contents: bytemuck::bytes_of(&camera_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("map_bind_group_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map_bind_group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&province_tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: province_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&height_tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: style_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&terrain_textures.albedo_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&terrain_textures.normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&forest.view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&terrain_textures.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&border_dist_view),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&biomes_tex_view),
                },
            ],
        });

        let backdrop_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("backdrop_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/backdrop.wgsl").into()),
        });
        let map_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/map.wgsl").into()),
        });
        let water_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("water_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/water.wgsl").into()),
        });
        let border_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("border_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/border.wgsl").into()),
        });
        let props_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("props_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/props.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let backdrop_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("backdrop_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &backdrop_shader,
                entry_point: Some("vs_backdrop"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &backdrop_shader,
                entry_point: Some("fs_backdrop"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MapVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
        };

        let border_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<BorderVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3,
                1 => Float32x2,
                2 => Float32,
                3 => Float32,
                4 => Float32,
                5 => Float32x4
            ],
        };

        let prop_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<PropVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32, 5 => Float32x2],
        };

        let prop_instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<PropInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32x4],
        };

        let terrain_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_terrain_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &map_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_layout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &map_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let water_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_water_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &water_shader,
                entry_point: Some("vs_water"),
                buffers: &[Some(vertex_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &water_shader,
                entry_point: Some("fs_water"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let border_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_border_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &border_shader,
                entry_point: Some("vs_border"),
                buffers: &[Some(border_vertex_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &border_shader,
                entry_point: Some("fs_border"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: -4,
                    slope_scale: -2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_contact_shadow_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &props_shader,
                entry_point: Some("vs_contact_shadow"),
                buffers: &[
                    Some(prop_vertex_layout.clone()),
                    Some(prop_instance_layout.clone()),
                ],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &props_shader,
                entry_point: Some("fs_contact_shadow"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: -8,
                    slope_scale: -4.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let prop_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_prop_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &props_shader,
                entry_point: Some("vs_prop"),
                buffers: &[
                    Some(prop_vertex_layout.clone()),
                    Some(prop_instance_layout.clone()),
                ],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &props_shader,
                entry_point: Some("fs_prop"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let marker_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_marker_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &props_shader,
                entry_point: Some("vs_marker"),
                buffers: &[Some(prop_vertex_layout), Some(prop_instance_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &props_shader,
                entry_point: Some("fs_marker"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: -6,
                    slope_scale: -2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let army_arrow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("army_arrow_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/army_arrows.wgsl").into()),
        });
        let army_arrow_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<crate::army_arrows::ArmyArrowVertex>()
                as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32],
        };
        let army_arrow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("army_arrow_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &army_arrow_shader,
                entry_point: Some("vs_arrow"),
                buffers: &[Some(army_arrow_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &army_arrow_shader,
                entry_point: Some("fs_arrow"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: -4,
                    slope_scale: -2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let army_arrow_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("army_arrow_vertex_buffer"),
            size: 16,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        #[cfg(feature = "editor")]
        let (brush_pipeline, brush_vertex_buffer) = {
            let brush_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("brush_shader"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders/brush.wgsl").into()),
            });
            let brush_layout = wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<BrushVertex>() as wgpu::BufferAddress,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
            };
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("map_brush_pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &brush_shader,
                    entry_point: Some("vs_brush"),
                    buffers: &[Some(brush_layout)],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &brush_shader,
                    entry_point: Some("fs_brush"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: surface_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            let init_verts = vec![
                BrushVertex {
                    pos: [0.0, BASE_FLOOR_Y, 0.0],
                    color: [0.0, 0.0, 0.0, 0.0],
                };
                BRUSH_RING_VERTICES
            ];
            let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("brush_ring_vb"),
                contents: bytemuck::cast_slice(&init_verts),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
            (pipeline, vb)
        };

        let textures_used_fallback = terrain_textures.used_fallback;

        Self {
            table: crate::table_scene::TableScene::new(
                device,
                queue,
                surface_format,
                vfs,
                map,
                &smoothed_heights,
                &bind_group_layout,
            ),
            backdrop_pipeline,
            terrain_pipeline,
            water_pipeline,
            border_pipeline,
            shadow_pipeline,
            prop_pipeline,
            marker_pipeline,
            army_arrow_pipeline,
            army_arrow_vertex_buffer,
            army_arrow_vertex_count: 0,
            #[cfg(feature = "editor")]
            brush_pipeline,
            #[cfg(feature = "editor")]
            brush_vertex_buffer,
            #[cfg(feature = "editor")]
            brush_vertex_count: 0,
            #[cfg(feature = "editor")]
            last_brush_ring_state: None,
            #[cfg(feature = "editor")]
            bind_group_layout,
            bind_group,
            vertex_buffer,
            index_buffer,
            index_count: indices.len() as u32,
            water_vertex_buffer,
            water_index_buffer,
            border_vertex_buffer,
            border_index_buffer,
            border_index_count,
            border_vertex_count,
            border_segment_count,
            border_dist_tex,
            #[cfg(feature = "editor")]
            border_dist_view,
            #[cfg(feature = "editor")]
            province_tex,
            #[cfg(feature = "editor")]
            province_tex_view,
            #[cfg(feature = "editor")]
            height_tex,
            #[cfg(feature = "editor")]
            height_tex_view,
            #[cfg(feature = "editor")]
            biomes_tex,
            #[cfg(feature = "editor")]
            biomes_tex_view,
            #[cfg(feature = "editor")]
            terrain_textures,
            #[cfg(feature = "editor")]
            forest,
            shadow_quad_vb,
            shadow_quad_ib,
            spruces,
            pines,
            deciduous,
            boulders,
            markers,
            camera_buffer,
            style_buffer,
            province_buffer,
            textures_used_fallback,
            max_province_id,
            map_width,
            map_height,
            sea_level,
            sea_y,
            cpu_province_ids: map.province_ids.clone(),
            smoothed_heights,
            #[cfg(feature = "editor")]
            terrain_vertices: vertices,
            #[cfg(feature = "editor")]
            terrain_step,
            #[cfg(feature = "editor")]
            terrain_cols,
            #[cfg(feature = "editor")]
            terrain_rows,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_camera(
        &self,
        queue: &wgpu::Queue,
        view_proj: glam::Mat4,
        camera_eye: glam::Vec3,
        camera_distance: f32,
        elapsed_secs: f32,
        hovered_id: Option<u16>,
        selected_id: Option<u16>,
    ) {
        let uniform = CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            camera_pos: [camera_eye.x, camera_eye.y, camera_eye.z, camera_distance],
            hovered_id: hovered_id.map(u32::from).unwrap_or(u32::MAX),
            selected_id: selected_id.map(u32::from).unwrap_or(u32::MAX),
            map_width: self.map_width,
            map_height: self.map_height,
            sea_level: self.sea_level as u32,
            height_scale: HEIGHT_SCALE,
            elapsed_secs,
            _pad: 0,
        };
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&uniform));
    }

    pub fn update_style_buffer(&self, queue: &wgpu::Queue, style: RenderStyleParams) {
        queue.write_buffer(&self.style_buffer, 0, bytemuck::bytes_of(&style));
    }

    pub fn update_province_buffer(
        &self,
        queue: &wgpu::Queue,
        map: &LoadedMap,
        world: &WorldState,
        catalog: &CompiledCatalog,
    ) {
        let data = build_province_gpu_data(map, world, catalog, self.max_province_id);
        queue.write_buffer(&self.province_buffer, 0, bytemuck::cast_slice(&data));
    }

    /// Пересоздаёт `province_buffer` и `bind_group`, если появилась новая провинция с `id > max_province_id`.
    #[cfg(feature = "editor")]
    pub fn ensure_province_buffer_capacity(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        map: &LoadedMap,
        world: &WorldState,
        catalog: &CompiledCatalog,
    ) {
        let needed_max = map.definitions.iter().map(|d| d.id).max().unwrap_or(0);
        if needed_max <= self.max_province_id {
            self.update_province_buffer(queue, map, world, catalog);
            return;
        }
        self.max_province_id = needed_max;
        let data = build_province_gpu_data(map, world, catalog, self.max_province_id);
        self.province_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("province_data_buffer"),
            contents: bytemuck::cast_slice(&data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        self.bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map_bind_group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.camera_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.province_tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.province_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.height_tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.style_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(
                        &self.terrain_textures.albedo_view,
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(
                        &self.terrain_textures.normal_view,
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&self.forest.view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&self.terrain_textures.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&self.border_dist_view),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&self.biomes_tex_view),
                },
            ],
        });
    }

    /// Обновляет только грязный прямоугольник текстуры пиксельных биомов `biomes_tex` (`R8Uint`).
    #[cfg(feature = "editor")]
    pub fn upload_biomes_dirty_rect(
        &mut self,
        queue: &wgpu::Queue,
        biomes: &[u8],
        rect: DirtyRect,
    ) {
        let x0 = rect.x0.min(self.map_width);
        let y0 = rect.y0.min(self.map_height);
        let x1 = rect.x1.min(self.map_width);
        let y1 = rect.y1.min(self.map_height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let rw = (x1 - x0) as usize;
        let rh = (y1 - y0) as usize;
        let mw = self.map_width as usize;
        let mut sub = Vec::with_capacity(rw * rh);
        for y in y0..y1 {
            let row = (y as usize) * mw;
            for x in x0..x1 {
                sub.push(biomes.get(row + (x as usize)).copied().unwrap_or(0));
            }
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.biomes_tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: x0, y: y0, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &sub,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(rw as u32),
                rows_per_image: Some(rh as u32),
            },
            wgpu::Extent3d {
                width: rw as u32,
                height: rh as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Обновляет только грязный прямоугольник `province_tex` (`R16Uint`) и `cpu_province_ids`.
    #[cfg(feature = "editor")]
    pub fn upload_province_pixels_dirty_rect(
        &mut self,
        queue: &wgpu::Queue,
        map: &LoadedMap,
        rect: DirtyRect,
    ) {
        let x0 = rect.x0.min(self.map_width);
        let y0 = rect.y0.min(self.map_height);
        let x1 = rect.x1.min(self.map_width);
        let y1 = rect.y1.min(self.map_height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let rw = (x1 - x0) as usize;
        let rh = (y1 - y0) as usize;
        let mw = self.map_width as usize;
        let mut sub = Vec::with_capacity(rw * rh);
        for y in y0..y1 {
            let row = (y as usize) * mw;
            for x in x0..x1 {
                let idx = row + (x as usize);
                let v = map.province_ids[idx];
                self.cpu_province_ids[idx] = v;
                sub.push(v);
            }
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.province_tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: x0, y: y0, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&sub),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some((rw as u32) * 2),
                rows_per_image: Some(rh as u32),
            },
            wgpu::Extent3d {
                width: rw as u32,
                height: rh as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Обновляет только грязный прямоугольник высот: локально пересчитывает `smoothed_heights`,
    /// пишет sub-rect в `height_tex` и обновляет вершины/нормали задетых строк меша террейна.
    #[cfg(feature = "editor")]
    pub fn upload_height_dirty_rect(
        &mut self,
        queue: &wgpu::Queue,
        map: &LoadedMap,
        rect: DirtyRect,
    ) {
        let mw = self.map_width;
        let mh = self.map_height;
        let x0 = rect.x0.saturating_sub(4).min(mw);
        let y0 = rect.y0.saturating_sub(4).min(mh);
        let x1 = rect.x1.saturating_add(4).min(mw);
        let y1 = rect.y1.saturating_add(4).min(mh);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let rw = (x1 - x0) as usize;
        let rh = (y1 - y0) as usize;
        let w = mw as usize;
        let sea_f = self.sea_level as f32;

        // Локальное мягкое сглаживание у берега (как smooth_heights_for_render),
        // чтобы при покраске заливов и островов не было ступенек и обрывов!
        let mut cur = vec![0.0f32; rw * rh];
        let mut next = vec![0.0f32; rw * rh];
        for yy in 0..rh {
            let row = (y0 as usize + yy) * w;
            for xx in 0..rw {
                cur[yy * rw + xx] = map.heights[row + x0 as usize + xx] as f32;
            }
        }
        for _ in 0..2 {
            for yy in 0..rh {
                let yn = yy.saturating_sub(1);
                let ys = (yy + 1).min(rh - 1);
                for xx in 0..rw {
                    let xw = xx.saturating_sub(1);
                    let xe = (xx + 1).min(rw - 1);
                    let c = cur[yy * rw + xx];
                    let blur = (cur[yn * rw + xw]
                        + cur[yn * rw + xx] * 2.0
                        + cur[yn * rw + xe]
                        + cur[yy * rw + xw] * 2.0
                        + c * 4.0
                        + cur[yy * rw + xe] * 2.0
                        + cur[ys * rw + xw]
                        + cur[ys * rw + xx] * 2.0
                        + cur[ys * rw + xe])
                        * (1.0 / 16.0);
                    let dist = (c - sea_f).abs();
                    let w_blend = if dist < 4_000.0 { 0.85 } else { 0.25 };
                    next[yy * rw + xx] = c + (blur - c) * w_blend;
                }
            }
            cur.copy_from_slice(&next);
        }

        let mut sub = Vec::with_capacity(rw * rh);
        for yy in 0..rh {
            let row = (y0 as usize + yy) * w;
            for xx in 0..rw {
                let idx = row + x0 as usize + xx;
                let val = cur[yy * rw + xx].clamp(0.0, 65_535.0).round() as u16;
                self.smoothed_heights[idx] = val;
                sub.push(val);
            }
        }
        // Сбрасываем кэш кольца кисти, чтобы оно сразу подтянулось к новой высоте рельефа.
        self.last_brush_ring_state = None;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.height_tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: x0, y: y0, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&sub),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some((rw as u32) * 2),
                rows_per_image: Some(rh as u32),
            },
            wgpu::Extent3d {
                width: rw as u32,
                height: rh as u32,
                depth_or_array_layers: 1,
            },
        );

        let step = self.terrain_step;
        let cols = self.terrain_cols;
        let rows = self.terrain_rows;
        let rx0 = (x0 / step).saturating_sub(1);
        let rz0 = (y0 / step).saturating_sub(1);
        let rx1 = x1.div_ceil(step).saturating_add(2).min(cols);
        let rz1 = y1.div_ceil(step).saturating_add(2).min(rows);
        let vert_stride = std::mem::size_of::<MapVertex>() as u64;

        for rz in rz0..rz1 {
            let zf = (rz * step).min(mh) as f32;
            let row_base = (rz * cols) as usize;
            for rx in rx0..rx1 {
                let xf = (rx * step).min(mw) as f32;
                let y =
                    sample_visual_height_y(&self.smoothed_heights, mw, mh, self.sea_level, xf, zf);
                let normal = sample_world_normal(
                    &self.smoothed_heights,
                    mw,
                    mh,
                    self.sea_level,
                    xf,
                    zf,
                    step as f32,
                );
                let v = &mut self.terrain_vertices[row_base + rx as usize];
                v.pos[1] = y;
                v.normal = normal.to_array();
            }
            let start_idx = row_base + rx0 as usize;
            let end_idx = row_base + rx1 as usize;
            queue.write_buffer(
                &self.vertex_buffer,
                (start_idx as u64) * vert_stride,
                bytemuck::cast_slice(&self.terrain_vertices[start_idx..end_idx]),
            );
        }

        // Обновляем 4-стороннюю юбку, если правка коснулась края карты.
        let skirt_base = (cols * rows) as usize;
        let south_off = skirt_base;
        let north_off = south_off + (cols as usize) * 2;
        let east_off = north_off + (cols as usize) * 2;
        let west_off = east_off + (rows as usize) * 2;
        let mwf = mw as f32;
        let mhf = mh as f32;

        if y1 >= mh {
            for rx in rx0..rx1 {
                let xf = (rx * step).min(mw) as f32;
                let top_y =
                    sample_visual_height_y(&self.smoothed_heights, mw, mh, self.sea_level, xf, mhf);
                self.terrain_vertices[south_off + (rx as usize) * 2].pos[1] = top_y;
            }
            let s = south_off + (rx0 as usize) * 2;
            let e = south_off + (rx1 as usize) * 2;
            queue.write_buffer(
                &self.vertex_buffer,
                (s as u64) * vert_stride,
                bytemuck::cast_slice(&self.terrain_vertices[s..e]),
            );
        }
        if y0 == 0 {
            for rx in rx0..rx1 {
                let xf = (rx * step).min(mw) as f32;
                let top_y =
                    sample_visual_height_y(&self.smoothed_heights, mw, mh, self.sea_level, xf, 0.0);
                self.terrain_vertices[north_off + (rx as usize) * 2].pos[1] = top_y;
            }
            let s = north_off + (rx0 as usize) * 2;
            let e = north_off + (rx1 as usize) * 2;
            queue.write_buffer(
                &self.vertex_buffer,
                (s as u64) * vert_stride,
                bytemuck::cast_slice(&self.terrain_vertices[s..e]),
            );
        }
        if x1 >= mw {
            for rz in rz0..rz1 {
                let zf = (rz * step).min(mh) as f32;
                let top_y =
                    sample_visual_height_y(&self.smoothed_heights, mw, mh, self.sea_level, mwf, zf);
                self.terrain_vertices[east_off + (rz as usize) * 2].pos[1] = top_y;
            }
            let s = east_off + (rz0 as usize) * 2;
            let e = east_off + (rz1 as usize) * 2;
            queue.write_buffer(
                &self.vertex_buffer,
                (s as u64) * vert_stride,
                bytemuck::cast_slice(&self.terrain_vertices[s..e]),
            );
        }
        if x0 == 0 {
            for rz in rz0..rz1 {
                let zf = (rz * step).min(mh) as f32;
                let top_y =
                    sample_visual_height_y(&self.smoothed_heights, mw, mh, self.sea_level, 0.0, zf);
                self.terrain_vertices[west_off + (rz as usize) * 2].pos[1] = top_y;
            }
            let s = west_off + (rz0 as usize) * 2;
            let e = west_off + (rz1 as usize) * 2;
            queue.write_buffer(
                &self.vertex_buffer,
                (s as u64) * vert_stride,
                bytemuck::cast_slice(&self.terrain_vertices[s..e]),
            );
        }
    }

    /// Пересобирает все процедурные пропы (леса, валуны, маркеры центров провинций).
    #[cfg(feature = "editor")]
    pub fn rebuild_props(&mut self, device: &wgpu::Device, map: &LoadedMap) {
        let mut map_for_props = map.clone();
        map_for_props.heights = self.smoothed_heights.clone();
        let props_data = generate_map_props(&map_for_props);
        let (sv_mesh, si_mesh) = build_spruce_mesh();
        self.spruces =
            create_instanced_prop_mesh(device, "spruces", &sv_mesh, &si_mesh, &props_data.spruces);
        let (pv_mesh, pi_mesh) = build_pine_mesh();
        self.pines =
            create_instanced_prop_mesh(device, "pines", &pv_mesh, &pi_mesh, &props_data.pines);
        self.deciduous = self.forest.instances(device, &props_data.deciduous);
        let (bv, bi) = build_boulder_mesh();
        self.boulders =
            create_instanced_prop_mesh(device, "boulders", &bv, &bi, &props_data.boulders);
        let (mv, mi) = build_marker_mesh();
        self.markers = create_instanced_prop_mesh(device, "markers", &mv, &mi, &props_data.markers);
    }

    /// Обновляет 3D-индикатор кисти по рельефу (круг или квадрат; скрывает при `center = None`).
    /// Повторные вызовы с теми же позицией/радиусом/формой/цветом не пересчитывают вершины и не пишут в GPU.
    #[cfg(feature = "editor")]
    pub fn update_brush_ring(
        &mut self,
        queue: &wgpu::Queue,
        center: Option<(f32, f32)>,
        radius: f32,
        is_square: bool,
        color: [f32; 4],
    ) {
        let key = BrushRingKey {
            center_bits: center.map(|(x, z)| (x.to_bits(), z.to_bits())),
            radius_bits: radius.to_bits(),
            is_square,
            color_bits: [
                color[0].to_bits(),
                color[1].to_bits(),
                color[2].to_bits(),
                color[3].to_bits(),
            ],
        };
        if self.last_brush_ring_state == Some(key) {
            return;
        }
        self.last_brush_ring_state = Some(key);

        let Some((cx, cz)) = center else {
            self.brush_vertex_count = 0;
            return;
        };
        let r = radius.clamp(1.0, 64.0);
        let half_thick = (r * 0.055).clamp(0.28, 1.35);
        let r_in = (r - half_thick).max(0.2);
        let r_out = r + half_thick;
        let mw = self.map_width;
        let mh = self.map_height;
        let mut verts = Vec::with_capacity(BRUSH_RING_VERTICES);
        let sample_pt = |p: [f32; 2]| -> BrushVertex {
            let y =
                sample_visual_height_y(&self.smoothed_heights, mw, mh, self.sea_level, p[0], p[1])
                    .max(self.sea_y)
                    + 0.75;
            BrushVertex {
                pos: [p[0], y, p[1]],
                color,
            }
        };
        if is_square {
            let segs_per_side = BRUSH_RING_SEGMENTS / 4;
            for side in 0..4usize {
                for j in 0..segs_per_side {
                    let t0 = -1.0 + 2.0 * (j as f32 / segs_per_side as f32);
                    let t1 = -1.0 + 2.0 * ((j + 1) as f32 / segs_per_side as f32);
                    let pt = |t: f32, rad: f32| -> [f32; 2] {
                        match side {
                            0 => [cx + t * rad, cz - rad],
                            1 => [cx + rad, cz + t * rad],
                            2 => [cx - t * rad, cz + rad],
                            _ => [cx - rad, cz - t * rad],
                        }
                    };
                    let v0i = sample_pt(pt(t0, r_in));
                    let v0o = sample_pt(pt(t0, r_out));
                    let v1i = sample_pt(pt(t1, r_in));
                    let v1o = sample_pt(pt(t1, r_out));
                    verts.extend_from_slice(&[v0i, v0o, v1i, v1i, v0o, v1o]);
                }
            }
        } else {
            for i in 0..BRUSH_RING_SEGMENTS {
                let a0 = (i as f32 / BRUSH_RING_SEGMENTS as f32) * std::f32::consts::TAU;
                let a1 = ((i + 1) as f32 / BRUSH_RING_SEGMENTS as f32) * std::f32::consts::TAU;
                let (s0, c0) = a0.sin_cos();
                let (s1, c1) = a1.sin_cos();
                let v0i = sample_pt([cx + c0 * r_in, cz + s0 * r_in]);
                let v0o = sample_pt([cx + c0 * r_out, cz + s0 * r_out]);
                let v1i = sample_pt([cx + c1 * r_in, cz + s1 * r_in]);
                let v1o = sample_pt([cx + c1 * r_out, cz + s1 * r_out]);
                verts.extend_from_slice(&[v0i, v0o, v1i, v1i, v0o, v1o]);
            }
        }
        queue.write_buffer(&self.brush_vertex_buffer, 0, bytemuck::cast_slice(&verts));
        self.brush_vertex_count = verts.len() as u32;
    }

    /// Перестраивает только буферы сглаженных границ и `R8Unorm`-маску пограничной полосы
    /// для режима «Смешанный», без пересборки меша террейна и пропов.
    pub fn rebuild_borders(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        map: &LoadedMap,
        world: &WorldState,
    ) {
        let (vb, ib, icount, vcount, segs) =
            create_border_buffers(device, map, &self.smoothed_heights, world, self.sea_y);
        self.border_vertex_buffer = vb;
        self.border_index_buffer = ib;
        self.border_index_count = icount;
        self.border_vertex_count = vcount;
        self.border_segment_count = segs;

        let mask = compute_owner_border_band_mask(map, &world.owners, 26);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.border_dist_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &mask,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.map_width),
                rows_per_image: Some(self.map_height),
            },
            wgpu::Extent3d {
                width: self.map_width,
                height: self.map_height,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn world_to_province_id(&self, x: f32, z: f32) -> Option<u16> {
        world_xz_to_province_id(
            &self.cpu_province_ids,
            self.map_width,
            self.map_height,
            x,
            z,
        )
    }
}

/// Строит `R8Unorm`-маску близости к **сухопутной внешней границе державы** (`255` на границе → `0` в глубине).
/// Побережье (суша↔море) получает значительно более мягкую/узкую полосу, чтобы берега дышали.
fn compute_owner_border_band_mask(
    map: &LoadedMap,
    owners_by_index: &[u16],
    max_dist: u8,
) -> Vec<u8> {
    let w = map.width as usize;
    let h = map.height as usize;
    let n_px = w * h;
    let max_id = map.definitions.iter().map(|d| d.id).max().unwrap_or(0) as usize;
    let mut owner_by_id = vec![0u16; max_id + 1];
    for (idx, def) in map.definitions.iter().enumerate() {
        if !def.is_sea && (def.id as usize) < owner_by_id.len() {
            owner_by_id[def.id as usize] =
                owners_by_index.get(idx).copied().unwrap_or(def.owner_id);
        }
    }

    let mut frontier_dist = vec![u8::MAX; n_px];
    let mut coast_dist = vec![u8::MAX; n_px];
    let mut q_front = VecDeque::new();
    let mut q_coast = VecDeque::new();
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let o = owner_by_id
                .get(map.province_ids[idx] as usize)
                .copied()
                .unwrap_or(0);
            if o == 0 {
                continue;
            }
            let nbs = [
                if x > 0 {
                    owner_by_id
                        .get(map.province_ids[idx - 1] as usize)
                        .copied()
                        .unwrap_or(0)
                } else {
                    o
                },
                if x + 1 < w {
                    owner_by_id
                        .get(map.province_ids[idx + 1] as usize)
                        .copied()
                        .unwrap_or(0)
                } else {
                    o
                },
                if y > 0 {
                    owner_by_id
                        .get(map.province_ids[idx - w] as usize)
                        .copied()
                        .unwrap_or(0)
                } else {
                    o
                },
                if y + 1 < h {
                    owner_by_id
                        .get(map.province_ids[idx + w] as usize)
                        .copied()
                        .unwrap_or(0)
                } else {
                    o
                },
            ];
            let touches_other_land = nbs.iter().any(|&no| no != 0 && no != o);
            let touches_sea = nbs.contains(&0);
            if touches_other_land {
                frontier_dist[idx] = 0;
                q_front.push_back(idx);
            } else if touches_sea {
                coast_dist[idx] = 0;
                q_coast.push_back(idx);
            }
        }
    }

    let bfs = |dist: &mut [u8], queue: &mut VecDeque<usize>, limit: u8| {
        while let Some(idx) = queue.pop_front() {
            let d = dist[idx];
            if d >= limit {
                continue;
            }
            let nd = d + 1;
            let x = idx % w;
            let y = idx / w;
            let o = owner_by_id
                .get(map.province_ids[idx] as usize)
                .copied()
                .unwrap_or(0);
            let nbs = [
                if x > 0 { Some(idx - 1) } else { None },
                if x + 1 < w { Some(idx + 1) } else { None },
                if y > 0 { Some(idx - w) } else { None },
                if y + 1 < h { Some(idx + w) } else { None },
            ];
            for n in nbs.into_iter().flatten() {
                let no = owner_by_id
                    .get(map.province_ids[n] as usize)
                    .copied()
                    .unwrap_or(0);
                if no == o && dist[n] > nd {
                    dist[n] = nd;
                    queue.push_back(n);
                }
            }
        }
    };

    bfs(&mut frontier_dist, &mut q_front, max_dist);
    let coast_limit = 9u8;
    bfs(&mut coast_dist, &mut q_coast, coast_limit);

    let md = max_dist.max(1) as f32;
    let cd = coast_limit.max(1) as f32;
    (0..n_px)
        .map(|i| {
            let df = frontier_dist[i];
            let dc = coast_dist[i];
            let vf = if df == u8::MAX || df >= max_dist {
                0.0
            } else {
                let t = 1.0 - (df as f32 / md);
                t * t
            };
            let vc = if dc == u8::MAX || dc >= coast_limit {
                0.0
            } else {
                let t = 1.0 - (dc as f32 / cd);
                t * t * 0.36
            };
            ((vf.max(vc)).clamp(0.0, 1.0) * 255.0).round() as u8
        })
        .collect()
}

struct ForestModels {
    meshes: Vec<(Vec<PropVertex>, Vec<u32>)>,
    view: wgpu::TextureView,
}

impl ForestModels {
    fn load(device: &wgpu::Device, queue: &wgpu::Queue, vfs: &VfsRoot) -> Self {
        use image::imageops::{FilterType, resize};
        use wgpu::util::TextureDataOrder;
        let mut meshes = Vec::new();
        let mut pixels = Vec::new();
        let mut layers = 0;
        for species in ["old_oak", "copper_maple", "golden_aspen"] {
            let path = format!("gfx/models/trees/{species}.glb");
            let Some(primitives) = vfs
                .read_bytes(&path)
                .ok()
                .and_then(|b| crate::gltf_loader::parse_glb_bytes(&b).ok())
            else {
                continue;
            };
            let mut verts = Vec::new();
            let mut indices = Vec::new();
            for prim in primitives {
                let Some(img) = prim
                    .png
                    .as_deref()
                    .and_then(|b| image::load_from_memory(b).ok())
                else {
                    continue;
                };
                let base = verts.len() as u32;
                for (i, p) in prim.positions.iter().enumerate() {
                    verts.push(PropVertex {
                        pos: p.map(|x| x * 0.53),
                        normal: prim.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                        uv: prim.texcoords.get(i).copied().unwrap_or_default(),
                        // Negative values encode the material layer for textured props.
                        ao_factor: -(layers as f32
                            + if img.color().has_alpha() { 1.0 } else { 1.25 }),
                    });
                }
                indices.extend(prim.indices.iter().map(|idx| base + idx));
                let mut mip = resize(&img.to_rgba8(), 512, 512, FilterType::Triangle);
                loop {
                    pixels.extend_from_slice(mip.as_raw());
                    let n = mip.width() / 2;
                    if n == 0 {
                        break;
                    }
                    mip = resize(&mip, n, n, FilterType::Triangle);
                }
                layers += 1;
            }
            if !indices.is_empty() {
                meshes.push((verts, indices));
            }
        }
        let size: u32 = if meshes.is_empty() {
            meshes.push(build_deciduous_mesh());
            pixels = vec![255; 4];
            layers = 1;
            1
        } else {
            512
        };
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("forest materials"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: layers,
                },
                mip_level_count: size.ilog2() + 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            TextureDataOrder::LayerMajor,
            &pixels,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        Self { meshes, view }
    }

    fn instances(&self, device: &wgpu::Device, trees: &[PropInstance]) -> Vec<InstancedPropMesh> {
        let mut groups = vec![Vec::new(); self.meshes.len()];
        for tree in trees {
            let index = ((tree.color_rot[3] * 13.91).fract() * groups.len() as f32) as usize;
            groups[index].push(*tree);
        }
        self.meshes
            .iter()
            .zip(groups)
            .map(|((v, i), group)| {
                create_instanced_prop_mesh(device, "forest species", v, i, &group)
            })
            .collect()
    }
}

fn create_instanced_prop_mesh(
    device: &wgpu::Device,
    label: &str,
    verts: &[PropVertex],
    inds: &[u32],
    instances: &[PropInstance],
) -> InstancedPropMesh {
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(&format!("{label}_vb")),
        contents: bytemuck::cast_slice(verts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(&format!("{label}_ib")),
        contents: bytemuck::cast_slice(inds),
        usage: wgpu::BufferUsages::INDEX,
    });
    let inst_data = if instances.is_empty() {
        vec![PropInstance {
            pos_scale: [0.0, BASE_FLOOR_Y, 0.0, 0.0],
            color_rot: [0.0, 0.0, 0.0, 0.0],
        }]
    } else {
        instances.to_vec()
    };
    let instance_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(&format!("{label}_inst")),
        contents: bytemuck::cast_slice(&inst_data),
        usage: wgpu::BufferUsages::VERTEX,
    });
    InstancedPropMesh {
        vertex_buffer,
        index_buffer,
        index_count: inds.len() as u32,
        instance_buffer,
        instance_count: instances.len() as u32,
    }
}

fn create_border_buffers(
    device: &wgpu::Device,
    map: &LoadedMap,
    smoothed_heights: &[u16],
    world: &WorldState,
    sea_y: f32,
) -> (wgpu::Buffer, wgpu::Buffer, u32, u32, usize) {
    let opts = BorderMeshOptions::for_map(map.sea_level, sea_y);
    let mut map_s = map.clone();
    map_s.heights = smoothed_heights.to_vec();
    let mesh = build_border_mesh_for_map(&map_s, &world.owners, opts);

    let (verts, inds) = if mesh.indices.is_empty() {
        (
            vec![BorderVertex {
                pos: [0.0, BASE_FLOOR_Y, 0.0],
                side_dir: [1.0, 0.0],
                across: 0.0,
                base_half_width: 0.0,
                kind: 0.0,
                color: [0.0, 0.0, 0.0, 0.0],
            }],
            vec![0u32, 0, 0],
        )
    } else {
        (mesh.vertices, mesh.indices)
    };

    let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("border_vertex_buffer"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("border_index_buffer"),
        contents: bytemuck::cast_slice(&inds),
        usage: wgpu::BufferUsages::INDEX,
    });

    let index_count = if mesh.segment_count == 0 {
        0
    } else {
        inds.len() as u32
    };
    let vertex_count = if mesh.segment_count == 0 {
        0
    } else {
        verts.len() as u32
    };
    (vb, ib, index_count, vertex_count, mesh.segment_count)
}

pub fn world_xz_to_pixel(width: u32, height: u32, x: f32, z: f32) -> Option<(u32, u32)> {
    if x < 0.0 || z < 0.0 || x >= width as f32 || z >= height as f32 {
        return None;
    }
    Some((x.floor() as u32, z.floor() as u32))
}

pub fn world_xz_to_province_id(
    cpu_ids: &[u16],
    width: u32,
    height: u32,
    x: f32,
    z: f32,
) -> Option<u16> {
    let (px, pz) = world_xz_to_pixel(width, height, x, z)?;
    let idx = (pz as usize)
        .checked_mul(width as usize)?
        .checked_add(px as usize)?;
    let id = *cpu_ids.get(idx)?;
    if id == 0 { None } else { Some(id) }
}

fn create_r8uint_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    width: u32,
    height: u32,
    data: &[u8],
) -> wgpu::Texture {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    tex
}

fn create_r8unorm_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    width: u32,
    height: u32,
    data: &[u8],
) -> wgpu::Texture {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    tex
}

fn create_r16uint_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    width: u32,
    height: u32,
    data: &[u16],
) -> wgpu::Texture {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R16Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(data),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 2),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    tex
}

fn build_province_gpu_data(
    map: &LoadedMap,
    world: &WorldState,
    catalog: &CompiledCatalog,
    max_province_id: u16,
) -> Vec<ProvinceDataGpu> {
    let len = (max_province_id as usize) + 1;
    let mut out = vec![
        ProvinceDataGpu {
            color: [0.05, 0.06, 0.08, 1.0],
            info: [0, 0, 0, 0],
        };
        len
    ];

    for (idx, def) in map.definitions.iter().enumerate() {
        let owner = world.owners.get(idx).copied().unwrap_or(def.owner_id);
        let color = if def.is_sea {
            [0.10, 0.24, 0.36, 1.0]
        } else {
            owner_palette_color_from_catalog(owner, catalog)
        };
        let terrain_code = match def.terrain.as_str() {
            "sea" => 0,
            "plains" => 1,
            "hills" => 2,
            "mountains" => 3,
            "swamp" => 4,
            _ => 1,
        };
        if let Some(slot) = out.get_mut(def.id as usize) {
            *slot = ProvinceDataGpu {
                color,
                info: [owner as u32, u32::from(def.is_sea), terrain_code, 0],
            };
        }
    }
    out
}

/// Возвращает sRGB-цвет державы из `CompiledCatalog` для любого `owner_id` (включая `> 5`),
/// с детерминированным fallback-цветом при отсутствии записи в каталоге.
pub fn owner_palette_color_from_catalog(owner: u16, catalog: &CompiledCatalog) -> [f32; 4] {
    if owner == 0 {
        return [0.45, 0.45, 0.45, 1.0];
    }
    if let Some(c) = catalog.country_by_owner_id(owner) {
        return [
            c.color[0] as f32 / 255.0,
            c.color[1] as f32 / 255.0,
            c.color[2] as f32 / 255.0,
            1.0,
        ];
    }
    // Детерминированный спокойный fallback-цвет по хэшу от owner_id.
    let mut h = (owner as u32).wrapping_mul(0x9E37_79B1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    let r = (0.24 + ((h & 0xFF) as f32 / 255.0) * 0.48).clamp(0.18, 0.80);
    let g = (0.24 + (((h >> 8) & 0xFF) as f32 / 255.0) * 0.48).clamp(0.18, 0.80);
    let b = (0.24 + (((h >> 16) & 0xFF) as f32 / 255.0) * 0.48).clamp(0.18, 0.80);
    [r, g, b, 1.0]
}

fn build_terrain_mesh(map: &LoadedMap, heights: &[u16]) -> (Vec<MapVertex>, Vec<u32>) {
    // Полная плотность step = 1 на 1024×512 полностью убирает диагональные «зубцы» на берегах!
    let step: u32 = if map.width > 1024 { 2 } else { 1 };
    let cols = map.width.div_ceil(step) + 1;
    let rows = map.height.div_ceil(step) + 1;
    let skirt_verts = (cols * 2 + rows * 2) * 2;
    let mut vertices = Vec::with_capacity((cols * rows + skirt_verts) as usize);

    for rz in 0..rows {
        let zf = (rz * step).min(map.height) as f32;
        for rx in 0..cols {
            let xf = (rx * step).min(map.width) as f32;
            let y = sample_visual_height_y(heights, map.width, map.height, map.sea_level, xf, zf);
            let normal = sample_world_normal(
                heights,
                map.width,
                map.height,
                map.sea_level,
                xf,
                zf,
                step as f32,
            );

            vertices.push(MapVertex {
                pos: [xf, y, zf],
                normal: normal.to_array(),
                uv: [xf / map.width as f32, zf / map.height as f32],
            });
        }
    }

    let cells_x = cols - 1;
    let cells_z = rows - 1;
    let skirt_inds = (cells_x * 2 + cells_z * 2) * 6;
    let mut indices = Vec::with_capacity((cells_x * cells_z * 6 + skirt_inds) as usize);
    for z in 0..cells_z {
        for x in 0..cells_x {
            let i0 = z * cols + x;
            let i1 = i0 + 1;
            let i2 = i0 + cols;
            let i3 = i2 + 1;
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }

    // 4-сторонняя матовая террейновая юбка (диорама) до BASE_FLOOR_Y.
    let mw = map.width as f32;
    let mh = map.height as f32;

    let base = vertices.len() as u32;
    for rx in 0..cols {
        let xf = (rx * step).min(map.width) as f32;
        let top_y = sample_visual_height_y(heights, map.width, map.height, map.sea_level, xf, mh);
        let u = xf / mw;
        vertices.push(MapVertex {
            pos: [xf, top_y, mh],
            normal: [0.0, 0.0, 1.0],
            uv: [u, 1.0],
        });
        vertices.push(MapVertex {
            pos: [xf, BASE_FLOOR_Y, mh],
            normal: [0.0, 0.0, 1.0],
            uv: [u, 1.0],
        });
    }
    for x in 0..cells_x {
        let tl = base + x * 2;
        let bl = tl + 1;
        let tr = tl + 2;
        let br = tl + 3;
        indices.extend_from_slice(&[tl, bl, tr, tr, bl, br]);
    }

    let base = vertices.len() as u32;
    for rx in 0..cols {
        let xf = (rx * step).min(map.width) as f32;
        let top_y = sample_visual_height_y(heights, map.width, map.height, map.sea_level, xf, 0.0);
        let u = xf / mw;
        vertices.push(MapVertex {
            pos: [xf, top_y, 0.0],
            normal: [0.0, 0.0, -1.0],
            uv: [u, 0.0],
        });
        vertices.push(MapVertex {
            pos: [xf, BASE_FLOOR_Y, 0.0],
            normal: [0.0, 0.0, -1.0],
            uv: [u, 0.0],
        });
    }
    for x in 0..cells_x {
        let tl = base + x * 2;
        let bl = tl + 1;
        let tr = tl + 2;
        let br = tl + 3;
        indices.extend_from_slice(&[tr, br, tl, tl, br, bl]);
    }

    let base = vertices.len() as u32;
    for rz in 0..rows {
        let zf = (rz * step).min(map.height) as f32;
        let top_y = sample_visual_height_y(heights, map.width, map.height, map.sea_level, mw, zf);
        let v = zf / mh;
        vertices.push(MapVertex {
            pos: [mw, top_y, zf],
            normal: [1.0, 0.0, 0.0],
            uv: [1.0, v],
        });
        vertices.push(MapVertex {
            pos: [mw, BASE_FLOOR_Y, zf],
            normal: [1.0, 0.0, 0.0],
            uv: [1.0, v],
        });
    }
    for z in 0..cells_z {
        let tn = base + z * 2;
        let bn = tn + 1;
        let ts = tn + 2;
        let bs = tn + 3;
        indices.extend_from_slice(&[ts, bs, tn, tn, bs, bn]);
    }

    let base = vertices.len() as u32;
    for rz in 0..rows {
        let zf = (rz * step).min(map.height) as f32;
        let top_y = sample_visual_height_y(heights, map.width, map.height, map.sea_level, 0.0, zf);
        let v = zf / mh;
        vertices.push(MapVertex {
            pos: [0.0, top_y, zf],
            normal: [-1.0, 0.0, 0.0],
            uv: [0.0, v],
        });
        vertices.push(MapVertex {
            pos: [0.0, BASE_FLOOR_Y, zf],
            normal: [-1.0, 0.0, 0.0],
            uv: [0.0, v],
        });
    }
    for z in 0..cells_z {
        let tn = base + z * 2;
        let bn = tn + 1;
        let ts = tn + 2;
        let bs = tn + 3;
        indices.extend_from_slice(&[tn, bn, ts, ts, bn, bs]);
    }

    (vertices, indices)
}

fn build_water_quad(w: f32, h: f32, sea_y: f32) -> (Vec<MapVertex>, Vec<u32>) {
    let inset = 1.0_f32.min(w * 0.1).min(h * 0.1);
    let x0 = inset;
    let z0 = inset;
    let x1 = (w - inset).max(x0);
    let z1 = (h - inset).max(z0);
    let verts = vec![
        MapVertex {
            pos: [x0, sea_y, z0],
            normal: [0.0, 1.0, 0.0],
            uv: [x0 / w, z0 / h],
        },
        MapVertex {
            pos: [x1, sea_y, z0],
            normal: [0.0, 1.0, 0.0],
            uv: [x1 / w, z0 / h],
        },
        MapVertex {
            pos: [x0, sea_y, z1],
            normal: [0.0, 1.0, 0.0],
            uv: [x0 / w, z1 / h],
        },
        MapVertex {
            pos: [x1, sea_y, z1],
            normal: [0.0, 1.0, 0.0],
            uv: [x1 / w, z1 / h],
        },
    ];
    let inds = vec![0, 2, 1, 1, 2, 3];
    (verts, inds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_structs_are_16_byte_aligned() {
        assert_eq!(std::mem::size_of::<ProvinceDataGpu>(), 32);
        assert_eq!(std::mem::size_of::<ProvinceDataGpu>() % 16, 0);
        assert!(std::mem::align_of::<ProvinceDataGpu>() >= 4);
        assert_eq!(std::mem::size_of::<CameraUniform>(), 112);
        assert_eq!(std::mem::size_of::<CameraUniform>() % 16, 0);
    }

    #[test]
    fn world_xz_picking_rectangular_no_flip() {
        let w = 1024u32;
        let h = 512u32;
        let mut ids = vec![0u16; (w * h) as usize];
        ids[0] = 10;
        ids[(w - 1) as usize] = 20;
        ids[((h - 1) * w) as usize] = 30;
        ids[(h * w - 1) as usize] = 40;
        ids[(256 * w + 512) as usize] = 50;

        assert_eq!(world_xz_to_province_id(&ids, w, h, 0.5, 0.5), Some(10));
        assert_eq!(world_xz_to_province_id(&ids, w, h, 1023.5, 0.5), Some(20));
        assert_eq!(world_xz_to_province_id(&ids, w, h, 0.5, 511.5), Some(30));
        assert_eq!(world_xz_to_province_id(&ids, w, h, 1023.5, 511.5), Some(40));
        assert_eq!(world_xz_to_province_id(&ids, w, h, 512.5, 256.5), Some(50));
        assert_eq!(world_xz_to_province_id(&ids, w, h, 10.5, 10.5), None);
        assert_eq!(world_xz_to_province_id(&ids, w, h, -0.1, 10.0), None);
        assert_eq!(world_xz_to_province_id(&ids, w, h, 1024.0, 10.0), None);
        assert_eq!(world_xz_to_province_id(&ids, w, h, 10.0, -0.1), None);
        assert_eq!(world_xz_to_province_id(&ids, w, h, 10.0, 512.0), None);
    }

    #[test]
    fn dynamic_owner_palette_uses_catalog_colors_and_hash_fallback() {
        let mut catalog = CompiledCatalog::default();
        catalog.countries.push(vfs_parser::CountryDef {
            id: "c06".to_string(),
            source_layer: "base".to_string(),
            source_path: "common/countries/c06.dsl".to_string(),
            span: vfs_parser::Span::default(),
            map_owner_id: 6,
            name_ru: "Новая держава 6".to_string(),
            color: [204, 102, 51],
            starting_treasury: core_sim::Fixed64::from_int(100),
            tax_rate: core_sim::Fixed64::from_raw(3_000),
        });
        catalog.country_by_map_owner.insert(6, 0);

        let c6 = owner_palette_color_from_catalog(6, &catalog);
        assert!((c6[0] - 204.0 / 255.0).abs() < 1e-4);
        assert!((c6[1] - 102.0 / 255.0).abs() < 1e-4);
        assert!((c6[2] - 51.0 / 255.0).abs() < 1e-4);
        assert_eq!(c6[3], 1.0);

        // Fallback for missing owner_id = 42 must be deterministic and in [0..1].
        let f1 = owner_palette_color_from_catalog(42, &catalog);
        let f2 = owner_palette_color_from_catalog(42, &catalog);
        assert_eq!(f1, f2);
        assert!(f1.iter().all(|&v| (0.0..=1.0).contains(&v)));
        assert_ne!(f1, owner_palette_color_from_catalog(43, &catalog));
        // Neutral owner 0.
        assert_eq!(
            owner_palette_color_from_catalog(0, &catalog),
            [0.45, 0.45, 0.45, 1.0]
        );
    }

    #[test]
    fn terrain_mesh_includes_four_sided_skirts_to_base_floor() {
        let map = LoadedMap {
            width: 8,
            height: 8,
            sea_level: 20_000,
            province_ids: vec![1u16; 64],
            heights: vec![30_000u16; 64],
            biomes: vec![1u8; 64],
            definitions: Vec::new(),
            adjacency_edges: Vec::new(),
        };
        let (verts, inds) = build_terrain_mesh(&map, &map.heights);
        let floor_verts = verts
            .iter()
            .filter(|v| (v.pos[1] - BASE_FLOOR_Y).abs() < 1e-4)
            .count();
        assert!(floor_verts >= 4 * 9);
        assert!(verts.iter().any(|v| v.normal[2] > 0.99));
        assert!(verts.iter().any(|v| v.normal[2] < -0.99));
        assert!(verts.iter().any(|v| v.normal[0] > 0.99));
        assert!(verts.iter().any(|v| v.normal[0] < -0.99));
        assert_eq!(inds.len() % 3, 0);
    }
}
