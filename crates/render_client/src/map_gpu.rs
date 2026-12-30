use bytemuck::{Pod, Zeroable};
use core_sim::WorldState;
use wgpu::util::DeviceExt;

pub const MAP_GRID_W: u32 = 100;
pub const MAP_GRID_H: u32 = 100;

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
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ProvinceDataGpu {
    pub color: [f32; 4],
}

pub struct MapGpu {
    pub pipeline: wgpu::RenderPipeline,
    pub bind_group: wgpu::BindGroup,
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
    pub camera_buffer: wgpu::Buffer,
    pub province_buffer: wgpu::Buffer,
    pub cpu_province_ids: Vec<u16>,
}

impl MapGpu {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        world: &WorldState,
    ) -> Self {
        let (vertices, indices) = build_terrain_mesh(MAP_GRID_W, MAP_GRID_H);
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

        let mut cpu_province_ids = Vec::with_capacity((MAP_GRID_W * MAP_GRID_H) as usize);
        for y in 0..MAP_GRID_H {
            for x in 0..MAP_GRID_W {
                cpu_province_ids.push((y * MAP_GRID_W + x) as u16);
            }
        }

        let province_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("province_id_texture"),
            size: wgpu::Extent3d {
                width: MAP_GRID_W,
                height: MAP_GRID_H,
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
                texture: &province_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&cpu_province_ids),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(MAP_GRID_W * 2),
                rows_per_image: Some(MAP_GRID_H),
            },
            wgpu::Extent3d {
                width: MAP_GRID_W,
                height: MAP_GRID_H,
                depth_or_array_layers: 1,
            },
        );

        let province_tex_view = province_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let initial_data = build_province_gpu_data(world);
        let province_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("province_data_buffer"),
            contents: bytemuck::cast_slice(&initial_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let camera_uniform = CameraUniform {
            view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            hovered_id: u32::MAX,
            selected_id: u32::MAX,
            map_width: MAP_GRID_W,
            map_height: MAP_GRID_H,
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

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<MapVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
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

        Self {
            pipeline,
            bind_group,
            vertex_buffer,
            index_buffer,
            index_count: indices.len() as u32,
            camera_buffer,
            province_buffer,
            cpu_province_ids,
        }
    }

    pub fn update_camera(
        &self,
        queue: &wgpu::Queue,
        view_proj: glam::Mat4,
        hovered_id: Option<u32>,
        selected_id: Option<u32>,
    ) {
        let uniform = CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            hovered_id: hovered_id.unwrap_or(u32::MAX),
            selected_id: selected_id.unwrap_or(u32::MAX),
            map_width: MAP_GRID_W,
            map_height: MAP_GRID_H,
        };
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&uniform));
    }

    pub fn update_province_buffer(&self, queue: &wgpu::Queue, world: &WorldState) {
        let data = build_province_gpu_data(world);
        queue.write_buffer(&self.province_buffer, 0, bytemuck::cast_slice(&data));
    }

    pub fn world_to_province_id(&self, x: f32, z: f32) -> Option<u32> {
        world_xz_to_province_id(&self.cpu_province_ids, MAP_GRID_W, MAP_GRID_H, x, z)
    }
}

pub fn world_xz_to_province_id(
    cpu_ids: &[u16],
    width: u32,
    height: u32,
    x: f32,
    z: f32,
) -> Option<u32> {
    if x < 0.0 || z < 0.0 || x >= width as f32 || z >= height as f32 {
        return None;
    }
    let px = x.floor() as u32;
    let pz = z.floor() as u32;
    let idx = (pz * width + px) as usize;
    cpu_ids.get(idx).map(|&id| id as u32)
}

fn build_province_gpu_data(world: &WorldState) -> Vec<ProvinceDataGpu> {
    world
        .owners
        .iter()
        .map(|&owner| ProvinceDataGpu {
            color: owner_palette_color(owner),
        })
        .collect()
}

fn owner_palette_color(owner: u16) -> [f32; 4] {
    const PALETTE: [[f32; 3]; 16] = [
        [0.72, 0.25, 0.22],
        [0.22, 0.45, 0.72],
        [0.25, 0.62, 0.35],
        [0.78, 0.64, 0.22],
        [0.58, 0.32, 0.66],
        [0.22, 0.64, 0.68],
        [0.76, 0.42, 0.20],
        [0.50, 0.56, 0.28],
        [0.68, 0.32, 0.48],
        [0.34, 0.38, 0.68],
        [0.42, 0.66, 0.48],
        [0.64, 0.54, 0.38],
        [0.48, 0.48, 0.54],
        [0.74, 0.48, 0.48],
        [0.36, 0.56, 0.66],
        [0.62, 0.62, 0.28],
    ];
    let c = PALETTE[(owner as usize) % PALETTE.len()];
    [c[0], c[1], c[2], 1.0]
}

fn height_at(x: f32, z: f32) -> f32 {
    let h1 = (x * 0.12).sin() * (z * 0.12).cos() * 1.4;
    let h2 = (x * 0.05 + z * 0.04).sin() * 0.8;
    (h1 + h2).max(0.0)
}

fn build_terrain_mesh(w: u32, h: u32) -> (Vec<MapVertex>, Vec<u32>) {
    let cols = w + 1;
    let rows = h + 1;
    let mut vertices = Vec::with_capacity((cols * rows) as usize);

    for z in 0..rows {
        for x in 0..cols {
            let xf = x as f32;
            let zf = z as f32;
            let y = height_at(xf, zf);
            let hl = height_at(xf - 0.5, zf);
            let hr = height_at(xf + 0.5, zf);
            let hu = height_at(xf, zf - 0.5);
            let hd = height_at(xf, zf + 0.5);
            let normal = glam::Vec3::new(hl - hr, 1.0, hu - hd).normalize();

            vertices.push(MapVertex {
                pos: [xf, y, zf],
                normal: normal.to_array(),
                uv: [xf / w as f32, zf / h as f32],
            });
        }
    }

    let mut indices = Vec::with_capacity((w * h * 6) as usize);
    for z in 0..h {
        for x in 0..w {
            let i0 = z * cols + x;
            let i1 = i0 + 1;
            let i2 = i0 + cols;
            let i3 = i2 + 1;
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }

    (vertices, indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn province_data_gpu_is_16_byte_aligned() {
        assert_eq!(std::mem::size_of::<ProvinceDataGpu>(), 16);
        assert_eq!(std::mem::size_of::<ProvinceDataGpu>() % 16, 0);
        assert!(std::mem::align_of::<ProvinceDataGpu>() >= 4);
        assert_eq!(std::mem::size_of::<CameraUniform>(), 80);
        assert_eq!(std::mem::size_of::<CameraUniform>() % 16, 0);
    }

    #[test]
    fn world_xz_picking_works() {
        let ids: Vec<u16> = (0..10_000u16).collect();
        assert_eq!(world_xz_to_province_id(&ids, 100, 100, 0.5, 0.5), Some(0));
        assert_eq!(
            world_xz_to_province_id(&ids, 100, 100, 12.7, 3.2),
            Some(312)
        );
        assert_eq!(
            world_xz_to_province_id(&ids, 100, 100, 99.9, 99.9),
            Some(9999)
        );
        assert_eq!(world_xz_to_province_id(&ids, 100, 100, -1.0, 5.0), None);
        assert_eq!(world_xz_to_province_id(&ids, 100, 100, 100.0, 5.0), None);
        assert_eq!(world_xz_to_province_id(&ids, 100, 100, 5.0, -0.1), None);
        assert_eq!(world_xz_to_province_id(&ids, 100, 100, 5.0, 100.0), None);
    }
}