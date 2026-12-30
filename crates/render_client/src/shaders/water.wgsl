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
    night_factor: f32,
    twilight_factor: f32,
    _pad0: f32,
    _pad1: f32,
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
    @location(2) screen_uv: vec2<f32>,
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

fn finalize_color(linear_col: vec3<f32>, screen_uv: vec2<f32>, frag_xy: vec2<f32>) -> vec3<f32> {
    var mapped = aces_filmic(max(linear_col, vec3<f32>(0.0)) * 1.12);
    let scurve = mapped * mapped * (vec3<f32>(3.0) - 2.0 * mapped);
    mapped = mix(mapped, scurve, 0.22);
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

fn cloud_shadow(p: vec2<f32>, t: f32) -> f32 {
    let q = p * 0.0055 + vec2<f32>(t * 0.022, t * 0.011);
    let c1 = sin(q.x * 1.3 + cos(q.y * 1.1) * 1.2) * cos(q.y * 1.4 - sin(q.x * 0.9) * 0.8);
    let c2 = sin(q.x * 2.7 - q.y * 1.9 + t * 0.015) * 0.5;
    let density = smoothstep(0.22, 0.92, c1 + c2);
    return mix(1.0, 0.68, density);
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

// Спокойные анизотропные направленные волны без «горошка» конструктивной интерференции.
fn sample_wave_normal(p: vec2<f32>, t: f32, detail_fade: f32) -> vec2<f32> {
    let d1 = vec2<f32>(0.927, 0.375);
    let d2 = vec2<f32>(-0.588, 0.809);
    let d3 = vec2<f32>(0.309, -0.951);
    let d4 = vec2<f32>(-0.848, -0.530);
    let d5 = vec2<f32>(0.731, 0.682);

    let ph1 = dot(p, d1) * 0.14 + t * 0.72;
    let ph2 = dot(p, d2) * 0.27 - t * 0.96;
    let ph3 = dot(p, d3) * 0.43 + t * 1.24;
    let ph4 = dot(p, d4) * 0.69 - t * 1.52;
    let ph5 = dot(p, d5) * 1.05 + t * 1.85;

    return d1 * (cos(ph1) * 0.030)
        + d2 * (cos(ph2) * 0.022)
        + d3 * (cos(ph3) * 0.015 * detail_fade)
        + d4 * (cos(ph4) * 0.011 * detail_fade)
        + d5 * (cos(ph5) * 0.008 * detail_fade);
}

fn caustics(p: vec2<f32>, t: f32) -> f32 {
    let a = sin(p.x * 0.45 + p.y * 0.21 + t * 0.85) * cos(p.y * 0.41 - p.x * 0.19 - t * 0.68);
    let b = sin(p.x * 0.62 - p.y * 0.37 - t * 1.12) * cos(p.y * 0.54 + p.x * 0.29 + t * 0.92);
    return pow(clamp(1.0 - abs(a + b) * 0.75, 0.0, 1.0), 3.0);
}

@vertex
fn vs_water(in: VertexIn) -> VertexOut {
    let clip = u_cam.view_proj * vec4<f32>(in.pos, 1.0);
    var out: VertexOut;
    out.clip_pos = clip;
    out.world_pos = in.pos;
    out.uv = in.uv;
    out.screen_uv = (clip.xy / max(clip.w, 0.0001)) * 0.5 + vec2<f32>(0.5);
    return out;
}

@fragment
fn fs_water(in: VertexOut) -> @location(0) vec4<f32> {
    if (in.uv.x < 0.0 || in.uv.x > 1.0 || in.uv.y < 0.0 || in.uv.y > 1.0) {
        discard;
    }

    let sea_f = f32(u_cam.sea_level);
    let h_raw = sample_height_raw_bilinear(in.uv);
    let p = in.world_pos.xz;
    let t = u_cam.elapsed_secs;

    // Лёгкое органическое искажение кромки воды + МЯГКИЙ переход вместо жёсткого discard!
    let shore_warp = sin(p.x * 0.16 + p.y * 0.11 + t * 0.45) * 32.0;
    let depth_raw = (sea_f - h_raw) + shore_warp;
    if (depth_raw < -95.0) {
        discard;
    }
    let shore_alpha = smoothstep(-45.0, 260.0, depth_raw);

    let paper_t = compute_paper_blend();
    let frag_dist = length(u_cam.camera_pos.xyz - in.world_pos);
    let detail_fade = 1.0 - smoothstep(260.0, 1180.0, frag_dist);

    let wg = sample_wave_normal(p, t, detail_fade);
    let n_scale = 1.0 - paper_t * 0.88;
    let n = normalize(vec3<f32>(-wg.x * n_scale, 1.0, -wg.y * n_scale));

    let view_dir = normalize(u_cam.camera_pos.xyz - in.world_pos);
    let sun_dir = sun_direction();
    let half_vec = normalize(sun_dir + view_dir);
    let cloud = cloud_shadow(p, t);

    // Спокойное глубокое сине-петролевое ядро + светящаяся бирюзовая мель.
    let depth = clamp(max(depth_raw, 0.0) / max(sea_f, 1.0), 0.0, 1.0);
    let depth_t = 1.0 - exp(-depth * 5.0);

    let shallow_lin = vec3<f32>(0.048, 0.285, 0.315);
    let deep_lin = vec3<f32>(0.004, 0.020, 0.052);
    var water_col = mix(shallow_lin, deep_lin, depth_t);

    // Тонкие анимированные каустики ТОЛЬКО на мелководье у берегов и островов!
    let caust = caustics(p, t) * (1.0 - smoothstep(0.0, 1600.0, max(depth_raw, 0.0)));
    water_col += vec3<f32>(0.040, 0.115, 0.125) * caust * (1.0 - paper_t * 0.85) * cloud;

    // Coastal AO — мягкое затемнение прямо у самого уреза воды.
    let coastal_ao = 1.0 - (1.0 - smoothstep(0.0, 380.0, max(depth_raw, 0.0))) * 0.28;
    water_col *= coastal_ao * mix(1.0, cloud, 0.85);

    // Fresnel (отражение холодного неба).
    let ndv = max(dot(n, view_dir), 0.0);
    let fresnel = pow(1.0 - ndv, 4.6);
    let sky_reflect = vec3<f32>(0.18, 0.30, 0.46);
    water_col = mix(water_col, sky_reflect, clamp(fresnel * 0.78, 0.0, 0.56) * (1.0 - paper_t * 0.65));

    let night = u_style.night_factor;
    let twi = u_style.twilight_factor;
    // Мягкий солнечный/лунный блик + тёплый ореол на закате.
    let day_sun = vec3<f32>(1.08, 0.85, 0.58) * u_style.sun_intensity;
    let twi_sun = vec3<f32>(1.30, 0.50, 0.22) * u_style.sun_intensity;
    let moon_col = vec3<f32>(0.28, 0.40, 0.68) * max(u_style.sun_intensity * 0.55, 0.52);
    let sun_col = mix(mix(day_sun, twi_sun, twi), moon_col, night);
    water_col *= mix(1.0, 0.38, night);
    let ndh = max(dot(n, half_vec), 0.0);
    let spec_broad = pow(ndh, 24.0) * 0.14;
    let spec_core = pow(ndh, 110.0) * 0.26;
    water_col += sun_col * (spec_broad + spec_core) * cloud * (1.0 - paper_t * 0.90);

    // Двухслойная рваная пена: чёткая внутренняя кромка прибоя + мягкий угасающий шлейф.
    let foam_noise = sin(p.x * 0.22 - t * 1.1) * cos(p.y * 0.19 + t * 0.8) * 0.5 + 0.5;
    let inner_foam = (1.0 - smoothstep(20.0, 420.0 + foam_noise * 240.0, max(depth_raw, 0.0)))
        * smoothstep(0.18, 0.85, shore_alpha);
    let outer_foam = (1.0 - smoothstep(180.0, 1100.0 + foam_noise * 480.0, max(depth_raw, 0.0)))
        * smoothstep(0.28, 0.74, sin(depth_raw * 0.012 - t * 2.0 + foam_noise * 4.0) * 0.5 + 0.5)
        * 0.55;
    let foam = clamp(inner_foam * 0.78 + outer_foam, 0.0, 1.0);
    water_col = mix(water_col, vec3<f32>(0.62, 0.76, 0.80), foam * 0.62 * (1.0 - paper_t * 0.65));

    // Тонкие кольца батиметрии.
    let bathy_d = abs(fract(depth * 5.0) - 0.5);
    let bathy_aa = max(fwidth(depth * 5.0) * 1.2, 0.02);
    let bathy_line = (1.0 - smoothstep(0.025 - bathy_aa, 0.025 + bathy_aa, bathy_d)) * (1.0 - depth_t * 0.5);
    water_col = mix(water_col, vec3<f32>(0.18, 0.30, 0.38), bathy_line * mix(0.09, 0.26, paper_t));

    // Деликатная картографическая сетка (еле видна в 3D, отчётливее в бумажной карте).
    let gx = abs(fract(p.x / 64.0) - 0.5);
    let gz = abs(fract(p.y / 64.0) - 0.5);
    let g_aa = max(fwidth(p.x / 64.0) * 1.15, 0.008);
    let grid_line = max(
        1.0 - smoothstep(0.011 - g_aa, 0.011 + g_aa, gx),
        1.0 - smoothstep(0.011 - g_aa, 0.011 + g_aa, gz),
    );
    water_col = mix(water_col, vec3<f32>(0.16, 0.25, 0.34), grid_line * mix(0.032, 0.26, paper_t));

    // Бумажный стиль моря при отдалении.
    let paper_sea = mix(vec3<f32>(0.11, 0.21, 0.28), vec3<f32>(0.045, 0.10, 0.16), depth_t);
    water_col = mix(water_col, paper_sea, paper_t * 0.78);

    // Гладкое 2×2 билинейное выделение / hover морской провинции (БЕЗ квадратной лесенки!).
    let cov_sel = sample_province_coverage(in.uv, u_cam.selected_id);
    let cov_hov = sample_province_coverage(in.uv, u_cam.hovered_id);
    let sel_aa = max(fwidth(cov_sel) * 1.25, 0.04);
    let hov_aa = max(fwidth(cov_hov) * 1.25, 0.04);
    let sel_fill = smoothstep(0.45 - sel_aa, 0.45 + sel_aa, cov_sel);
    let hov_fill = smoothstep(0.45 - hov_aa, 0.45 + hov_aa, cov_hov);
    let sel_rim = smoothstep(0.08, 0.46, cov_sel) * (1.0 - smoothstep(0.46, 0.90, cov_sel));
    let hov_rim = smoothstep(0.08, 0.46, cov_hov) * (1.0 - smoothstep(0.46, 0.90, cov_hov));
    let pulse = 0.85 + 0.15 * sin(t * 3.2);

    if (sel_fill > 0.001 || sel_rim > 0.001) {
        let gold = srgb_to_linear(vec3<f32>(1.0, 0.86, 0.36));
        water_col = mix(water_col, gold, clamp(sel_fill * 0.16 + sel_rim * 0.68 * pulse, 0.0, 0.82));
    } else if (hov_fill > 0.001 || hov_rim > 0.001) {
        let glow = vec3<f32>(0.90, 0.94, 1.0);
        water_col = mix(water_col, glow, clamp(hov_fill * 0.10 + hov_rim * 0.42, 0.0, 0.52));
    }

    // Высотный туман над морем + дальняя дымка.
    let fog_density = u_style.fog_strength * 0.0014;
    let dist_fog = 1.0 - exp(-frag_dist * fog_density);
    let height_fog = 0.36 * u_style.fog_strength;
    let fog_factor = clamp((dist_fog + height_fog * 0.55) * (1.0 - paper_t * 0.78), 0.0, 0.60);
    let haze_col = mix(
        mix(vec3<f32>(0.16, 0.23, 0.34), vec3<f32>(0.24, 0.15, 0.13), twi * 0.65),
        vec3<f32>(0.025, 0.042, 0.088),
        night,
    );
    water_col = mix(water_col, haze_col, fog_factor);

    let base_alpha = clamp(mix(0.42, 0.94, depth_t) + foam * 0.28 + fresnel * 0.10, 0.0, 0.96);
    let alpha = base_alpha * shore_alpha;
    return vec4<f32>(finalize_color(water_col, in.screen_uv, in.clip_pos.xy), alpha);
}
