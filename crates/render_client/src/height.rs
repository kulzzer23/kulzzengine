//! Единая детерминированная функция визуального профилирования высоты (`visual_height`)
//! для меша террейна, нормалей/raymarch-теней, границ `borders.rs`, воды и пропов `map_props.rs`.
//!
//! Гарантирует отсутствие рассинхрона (летающие/утонувшие деревья, камни, границы) без изменения
//! исходных 16-битных PNG на диске.

/// Масштаб вертикальной высоты для преобразования нормализованной высоты в мировые единицы `Y`.
pub const HEIGHT_SCALE: f32 = 72.0;

/// Уровень единого основания террейновой юбки диорамы по 4 краям карты.
pub const BASE_FLOOR_Y: f32 = -4.0;

/// Визуальная кривая высоты (должна посимвольно совпадать с WGSL-версией в `map.wgsl`/`water.wgsl`).
/// - Ниже/на уровне моря: плавная линейная глубина дна (`h_norm`).
/// - Выше уровня моря: пологие низины + заострённые хребты и пики (`t * 0.72 + t^2.35 * 0.92`).
#[inline]
pub fn visual_height_norm(h_norm: f32, sea_norm: f32) -> f32 {
    if h_norm <= sea_norm {
        return h_norm;
    }
    let span = (1.0 - sea_norm).max(1e-4);
    let t = ((h_norm - sea_norm) / span).clamp(0.0, 1.0);
    let curved = t * 0.72 + t.powf(2.35) * 0.92;
    sea_norm + span * curved
}

/// Уровень моря в мировых координатах `Y`.
#[inline]
pub fn sea_level_y(sea_level: u16) -> f32 {
    (sea_level as f32 / 65535.0) * HEIGHT_SCALE
}

/// Билинейная выборка сырой высоты `0..=65535` (в центре пикселя `(x + 0.5, z + 0.5)`).
#[inline]
pub fn sample_raw_height_bilinear(
    heights: &[u16],
    width: u32,
    height: u32,
    x: f32,
    z: f32,
) -> f32 {
    if width == 0 || height == 0 || heights.is_empty() {
        return 0.0;
    }
    let w = width as usize;
    let h = height as usize;
    let max_x = (width - 1) as f32;
    let max_z = (height - 1) as f32;
    let cx = (x - 0.5).clamp(0.0, max_x);
    let cz = (z - 0.5).clamp(0.0, max_z);

    let x0 = cx.floor() as usize;
    let z0 = cz.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let z1 = (z0 + 1).min(h - 1);
    let fx = cx - x0 as f32;
    let fz = cz - z0 as f32;

    let h00 = heights[z0 * w + x0] as f32;
    let h10 = heights[z0 * w + x1] as f32;
    let h01 = heights[z1 * w + x0] as f32;
    let h11 = heights[z1 * w + x1] as f32;

    let hx0 = h00 + (h10 - h00) * fx;
    let hx1 = h01 + (h11 - h01) * fx;
    hx0 + (hx1 - hx0) * fz
}

/// Мировая высота `Y` в точке `(x, z)` с применением `visual_height_norm`.
#[inline]
pub fn sample_visual_height_y(
    heights: &[u16],
    width: u32,
    height: u32,
    sea_level: u16,
    x: f32,
    z: f32,
) -> f32 {
    let raw = sample_raw_height_bilinear(heights, width, height, x, z);
    let h_norm = raw / 65535.0;
    let sea_norm = sea_level as f32 / 65535.0;
    visual_height_norm(h_norm, sea_norm) * HEIGHT_SCALE
}

/// Аналитическая нормаль поверхности в мировых координатах `(x, z)` (единый шаг `1.0`).
#[inline]
pub fn sample_world_normal(
    heights: &[u16],
    width: u32,
    height: u32,
    sea_level: u16,
    x: f32,
    z: f32,
    step: f32,
) -> glam::Vec3 {
    let hl = sample_visual_height_y(heights, width, height, sea_level, x - step, z);
    let hr = sample_visual_height_y(heights, width, height, sea_level, x + step, z);
    let hu = sample_visual_height_y(heights, width, height, sea_level, x, z - step);
    let hd = sample_visual_height_y(heights, width, height, sea_level, x, z + step);
    glam::Vec3::new(hl - hr, step * 2.0, hu - hd).normalize()
}
