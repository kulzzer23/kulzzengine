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

// Выровнено по 16 байтам (80 байт = 5 * vec4), совпадает с terrain_textures.rs::RenderStyleParams.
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
    water_wave_strength: f32,
    water_ripple_scale: f32,
    water_foam_strength: f32,
    water_shallow_alpha: f32,
    water_specular_strength: f32,
    _pad_water: f32,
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
    let shadow_tint = vec3<f32>(0.90, 0.96, 1.07);
    let highlight_tint = vec3<f32>(1.06, 1.01, 0.92);
    return c * mix(shadow_tint, highlight_tint, smoothstep(0.18, 0.78, lum));
}

fn film_grain(screen_pos: vec2<f32>, t: f32) -> f32 {
    let h = fract(sin(dot(screen_pos + fract(t * 0.13) * 100.0, vec2<f32>(12.9898, 78.233))) * 43758.5453);
    return (h - 0.5) * 0.009;
}

fn finalize_color(linear_col: vec3<f32>, screen_uv: vec2<f32>, frag_xy: vec2<f32>) -> vec3<f32> {
    var mapped = aces_filmic(max(linear_col, vec3<f32>(0.0)) * 1.08);
    let scurve = mapped * mapped * (vec3<f32>(3.0) - 2.0 * mapped);
    mapped = mix(mapped, scurve, 0.20);
    mapped = split_tone(mapped);

    let vig = 1.0 - pow(length(screen_uv - vec2<f32>(0.5)) * 1.15, 2.2) * 0.22;
    mapped *= clamp(vig, 0.68, 1.0);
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

// --- Бесшовный C∞-шум (без floor/fract/hash — исключает прямые швы и трещины на любом GPU) ---

fn organic_fbm(p: vec2<f32>) -> f32 {
    let a = sin(p.x * 1.07 + cos(p.y * 0.93 + 1.3) * 1.10) * cos(p.y * 1.11 - sin(p.x * 0.87 - 0.7) * 1.08);
    let q = mat2x2<f32>(0.766, -0.643, 0.643, 0.766) * (p * 2.15) + vec2<f32>(3.7, -5.2);
    let b = sin(q.x * 1.03 - cos(q.y * 0.99) * 1.02) * cos(q.y * 1.07 + sin(q.x * 0.91) * 0.96);
    let r = mat2x2<f32>(-0.530, 0.848, -0.848, -0.530) * (q * 2.09) + vec2<f32>(-2.1, 4.4);
    let c = sin(r.x * 1.05 + r.y * 0.61) * cos(r.y * 0.97 - r.x * 0.59);
    return clamp(0.5 + a * 0.34 + b * 0.16 + c * 0.08, 0.0, 1.0);
}

// --- Облака (синхронно с map.wgsl) ---

fn cloud_density(p: vec2<f32>, t: f32) -> f32 {
    let q = p * 0.0055 + vec2<f32>(t * 0.022, t * 0.011);
    let c1 = sin(q.x * 1.3 + cos(q.y * 1.1) * 1.2) * cos(q.y * 1.4 - sin(q.x * 0.9) * 0.8);
    let c2 = sin(q.x * 2.7 - q.y * 1.9 + t * 0.015) * 0.5;
    return smoothstep(0.22, 0.92, c1 + c2);
}

fn cloud_shadow(p: vec2<f32>, t: f32) -> f32 {
    return mix(1.0, 0.70, cloud_density(p, t));
}

// --- Высота и визуальный профиль (синхронно с map.wgsl / height.rs) ---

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

// Мягкие, читаемые тени от островов и скал на всей толще воды.
fn compute_water_terrain_shadow(uv: vec2<f32>, sea_y: f32, sun_dir: vec3<f32>) -> f32 {
    let inv_w = 1.0 / max(f32(u_cam.map_width), 1.0);
    let inv_h = 1.0 / max(f32(u_cam.map_height), 1.0);
    let dir_xz = sun_dir.xz;
    let dir_len = length(dir_xz);
    if (dir_len < 0.001 || sun_dir.y <= 0.02) {
        return 0.22;
    }
    let ray_xz = dir_xz / dir_len;
    let slope_y = (sun_dir.y / dir_len) * 0.72;
    let dists = array<f32, 14>(
        1.5, 3.0, 5.5, 8.5, 12.5, 17.5, 24.0, 32.0, 41.0, 52.0, 64.0, 78.0, 94.0, 112.0
    );
    var shadow_occ = 0.0;
    for (var i = 0u; i < 14u; i = i + 1u) {
        let d = dists[i];
        let suv = uv + vec2<f32>(ray_xz.x * d * inv_w, ray_xz.y * d * inv_h);
        if (suv.x < 0.0 || suv.x > 1.0 || suv.y < 0.0 || suv.y > 1.0) {
            break;
        }
        let sample_y = sample_visual_world_y(suv);
        let ray_y = sea_y + d * slope_y;
        let diff = sample_y - ray_y;
        if (diff > 0.0) {
            let penumbra = diff / (0.42 + d * 0.052);
            let reach_fade = 1.0 - smoothstep(76.0, 112.0, d);
            shadow_occ = max(shadow_occ, clamp(penumbra, 0.0, 1.0) * reach_fade);
        }
    }
    return 1.0 - shadow_occ;
}

// --- Гладкое 5×5 покрытие провинции для выделения/hover ---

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

// --- Изотропные многомасштабные волны (углы ~120°, без диагональных штрихов и без 360p мыла!) ---
// Возвращает vec3(grad_x, grad_z, height_0_1). Точные аналитические производные.

fn wave_component(p: vec2<f32>, dir: vec2<f32>, freq: f32, amp: f32, speed: f32, warp: f32, t: f32) -> vec3<f32> {
    let ph = dot(p, dir) * freq + t * speed + warp;
    let s = sin(ph) * 0.5 + 0.5;
    let c = cos(ph) * 0.5 * freq * amp;
    return vec3<f32>(dir.x * c, dir.y * c, s * amp);
}

fn sample_isotropic_waves(p: vec2<f32>, t: f32, ripple_scale: f32, detail_fade: f32, close_fade: f32, night: f32) -> vec3<f32> {
    let s = max(ripple_scale, 0.25);
    // Мягкий низкочастотный domain warp, ломающий периодичность всех слоёв.
    let warp_1 = sin(p.x * 0.024 * s + cos(p.y * 0.021 * s + t * 0.14) * 1.4) * 1.35;
    let warp_2 = cos(p.y * 0.027 * s - sin(p.x * 0.023 * s - t * 0.12) * 1.3) * 1.20;
    let warp_3 = sin((p.x + p.y) * 0.019 * s + t * 0.10) * 1.15;

    var grad = vec2<f32>(0.0);
    var h_acc = 0.0;
    var amp_sum = 0.0;

    // Слой 1 (масштаб ~1.0): 3 почти изотропные направления под ~120° друг к другу.
    let w1a = wave_component(p, vec2<f32>(0.990, 0.139), 0.155 * s, 0.72, 0.62, warp_1, t);
    let w1b = wave_component(p, vec2<f32>(-0.469, 0.883), 0.172 * s, 0.68, 0.74, warp_2, t);
    let w1c = wave_component(p, vec2<f32>(-0.545, -0.839), 0.190 * s, 0.62, 0.68, warp_3, t);
    grad += w1a.xy + w1b.xy + w1c.xy;
    h_acc += w1a.z + w1b.z + w1c.z;
    amp_sum += 0.72 + 0.68 + 0.62;

    // Слой 2 (масштаб ~2.15): живая средняя рябь под углом ~115°–135° к первому слою.
    let mid_w = (0.48 + 0.52 * detail_fade) * mix(1.0, 0.78, night);
    let w2a = wave_component(p, vec2<f32>(-0.342, 0.940), 0.340 * s, 0.40 * mid_w, 1.05, warp_2 * 0.7, t);
    let w2b = wave_component(p, vec2<f32>(0.940, -0.342), 0.382 * s, 0.36 * mid_w, 1.18, -warp_1 * 0.65, t);
    let w2c = wave_component(p, vec2<f32>(-0.788, -0.616), 0.435 * s, 0.32 * mid_w, 1.28, warp_3 * 0.6, t);
    grad += (w2a.xy + w2b.xy + w2c.xy) * 1.15;
    h_acc += (w2a.z + w2b.z + w2c.z) * 0.75;
    amp_sum += (0.40 + 0.36 + 0.32) * mid_w * 0.75;

    // Слой 3 (высокочастотная чёткая микрорябь для близкого зума — убирает «360p мыло»!).
    if (close_fade > 0.01) {
        let fine_w = close_fade * mix(1.0, 0.62, night);
        let w3a = wave_component(p, vec2<f32>(0.616, 0.788), 0.88 * s, 0.145 * fine_w, 1.75, warp_1 * 0.35, t);
        let w3b = wave_component(p, vec2<f32>(-0.966, 0.259), 1.34 * s, 0.095 * fine_w, 2.25, -warp_2 * 0.30, t);
        let w3c = wave_component(p, vec2<f32>(0.292, -0.956), 1.98 * s, 0.062 * fine_w, 2.85, warp_3 * 0.25, t);
        let w3d = wave_component(p, vec2<f32>(0.848, -0.530), 2.72 * s, 0.038 * fine_w, 3.30, warp_2 * 0.20, t);
        grad += (w3a.xy + w3b.xy + w3c.xy + w3d.xy) * 1.18;
        h_acc += (w3a.z + w3b.z + w3c.z + w3d.z) * 0.25;
        amp_sum += (0.145 + 0.095 + 0.062 + 0.038) * fine_w * 0.25;
    }

    return vec3<f32>(grad.x, grad.y, clamp(h_acc / max(amp_sum, 0.001), 0.0, 1.0));
}

// --- Спокойное приглушённое небо для деликатного Fresnel ---

fn sample_sky_reflection(refl: vec3<f32>, sun_dir: vec3<f32>, p: vec2<f32>, t: f32) -> vec3<f32> {
    let up_t = clamp(refl.y, 0.0, 1.0);
    let night = u_style.night_factor;
    let twi = u_style.twilight_factor;

    let day_hor = vec3<f32>(0.22, 0.32, 0.44);
    let day_zen = vec3<f32>(0.045, 0.095, 0.185);
    let twi_hor = vec3<f32>(0.58, 0.30, 0.20);
    let twi_zen = vec3<f32>(0.075, 0.085, 0.175);
    let night_hor = vec3<f32>(0.038, 0.062, 0.118);
    let night_zen = vec3<f32>(0.012, 0.020, 0.045);

    let hor = mix(mix(day_hor, twi_hor, twi), night_hor, night);
    let zen = mix(mix(day_zen, twi_zen, twi), night_zen, night);
    var sky = mix(hor, zen, pow(up_t, 0.65));

    // Очень мягкий рассеянный отблеск от солнца/луны в небе.
    let sun_dot = max(dot(normalize(refl), sun_dir), 0.0);
    let sun_col = mix(
        mix(vec3<f32>(0.90, 0.78, 0.60), vec3<f32>(1.05, 0.50, 0.26), twi),
        vec3<f32>(0.28, 0.40, 0.66),
        night,
    );
    sky += sun_col * pow(sun_dot, 12.0) * 0.22 * u_style.sun_intensity;

    let cloud_p = p + refl.xz * (200.0 / max(refl.y + 0.40, 0.40));
    let cd = cloud_density(cloud_p, t);
    let cloud_col = mix(
        mix(vec3<f32>(0.36, 0.43, 0.50), vec3<f32>(0.62, 0.42, 0.32), twi),
        vec3<f32>(0.05, 0.075, 0.12),
        night,
    );
    sky = mix(sky, cloud_col, cd * 0.20 * (1.0 - up_t * 0.35));
    return sky;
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

    // Незаметное живое дыхание самого уреза воды.
    let edge_sway = (organic_fbm(p * 0.11 + vec2<f32>(t * 0.08, -t * 0.05)) - 0.5) * 65.0;
    let depth_raw = (sea_f - h_raw) + edge_sway;
    if (depth_raw < -95.0) {
        discard;
    }
    let shore_alpha = smoothstep(-42.0, 175.0, depth_raw);

    let paper_t = compute_paper_blend();
    let frag_dist = length(u_cam.camera_pos.xyz - in.world_pos);
    let detail_fade = 1.0 - smoothstep(320.0, 1360.0, frag_dist);
    let close_fade = 1.0 - smoothstep(90.0, 620.0, frag_dist);
    let night = u_style.night_factor;
    let twi = u_style.twilight_factor;

    let d_surf = max(depth_raw, 0.0);
    let depth_norm = clamp(d_surf / max(sea_f, 1.0), 0.0, 1.0);

    // Изотропные плавные волны с ползунками «Сила волн» и «Масштаб ряби».
    let wf = sample_isotropic_waves(p, t, u_style.water_ripple_scale, detail_fade, close_fade, night);
    let n_scale = u_style.water_wave_strength * 0.95 * (1.0 - paper_t * 0.92);
    let n = normalize(vec3<f32>(-wf.x * n_scale, 1.0, -wf.y * n_scale));
    let wave_h = wf.z;

    let view_dir = normalize(u_cam.camera_pos.xyz - in.world_pos);
    let sun_dir = sun_direction();
    let half_vec = normalize(sun_dir + view_dir);
    let cloud = cloud_shadow(p, t);
    let terrain_shadow = compute_water_terrain_shadow(in.uv, in.world_pos.y, sun_dir);
    let lit_mask = cloud * terrain_shadow;

    // --- Благородная картографическая палитра CK3 / Vic3 / EU5 (Beer–Lambert) ---
    // Никакого неонового кобальта и кислотной бирюзы!
    let optical_depth = depth_norm * 4.4;
    let transmittance = exp(-optical_depth * vec3<f32>(3.2, 1.45, 0.95));

    let col_shallow = vec3<f32>(0.075, 0.165, 0.165); // мягкий оливково-серо-бирюзовый берег
    let col_mid     = vec3<f32>(0.022, 0.078, 0.122); // спокойный slate-teal
    let col_deep    = vec3<f32>(0.005, 0.021, 0.048); // припылённый petrol / navy

    let d_curve = 1.0 - exp(-depth_norm * 5.2);
    var water_tint = mix(col_shallow, col_mid, smoothstep(0.0, 0.36, d_curve));
    water_tint = mix(water_tint, col_deep, smoothstep(0.28, 0.92, d_curve));

    // Едва заметное дыхание оттенка в глубине (±4%) — без пятен и полос.
    let slow_tint = organic_fbm(p * 0.012 + vec2<f32>(t * 0.008, -t * 0.006));
    water_tint *= mix(0.96, 1.04, slow_tint);

    // Очень мягкий перелив оттенка на склонах волн (±5%, НИКАКОЙ белой пены в открытом море!).
    let wave_ndl = clamp(dot(n, sun_dir) * 0.5 + 0.5, 0.0, 1.0);
    let wave_shade = mix(0.93, 1.08, smoothstep(0.20, 0.82, wave_ndl))
        * mix(0.97, 1.03, wave_h);
    water_tint *= mix(1.0, wave_shade, clamp(u_style.water_wave_strength, 0.0, 1.2) * (1.0 - paper_t * 0.90));

    // Тёплое приглушённое песчаное дно сквозь прозрачное мелководье (Beer–Lambert).
    let sand_col = vec3<f32>(0.24, 0.21, 0.15);
    let silt_col = vec3<f32>(0.045, 0.088, 0.095);
    let bed_n = organic_fbm(p * 0.09 + wf.xy * 0.45);
    let bed_col = mix(sand_col, silt_col, clamp(depth_norm * 6.5 + bed_n * 0.28, 0.0, 1.0));
    var water_col = mix(water_tint, bed_col * (0.45 + 0.55 * lit_mask), clamp(transmittance.g * 0.46, 0.0, 0.48));

    // Мягкое контактное затемнение прямо под берегом и скалами (приземляет сушу в воду).
    let coastal_ao = 1.0 - (1.0 - smoothstep(0.0, 290.0, d_surf)) * 0.34;
    water_col *= coastal_ao;

    // --- Деликатный Fresnel (отражение прохладного неба под углом камеры) ---
    let refl = reflect(-view_dir, n);
    let sky_col = sample_sky_reflection(refl, sun_dir, p, t);
    let ndv = clamp(dot(n, view_dir), 0.0, 1.0);
    let fresnel = 0.04 + 0.96 * pow(max(1.0 - ndv, 0.0), 4.0);
    let refl_vis = mix(0.45, 1.0, terrain_shadow);
    let refl_strength = clamp(fresnel * 0.58, 0.035, 0.44) * refl_vis * (1.0 - paper_t * 0.80);
    water_col = mix(water_col, sky_col, refl_strength);

    // --- Спокойные тени от островов и обрывов + облаков ---
    let shadow_tint = mix(vec3<f32>(0.30, 0.38, 0.54), vec3<f32>(1.0), terrain_shadow);
    let cloud_tint = mix(vec3<f32>(0.76, 0.80, 0.88), vec3<f32>(1.0), cloud);
    water_col *= shadow_tint * cloud_tint;

    // --- Широкий, мягкий, «дорогой» блик солнца/луны (roughness ~0.34–0.42) ---
    let day_sun = vec3<f32>(0.98, 0.86, 0.68) * u_style.sun_intensity;
    let twi_sun = vec3<f32>(1.20, 0.56, 0.28) * u_style.sun_intensity;
    let moon_col = vec3<f32>(0.30, 0.42, 0.68) * max(u_style.sun_intensity * 0.52, 0.48);
    let sun_col = mix(mix(day_sun, twi_sun, twi), moon_col, night);
    water_col *= mix(1.0, 0.46, night);

    let ndh = max(dot(n, half_vec), 0.0);
    let spec_wide = pow(ndh, 14.0) * 0.14;
    let spec_soft = pow(ndh, 38.0) * 0.20;
    let spec_clamped = clamp(spec_wide + spec_soft, 0.0, 0.34) * u_style.water_specular_strength;
    water_col += sun_col * spec_clamped * lit_mask * (1.0 - paper_t * 0.92);

    // --- ОДНА тонкая рваная линия пены строго у самого уреза воды (никакой «зебры» и пены в море!) ---
    let foam_mask_a = organic_fbm(p * 0.14 + vec2<f32>(t * 0.09, -t * 0.06));
    let foam_mask_b = organic_fbm(p * 0.33 + vec2<f32>(-t * 0.13, t * 0.08) + vec2<f32>(4.1, -2.7));
    let foam_break = smoothstep(0.36, 0.78, foam_mask_a * 0.62 + foam_mask_b * 0.48);
    let edge_width = 140.0 + foam_mask_a * 170.0;
    let shore_foam = (1.0 - smoothstep(0.0, edge_width, d_surf))
        * smoothstep(0.08, 0.58, shore_alpha)
        * foam_break
        * clamp(u_style.water_foam_strength * 0.68, 0.0, 1.0)
        * (1.0 - paper_t * 0.78);

    let foam_day = vec3<f32>(0.68, 0.74, 0.76);
    let foam_twi = vec3<f32>(0.76, 0.60, 0.52);
    let foam_night = vec3<f32>(0.24, 0.32, 0.44);
    let foam_base = mix(mix(foam_day, foam_twi, twi * 0.52), foam_night, night);
    let foam_lit = foam_base * mix(vec3<f32>(0.48, 0.54, 0.68), vec3<f32>(1.0), terrain_shadow)
        * (0.82 + 0.18 * cloud);
    water_col = mix(water_col, foam_lit, shore_foam * 0.72);

    // --- Бумажная морская карта (только в режиме отдаления paper_t!) ---
    if (paper_t > 0.01) {
        let paper_sea = mix(vec3<f32>(0.12, 0.21, 0.26), vec3<f32>(0.05, 0.10, 0.15), d_curve);
        let ring_val = depth_norm * 18.0;
        let ring_d = abs(fract(ring_val) - 0.5);
        let ring_aa = max(fwidth(ring_val) * 1.15, 0.02);
        let coast_rings = (1.0 - smoothstep(0.035 - ring_aa, 0.035 + ring_aa, ring_d))
            * (1.0 - smoothstep(0.04, 0.38, depth_norm));

        let gx = abs(fract(p.x / 64.0) - 0.5);
        let gz = abs(fract(p.y / 64.0) - 0.5);
        let g_aa = max(fwidth(p.x / 64.0) * 1.15, 0.008);
        let grid_line = max(
            1.0 - smoothstep(0.012 - g_aa, 0.012 + g_aa, gx),
            1.0 - smoothstep(0.012 - g_aa, 0.012 + g_aa, gz),
        );
        var map_sea = mix(paper_sea, vec3<f32>(0.21, 0.30, 0.36), coast_rings * 0.34);
        map_sea = mix(map_sea, vec3<f32>(0.18, 0.26, 0.32), grid_line * 0.22);
        water_col = mix(water_col, map_sea, paper_t * 0.84);
    }

    // --- Гладкое 5×5 выделение / hover морской провинции ---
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

    // --- Атмосферная дымка ---
    let fog_density = u_style.fog_strength * 0.0014;
    let dist_fog = 1.0 - exp(-frag_dist * fog_density);
    let height_fog = 0.28 * u_style.fog_strength;
    let fog_factor = clamp((dist_fog + height_fog * 0.46) * (1.0 - paper_t * 0.78), 0.0, 0.56);
    let haze_col = mix(
        mix(vec3<f32>(0.14, 0.21, 0.30), vec3<f32>(0.22, 0.15, 0.13), twi * 0.62),
        vec3<f32>(0.025, 0.042, 0.082),
        night,
    );
    water_col = mix(water_col, haze_col, fog_factor);

    // Прозрачность мели управляется ползунком `Прозрачность мели`.
    let shallow_a = clamp(u_style.water_shallow_alpha, 0.0, 1.0);
    let base_alpha = clamp(
        mix(shallow_a, 0.97, smoothstep(0.0, 0.24, depth_norm)) + shore_foam * 0.24 + fresnel * 0.06,
        0.0,
        0.98,
    );
    let alpha = base_alpha * shore_alpha;
    return vec4<f32>(finalize_color(water_col, in.screen_uv, in.clip_pos.xy), alpha);
}
