use bytemuck::{Pod, Zeroable};
use core_sim::WorldState;
use vfs_parser::LoadedMap;
use wgpu::util::DeviceExt;

/// Масштаб вертикальной высоты для преобразования 16-битного `heightmap` (`0..=65535`)
/// в мировые координаты `Y`.
pub const HEIGHT_SCALE: f32 = 28.0;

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
    pub hovered_id: u32,
    pub selected_id: u32,
    pub map_width: u32,
    pub map_height: u32,
    pub sea_level: u32,
    pub height_scale: f32,
    pub _pad: [u32; 2],
}

/// GPU-запись провинции, индексируемая напрямую по растровому `R16Uint` ID
/// (индекс `0` зарезервирован под пустой/невалидный пиксель).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ProvinceDataGpu {
    pub color: [f32; 4],
    /// `x = owner_id`, `y = is_sea (0/1)`, `z = terrain_code`, `w = 0`.
    pub info: [u32; 4],
}

pub struct MapGpu {
    pub terrain_pipeline: wgpu::RenderPipeline,
    pub water_pipeline: wgpu::RenderPipeline,
    pub bind_group: wgpu::BindGroup,
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
    pub water_vertex_buffer: wgpu::Buffer,
    pub water_index_buffer: wgpu::Buffer,
    pub camera_buffer: wgpu::Buffer,
    pub province_buffer: wgpu::Buffer,
    pub max_province_id: u16,
    pub map_width: u32,
    pub map_height: u32,
    pub sea_level: u16,
    pub sea_y: f32,
    pub cpu_province_ids: Vec<u16>,
}

impl MapGpu {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        map: &LoadedMap,
        world: &WorldState,
    ) -> Self {
        let map_width = map.width;
        let map_height = map.height;
        let sea_level = map.sea_level;
        let sea_y = (sea_level as f32 / 65535.0) * HEIGHT_SCALE;
        let max_province_id = map.definitions.iter().map(|d| d.id).max().unwrap_or(0);

        let (vertices, indices) = build_terrain_mesh(map);
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("map_vertex_buffer"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("map_index_buffer"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let (water_verts, water_inds) = build_water_quad(map_width as f32, map_height as f32, sea_y);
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
            &map.heights,
        );
        let height_tex_view = height_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let initial_data = build_province_gpu_data(map, world, max_province_id);
        let province_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("province_data_buffer"),
            contents: bytemuck::cast_slice(&initial_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let camera_uniform = CameraUniform {
            view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            hovered_id: u32::MAX,
            selected_id: u32::MAX,
            map_width,
            map_height,
            sea_level: sea_level as u32,
            height_scale: HEIGHT_SCALE,
            _pad: [0; 2],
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
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/map.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MapVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
        };

        let terrain_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_terrain_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_layout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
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
                module: &shader,
                entry_point: Some("vs_water"),
                buffers: &[Some(vertex_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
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

        Self {
            terrain_pipeline,
            water_pipeline,
            bind_group,
            vertex_buffer,
            index_buffer,
            index_count: indices.len() as u32,
            water_vertex_buffer,
            water_index_buffer,
            camera_buffer,
            province_buffer,
            max_province_id,
            map_width,
            map_height,
            sea_level,
            sea_y,
            cpu_province_ids: map.province_ids.clone(),
        }
    }

    pub fn update_camera(
        &self,
        queue: &wgpu::Queue,
        view_proj: glam::Mat4,
        hovered_id: Option<u16>,
        selected_id: Option<u16>,
    ) {
        let uniform = CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            hovered_id: hovered_id.map(u32::from).unwrap_or(u32::MAX),
            selected_id: selected_id.map(u32::from).unwrap_or(u32::MAX),
            map_width: self.map_width,
            map_height: self.map_height,
            sea_level: self.sea_level as u32,
            height_scale: HEIGHT_SCALE,
            _pad: [0; 2],
        };
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&uniform));
    }

    pub fn update_province_buffer(&self, queue: &wgpu::Queue, map: &LoadedMap, world: &WorldState) {
        let data = build_province_gpu_data(map, world, self.max_province_id);
        queue.write_buffer(&self.province_buffer, 0, bytemuck::cast_slice(&data));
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

/// Преобразует мировые координаты `(x, z)` в пиксельные `(px, py)` без переворота осей:
/// `row 0` (`provinces.png`) соответствует северу (`z = 0`).
pub fn world_xz_to_pixel(width: u32, height: u32, x: f32, z: f32) -> Option<(u32, u32)> {
    if x < 0.0 || z < 0.0 || x >= width as f32 || z >= height as f32 {
        return None;
    }
    Some((x.floor() as u32, z.floor() as u32))
}

/// `O(1)` picking по CPU-копии `R16Uint`. Возвращает `None` вне карты или для пустого ID `0`.
pub fn world_xz_to_province_id(
    cpu_ids: &[u16],
    width: u32,
    height: u32,
    x: f32,
    z: f32,
) -> Option<u16> {
    let (px, pz) = world_xz_to_pixel(width, height, x, z)?;
    let idx = (pz as usize).checked_mul(width as usize)?.checked_add(px as usize)?;
    let id = *cpu_ids.get(idx)?;
    if id == 0 { None } else { Some(id) }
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
            owner_palette_color(owner)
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

fn owner_palette_color(owner: u16) -> [f32; 4] {
    match owner {
        // 1: Архонат Стеклянного Вала (холодный стальной синий)
        1 => [0.30, 0.50, 0.72, 1.0],
        // 2: Союз Семи Мостов (тёплый янтарный / латунный)
        2 => [0.80, 0.64, 0.28, 1.0],
        // 3: Аббатство Ржавого Кодекса (бордово-медный)
        3 => [0.68, 0.30, 0.28, 1.0],
        // 4: Каганат Пыльных Колей (шалфейно-оливковый)
        4 => [0.40, 0.60, 0.36, 1.0],
        // 5: Республика Нижнего Котла (терракотово-оранжевый)
        5 => [0.76, 0.44, 0.24, 1.0],
        _ => [0.50, 0.50, 0.52, 1.0],
    }
}

fn sample_height_y(map: &LoadedMap, x: f32, z: f32) -> f32 {
    let w = map.width.max(1) as usize;
    let h = map.height.max(1) as usize;
    let px = (x.floor().max(0.0) as usize).min(w - 1);
    let pz = (z.floor().max(0.0) as usize).min(h - 1);
    let raw = map.heights.get(pz * w + px).copied().unwrap_or(0);
    (raw as f32 / 65535.0) * HEIGHT_SCALE
}

fn build_terrain_mesh(map: &LoadedMap) -> (Vec<MapVertex>, Vec<u32>) {
    let step: u32 = if map.width >= 256 { 2 } else { 1 };
    let cols = map.width.div_ceil(step) + 1;
    let rows = map.height.div_ceil(step) + 1;
    let mut vertices = Vec::with_capacity((cols * rows) as usize);

    for rz in 0..rows {
        let zf = (rz * step).min(map.height) as f32;
        for rx in 0..cols {
            let xf = (rx * step).min(map.width) as f32;
            let y = sample_height_y(map, xf, zf);
            let s = step as f32;
            let hl = sample_height_y(map, xf - s, zf);
            let hr = sample_height_y(map, xf + s, zf);
            let hu = sample_height_y(map, xf, zf - s);
            let hd = sample_height_y(map, xf, zf + s);
            let normal = glam::Vec3::new(hl - hr, s * 2.0, hu - hd).normalize();

            vertices.push(MapVertex {
                pos: [xf, y, zf],
                normal: normal.to_array(),
                uv: [xf / map.width as f32, zf / map.height as f32],
            });
        }
    }

    let cells_x = cols - 1;
    let cells_z = rows - 1;
    let mut indices = Vec::with_capacity((cells_x * cells_z * 6) as usize);
    for z in 0..cells_z {
        for x in 0..cells_x {
            let i0 = z * cols + x;
            let i1 = i0 + 1;
            let i2 = i0 + cols;
            let i3 = i2 + 1;
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }

    (vertices, indices)
}

fn build_water_quad(w: f32, h: f32, sea_y: f32) -> (Vec<MapVertex>, Vec<u32>) {
    let verts = vec![
        MapVertex {
            pos: [0.0, sea_y, 0.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
        },
        MapVertex {
            pos: [w, sea_y, 0.0],
            normal: [0.0, 1.0, 0.0],
            uv: [1.0, 0.0],
        },
        MapVertex {
            pos: [0.0, sea_y, h],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 1.0],
        },
        MapVertex {
            pos: [w, sea_y, h],
            normal: [0.0, 1.0, 0.0],
            uv: [1.0, 1.0],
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
        assert_eq!(std::mem::size_of::<CameraUniform>(), 96);
        assert_eq!(std::mem::size_of::<CameraUniform>() % 16, 0);
    }

    #[test]
    fn world_xz_picking_rectangular_no_flip() {
        let w = 512u32;
        let h = 256u32;
        let mut ids = vec![0u16; (w * h) as usize];
        // Four distinct corners + center (row 0 = north = z=0).
        ids[0] = 10; // NW (0, 0)
        ids[(w - 1) as usize] = 20; // NE (511, 0)
        ids[((h - 1) * w) as usize] = 30; // SW (0, 255)
        ids[(h * w - 1) as usize] = 40; // SE (511, 255)
        ids[(128 * w + 256) as usize] = 50; // Center

        assert_eq!(world_xz_to_pixel(w, h, 0.5, 0.5), Some((0, 0)));
        assert_eq!(world_xz_to_pixel(w, h, 511.9, 0.2), Some((511, 0)));
        assert_eq!(world_xz_to_pixel(w, h, 0.2, 255.9), Some((0, 255)));
        assert_eq!(world_xz_to_pixel(w, h, 511.9, 255.9), Some((511, 255)));

        assert_eq!(world_xz_to_province_id(&ids, w, h, 0.5, 0.5), Some(10));
        assert_eq!(world_xz_to_province_id(&ids, w, h, 511.5, 0.5), Some(20));
        assert_eq!(world_xz_to_province_id(&ids, w, h, 0.5, 255.5), Some(30));
        assert_eq!(world_xz_to_province_id(&ids, w, h, 511.5, 255.5), Some(40));
        assert_eq!(world_xz_to_province_id(&ids, w, h, 256.5, 128.5), Some(50));

        // Reserved ID 0 and out-of-bounds return None.
        assert_eq!(world_xz_to_province_id(&ids, w, h, 10.5, 10.5), None);
        assert_eq!(world_xz_to_province_id(&ids, w, h, -0.1, 10.0), None);
        assert_eq!(world_xz_to_province_id(&ids, w, h, 512.0, 10.0), None);
        assert_eq!(world_xz_to_province_id(&ids, w, h, 10.0, -0.1), None);
        assert_eq!(world_xz_to_province_id(&ids, w, h, 10.0, 256.0), None);
    }
}
