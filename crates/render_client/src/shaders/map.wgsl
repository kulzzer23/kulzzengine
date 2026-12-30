struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>, // xyz = eye, w = distance
    hovered_id: u32,
    selected_id: u32,
    map_width: u32,
    map_height: u32,
    sea_level: u32,
    height_scale: f32,
    elapsed_secs: f32,
    _pad: u32,
};

struct RenderStyleParams {
    sun_azimuth: f32,
    sun_elevation: f32,
    sun_intensity: f32,
    political_opacity: f32,
    relief_contrast: f32,
    ao_strength: f32,
    fog_strength: f32,
    paper_map_start_dist: f32,
    paper_map_full_dist: f32,
    paper_map_blend_override: f32,
    map_mode: f32, // 0 = landscape, 1 = mixed (border tint), 2 = political
    is_srgb_surface: f32,
    night_factor: f32,
    twilight_factor: f32,
    _pad0: f32,
    _pad1: f32,
};

struct ProvinceData {
    color: vec4<f32>,
    // x = owner_id, y = is_sea (0/1), z = terrain_code, w = 0
    info: vec4<u32>,
};

@group(0) @binding(0)
var<uniform> u_cam: CameraUniform;

@group(0) @binding(1)
var t_provinces: texture_2d<u32>;

@group(0) @binding(2)
var<storage, read> b_provinces: array<ProvinceData>;

@group(0) @binding(3)
var t_height: texture_2d<u32>;

@group(0) @binding(4)
var<uniform> u_style: RenderStyleParams;

@group(0) @binding(5)
var t_biome_albedo: texture_2d_array<f32>;

@group(0) @binding(6)
var t_biome_normal: texture_2d_array<f32>;

@group(0) @binding(7)
var s_biome: sampler;

@group(0) @binding(8)
var t_border_dist: texture_2d<f32>;

@group(0) @binding(9)
var t_biomes: texture_2d<u32>;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) screen_uv: vec2<f32>,
};

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow(max((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(0.0)), vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn split_tone(c: vec3<f32>) -> vec3<f32> {
    let lum = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let shadow_tint = vec3<f32>(0.89, 0.96, 1.08);
    let highlight_tint = vec3<f32>(1.07, 1.01, 0.91);
    return c * mix(shadow_tint, highlight_tint, smoothstep(0.18, 0.78, lum));
}

fn film_grain(screen_pos: vec2<f32>, t: f32) -> f32 {
    let h = fract(sin(dot(screen_pos + fract(t * 0.13) * 100.0, vec2<f32>(12.9898, 78.233))) * 43758.5453);
    return (h - 0.5) * 0.011;
}

// ACES + S-curve + saturation + Hollywood split-toning + vignette + anti-banding grain.
fn finalize_color(linear_col: vec3<f32>, screen_uv: vec2<f32>, frag_xy: vec2<f32>) -> vec3<f32> {
    var mapped = aces_filmic(max(linear_col, vec3<f32>(0.0)) * 1.12);
    let scurve = mapped * mapped * (vec3<f32>(3.0) - 2.0 * mapped);
    mapped = mix(mapped, scurve, 0.24);
    let lum = dot(mapped, vec3<f32>(0.2126, 0.7152, 0.0722));
    mapped = clamp(mix(vec3<f32>(lum), mapped, 1.18), vec3<f32>(0.0), vec3<f32>(1.0));
    mapped = split_tone(mapped);

    let vig = 1.0 - pow(length(screen_uv - vec2<f32>(0.5)) * 1.15, 2.2) * 0.24;
    mapped *= clamp(vig, 0.66, 1.0);
    mapped = clamp(mapped + vec3<f32>(film_grain(frag_xy, u_cam.elapsed_secs)), vec3<f32>(0.0), vec3<f32>(1.0));

    if (u_style.is_srgb_surface < 0.5) {
        return linear_to_srgb(mapped);
    }
    return mapped;
}

fn sun_direction() -> vec3<f32> {
    let ce = cos(u_style.sun_elevation);
    let se = sin(u_style.sun_elevation);
    return normalize(vec3<f32>(cos(u_style.sun_azimuth) * ce, se, sin(u_style.sun_azimuth) * ce));
}

fn compute_paper_blend() -> f32 {
    if (u_style.paper_map_blend_override >= 0.0) {
        return clamp(u_style.paper_map_blend_override, 0.0, 1.0);
    }
    return smoothstep(
        u_style.paper_map_start_dist,
        max(u_style.paper_map_full_dist, u_style.paper_map_start_dist + 1.0),
        u_cam.camera_pos.w
    );
}

// Медленные мягкие тени от облаков (синхронно с water.wgsl и props.wgsl).
fn cloud_shadow(p: vec2<f32>, t: f32) -> f32 {
    let q = p * 0.0055 + vec2<f32>(t * 0.022, t * 0.011);
    let c1 = sin(q.x * 1.3 + cos(q.y * 1.1) * 1.2) * cos(q.y * 1.4 - sin(q.x * 0.9) * 0.8);
    let c2 = sin(q.x * 2.7 - q.y * 1.9 + t * 0.015) * 0.5;
    let density = smoothstep(0.22, 0.92, c1 + c2);
    return mix(1.0, 0.68, density);
}

// Должно совпадать с height.rs::visual_height_norm.
fn visual_height_norm(h_norm: f32, sea_norm: f32) -> f32 {
    if (h_norm <= sea_norm) {
        return h_norm;
    }
    let span = max(1.0 - sea_norm, 0.0001);
    let t = clamp((h_norm - sea_norm) / span, 0.0, 1.0);
    let curved = t * 0.65 + pow(t, 2.25) * 1.15;
    return sea_norm + span * curved;
}

fn sample_height_raw_bilinear(uv: vec2<f32>) -> f32 {
    let wf = f32(u_cam.map_width);
    let hf = f32(u_cam.map_height);
    let max_x = i32(u_cam.map_width) - 1;
    let max_y = i32(u_cam.map_height) - 1;
    let fx = clamp(uv.x * wf - 0.5, 0.0, f32(max_x));
    let fy = clamp(uv.y * hf - 0.5, 0.0, f32(max_y));
    let x0 = i32(floor(fx));
    let y0 = i32(floor(fy));
    let x1 = min(x0 + 1, max_x);
    let y1 = min(y0 + 1, max_y);
    let tx = fx - floor(fx);
    let ty = fy - floor(fy);
    let h00 = f32(textureLoad(t_height, vec2<i32>(x0, y0), 0).r);
    let h10 = f32(textureLoad(t_height, vec2<i32>(x1, y0), 0).r);
    let h01 = f32(textureLoad(t_height, vec2<i32>(x0, y1), 0).r);
    let h11 = f32(textureLoad(t_height, vec2<i32>(x1, y1), 0).r);
    return mix(mix(h00, h10, tx), mix(h01, h11, tx), ty);
}

fn sample_visual_world_y(uv: vec2<f32>) -> f32 {
    let h_norm = sample_height_raw_bilinear(uv) / 65535.0;
    let sea_norm = f32(u_cam.sea_level) / 65535.0;
    return visual_height_norm(h_norm, sea_norm) * u_cam.height_scale;
}

fn sample_border_band_bilinear(uv: vec2<f32>) -> f32 {
    let dims = textureDimensions(t_border_dist);
    let wf = f32(dims.x);
    let hf = f32(dims.y);
    let max_x = i32(dims.x) - 1;
    let max_y = i32(dims.y) - 1;
    let fx = clamp(uv.x * wf - 0.5, 0.0, f32(max_x));
    let fy = clamp(uv.y * hf - 0.5, 0.0, f32(max_y));
    let x0 = i32(floor(fx));
    let y0 = i32(floor(fy));
    let x1 = min(x0 + 1, max_x);
    let y1 = min(y0 + 1, max_y);
    let tx = fx - floor(fx);
    let ty = fy - floor(fy);
    let b00 = textureLoad(t_border_dist, vec2<i32>(x0, y0), 0).r;
    let b10 = textureLoad(t_border_dist, vec2<i32>(x1, y0), 0).r;
    let b01 = textureLoad(t_border_dist, vec2<i32>(x0, y1), 0).r;
    let b11 = textureLoad(t_border_dist, vec2<i32>(x1, y1), 0).r;
    return mix(mix(b00, b10, tx), mix(b01, b11, tx), ty);
}

// Гладкое 5×5 гауссово покрытие провинции (убирает пиксельные ступеньки при выделении вблизи!).
fn sample_province_coverage(uv: vec2<f32>, target_id: u32) -> f32 {
    if (target_id == 0xffffffffu) {
        return 0.0;
    }
    let wf = f32(u_cam.map_width);
    let hf = f32(u_cam.map_height);
    let max_x = i32(u_cam.map_width) - 1;
    let max_y = i32(u_cam.map_height) - 1;
    let cx = i32(floor(uv.x * wf));
    let cy = i32(floor(uv.y * hf));
    let fx = uv.x * wf - floor(uv.x * wf) - 0.5;
    let fy = uv.y * hf - floor(uv.y * hf) - 0.5;

    var sum = 0.0;
    var wsum = 0.0;
    for (var dy = -2; dy <= 2; dy = dy + 1) {
        for (var dx = -2; dx <= 2; dx = dx + 1) {
            let ddx = f32(dx) - fx;
            let ddy = f32(dy) - fy;
            let w = exp(-(ddx * ddx + ddy * ddy) * 0.42);
            let sx = clamp(cx + dx, 0, max_x);
            let sy = clamp(cy + dy, 0, max_y);
            let hit = select(0.0, 1.0, textureLoad(t_provinces, vec2<i32>(sx, sy), 0).r == target_id);
            sum += hit * w;
            wsum += w;
        }
    }
    return sum / max(wsum, 0.0001);
}

// Сглаженный билинейный политический цвет между соседними провинциями (убирает лесенку заливки).
fn sample_smooth_political_color(uv: vec2<f32>, fallback_lin: vec3<f32>) -> vec3<f32> {
    let wf = f32(u_cam.map_width);
    let hf = f32(u_cam.map_height);
    let max_x = i32(u_cam.map_width) - 1;
    let max_y = i32(u_cam.map_height) - 1;
    let fx = clamp(uv.x * wf - 0.5, 0.0, f32(max_x));
    let fy = clamp(uv.y * hf - 0.5, 0.0, f32(max_y));
    let x0 = i32(floor(fx));
    let y0 = i32(floor(fy));
    let x1 = min(x0 + 1, max_x);
    let y1 = min(y0 + 1, max_y);
    let tx = fx - floor(fx);
    let ty = fy - floor(fy);

    let d00 = b_provinces[textureLoad(t_provinces, vec2<i32>(x0, y0), 0).r];
    let d10 = b_provinces[textureLoad(t_provinces, vec2<i32>(x1, y0), 0).r];
    let d01 = b_provinces[textureLoad(t_provinces, vec2<i32>(x0, y1), 0).r];
    let d11 = b_provinces[textureLoad(t_provinces, vec2<i32>(x1, y1), 0).r];

    let w00 = select(0.0, (1.0 - tx) * (1.0 - ty), d00.info.y == 0u);
    let w10 = select(0.0, tx * (1.0 - ty), d10.info.y == 0u);
    let w01 = select(0.0, (1.0 - tx) * ty, d01.info.y == 0u);
    let w11 = select(0.0, tx * ty, d11.info.y == 0u);
    let wsum = w00 + w10 + w01 + w11;
    if (wsum < 0.001) {
        return fallback_lin;
    }
    return (srgb_to_linear(d00.color.rgb) * w00
        + srgb_to_linear(d10.color.rgb) * w10
        + srgb_to_linear(d01.color.rgb) * w01
        + srgb_to_linear(d11.color.rgb) * w11)
        / wsum;
}

fn hash_u32(x: u32, y: u32, salt: u32) -> f32 {
    var h = x * 374761393u + y * 668265263u + salt * 2147483647u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h & 0x00ffffffu) / 16777215.0;
}

fn vnoise2(p: vec2<f32>, salt: u32) -> f32 {
    let i = floor(p);
    let f = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), p - i);
    let ix = u32(i32(i.x));
    let iy = u32(i32(i.y));
    let n00 = hash_u32(ix, iy, salt);
    let n10 = hash_u32(ix + 1u, iy, salt);
    let n01 = hash_u32(ix, iy + 1u, salt);
    let n11 = hash_u32(ix + 1u, iy + 1u, salt);
    return mix(mix(n00, n10, f.x), mix(n01, n11, f.x), f.y);
}

// Синхронизировано с map_props.rs::grove_density для покраски «подлеска» под рощами.
fn grove_density_wgsl(xz: vec2<f32>) -> f32 {
    let n1 = vnoise2(xz * 0.016 + vec2<f32>(3.1, -2.4), 0xF0F1u);
    let n2 = vnoise2(xz * 0.042 + vec2<f32>(-7.3, 4.9), 0xC1C2u);
    return clamp(n1 * 0.72 + n2 * 0.28, 0.0, 1.0);
}

// 4-tap (2×2) билинейные веса пиксельных биомов с лёгким noise warp (без ступенек!).
// Возвращает (w_plains, w_hills, w_mountains, w_swamp).
fn sample_biome_weights_bilinear(uv: vec2<f32>, world_xz: vec2<f32>, fallback_code: u32) -> vec4<f32> {
    let wf = f32(u_cam.map_width);
    let hf = f32(u_cam.map_height);
    let max_x = i32(u_cam.map_width) - 1;
    let max_y = i32(u_cam.map_height) - 1;

    // Органическое искривление края покраски на ~1.1 px.
    let warp_x = (vnoise2(world_xz * 0.22, 0xB101u) - 0.5) * 2.2;
    let warp_y = (vnoise2(world_xz * 0.22 + vec2<f32>(11.7, -5.3), 0xB202u) - 0.5) * 2.2;
    let fx = clamp(uv.x * wf - 0.5 + warp_x, 0.0, f32(max_x));
    let fy = clamp(uv.y * hf - 0.5 + warp_y, 0.0, f32(max_y));
    let x0 = i32(floor(fx));
    let y0 = i32(floor(fy));
    let x1 = min(x0 + 1, max_x);
    let y1 = min(y0 + 1, max_y);
    let tx = fx - floor(fx);
    let ty = fy - floor(fy);

    let b00 = textureLoad(t_biomes, vec2<i32>(x0, y0), 0).r;
    let b10 = textureLoad(t_biomes, vec2<i32>(x1, y0), 0).r;
    let b01 = textureLoad(t_biomes, vec2<i32>(x0, y1), 0).r;
    let b11 = textureLoad(t_biomes, vec2<i32>(x1, y1), 0).r;

    var weights = vec4<f32>(0.0);
    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;

    if (b00 == 1u) { weights.x += w00; } else if (b00 == 2u) { weights.y += w00; } else if (b00 == 3u) { weights.z += w00; } else if (b00 == 4u) { weights.w += w00; }
    if (b10 == 1u) { weights.x += w10; } else if (b10 == 2u) { weights.y += w10; } else if (b10 == 3u) { weights.z += w10; } else if (b10 == 4u) { weights.w += w10; }
    if (b01 == 1u) { weights.x += w01; } else if (b01 == 2u) { weights.y += w01; } else if (b01 == 3u) { weights.z += w01; } else if (b01 == 4u) { weights.w += w01; }
    if (b11 == 1u) { weights.x += w11; } else if (b11 == 2u) { weights.y += w11; } else if (b11 == 3u) { weights.z += w11; } else if (b11 == 4u) { weights.w += w11; }

    let total = weights.x + weights.y + weights.z + weights.w;
    if (total < 0.001) {
        if (fallback_code == 2u) { return vec4<f32>(0.0, 1.0, 0.0, 0.0); }
        if (fallback_code == 3u) { return vec4<f32>(0.0, 0.0, 1.0, 0.0); }
        if (fallback_code == 4u) { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
        return vec4<f32>(1.0, 0.0, 0.0, 0.0);
    }
    return weights / total;
}

fn sample_world_normal_and_ao(uv: vec2<f32>, hc_world_y: f32) -> vec4<f32> {
    let inv_w = 1.0 / max(f32(u_cam.map_width), 1.0);
    let inv_h = 1.0 / max(f32(u_cam.map_height), 1.0);
    let step = 1.5;

    let hl = sample_visual_world_y(uv + vec2<f32>(-step * inv_w, 0.0));
    let hr = sample_visual_world_y(uv + vec2<f32>(step * inv_w, 0.0));
    let hu = sample_visual_world_y(uv + vec2<f32>(0.0, -step * inv_h));
    let hd = sample_visual_world_y(uv + vec2<f32>(0.0, step * inv_h));
    let n = normalize(vec3<f32>(hl - hr, step * 2.0, hu - hd));

    let avg_nb = (hl + hr + hu + hd) * 0.25;
    let curv = clamp((hc_world_y - avg_nb) / 0.85, -1.4, 1.4);
    let ao_local = 1.0 + curv * 0.62 * u_style.ao_strength;

    let wl = sample_visual_world_y(uv + vec2<f32>(-6.0 * inv_w, 0.0));
    let wr = sample_visual_world_y(uv + vec2<f32>(6.0 * inv_w, 0.0));
    let wu = sample_visual_world_y(uv + vec2<f32>(0.0, -6.0 * inv_h));
    let wd = sample_visual_world_y(uv + vec2<f32>(0.0, 6.0 * inv_h));
    let wide_curv = clamp((hc_world_y - (wl + wr + wu + wd) * 0.25) / 5.5, -1.0, 1.0);
    let ao_wide = 1.0 + wide_curv * 0.48 * u_style.ao_strength;

    return vec4<f32>(n, clamp(ao_local * ao_wide, 0.22, 1.24));
}

fn compute_terrain_shadow(uv: vec2<f32>, origin_y: f32, sun_dir: vec3<f32>) -> f32 {
    let inv_w = 1.0 / max(f32(u_cam.map_width), 1.0);
    let inv_h = 1.0 / max(f32(u_cam.map_height), 1.0);
    let dir_xz = sun_dir.xz;
    let dir_len = length(dir_xz);
    if (dir_len < 0.001 || sun_dir.y <= 0.02) {
        return 0.20;
    }
    let ray_xz = dir_xz / dir_len;
    let slope_y = sun_dir.y / dir_len;
    let dists = array<f32, 14>(
        2.0, 4.5, 7.5, 11.5, 16.5, 22.5, 30.0, 38.5, 48.0, 59.0, 71.0, 84.0, 98.0, 114.0
    );
    var shadow_occ = 0.0;
    for (var i = 0u; i < 14u; i = i + 1u) {
        let d = dists[i];
        let suv = uv + vec2<f32>(ray_xz.x * d * inv_w, ray_xz.y * d * inv_h);
        if (suv.x < 0.0 || suv.x > 1.0 || suv.y < 0.0 || suv.y > 1.0) {
            break;
        }
        let sample_y = sample_visual_world_y(suv);
        let ray_y = origin_y + d * slope_y;
        let diff = sample_y - ray_y;
        if (diff > 0.0) {
            let penumbra = diff / (0.65 + d * 0.065);
            shadow_occ = max(shadow_occ, clamp(penumbra, 0.0, 1.0));
        }
    }
    return mix(1.0, 0.14, shadow_occ);
}

fn macro_noise(p: vec2<f32>) -> f32 {
    let n1 = sin(p.x * 0.017 + p.y * 0.011) * cos(p.y * 0.019 - p.x * 0.008);
    let n2 = sin(p.x * 0.043 - p.y * 0.031 + 1.4) * cos(p.y * 0.037 + p.x * 0.023 - 0.7);
    let n3 = sin(p.x * 0.091 + p.y * 0.067 - 2.1);
    return n1 * 0.50 + n2 * 0.34 + n3 * 0.16;
}

fn sample_biome_antitiled(uv_base: vec2<f32>, layer: i32) -> vec4<f32> {
    let s1 = textureSample(t_biome_albedo, s_biome, uv_base * 0.040, layer);
    let rot = mat2x2<f32>(0.7986, -0.6018, 0.6018, 0.7986);
    let uv2 = (rot * uv_base) * 0.014 + vec2<f32>(0.31, 0.57);
    let s2 = textureSample(t_biome_albedo, s_biome, uv2, layer);
    let blend_w = 0.5 + 0.5 * macro_noise(uv_base * 0.7);
    let mixed = mix(s1, s2, 0.32 + 0.28 * blend_w);
    return vec4<f32>(srgb_to_linear(mixed.rgb), mixed.a);
}

fn sample_biome_normal_antitiled(uv_base: vec2<f32>, layer: i32) -> vec3<f32> {
    let n1 = textureSample(t_biome_normal, s_biome, uv_base * 0.040, layer).rgb * 2.0 - 1.0;
    let rot = mat2x2<f32>(0.7986, -0.6018, 0.6018, 0.7986);
    let uv2 = (rot * uv_base) * 0.014 + vec2<f32>(0.31, 0.57);
    let n2 = textureSample(t_biome_normal, s_biome, uv2, layer).rgb * 2.0 - 1.0;
    return normalize(mix(n1, n2, 0.42));
}

fn sample_rock_triplanar(world_pos: vec3<f32>, n_geom: vec3<f32>) -> vec4<f32> {
    let w = pow(abs(n_geom), vec3<f32>(4.0));
    let wsum = max(w.x + w.y + w.z, 1e-4);
    let nw = w / wsum;
    let scale = 0.044;
    let sx = textureSample(t_biome_albedo, s_biome, world_pos.zy * scale, 3);
    let sy = textureSample(t_biome_albedo, s_biome, world_pos.xz * scale, 3);
    let sz = textureSample(t_biome_albedo, s_biome, world_pos.xy * scale, 3);
    let mixed = sx * nw.x + sy * nw.y + sz * nw.z;
    return vec4<f32>(srgb_to_linear(mixed.rgb), mixed.a);
}

fn overlay_blend(base: vec3<f32>, tint: vec3<f32>) -> vec3<f32> {
    let lo = 2.0 * base * tint;
    let hi = vec3<f32>(1.0) - 2.0 * (vec3<f32>(1.0) - base) * (vec3<f32>(1.0) - tint);
    return select(hi, lo, base <= vec3<f32>(0.5));
}

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let clip = u_cam.view_proj * vec4<f32>(in.pos, 1.0);
    var out: VertexOut;
    out.clip_pos = clip;
    out.world_pos = in.pos;
    out.normal = in.normal;
    out.uv = in.uv;
    out.screen_uv = (clip.xy / max(clip.w, 0.0001)) * 0.5 + vec2<f32>(0.5);
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let sun_dir = sun_direction();
    let paper_t = compute_paper_blend();

    // Чистый матовый графитовый срез диорамы.
    if (abs(in.normal.y) < 0.05) {
        let n = normalize(in.normal);
        let depth_t = clamp((in.world_pos.y + 5.0) / 56.0, 0.0, 1.0);
        let bottom_col = vec3<f32>(0.004, 0.006, 0.010);
        let top_col = vec3<f32>(0.019, 0.021, 0.026);
        let wall_base = mix(bottom_col, top_col, pow(depth_t, 0.78));
        let ndl = max(dot(n, sun_dir), 0.0);
        let lit = wall_base * (0.40 + ndl * 0.25 * u_style.sun_intensity);
        return vec4<f32>(finalize_color(lit, in.screen_uv, in.clip_pos.xy), 1.0);
    }

    let wf = f32(u_cam.map_width);
    let hf = f32(u_cam.map_height);
    let max_x = i32(u_cam.map_width) - 1;
    let max_y = i32(u_cam.map_height) - 1;
    let px = clamp(i32(in.uv.x * wf), 0, max_x);
    let py = clamp(i32(in.uv.y * hf), 0, max_y);

    let pid = textureLoad(t_provinces, vec2<i32>(px, py), 0).r;
    let pdata = b_provinces[pid];
    let is_sea = pdata.info.y == 1u;
    let terrain = pdata.info.z;

    let h_raw = sample_height_raw_bilinear(in.uv);
    let sea_f = f32(u_cam.sea_level);
    let world_y = in.world_pos.y;

    let na = sample_world_normal_and_ao(in.uv, world_y);
    let n_geom = na.xyz;
    let ao = na.w;
    let slope = clamp(1.0 - n_geom.y, 0.0, 1.0);
    let m_noise = macro_noise(in.world_pos.xz);

    // Высокочастотная микро-фактура почвы против «мыла» при близком зуме.
    let micro_grain = vnoise2(in.world_pos.xz * 0.55, 0x3A3Bu) * 0.65
        + vnoise2(in.world_pos.xz * 1.45, 0x7C7Du) * 0.35
        - 0.5;

    var albedo_lin = vec3<f32>(0.015, 0.055, 0.10);
    var detail_n = vec3<f32>(0.0, 0.0, 1.0);
    var tex_height = 0.5;
    var spec_weight = 0.04;
    var shadow = 1.0;
    var snow_sparkle = 0.0;

    let cloud = cloud_shadow(in.world_pos.xz, u_cam.elapsed_secs);

    if (is_sea) {
        let depth = clamp((sea_f - h_raw) / max(sea_f, 1.0), 0.0, 1.0);
        albedo_lin = mix(vec3<f32>(0.025, 0.11, 0.15), vec3<f32>(0.004, 0.018, 0.044), pow(depth, 0.72));
        spec_weight = 0.01;
    } else {
        let elev = clamp((h_raw - sea_f) / max(65535.0 - sea_f, 1.0), 0.0, 1.0);
        shadow = compute_terrain_shadow(in.uv, world_y, sun_dir) * cloud;

        let s_plains = sample_biome_antitiled(in.world_pos.xz, 0);
        let s_swamp = sample_biome_antitiled(in.world_pos.xz, 1);
        let s_hills = sample_biome_antitiled(in.world_pos.xz, 2);
        let s_rock = sample_rock_triplanar(in.world_pos, n_geom);
        let s_shore = sample_biome_antitiled(in.world_pos.xz, 4);

        // Богатая природная вариация (изумрудные низины, тёплые луговые поляны, сухие степные пятна).
        let steppe_patch = smoothstep(0.15, 0.72, m_noise) * 0.35;
        let meadow_col = mix(
            vec3<f32>(0.050, 0.145, 0.038),
            vec3<f32>(0.118, 0.162, 0.046),
            clamp(smoothstep(0.06, 0.38, elev) + steppe_patch, 0.0, 1.0),
        );
        let plains_col = mix(s_plains.rgb, meadow_col, 0.70);

        let swamp_col = mix(s_swamp.rgb, vec3<f32>(0.026, 0.062, 0.032), 0.70);
        let hills_col = mix(s_hills.rgb, vec3<f32>(0.128, 0.122, 0.052), 0.56);

        // Тёмный графитово-гранитный камень со strata-слоями.
        let strata_wave = sin(world_y * 0.52 + m_noise * 3.6);
        let strata_band = 0.58 + 0.42 * smoothstep(-0.35, 0.55, strata_wave);
        let granite = vec3<f32>(0.050, 0.053, 0.060);
        let rock_col = mix(s_rock.rgb * 0.54, granite, 0.56) * strata_band;

        // Узкая чистая пляжная кромка + плавные веса пиксельных биомов из t_biomes.
        let bw = sample_biome_weights_bilinear(in.uv, in.world_pos.xz, terrain);
        let shore_col = mix(s_shore.rgb, vec3<f32>(0.30, 0.25, 0.17), 0.42);
        let shore_w = (1.0 - smoothstep(0.0, 620.0, max(h_raw - sea_f, 0.0))) * 1.45;
        let rock_w = smoothstep(0.16, 0.38, slope) * 2.5
            + bw.z * 1.45
            + smoothstep(0.42, 0.68, elev) * 0.85;
        let swamp_w = bw.w * 1.65 * (1.0 - smoothstep(0.08, 0.28, slope));
        let hills_w = bw.y * 1.40 + smoothstep(0.16, 0.42, elev) * 0.40;
        let plains_w = (0.18 + bw.x * 1.35) * (1.0 - smoothstep(0.36, 0.64, elev));

        let hc = max(u_style.relief_contrast, 0.2);
        let w0 = plains_w * (0.20 + s_plains.a * hc * 1.15);
        let w1 = swamp_w * (0.20 + s_swamp.a * hc * 1.15);
        let w2 = hills_w * (0.20 + s_hills.a * hc * 1.15);
        let w3 = rock_w * (0.20 + s_rock.a * hc * 1.25);
        let w4 = shore_w * (0.22 + s_shore.a * hc);
        let wsum = max(w0 + w1 + w2 + w3 + w4, 1e-4);

        albedo_lin = (plains_col * w0 + swamp_col * w1 + hills_col * w2 + rock_col * w3 + shore_col * w4) / wsum;
        tex_height = (s_plains.a * w0 + s_swamp.a * w1 + s_hills.a * w2 + s_rock.a * w3 + s_shore.a * w4) / wsum;

        let n_plains = sample_biome_normal_antitiled(in.world_pos.xz, 0);
        let n_swamp = sample_biome_normal_antitiled(in.world_pos.xz, 1);
        let n_hills = sample_biome_normal_antitiled(in.world_pos.xz, 2);
        let n_rock = sample_biome_normal_antitiled(in.world_pos.xz, 3);
        let n_shore = sample_biome_normal_antitiled(in.world_pos.xz, 4);
        detail_n = normalize((n_plains * w0 + n_swamp * w1 + n_hills * w2 + n_rock * w3 + n_shore * w4) / wsum);

        // Тёмный «подлесок» под рощами (сращивает деревья с почвой!).
        let grove = grove_density_wgsl(in.world_pos.xz);
        let understory = smoothstep(0.42, 0.72, grove)
            * smoothstep(0.05, 0.10, elev)
            * (1.0 - smoothstep(0.48, 0.62, elev))
            * (1.0 - paper_t * 0.80);
        albedo_lin = mix(albedo_lin, albedo_lin * vec3<f32>(0.54, 0.64, 0.48), understory * 0.65);

        // Макро-вариация + микро-зерно почвы против мыла вблизи.
        albedo_lin *= 1.0 + m_noise * 0.13 + micro_grain * 0.11 * (1.0 - paper_t * 0.85);

        // Узкая мокрая земля у самого уреза воды.
        let wet_rim = 1.0 - smoothstep(0.0, 460.0, max(h_raw - sea_f, 0.0));
        albedo_lin = mix(albedo_lin, albedo_lin * 0.50, wet_rim * 0.75);

        // Чёткая снежная шапка + редкие микро-искры на солнце.
        let snow_mask = smoothstep(0.52, 0.70, elev) * (1.0 - smoothstep(0.32, 0.56, slope));
        albedo_lin = mix(albedo_lin, vec3<f32>(0.78, 0.84, 0.92), snow_mask * 0.92 * (1.0 - paper_t * 0.52));
        let sparkle_n = vnoise2(in.world_pos.xz * 2.8, 0x9988u);
        snow_sparkle = snow_mask * smoothstep(0.84, 0.96, sparkle_n) * shadow * 0.65 * (1.0 - paper_t);

        spec_weight = clamp((w3 * 0.24 + w4 * 0.28 + w1 * 0.30) / wsum + wet_rim * 0.34, 0.04, 0.56);

        // Тонкие топографические изолинии на холмах и горах.
        let contour_dist = abs(fract(world_y * 0.14) - 0.5);
        let contour_aa = max(fwidth(world_y * 0.14) * 1.15, 0.015);
        let contour_line = 1.0 - smoothstep(0.028 - contour_aa, 0.028 + contour_aa, contour_dist);
        let contour_mask = smoothstep(0.14, 0.32, elev) * mix(0.08, 0.28, paper_t);
        albedo_lin = mix(albedo_lin, vec3<f32>(0.020, 0.016, 0.014), contour_line * contour_mask);

        // Режим карты с плавным 4-таповым сглаживанием политического цвета.
        let pol_lin = sample_smooth_political_color(in.uv, srgb_to_linear(pdata.color.rgb));
        let mode_id = i32(round(u_style.map_mode));
        var pol_strength = 0.0;
        if (mode_id == 1) {
            let border_band = sample_border_band_bilinear(in.uv);
            let inner_wash = 0.06;
            let base_band = mix(inner_wash, 0.78, pow(border_band, 0.75));
            pol_strength = u_style.political_opacity * base_band;
            pol_strength = mix(pol_strength, max(pol_strength, 0.46 * mix(0.36, 1.0, border_band)), paper_t);
        } else if (mode_id >= 2) {
            pol_strength = mix(u_style.political_opacity * 0.88, max(u_style.political_opacity, 0.72), paper_t);
        }
        if (pol_strength > 0.001) {
            let ov = overlay_blend(clamp(albedo_lin * 1.45, vec3<f32>(0.0), vec3<f32>(1.0)), pol_lin);
            let blended = mix(pol_lin * mix(0.70, 1.18, tex_height), ov, 0.52);
            albedo_lin = mix(albedo_lin, blended, clamp(pol_strength, 0.0, 0.85));
        }
    }

    // Гладкое 2×2 билинейное выделение и hover (БЕЗ квадратной лесенки!).
    let cov_sel = sample_province_coverage(in.uv, u_cam.selected_id);
    let cov_hov = sample_province_coverage(in.uv, u_cam.hovered_id);
    let sel_aa = max(fwidth(cov_sel) * 1.25, 0.04);
    let hov_aa = max(fwidth(cov_hov) * 1.25, 0.04);
    let sel_fill = smoothstep(0.45 - sel_aa, 0.45 + sel_aa, cov_sel);
    let hov_fill = smoothstep(0.45 - hov_aa, 0.45 + hov_aa, cov_hov);
    let sel_rim = smoothstep(0.08, 0.46, cov_sel) * (1.0 - smoothstep(0.46, 0.90, cov_sel));
    let hov_rim = smoothstep(0.08, 0.46, cov_hov) * (1.0 - smoothstep(0.46, 0.90, cov_hov));
    let pulse = 0.85 + 0.15 * sin(u_cam.elapsed_secs * 3.2);

    if (sel_fill > 0.001 || sel_rim > 0.001) {
        let gold = srgb_to_linear(vec3<f32>(1.0, 0.86, 0.36));
        albedo_lin = mix(albedo_lin, gold, clamp(sel_fill * 0.18 + sel_rim * 0.72 * pulse, 0.0, 0.85));
    } else if (hov_fill > 0.001 || hov_rim > 0.001) {
        let glow = vec3<f32>(0.96, 0.94, 0.86);
        albedo_lin = mix(albedo_lin, glow, clamp(hov_fill * 0.08 + hov_rim * 0.45, 0.0, 0.55));
    }

    // Финальная нормаль с микро-зерном и detail-нормалями.
    let detail_strength = (0.72 * u_style.relief_contrast) * (1.0 - paper_t * 0.85);
    let n = normalize(vec3<f32>(
        n_geom.x + detail_n.x * detail_strength + micro_grain * 0.16,
        n_geom.y,
        n_geom.z + detail_n.y * detail_strength + micro_grain * 0.16,
    ));

    let view_dir = normalize(u_cam.camera_pos.xyz - in.world_pos);
    let half_vec = normalize(sun_dir + view_dir);
    let ndl = max(dot(n, sun_dir), 0.0);
    let night = u_style.night_factor;
    let twi = u_style.twilight_factor;
    let day_sun = vec3<f32>(1.08, 0.85, 0.58) * u_style.sun_intensity;
    let twi_sun = vec3<f32>(1.28, 0.52, 0.24) * u_style.sun_intensity;
    let moon_col = vec3<f32>(0.24, 0.34, 0.58) * max(u_style.sun_intensity * 0.58, 0.55);
    let sun_col = mix(mix(day_sun, twi_sun, twi), moon_col, night);

    let day_sky = vec3<f32>(0.09, 0.16, 0.30);
    let night_sky = vec3<f32>(0.024, 0.042, 0.092);
    let sky_fill = mix(mix(day_sky, vec3<f32>(0.12, 0.11, 0.20), twi * 0.65), night_sky, night);
    let ground_fill = mix(vec3<f32>(0.028, 0.034, 0.055), vec3<f32>(0.008, 0.012, 0.026), night);
    let hemi = mix(ground_fill, sky_fill, clamp(n.y * 0.5 + 0.5, 0.0, 1.0));

    // Мягкий контровой rim-light на освещённых хребтах.
    let rim = pow(1.0 - max(dot(n, view_dir), 0.0), 3.4)
        * smoothstep(0.18, 0.50, slope)
        * max(dot(view_dir, -sun_dir) * 0.5 + 0.5, 0.0)
        * 0.28
        * (1.0 - paper_t);

    let shininess = mix(18.0, 52.0, tex_height);
    let spec = pow(max(dot(n, half_vec), 0.0), shininess) * spec_weight * u_style.sun_intensity * shadow * (1.0 - paper_t);

    let lit_3d = albedo_lin * (hemi + sun_col * ndl * shadow * 1.28) * ao
        + sun_col * (spec * 0.44 + rim + snow_sparkle);

    // Бумажная карта при отдалении.
    let parchment_grain = 0.94 + 0.06 * macro_noise(in.world_pos.xz * 2.2);
    let paper_col = albedo_lin
        * vec3<f32>(1.12, 1.03, 0.90)
        * mix(0.62, 1.06, clamp(n_geom.y * 0.5 + 0.5, 0.0, 1.0))
        * parchment_grain
        * mix(1.0, ao, 0.48);
    var final_lin = mix(lit_3d, paper_col, paper_t);

    // Высотный туман (собирается в низинах, болотах и над водой; пики пробиваются вверх).
    let frag_dist = length(u_cam.camera_pos.xyz - in.world_pos);
    let fog_density = u_style.fog_strength * 0.0014;
    let dist_fog = 1.0 - exp(-frag_dist * fog_density);
    let height_fog = (1.0 - smoothstep(18.0, 72.0, world_y)) * (0.45 * u_style.fog_strength);
    let fog_factor = clamp((dist_fog + height_fog * 0.65) * (1.0 - paper_t * 0.78), 0.0, 0.62);
    let haze_col = mix(
        mix(vec3<f32>(0.16, 0.23, 0.34), vec3<f32>(0.24, 0.15, 0.13), twi * 0.65),
        vec3<f32>(0.025, 0.042, 0.088),
        night,
    );
    final_lin = mix(final_lin, haze_col, fog_factor);

    return vec4<f32>(finalize_color(final_lin, in.screen_uv, in.clip_pos.xy), 1.0);
}
