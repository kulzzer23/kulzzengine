use crate::height::{BASE_FLOOR_Y, sample_visual_height_y};
use bytemuck::{Pod, Zeroable};
use glam::{Quat, Vec2, Vec3};
use std::f32::consts::TAU;
use vfs_parser::{LoadedMap, VfsRoot};
use wgpu::util::DeviceExt;

const NAMES: [&str; 7] = [
    "table_surface",
    "table_skirt",
    "frame_rail",
    "frame_corner",
    "compass_rose",
    "cartouche_relief",
    "parchment_chart",
];
const BRONZE: [f32; 3] = [0.31, 0.16, 0.055];
const CREAM: [f32; 3] = [0.82, 0.72, 0.51];
const TEAL: [f32; 3] = [0.08, 0.46, 0.48];
const WHITE: [f32; 3] = [1.; 3];
const FLOOR: f32 = BASE_FLOOR_Y - 1.;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    pos: [f32; 3],
    uv: [f32; 2],
    color: [f32; 3],
    layer: u32,
    normal: [f32; 3],
    material: [f32; 2],
}

#[derive(Default)]
struct Mesh {
    vertices: Vec<Vertex>,
    model_images: Vec<image::DynamicImage>,
}
impl Mesh {
    fn model(&mut self, vfs: &VfsRoot, name: &str, anchor: Vec3, span: f32) -> bool {
        let Some(path) = [
            format!("gfx/table/models/{name}.glb"),
            format!("gfx/models/{name}.glb"),
        ]
        .into_iter()
        .find(|p| vfs.resolve(p).is_some()) else {
            return false;
        };
        let bytes = match vfs.read_bytes(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::warn!("{path}: {error}");
                return false;
            }
        };
        let primitives = match crate::gltf_loader::parse_glb_bytes(&bytes) {
            Ok(p) => p,
            Err(error) => {
                tracing::warn!("{path}: {error}");
                return false;
            }
        };
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = -min;
        for pos in primitives.iter().flat_map(|p| &p.positions) {
            let v = Vec3::from(*pos);
            min = min.min(v);
            max = max.max(v);
        }
        let extent = (max - min).max_element();
        if extent <= 0. || !extent.is_finite() {
            return false;
        }
        let pivot = ((min + max) * 0.5).with_y(min.y);
        let start = self.vertices.len();
        for p in primitives {
            let layer =
                if let Some(img) = p.png.as_ref().and_then(|b| image::load_from_memory(b).ok()) {
                    self.model_images.push(img);
                    9 + self.model_images.len() as u32
                } else {
                    7
                };
            for index in p.indices {
                let i = index as usize;
                self.vertices.push(Vertex {
                    pos: (anchor + (Vec3::from(p.positions[i]) - pivot) * (span / extent)).into(),
                    uv: p.texcoords.get(i).copied().unwrap_or([0.; 2]),
                    color: [p.base_color[0], p.base_color[1], p.base_color[2]],
                    layer,
                    normal: p.normals.get(i).copied().unwrap_or([0.; 3]),
                    material: [p.roughness, p.metallic],
                });
            }
        }
        tracing::info!("OK {path} (tris={})", (self.vertices.len() - start) / 3);
        true
    }
    fn quad(&mut self, p: [Vec3; 4], repeat: Vec2, layer: u32, color: [f32; 3]) {
        let uv = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
        for i in [0, 1, 2, 0, 2, 3] {
            self.vertices.push(Vertex {
                pos: p[i].into(),
                uv: (uv[i] * repeat).into(),
                layer,
                normal: [0.; 3],
                material: if color == TEAL {
                    [0.18, 0.2]
                } else if color == BRONZE || (2..=5).contains(&layer) {
                    [0.32, 0.72]
                } else if layer == 6 {
                    [0.90, 0.]
                } else {
                    [0.85, 0.]
                },
                color,
            });
        }
    }
    fn block(&mut self, center: Vec3, size: Vec3, rotation: Quat, color: [f32; 3]) {
        for (u, v) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
            let n = u.cross(v);
            for s in [-1., 1.] {
                self.quad(
                    [-u - v, u - v, u + v, -u + v]
                        .map(|p| center + rotation * ((p + n * s) * size * 0.5)),
                    Vec2::ONE,
                    7,
                    color,
                );
            }
        }
    }
    fn cylinder(&mut self, a: Vec3, b: Vec3, r: f32, color: [f32; 3], layer: u32) {
        let axis = (b - a).normalize();
        let u = axis.any_orthonormal_vector() * r;
        let v = axis.cross(u);
        let rim = |i: usize| {
            let (s, c) = (i as f32 * TAU / 16.).sin_cos();
            u * c + v * s
        };
        for i in 0..16 {
            let (j, k) = (rim(i), rim(i + 1));
            self.quad([a + j, a + k, b + k, b + j], Vec2::ONE, layer, color);
            self.quad([b, b + j, b + k, b], Vec2::ONE, layer, color);
            self.quad([a, a + k, a + j, a], Vec2::ONE, layer, color);
        }
    }
}
fn build(map: &LoadedMap, heights: &[u16], vfs: &VfsRoot) -> Mesh {
    let (w, h) = (map.width as f32, map.height as f32);
    let mut m = Mesh::default();
    let at = |x, z| Vec3::new(x, FLOOR, z);
    m.quad(
        [
            at(-2. * w, -2. * h),
            at(3. * w, -2. * h),
            at(3. * w, 3. * h),
            at(-2. * w, 3. * h),
        ],
        Vec2::new(12., 8.),
        0,
        WHITE,
    );
    for (a, b, out) in [
        (at(0., 0.), at(w, 0.), -Vec3::Z),
        (at(w, 0.), at(w, h), Vec3::X),
        (at(w, h), at(0., h), Vec3::Z),
        (at(0., h), at(0., 0.), -Vec3::X),
    ] {
        let dir = (b - a).normalize();
        let len = (b - a).length();
        let bottom = |i: f32| a + dir * i + out * 0.08;
        let top = |i| {
            let p = bottom(i);
            p.with_y(sample_visual_height_y(
                heights,
                map.width,
                map.height,
                map.sea_level,
                p.x,
                p.z,
            ))
        };
        for i in 0..len as usize {
            let i = i as f32;
            let start = m.vertices.len();
            m.quad(
                [bottom(i), bottom(i + 1.), top(i + 1.), top(i)],
                Vec2::new(1. / 48., 1.),
                1,
                WHITE,
            );
            for v in &mut m.vertices[start..] {
                v.uv[0] += i / 48.;
            }
        }
        let profile = [(0.1, 1.), (3., 10.), (13., 12.), (18., 8.), (20., 0.2)];
        for pair in profile.windows(2) {
            let offset = |(r, y): (f32, f32)| out * r + Vec3::Y * y;
            let (p, q) = (offset(pair[0]), offset(pair[1]));
            m.quad(
                [a + p, b + p, b + q, a + q],
                Vec2::new(len / 65., 1.),
                2,
                WHITE,
            );
        }
        let corner = a + (out - dir) * 8. + Vec3::Y * 9.;
        m.block(corner, Vec3::new(24., 8., 24.), Quat::IDENTITY, BRONZE);
        m.quad(
            [(-12., -12.), (12., -12.), (12., 12.), (-12., 12.)]
                .map(|(x, z)| corner + Vec3::new(x, 4.1, z)),
            Vec2::ONE,
            3,
            WHITE,
        );
    }
    for (cx, cz, sx, sz, layer) in [
        (-99., h * 0.19, 74., 74., 4),
        (w * 0.5, -146., 145., 38., 5),
        (w * 0.5, h + 47., 145., 38., 5),
    ] {
        m.quad(
            [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
                .map(|(x, z)| at(cx + x * sx, cz + z * sz) + Vec3::Y * 0.22),
            Vec2::ONE,
            layer,
            WHITE,
        );
    }
    let chart = |x: f32, z: f32| {
        at(w * 0.30, h + 78.)
            + Quat::from_rotation_y(0.16) * Vec3::new(x, 0.45 + 1.4 * (x / 63.).powi(2), z)
    };
    for i in 0..12 {
        let (x, j) = (-63. + 10.5 * i as f32, -52.5 + 10.5 * i as f32);
        let start = m.vertices.len();
        m.quad(
            [chart(x, -34.), chart(j, -34.), chart(j, 34.), chart(x, 34.)],
            Vec2::new(1. / 12., 1.),
            6,
            WHITE,
        );
        for v in &mut m.vertices[start..] {
            v.uv[0] += i as f32 / 12.;
        }
    }
    for x in [-59., 59.] {
        for z in [-30., 30.] {
            let p = chart(x, z);
            m.cylinder(p, p + Vec3::Y * 4., 3., BRONZE, 7);
        }
    }
    if !m.model(vfs, "lantern", at(-70., h * 0.085), 34.) {
        let p = at(-70., h * 0.085);
        m.cylinder(p, p + Vec3::Y * 5., 12., BRONZE, 7);
        m.cylinder(
            p + Vec3::Y * 5.,
            p + Vec3::Y * 30.,
            7.,
            [0.32, 0.12, 0.025],
            8,
        );
        for x in [-7., 7.] {
            for z in [-7., 7.] {
                let q = p + Vec3::new(x, 0., z);
                m.cylinder(q, q + Vec3::Y * 30., 1.4, BRONZE, 7);
            }
        }
        m.cylinder(p + Vec3::Y * 30., p + Vec3::Y * 34., 11., BRONZE, 7);
        for j in 0..8 {
            let rim = |i| {
                let (z, x) = (TAU * i as f32 / 8.).sin_cos();
                p + Vec3::new(x * 11., 34., z * 11.)
            };
            let apex = p + Vec3::Y * 43.;
            m.quad([rim(j), rim(j + 1), apex, apex], Vec2::ONE, 7, BRONZE);
        }
        m.cylinder(p + Vec3::Y * 42., p + Vec3::Y * 46., 1.4, BRONZE, 7);
    }
    if !m.model(vfs, "armillary", at(-70., h * 0.42), 58.) {
        let p = at(-70., h * 0.42);
        m.cylinder(p, p + Vec3::Y * 9., 16., BRONZE, 7);
        let center = p + Vec3::Y * 34.;
        for i in 0..4 {
            let rot =
                Quat::from_rotation_y(i as f32 * 0.8) * Quat::from_rotation_x(i as f32 * 0.24);
            let ring = |j| {
                let (s, c) = (TAU * j as f32 / 48.).sin_cos();
                center + rot * Vec3::new(s, c, 0.) * (25. - i as f32 * 2.)
            };
            for j in 0..48 {
                m.cylinder(
                    ring(j),
                    ring(j + 1),
                    1.25,
                    BRONZE,
                    if i == 0 { 7 } else { 9 },
                );
            }
        }
        for j in 0..12 {
            for k in 0..24 {
                let sphere = |(lat, lon): (i32, i32)| {
                    let (y, r) = (std::f32::consts::PI * (lat as f32 / 12. - 0.5)).sin_cos();
                    let (z, x) = (TAU * lon as f32 / 24.).sin_cos();
                    center + 7. * Vec3::new(r * x, y, r * z)
                };
                let start = m.vertices.len();
                m.quad(
                    [(j, k), (j, k + 1), (j + 1, k + 1), (j + 1, k)].map(sphere),
                    Vec2::ONE,
                    7,
                    TEAL,
                );
                for v in &mut m.vertices[start..] {
                    v.normal = ((Vec3::from(v.pos) - center) / 7.).into();
                }
            }
        }
    }
    if !m.model(vfs, "books", at(w * 0.79, h + 59.), 45.) {
        for i in 0..3 {
            let c = at(w * 0.79, h + 59.) + Vec3::Y * (4. + i as f32 * 8.);
            let rot = Quat::from_rotation_y(i as f32 * 0.09);
            m.block(c, Vec3::new(43., 6., 29.), rot, CREAM);
            for y in [-3.4, 3.4] {
                m.block(
                    c + Vec3::Y * y,
                    Vec3::new(45., 1.4, 31.),
                    rot,
                    if i == 1 {
                        [0.3, 0.1, 0.12]
                    } else {
                        [0.09, 0.18, 0.18]
                    },
                );
            }
            m.block(c + rot * Vec3::X * 21., Vec3::new(3., 8., 5.), rot, BRONZE);
        }
    }
    if !m.model(vfs, "scrolls", at(w * 0.64, h + 65.), 43.) {
        for i in 0..2 {
            let p = at(w * 0.64, h + 65. - i as f32 * 12.) + Vec3::Y * 5.;
            m.cylinder(p, p + Vec3::X * 42., 5., CREAM, 7);
            for x in [0., 42.] {
                m.cylinder(
                    p + Vec3::X * (x - 1.),
                    p + Vec3::X * (x + 1.),
                    5.6,
                    BRONZE,
                    7,
                );
            }
        }
    }
    if !m.model(vfs, "ruler", chart(4., 12.), 58.) {
        let p = chart(4., 12.) + Vec3::Y * 2.;
        m.block(p, Vec3::new(58., 2., 6.), Quat::IDENTITY, BRONZE);
        for i in 0..28 {
            m.block(
                p + Vec3::new(-27. + 2. * i as f32, 1.05, 1.),
                Vec3::new(0.3, 0.2, 2.),
                Quat::IDENTITY,
                [0.14; 3],
            );
        }
    }
    if !m.model(vfs, "dividers", chart(-14., -16.), 24.) {
        let p = chart(-14., -16.) + Vec3::Y * 2.;
        for z in [-6., 6.] {
            m.cylinder(p, p + Vec3::new(23., 0., z), 1.1, BRONZE, 7);
        }
    }
    if !m.model(vfs, "inkwell", at(w * 0.40, h + 83.), 12.) {
        let p = at(w * 0.40, h + 83.);
        m.cylinder(p, p + Vec3::Y * 9., 6., BRONZE, 7);
        m.cylinder(p + Vec3::Y * 9., p + Vec3::Y * 9.5, 3.5, [0.03; 3], 7);
    }
    if !m.model(vfs, "seal", at(w * 0.40, h + 83.) + Vec3::X * 15., 11.) {
        let p = at(w * 0.40, h + 83.) + Vec3::X * 15.;
        m.cylinder(p, p + Vec3::Y * 2., 5., TEAL, 7);
        m.cylinder(p + Vec3::Y * 2., p + Vec3::Y * 11., 2.8, BRONZE, 7);
    }
    m
}
pub struct TableScene {
    edge_pipeline: wgpu::RenderPipeline,
    edge_indices: wgpu::Buffer,
    edge_count: u32,
    pipeline: wgpu::RenderPipeline,
    textures: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    count: u32,
}
impl TableScene {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        vfs: &VfsRoot,
        map: &LoadedMap,
        heights: &[u16],
        layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let mesh = build(map, heights, vfs);
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("table geometry"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut report = Vec::new();
        let views = [false, true].map(|normal| {
            let mut data = Vec::new();
            for index in 0..(NAMES.len() + mesh.model_images.len()) {
                let name = NAMES.get(index).copied().unwrap_or("model");
                let path = format!(
                    "gfx/table/{name}{}.png",
                    if normal { "_normal" } else { "" }
                );
                let img = if index >= NAMES.len() {
                    if normal {
                        None
                    } else {
                        Some(mesh.model_images[index - NAMES.len()].clone())
                    }
                } else if normal && name == "parchment_chart" {
                    None
                } else {
                    vfs.read_bytes(&path)
                        .ok()
                        .and_then(|b| image::load_from_memory(&b).ok())
                };
                if let Some(ref img) = img {
                    report.push(format!(
                        "{path} OK {}x{} (GPU 512x512, mips=10)",
                        img.width(),
                        img.height()
                    ));
                } else if index < NAMES.len() && !(normal && name == "parchment_chart") {
                    report.push(format!("MISSING {path}"));
                }
                let mut level = img
                    .map(|im| {
                        im.resize_exact(512, 512, image::imageops::FilterType::Triangle)
                            .into_rgba8()
                    })
                    .unwrap_or_else(|| {
                        image::RgbaImage::from_fn(512, 512, |x, y| {
                            image::Rgba(if normal {
                                [128, 128, 255, 255]
                            } else if (x + y) % 128 < 2 {
                                [176, 139, 79, 255]
                            } else {
                                [18, 25, 28, 255]
                            })
                        })
                    });
                loop {
                    data.extend_from_slice(level.as_raw());
                    let d = level.width() / 2;
                    if d == 0 {
                        break;
                    }
                    level = image::imageops::resize(
                        &level,
                        d,
                        d,
                        image::imageops::FilterType::Triangle,
                    );
                }
            }
            device
                .create_texture_with_data(
                    queue,
                    &wgpu::TextureDescriptor {
                        label: Some("table layers"),
                        size: wgpu::Extent3d {
                            width: 512,
                            height: 512,
                            depth_or_array_layers: (NAMES.len() + mesh.model_images.len()) as u32,
                        },
                        mip_level_count: 10,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: if normal {
                            wgpu::TextureFormat::Rgba8Unorm
                        } else {
                            wgpu::TextureFormat::Rgba8UnormSrgb
                        },
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    },
                    wgpu::util::TextureDataOrder::LayerMajor,
                    &data,
                )
                .create_view(&Default::default())
        });
        tracing::info!("Table: {}", report.join(", "));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let array = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        };
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("table textures"),
            entries: &[
                entry(0, array),
                entry(1, array),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let textures = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("table textures"),
            layout: &texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("table"),
            bind_group_layouts: &[Some(layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("table"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/table.wgsl").into()),
        });
        let attributes = wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x2,2=>Float32x3,3=>Uint32,4=>Float32x3,5=>Float32x2];
        let vertices_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("table"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(vertices_layout)],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // Reuse the terrain vertex buffer, including editor height updates.
        // Only cells within the lantern's finite range need a second light pass.
        let step = if map.width > 1024 { 2 } else { 1 };
        let cols = map.width.div_ceil(step) + 1;
        let rows = map.height.div_ceil(step) + 1;
        let lamp_row = (map.height as f32 * 0.085 / step as f32) as u32;
        let radius = 125_u32.div_ceil(step);
        let mut edge = Vec::new();
        for row in lamp_row.saturating_sub(radius)..(lamp_row + radius).min(rows - 1) {
            for col in 0..(cols - 1).min(radius) {
                let a = row * cols + col;
                edge.extend_from_slice(&[a, a + cols, a + 1, a + 1, a + cols, a + cols + 1]);
            }
        }
        let edge_count = edge.len() as u32;
        let edge_indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("lantern terrain cells"),
            contents: bytemuck::cast_slice(&edge),
            usage: wgpu::BufferUsages::INDEX,
        });
        let edge_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<crate::map_gpu::MapVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2],
        };
        let blend = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let edge_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lantern terrain light"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_edge"),
                buffers: &[Some(edge_layout)],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_edge"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: blend,
                        alpha: wgpu::BlendComponent::OVER,
                    }),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Equal),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            edge_pipeline,
            edge_indices,
            edge_count,
            pipeline,
            textures,
            vertices,
            count: mesh.vertices.len() as u32,
        }
    }
    pub fn light_terrain(&self, pass: &mut wgpu::RenderPass<'_>, vertices: &wgpu::Buffer) {
        pass.set_pipeline(&self.edge_pipeline);
        pass.set_bind_group(1, &self.textures, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(self.edge_indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.edge_count, 0, 0..1);
    }
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(1, &self.textures, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.draw(0..self.count, 0..1);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn table_shader_validates() {
        use wgpu::naga::{
            front::wgsl,
            valid::{Capabilities, ValidationFlags, Validator},
        };
        let source = include_str!("shaders/table.wgsl");
        let module = wgsl::parse_str(source).expect("table shader syntax");
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .expect("table shader validation");
    }
}
