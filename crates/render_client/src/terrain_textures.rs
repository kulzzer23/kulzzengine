//! Загрузчик массива PBR-lite текстур биомов (`texture_2d_array`, `layers = 5`) из `VfsRoot`
//! и структура параметров стиля рендера (`RenderStyleParams`).

use bytemuck::{Pod, Zeroable};
use vfs_parser::{VfsRoot, decode_png_bytes};

/// Фиксированный порядок слоёв в `albedo_height_array` и `normal_array`.
pub const BIOME_LAYER_NAMES: [&str; 5] = ["0_plains", "1_swamp", "2_hills", "3_rock", "4_shore"];

/// Цвета 4×4 fallback-слоёв на случай отсутствия файлов в `game/gfx/terrain/`.
const FALLBACK_ALBEDO: [[u8; 4]; 5] = [
    [102, 122, 72, 128],  // 0_plains
    [56, 68, 46, 110],    // 1_swamp
    [118, 110, 80, 140],  // 2_hills
    [106, 104, 100, 160], // 3_rock
    [172, 158, 120, 120], // 4_shore
];

/// Параметры освещения, материалов, дымки, дня/ночи, воды и перехода 3D ↔ бумажная карта.
/// Выровнено по 16 байтам (80 байт = `5 * vec4`); первые 64 байта совместимы со всеми шейдерами.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct RenderStyleParams {
    pub sun_azimuth: f32,
    pub sun_elevation: f32,
    pub sun_intensity: f32,
    pub political_opacity: f32,
    pub relief_contrast: f32,
    pub ao_strength: f32,
    /// Нормализованная дымка (`0.00..=1.00`, внутри шейдера умножается на `0.0014`).
    pub fog_strength: f32,
    pub paper_map_start_dist: f32,
    pub paper_map_full_dist: f32,
    /// `-1.0` = авто по расстоянию камеры, `0.0` = 3D-рельеф, `1.0` = бумажная карта.
    pub paper_map_blend_override: f32,
    /// `0.0` = Ландшафт, `1.0` = Смешанный (пограничная политика), `2.0` = Политика.
    pub map_mode: f32,
    /// `1.0`, если swapchain-формат уже `sRGB` (не кодировать повторно), иначе `0.0`.
    pub is_srgb_surface: f32,
    /// `0.0` = день, `1.0` = глубокая лунная ночь.
    pub night_factor: f32,
    /// `0.0` = нейтрально, `1.0` = золотой/багровый рассвет или закат.
    pub twilight_factor: f32,
    /// Сила волн / амплитуда нормали (`0.0..=1.5`).
    pub water_wave_strength: f32,
    /// Масштаб ряби (`0.4..=2.5`).
    pub water_ripple_scale: f32,
    /// Интенсивность тонкой береговой пены (`0.0..=1.5`).
    pub water_foam_strength: f32,
    /// Прозрачность/плотность мелководья у самого берега (`0.0..=1.0`).
    pub water_shallow_alpha: f32,
    /// Сила широкого и острого блика воды (`0.0..=1.5`).
    pub water_specular_strength: f32,
    /// Интенсивность подводной каустики и просвета гребней SSS (`0.0..=1.5`).
    pub water_caustics_sss: f32,
}

impl Default for RenderStyleParams {
    fn default() -> Self {
        let mut s = Self {
            sun_azimuth: 54.0_f32.to_radians(),
            sun_elevation: 22.0_f32.to_radians(),
            sun_intensity: 1.65,
            political_opacity: 0.52,
            relief_contrast: 1.35,
            ao_strength: 0.68,
            fog_strength: 0.22,
            paper_map_start_dist: 760.0,
            paper_map_full_dist: 1380.0,
            paper_map_blend_override: -1.0,
            map_mode: 1.0,
            is_srgb_surface: 0.0,
            night_factor: 0.0,
            twilight_factor: 0.0,
            water_wave_strength: 0.10,
            water_ripple_scale: 1.40,
            water_foam_strength: 0.90,
            water_shallow_alpha: 0.56,
            water_specular_strength: 0.85,
            water_caustics_sss: 0.30,
        };
        s.apply_time_of_day(10.5);
        s
    }
}

impl RenderStyleParams {
    /// Вычисляет направление солнца/луны, `night_factor` и `twilight_factor` из часов `0..24`.
    pub fn apply_time_of_day(&mut self, hours: f32) {
        let h = hours.rem_euclid(24.0);
        // Солнечная дуга: рассвет 6:00, полдень 12:30, закат 19:00.
        let phase = (h - 12.5) * std::f32::consts::TAU / 24.0;
        let raw_sin = phase.cos() + 0.13;

        // Плавный коэффициент ночи: 0 (день) → 1 (глубокая ночь).
        let night = 1.0 - smoothstep_f32(-0.18, 0.26, raw_sin);
        // Коэффициент рассвета/заката: широкий золотой/багровый пик у горизонта (6:00 и 19:00).
        let twilight = (1.0 - ((raw_sin - 0.08).abs() / 0.34)).clamp(0.0, 1.0);
        self.night_factor = night;
        self.twilight_factor = twilight * (1.0 - night * 0.45);

        self.sun_azimuth = (25.0 + (h - 6.0) * 15.0).to_radians();
        let sun_height = 8.0 + 38.0 * raw_sin.max(0.0);
        let moon_height = 8.0 + 21.0 * (-raw_sin).max(0.0);
        self.sun_elevation = (sun_height + (moon_height - sun_height) * night).to_radians();
    }

    pub fn with_surface_srgb(mut self, is_srgb: bool) -> Self {
        self.is_srgb_surface = if is_srgb { 1.0 } else { 0.0 };
        self
    }

    #[cfg(feature = "editor")]
    pub fn to_look_dev(
        self,
        show_forests: bool,
        show_rocks: bool,
        show_markers: bool,
        day_night_enabled: bool,
        time_of_day_hours: f32,
    ) -> editor_ui::LookDevParams {
        editor_ui::LookDevParams {
            sun_azimuth_deg: self.sun_azimuth.to_degrees(),
            sun_elevation_deg: self.sun_elevation.to_degrees(),
            sun_intensity: self.sun_intensity,
            political_opacity: self.political_opacity,
            relief_contrast: self.relief_contrast,
            ao_strength: self.ao_strength,
            fog_strength: self.fog_strength,
            paper_mode_override: self.paper_map_blend_override,
            map_mode: self.map_mode.round().clamp(0.0, 2.0) as u8,
            show_forests,
            show_rocks,
            show_markers,
            day_night_enabled,
            time_of_day_hours,
            water_wave_strength: self.water_wave_strength,
            water_ripple_scale: self.water_ripple_scale,
            water_foam_strength: self.water_foam_strength,
            water_shallow_alpha: self.water_shallow_alpha,
            water_specular_strength: self.water_specular_strength,
            water_caustics_sss: self.water_caustics_sss,
        }
    }

    #[cfg(feature = "editor")]
    pub fn apply_look_dev(&mut self, ld: editor_ui::LookDevParams) {
        self.sun_azimuth = ld.sun_azimuth_deg.clamp(0.0, 360.0).to_radians();
        self.sun_elevation = ld.sun_elevation_deg.clamp(8.0, 78.0).to_radians();
        self.sun_intensity = ld.sun_intensity.clamp(0.4, 3.2);
        self.political_opacity = ld.political_opacity.clamp(0.0, 1.0);
        self.relief_contrast = ld.relief_contrast.clamp(0.2, 2.8);
        self.ao_strength = ld.ao_strength.clamp(0.0, 1.2);
        self.fog_strength = ld.fog_strength.clamp(0.0, 1.0);
        self.paper_map_blend_override = ld.paper_mode_override;
        self.map_mode = (ld.map_mode.min(2)) as f32;
        self.water_wave_strength = ld.water_wave_strength.clamp(0.0, 1.5);
        self.water_ripple_scale = ld.water_ripple_scale.clamp(0.4, 2.5);
        self.water_foam_strength = ld.water_foam_strength.clamp(0.0, 1.5);
        self.water_shallow_alpha = ld.water_shallow_alpha.clamp(0.0, 1.0);
        self.water_specular_strength = ld.water_specular_strength.clamp(0.0, 1.5);
        self.water_caustics_sss = ld.water_caustics_sss.clamp(0.0, 1.5);
    }
}

#[inline]
fn smoothstep_f32(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// CPU-представление массива 5 текстур биомов (пригодно для юнит-тестов без GPU).
#[derive(Clone, Debug)]
pub struct LoadedBiomeTextureArrays {
    pub width: u32,
    pub height: u32,
    pub albedo_layers: Vec<Vec<u8>>,
    pub normal_layers: Vec<Vec<u8>>,
    pub used_fallback: bool,
}

impl LoadedBiomeTextureArrays {
    /// Загружает 5 пар текстур биомов из `gfx/terrain/` через `VfsRoot`.
    /// При отсутствии файла или несовпадении размеров возвращает безопасный 4×4 fallback.
    pub fn load_from_vfs(vfs: &VfsRoot) -> Self {
        let mut albedo_layers = Vec::with_capacity(BIOME_LAYER_NAMES.len());
        let mut normal_layers = Vec::with_capacity(BIOME_LAYER_NAMES.len());
        let mut target_size: Option<(u32, u32)> = None;

        for name in BIOME_LAYER_NAMES {
            let albedo_rel = format!("gfx/terrain/{name}_albedo.png");
            let normal_rel = format!("gfx/terrain/{name}_normal.png");

            let (Ok(ab), Ok(nb)) = (vfs.read_bytes(&albedo_rel), vfs.read_bytes(&normal_rel))
            else {
                return Self::fallback_4x4();
            };
            let (Ok(a_img), Ok(n_img)) = (decode_png_bytes(&ab), decode_png_bytes(&nb)) else {
                return Self::fallback_4x4();
            };

            let a_rgba = a_img.to_rgba8();
            let n_rgba = n_img.to_rgba8();
            let a_dim = a_rgba.dimensions();
            let n_dim = n_rgba.dimensions();
            if a_dim != n_dim || a_dim.0 == 0 || a_dim.1 == 0 {
                return Self::fallback_4x4();
            }
            match target_size {
                None => target_size = Some(a_dim),
                Some(sz) if sz != a_dim => return Self::fallback_4x4(),
                Some(_) => {}
            }

            albedo_layers.push(a_rgba.into_raw());
            normal_layers.push(n_rgba.into_raw());
        }

        let (width, height) = target_size.unwrap_or((4, 4));
        Self {
            width,
            height,
            albedo_layers,
            normal_layers,
            used_fallback: false,
        }
    }

    /// Встроенный безопасный 4×4 fallback на 5 слоёв без обращений к диску.
    pub fn fallback_4x4() -> Self {
        let size = 4usize * 4usize;
        let mut albedo_layers = Vec::with_capacity(5);
        let mut normal_layers = Vec::with_capacity(5);
        for rgba in FALLBACK_ALBEDO {
            albedo_layers.push(rgba.repeat(size));
            normal_layers.push([128u8, 128, 255, 255].repeat(size));
        }
        Self {
            width: 4,
            height: 4,
            albedo_layers,
            normal_layers,
            used_fallback: true,
        }
    }
}

/// GPU-обёртка над двумя `texture_2d_array` (`layers = 5`) и сэмплером `Repeat + Linear`.
pub struct TerrainTexturesGpu {
    pub albedo_view: wgpu::TextureView,
    pub normal_view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub used_fallback: bool,
}

impl TerrainTexturesGpu {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, vfs: &VfsRoot) -> Self {
        let cpu = LoadedBiomeTextureArrays::load_from_vfs(vfs);
        Self::from_cpu(device, queue, &cpu)
    }

    pub fn from_cpu(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cpu: &LoadedBiomeTextureArrays,
    ) -> Self {
        let albedo_tex = upload_rgba_array_texture(
            device,
            queue,
            "biome_albedo_height_array",
            cpu.width,
            cpu.height,
            &cpu.albedo_layers,
        );
        let normal_tex = upload_rgba_array_texture(
            device,
            queue,
            "biome_normal_array",
            cpu.width,
            cpu.height,
            &cpu.normal_layers,
        );

        let desc = wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            array_layer_count: Some(BIOME_LAYER_NAMES.len() as u32),
            ..Default::default()
        };
        let albedo_view = albedo_tex.create_view(&desc);
        let normal_view = normal_tex.create_view(&desc);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("biome_array_sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        Self {
            albedo_view,
            normal_view,
            sampler,
            used_fallback: cpu.used_fallback,
        }
    }
}

fn upload_rgba_array_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    width: u32,
    height: u32,
    layers: &[Vec<u8>],
) -> wgpu::Texture {
    let layer_count = layers.len().max(1) as u32;
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layer_count,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        // Храним в Rgba8Unorm, чтобы альфа-канал высоты оставался строго линейным.
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    for (layer_idx, data) in layers.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer_idx as u32,
                },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }

    tex
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use vfs_parser::DiagnosticReport;

    #[test]
    fn render_style_params_aligned_to_16_bytes() {
        assert_eq!(std::mem::size_of::<RenderStyleParams>(), 80);
        assert_eq!(std::mem::size_of::<RenderStyleParams>() % 16, 0);
        assert!(std::mem::align_of::<RenderStyleParams>() >= 4);
    }

    #[test]
    fn lighting_is_continuous_across_a_full_day() {
        let mut style = RenderStyleParams::default();
        style.apply_time_of_day(0.0);
        for minute in 1..=1440 {
            let prev = style;
            style.apply_time_of_day(minute as f32 / 60.0);
            let turn = style.sun_azimuth - prev.sun_azimuth;
            assert!(turn.sin().atan2(turn.cos()).abs() < 0.01);
            assert!((style.sun_elevation - prev.sun_elevation).abs() < 0.01);
            assert!((style.night_factor - prev.night_factor).abs() < 0.025);
            assert!((style.twilight_factor - prev.twilight_factor).abs() < 0.025);
        }
    }

    #[test]
    fn time_of_day_drives_night_and_twilight_factors() {
        let mut s = RenderStyleParams::default();
        s.apply_time_of_day(12.5);
        assert!(s.night_factor < 0.05, "noon must be bright day");
        s.apply_time_of_day(19.0);
        assert!(s.twilight_factor > 0.25, "sunset must trigger twilight");
        s.apply_time_of_day(0.5);
        assert!(s.night_factor > 0.90, "midnight must be night");
    }

    #[test]
    fn fallback_4x4_has_five_valid_layers() {
        let fb = LoadedBiomeTextureArrays::fallback_4x4();
        assert!(fb.used_fallback);
        assert_eq!(fb.width, 4);
        assert_eq!(fb.height, 4);
        assert_eq!(fb.albedo_layers.len(), 5);
        assert_eq!(fb.normal_layers.len(), 5);
        for l in &fb.albedo_layers {
            assert_eq!(l.len(), 4 * 4 * 4);
        }
        for l in &fb.normal_layers {
            assert_eq!(l.len(), 4 * 4 * 4);
        }
    }

    #[test]
    fn loads_workspace_terrain_textures_and_checks_seamless_tiling() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut report = DiagnosticReport::new();
        let vfs = VfsRoot::from_project_dir(&root, &[], &mut report)
            .expect("workspace project.toml should mount");
        let arrays = LoadedBiomeTextureArrays::load_from_vfs(&vfs);
        assert!(
            !arrays.used_fallback,
            "expected real 256x256 textures in game/gfx/terrain/"
        );
        assert_eq!(arrays.width, 256);
        assert_eq!(arrays.height, 256);
        assert_eq!(arrays.albedo_layers.len(), 5);
        assert_eq!(arrays.normal_layers.len(), 5);

        // Проверяем плавность стыка левого/правого и верхнего/нижнего краёв.
        let w = arrays.width as usize;
        let h = arrays.height as usize;
        for layer in &arrays.albedo_layers {
            let mut max_lr = 0i32;
            for y in 0..h {
                let l = layer[(y * w) * 4 + 3] as i32;
                let r = layer[(y * w + (w - 1)) * 4 + 3] as i32;
                max_lr = max_lr.max((l - r).abs());
            }
            let mut max_tb = 0i32;
            for x in 0..w {
                let t = layer[x * 4 + 3] as i32;
                let b = layer[((h - 1) * w + x) * 4 + 3] as i32;
                max_tb = max_tb.max((t - b).abs());
            }
            assert!(max_lr < 80, "horizontal seam too large: {max_lr}");
            assert!(max_tb < 80, "vertical seam too large: {max_tb}");
        }
    }
}
