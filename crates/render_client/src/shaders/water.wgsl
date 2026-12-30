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
    map_mode: f32,
    is_srgb_surface: f32,
};

@group(0) @binding(0)
var<uniform> u_cam: CameraUniform;

@group(0) @binding(1)
var t_provinces: texture_2d<u32>;

@group(0) @binding(3)
var t_height: texture_2d<u32>;

@group(0) @binding(4)
var<uniform> u_style: RenderStyleParams;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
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

fn finalize_color(linear_col: vec3<f32>) -> vec3<f32> {
    let mapped = aces_filmic(max(linear_col, vec3<f32>(0.0)));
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

    let hx0 = mix(h00, h10, tx);
    let hx1 = mix(h01, h11, tx);
    return mix(hx0, hx1, ty);
}

// Сумма 5 направленных волн под неортогональными углами и несоизмеримыми частотами
// (полностью устраняет регулярную диагональную сетку).
fn sample_wave_grad(p: vec2<f32>, t: f32, detail_fade: f32) -> vec3<f32> {
    let d1 = vec2<f32>(0.914, 0.405);
    let d2 = vec2<f32>(-0.542, 0.840);
    let d3 = vec2<f32>(0.276, -0.961);
    let d4 = vec2<f32>(-0.883, -0.469);
    let d5 = vec2<f32>(0.682, 0.731);

    let ph1 = dot(p, d1) * 0.130 + t * 0.72;
    let ph2 = dot(p, d2) * 0.225 - t * 0.94; // * 1.73
    let ph3 = dot(p, d3) * 0.339 + t * 1.21; // * 2.61
    let ph4 = dot(p, d4) * 0.506 - t * 1.56; // * 3.89
    let ph5 = dot(p, d5) * 0.672 + t * 1.84; // * 5.17

    let w1 = 0.036;
    let w2 = 0.024;
    let w3 = 0.017 * detail_fade;
    let w4 = 0.012 * detail_fade;
    let w5 = 0.008 * detail_fade;

    let g = d1 * (cos(ph1) * w1)
        + d2 * (cos(ph2) * w2)
        + d3 * (cos(ph3) * w3)
        + d4 * (cos(ph4) * w4)
        + d5 * (cos(ph5) * w5);
    let h = sin(ph1) * 0.35 + sin(ph2) * 0.28 + sin(ph3) * 0.20 + sin(ph4) * 0.11 + sin(ph5) * 0.06;
    return vec3<f32>(g.x, g.y, h);
}

@vertex
fn vs_water(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_water(in: VertexOut) -> @location(0) vec4<f32> {
    if (in.uv.x < 0.0 || in.uv.x > 1.0 || in.uv.y < 0.0 || in.uv.y > 1.0) {
        discard;
    }

    let sea_f = f32(u_cam.sea_level);
    let h_raw = sample_height_raw_bilinear(in.uv);
    // Строгий clip по height < sea_level.
    if (h_raw >= sea_f - 6.0) {
        discard;
    }

    let paper_t = compute_paper_blend();
    let t = u_cam.elapsed_secs;
    let p = in.world_pos.xz;
    let frag_dist = length(u_cam.camera_pos.xyz - in.world_pos);
    let detail_fade = 1.0 - smoothstep(260.0, 1080.0, frag_dist);

    let wg = sample_wave_grad(p, t, detail_fade);
    let n_scale = 1.0 - paper_t * 0.88;
    let n = normalize(vec3<f32>(-wg.x * n_scale, 1.0, -wg.y * n_scale));

    let view_dir = normalize(u_cam.camera_pos.xyz - in.world_pos);
    let sun_dir = sun_direction();
    let half_vec = normalize(sun_dir + view_dir);

    // Выраженный экспоненциальный градиент глубины.
    let depth_raw = max(0.0, sea_f - h_raw);
    let depth = clamp(depth_raw / max(sea_f, 1.0), 0.0, 1.0);
    let depth_t = 1.0 - exp(-depth * 4.2);

    let shallow_lin = vec3<f32>(0.048, 0.255, 0.295);
    let deep_lin = vec3<f32>(0.008, 0.032, 0.078);
    var water_col = mix(shallow_lin, deep_lin, depth_t);

    // Coastal AO — лёгкое затемнение воды прямо у уреза берега.
    let coastal_ao = 1.0 - (1.0 - smoothstep(0.0, 420.0, depth_raw)) * 0.34;
    water_col *= coastal_ao;

    // Fresnel (отражение холодного неба).
    let ndv = max(dot(n, view_dir), 0.0);
    let fresnel = pow(1.0 - ndv, 5.0);
    let sky_reflect = vec3<f32>(0.24, 0.36, 0.52);
    water_col = mix(water_col, sky_reflect, clamp(fresnel * 0.82, 0.0, 0.62) * (1.0 - paper_t * 0.65));

    // Мягкий широкий солнечный блик без «диско-эффекта».
    let sun_col = vec3<f32>(1.00, 0.86, 0.68) * u_style.sun_intensity;
    let ndh = max(dot(n, half_vec), 0.0);
    let spec_broad = pow(ndh, 28.0) * 0.16;
    let spec_core = pow(ndh, 96.0) * 0.22;
    water_col += sun_col * (spec_broad + spec_core) * (1.0 - paper_t * 0.90);

    // Рваная анимированная полоса прибойной пены (модулированная шумом волн).
    let noise_mod = 0.55 + 0.45 * wg.z;
    let foam_edge = 1.0 - smoothstep(10.0, 1250.0 + noise_mod * 700.0, depth_raw);
    let surf_crest = smoothstep(0.28, 0.72, sin(depth_raw * 0.011 - t * 1.9 + wg.z * 3.8) * 0.5 + 0.5);
    let foam = clamp(foam_edge * (0.45 + 0.55 * surf_crest), 0.0, 1.0);
    water_col = mix(water_col, vec3<f32>(0.54, 0.68, 0.72), foam * 0.58 * (1.0 - paper_t * 0.65));

    // Тонкие кольца батиметрии.
    let bathy_d = abs(fract(depth * 5.0) - 0.5);
    let bathy_aa = max(fwidth(depth * 5.0) * 1.2, 0.02);
    let bathy_line = (1.0 - smoothstep(0.025 - bathy_aa, 0.025 + bathy_aa, bathy_d)) * (1.0 - depth_t * 0.45);
    water_col = mix(water_col, vec3<f32>(0.22, 0.36, 0.44), bathy_line * mix(0.14, 0.30, paper_t));

    // Деликатная картографическая сетка координат (усиливается в бумажном режиме).
    let gx = abs(fract(p.x / 64.0) - 0.5);
    let gz = abs(fract(p.y / 64.0) - 0.5);
    let g_aa = max(fwidth(p.x / 64.0) * 1.15, 0.008);
    let grid_line = max(
        1.0 - smoothstep(0.012 - g_aa, 0.012 + g_aa, gx),
        1.0 - smoothstep(0.012 - g_aa, 0.012 + g_aa, gz),
    );
    water_col = mix(water_col, vec3<f32>(0.18, 0.28, 0.36), grid_line * mix(0.08, 0.32, paper_t));

    // Картографический стиль моря на дальнем зуме.
    let paper_sea = mix(vec3<f32>(0.13, 0.23, 0.30), vec3<f32>(0.06, 0.12, 0.18), depth_t);
    water_col = mix(water_col, paper_sea, paper_t * 0.78);

    // Подсветка выбранной и наведённой морской провинции.
    let max_x = i32(u_cam.map_width) - 1;
    let max_y = i32(u_cam.map_height) - 1;
    let px = clamp(i32(in.uv.x * f32(u_cam.map_width)), 0, max_x);
    let py = clamp(i32(in.uv.y * f32(u_cam.map_height)), 0, max_y);
    let pid = textureLoad(t_provinces, vec2<i32>(px, py), 0).r;
    if (pid == u_cam.selected_id) {
        water_col = mix(water_col, srgb_to_linear(vec3<f32>(1.0, 0.88, 0.40)), 0.28);
    } else if (pid == u_cam.hovered_id) {
        water_col = mix(water_col, vec3<f32>(0.92, 0.94, 0.98), 0.12);
    }

    // Воздушная дымка.
    let fog_density = u_style.fog_strength * 0.0014;
    let fog_factor = (1.0 - exp(-frag_dist * fog_density)) * (1.0 - paper_t * 0.78);
    let haze_col = vec3<f32>(0.24, 0.31, 0.42);
    water_col = mix(water_col, haze_col, clamp(fog_factor, 0.0, 0.58));

    let alpha = clamp(mix(0.48, 0.92, depth_t) + foam * 0.24 + fresnel * 0.14, 0.0, 0.96);
    return vec4<f32>(finalize_color(water_col), alpha);
}
