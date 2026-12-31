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
    water_caustics_sss: f32,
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
    var mapped = aces_filmic(max(linear_col, vec3<f32>(0.0)) * 1.12);
    let scurve = mapped * mapped * (vec3<f32>(3.0) - 2.0 * mapped);
    mapped = mix(mapped, scurve, 0.22);
    let lum = dot(mapped, vec3<f32>(0.2126, 0.7152, 0.0722));
    mapped = clamp(mix(vec3<f32>(lum), mapped, 1.12), vec3<f32>(0.0), vec3<f32>(1.0));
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

// --- Бесшовный C∞-шум (для warp/прибоя без прямых швов на GPU) ---

fn organic_fbm(p: vec2<f32>) -> f32 {
    let a = sin(p.x * 1.07 + cos(p.y * 0.93 + 1.3) * 1.10) * cos(p.y * 1.11 - sin(p.x * 0.87 - 0.7) * 1.08);
    let q = mat2x2<f32>(0.766, -0.643, 0.643, 0.766) * (p * 2.15) + vec2<f32>(3.7, -5.2);
    let b = sin(q.x * 1.03 - cos(q.y * 0.99) * 1.02) * cos(q.y * 1.07 + sin(q.x * 0.91) * 0.96);
    let r = mat2x2<f32>(-0.530, 0.848, -0.848, -0.530) * (q * 2.09) + vec2<f32>(-2.1, 4.4);
    let c = sin(r.x * 1.05 + r.y * 0.61) * cos(r.y * 0.97 - r.x * 0.59);
    return clamp(0.5 + a * 0.34 + b * 0.16 + c * 0.08, 0.0, 1.0);
}

// --- Worley / Voronoi кружево (строго для каустик на мели и пузырьковой пены!) ---

fn hash22(p: vec2<f32>) -> vec2<f32> {
    let k = vec2<f32>(
        dot(p, vec2<f32>(127.1, 311.7)),
        dot(p, vec2<f32>(269.5, 183.3)),
    );
    return fract(sin(k) * 43758.5453123);
}

// Возвращает расстояние до ближайшей грани ячейки (`d2 - d1`): 0 на кружевной жилке.
fn worley_edge(p: vec2<f32>, phase: f32) -> f32 {
    let n = floor(p);
    let f = fract(p);
    var md1 = 8.0;
    var md2 = 8.0;
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            let g = vec2<f32>(f32(dx), f32(dy));
            let rnd = hash22(n + g);
            let o = vec2<f32>(0.5) + 0.40 * sin(vec2<f32>(phase) + 6.2831853 * rnd);
            let r = g + o - f;
            let d = dot(r, r);
            if (d < md1) {
                md2 = md1;
                md1 = d;
            } else if (d < md2) {
                md2 = d;
            }
        }
    }
    return sqrt(max(md2, 0.0)) - sqrt(max(md1, 0.0));
}

// Двухслойное искажённое кружево морской пены (не даёт регулярной ячеистой плитки!).
fn sea_lace(p: vec2<f32>, t: f32) -> f32 {
    let warp = vec2<f32>(
        organic_fbm(p * 0.28 + vec2<f32>(t * 0.14, -t * 0.10)),
        organic_fbm(p * 0.28 + vec2<f32>(-t * 0.11 + 5.2, t * 0.13 + 1.9)),
    ) - vec2<f32>(0.5);
    let pw = p + warp * 1.45;
    let e1 = worley_edge(pw * 0.58, t * 0.85);
    let e2 = worley_edge(mat2x2<f32>(0.80, -0.60, 0.60, 0.80) * pw * 1.12 + vec2<f32>(3.1, -4.7), -t * 1.05);
    let web = 1.0 - smoothstep(0.0, 0.26, min(e1, e2 * 1.15));
    let clump = organic_fbm(pw * 0.36 - vec2<f32>(t * 0.12, t * 0.08));
    return clamp(web * (0.45 + 0.55 * clump) + smoothstep(0.68, 0.90, clump) * 0.45, 0.0, 1.0);
}

// --- Облака (синхронно с map.wgsl) ---

fn cloud_density(p: vec2<f32>, t: f32) -> f32 {
    let q = p * 0.0055 + vec2<f32>(t * 0.022, t * 0.011);
    let c1 = sin(q.x * 1.3 + cos(q.y * 1.1) * 1.2) * cos(q.y * 1.4 - sin(q.x * 0.9) * 0.8);
    let c2 = sin(q.x * 2.7 - q.y * 1.9 + t * 0.015) * 0.5;
    return smoothstep(0.22, 0.92, c1 + c2);
}

fn cloud_shadow(p: vec2<f32>, t: f32) -> f32 {
    return mix(1.0, 0.72, cloud_density(p, t));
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

// Мягкие, читаемые тени от островов и обрывов на всей толще воды.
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

// --- Слой 1: 6 неортогональных аналитических волн Gerstner + 2 перекрёстные ряби ---
// Возвращает vec3(dh_dx, dh_dz, crest_h_0_1). Полностью C∞ (без трещин и сетки!).

fn gerstner_wave(
    p: vec2<f32>,
    dir: vec2<f32>,
    freq: f32,
    amp: f32,
    steepness: f32,
    speed: f32,
    warp: f32,
    t: f32,
) -> vec3<f32> {
    let ph = dot(p, dir) * freq + t * speed + warp;
    let s = sin(ph) * 0.5 + 0.5;
    let h = pow(max(s, 0.0001), steepness);
    let dh_dp = 0.5 * steepness * pow(max(s, 0.0001), max(steepness - 1.0, 0.0)) * cos(ph);
    let g = dir * (dh_dp * freq * amp);
    return vec3<f32>(g.x, g.y, h * amp);
}

fn sample_wave_field(p: vec2<f32>, t: f32, ripple_scale: f32, dist_fade: f32, night: f32) -> vec3<f32> {
    let s = max(ripple_scale, 0.25);
    // Плавный C∞ изгиб фаз, чтобы не было длинных прямых линеек и сетки точек.
    let w1 = sin(p.x * 0.021 * s + cos(p.y * 0.019 * s + t * 0.16) * 1.4) * 1.35;
    let w2 = cos(p.y * 0.026 * s - sin(p.x * 0.023 * s - t * 0.13) * 1.2) * 1.15;
    let w3 = sin((p.x * 0.72 - p.y * 0.69) * 0.029 * s + t * 0.11) * 1.05;

    var grad = vec2<f32>(0.0);
    var crest_acc = 0.0;
    var amp_sum = 0.0;

    // 6 неортогональных Gerstner-волн: доминирующая зыбь + перекрёстные свалы.
    let g1 = gerstner_wave(p, vec2<f32>(0.914, 0.406), 0.118 * s, 1.18, 2.2, 1.15, w1, t);
    let g2 = gerstner_wave(p, vec2<f32>(-0.515, 0.857), 0.157 * s, 0.92, 2.1, 1.42, -w2, t);
    let g3 = gerstner_wave(p, vec2<f32>(0.292, -0.956), 0.211 * s, 0.74, 2.0, 1.68, w3, t);
    let g4 = gerstner_wave(p, vec2<f32>(-0.848, -0.530), 0.289 * s, 0.56, 1.9, 1.94, w2 * 0.8, t);
    let g5 = gerstner_wave(p, vec2<f32>(0.629, -0.777), 0.377 * s, 0.42, 1.8, 2.28, -w1 * 0.7, t);
    let g6 = gerstner_wave(p, vec2<f32>(-0.191, 0.982), 0.487 * s, 0.31, 1.7, 2.61, w3 * 0.6, t);
    let g_sum = g1 + g2 + g3 + g4 + g5 + g6;
    grad += g_sum.xy * 1.95;
    crest_acc += g_sum.z;
    amp_sum += 1.18 + 0.92 + 0.74 + 0.56 + 0.42 + 0.31;

    // 2 повёрнутых скроллящихся слоя высокочастотной ряби (углы ~118°, масштабы 1.0 и 2.3).
    // Работают на стандартном зуме, гаснут только при сильном отдалении в бумажную карту!
    let r_w = dist_fade * mix(1.0, 0.72, night);
    if (r_w > 0.01) {
        let p_r1 = mat2x2<f32>(0.883, -0.469, 0.469, 0.883) * (p * s) + vec2<f32>(w1 * 0.6, w2 * 0.5);
        let p_r2 = mat2x2<f32>(-0.438, -0.899, 0.899, -0.438) * (p * s) + vec2<f32>(-w2 * 0.4, w3 * 0.5);
        let r1a = gerstner_wave(p_r1, vec2<f32>(0.97, 0.24), 0.72, 0.16 * r_w, 1.5, 2.85, 0.0, t);
        let r1b = gerstner_wave(p_r1, vec2<f32>(-0.32, 0.95), 0.94, 0.12 * r_w, 1.5, 3.20, 0.0, t);
        let r2a = gerstner_wave(p_r2, vec2<f32>(0.82, -0.57), 1.65, 0.075 * r_w, 1.4, 3.75, 0.0, t);
        let r2b = gerstner_wave(p_r2, vec2<f32>(-0.64, -0.77), 2.18, 0.052 * r_w, 1.4, 4.15, 0.0, t);
        grad += (r1a.xy + r1b.xy + r2a.xy + r2b.xy) * 2.10;
        crest_acc += (r1a.z + r1b.z + r2a.z + r2b.z) * 0.35;
        amp_sum += (0.16 + 0.12 + 0.075 + 0.052) * r_w * 0.35;
    }

    let crest = clamp(crest_acc / max(amp_sum, 0.001), 0.0, 1.0);
    return vec3<f32>(grad.x, grad.y, crest);
}

// --- Слой 2: Небесный купол с тёплым горизонтом и плывущими облаками для отражений ---

fn sample_sky_reflection(refl: vec3<f32>, sun_dir: vec3<f32>, p: vec2<f32>, t: f32) -> vec3<f32> {
    let up_t = clamp(refl.y, 0.0, 1.0);
    let night = u_style.night_factor;
    let twi = u_style.twilight_factor;

    let day_hor = vec3<f32>(0.48, 0.62, 0.74);
    let day_zen = vec3<f32>(0.055, 0.16, 0.34);
    let twi_hor = vec3<f32>(0.92, 0.42, 0.21);
    let twi_zen = vec3<f32>(0.09, 0.10, 0.24);
    let night_hor = vec3<f32>(0.055, 0.09, 0.175);
    let night_zen = vec3<f32>(0.014, 0.024, 0.058);

    let hor = mix(mix(day_hor, twi_hor, twi), night_hor, night);
    let zen = mix(mix(day_zen, twi_zen, twi), night_zen, night);
    var sky = mix(hor, zen, pow(up_t, 0.56));

    // Тёплый солнечный / лунный ореол у горизонта.
    let sun_dot = max(dot(normalize(refl), sun_dir), 0.0);
    let sun_col = mix(
        mix(vec3<f32>(1.28, 0.96, 0.64), vec3<f32>(1.52, 0.60, 0.24), twi),
        vec3<f32>(0.38, 0.52, 0.86),
        night,
    );
    sky += sun_col * (pow(sun_dot, 8.0) * 0.30 + pow(sun_dot, 54.0) * 0.75) * u_style.sun_intensity;

    // Плывущие силуэты облаков на отражённом луче R.
    let cloud_p = p + refl.xz * (260.0 / max(refl.y + 0.32, 0.32));
    let cd = smoothstep(0.42, 0.82, organic_fbm(cloud_p * 0.0085 + vec2<f32>(t * 0.032, t * 0.014)));
    let cloud_col = mix(
        mix(vec3<f32>(0.78, 0.82, 0.86), vec3<f32>(0.96, 0.62, 0.42), twi),
        vec3<f32>(0.08, 0.11, 0.18),
        night,
    );
    sky = mix(sky, cloud_col, cd * 0.38 * (1.0 - up_t * 0.30));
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
    let p = in.world_pos.xz;
    let t = u_cam.elapsed_secs;
    let paper_t = compute_paper_blend();
    let frag_dist = length(u_cam.camera_pos.xyz - in.world_pos);
    // НЕ глушим волны на рабочем зуме (700..900)! Затухание включается ближе к бумажной карте.
    let dist_fade = 1.0 - smoothstep(920.0, 1620.0, frag_dist);
    let night = u_style.night_factor;
    let twi = u_style.twilight_factor;

    // Предварительный расчёт волн для нормали и псевдо-преломления берега/отмели.
    let wf = sample_wave_field(p, t, u_style.water_ripple_scale, dist_fade, night);
    let n_scale = u_style.water_wave_strength * 1.45 * (1.0 - paper_t * 0.90);
    let n = normalize(vec3<f32>(-wf.x * n_scale, 1.0, -wf.y * n_scale));
    let crest = wf.z;

    // Слой 4: лёгкое преломление координат глубины и дна от нормали волн.
    let inv_w = 1.0 / max(f32(u_cam.map_width), 1.0);
    let inv_h = 1.0 / max(f32(u_cam.map_height), 1.0);
    let h_raw_exact = sample_height_raw_bilinear(in.uv);
    let edge_sway = (organic_fbm(p * 0.095 + vec2<f32>(t * 0.09, -t * 0.06)) - 0.5) * 90.0;
    let depth_raw = (sea_f - h_raw_exact) + edge_sway;
    if (depth_raw < -110.0) {
        discard;
    }
    let shore_alpha = smoothstep(-48.0, 185.0, depth_raw);
    let d_surf = max(depth_raw, 0.0);
    let depth_norm = clamp(d_surf / max(sea_f, 1.0), 0.0, 1.0);

    let refr_uv = clamp(
        in.uv + n.xz * (vec2<f32>(inv_w, inv_h) * 2.2 * clamp(depth_norm * 5.0, 0.0, 1.0) * (1.0 - paper_t)),
        vec2<f32>(0.0),
        vec2<f32>(1.0),
    );
    let h_refr = sample_height_raw_bilinear(refr_uv);
    let depth_refr = clamp(max(sea_f - h_refr, 0.0) / max(sea_f, 1.0), 0.0, 1.0);

    let view_dir = normalize(u_cam.camera_pos.xyz - in.world_pos);
    let sun_dir = sun_direction();
    let half_vec = normalize(sun_dir + view_dir);
    let cloud = cloud_shadow(p, t);
    let terrain_shadow = compute_water_terrain_shadow(in.uv, in.world_pos.y, sun_dir);
    let lit_mask = cloud * terrain_shadow;

    // --- Сохраняем хорошую базовую палитру: тёмный петроль → мягкая бирюзовая отмель ---
    let optical_depth = depth_refr * 4.5;
    let transmittance = exp(-optical_depth * vec3<f32>(3.0, 1.38, 0.90));

    let col_shallow = vec3<f32>(0.055, 0.210, 0.215); // мягкая выраженная бирюзовая отмель
    let col_mid     = vec3<f32>(0.018, 0.088, 0.132); // спокойный slate-teal
    let col_deep    = vec3<f32>(0.004, 0.022, 0.052); // тёмный глубокий петроль

    let d_curve = 1.0 - exp(-depth_refr * 4.8);
    var water_tint = mix(col_shallow, col_mid, smoothstep(0.0, 0.34, d_curve));
    water_tint = mix(water_tint, col_deep, smoothstep(0.28, 0.92, d_curve));

    // Рельефный объём зыби: солнечные склоны заметно светлее, впадины — глубокий петроль!
    let wave_ndl = clamp(dot(n, sun_dir) * 0.5 + 0.5, 0.0, 1.0);
    let wave_lit = mix(0.68, 1.38, smoothstep(0.18, 0.82, wave_ndl));
    water_tint *= mix(1.0, wave_lit, clamp(u_style.water_wave_strength, 0.0, 1.4) * (1.0 - paper_t * 0.88));

    // --- Слой 4: Песчаное дно + двухслойная анимированная Voronoi-каустика с RGB-дисперсией ---
    let bed_p = p + n.xz * (3.6 * clamp(depth_norm * 5.0, 0.0, 1.0)) * (1.0 - paper_t);
    let sand_col = vec3<f32>(0.29, 0.24, 0.16);
    let silt_col = vec3<f32>(0.045, 0.100, 0.105);
    let bed_n = organic_fbm(bed_p * 0.09);
    var bed_col = mix(sand_col, silt_col, clamp(depth_refr * 5.8 + bed_n * 0.26, 0.0, 1.0));

    let caust_mask = exp(-depth_norm * 10.5)
        * smoothstep(0.08, 0.62, shore_alpha)
        * (1.0 - paper_t * 0.88)
        * u_style.water_caustics_sss;
    if (caust_mask > 0.01) {
        let cp = bed_p * 0.26;
        let er = min(worley_edge(cp + vec2<f32>(0.06, 0.02), t * 1.18), worley_edge(cp * 1.35 + vec2<f32>(2.4, -1.7), -t * 0.96));
        let eg = min(worley_edge(cp, t * 1.18), worley_edge(cp * 1.35 + vec2<f32>(2.34, -1.72), -t * 0.96));
        let eb = min(worley_edge(cp - vec2<f32>(0.06, 0.03), t * 1.18), worley_edge(cp * 1.35 + vec2<f32>(2.28, -1.75), -t * 0.96));
        let c_r = pow(clamp(1.0 - er * 2.8, 0.0, 1.0), 3.0);
        let c_g = pow(clamp(1.0 - eg * 2.8, 0.0, 1.0), 3.0);
        let c_b = pow(clamp(1.0 - eb * 2.8, 0.0, 1.0), 3.0);
        let caust_rgb = vec3<f32>(c_r * 0.26, c_g * 0.42, c_b * 0.48);
        bed_col += caust_rgb * caust_mask * lit_mask * u_style.sun_intensity;
    }

    var water_col = mix(water_tint, bed_col * (0.44 + 0.56 * lit_mask), clamp(transmittance.g * 0.54, 0.0, 0.56));

    // --- Слой 3: Яркий бирюзово-изумрудный SSS-просвет в гребнях волн ---
    let sss_view = pow(max(dot(view_dir, -sun_dir + n * 0.55), 0.0), 3.0);
    let sss_crest = smoothstep(0.46, 0.88, crest);
    let sss_depth = 0.55 + 0.45 * exp(-depth_norm * 4.0);
    let sss = (sss_view * 0.95 + 0.14 * smoothstep(0.55, 0.92, crest) * wave_ndl)
        * sss_crest
        * sss_depth
        * lit_mask
        * u_style.water_caustics_sss
        * (1.0 - night * 0.86)
        * (1.0 - paper_t * 0.90);
    water_col += vec3<f32>(0.025, 0.260, 0.245) * sss * u_style.sun_intensity;

    // Контактное затемнение прямо под островами и скалами.
    let coastal_ao = 1.0 - (1.0 - smoothstep(0.0, 300.0, d_surf)) * 0.34;
    water_col *= coastal_ao;

    // --- Слой 2: Fresnel (Schlick F0=0.032) с отражением неба и облаков ---
    let refl = reflect(-view_dir, n);
    let sky_col = sample_sky_reflection(refl, sun_dir, p, t);
    let ndv = clamp(dot(n, view_dir), 0.0, 1.0);
    let fresnel = 0.032 + (1.0 - 0.032) * pow(max(1.0 - ndv, 0.0), 3.8);
    let refl_vis = mix(0.42, 1.0, terrain_shadow);
    let refl_strength = clamp(fresnel * 0.72, 0.035, 0.58) * refl_vis * (1.0 - paper_t * 0.82);
    water_col = mix(water_col, sky_col, refl_strength);

    // Холодные тени от островов, скал и облаков.
    let shadow_tint = mix(vec3<f32>(0.26, 0.35, 0.54), vec3<f32>(1.0), terrain_shadow);
    let cloud_tint = mix(vec3<f32>(0.74, 0.78, 0.86), vec3<f32>(1.0), cloud);
    water_col *= shadow_tint * cloud_tint;

    // --- Слой 2: Двойной «мокрый» блик солнца/луны ---
    let day_sun = vec3<f32>(1.24, 0.98, 0.68) * u_style.sun_intensity;
    let twi_sun = vec3<f32>(1.56, 0.58, 0.24) * u_style.sun_intensity;
    let moon_col = vec3<f32>(0.36, 0.50, 0.86) * max(u_style.sun_intensity * 0.60, 0.56);
    let sun_col = mix(mix(day_sun, twi_sun, twi), moon_col, night);
    water_col *= mix(1.0, 0.44, night);

    let ndh = max(dot(n, half_vec), 0.0);
    // Lobe 1: острые искры/зайчики на гребнях (roughness ~0.05..0.07).
    let spec_sharp = pow(ndh, 240.0) * 1.65 + pow(ndh, 96.0) * 0.48;
    // Lobe 2: широкий шёлковый отблеск объёма зыби (roughness ~0.22..0.28).
    let spec_broad = pow(ndh, 24.0) * 0.20;
    let spec_total = clamp(spec_sharp + spec_broad, 0.0, 2.2) * u_style.water_specular_strength;
    water_col += sun_col * spec_total * lit_mask * (1.0 - paper_t * 0.92);

    // --- Слой 5: 2–3 накатывающие К БЕРЕГУ волны прибоя + кружево Worley + редкие острые барашки ---
    let foam_ctrl = clamp(u_style.water_foam_strength, 0.0, 1.5);
    if (foam_ctrl > 0.005) {
        let lace = sea_lace(p * 0.52, t);
        let warp_f = organic_fbm(p * 0.055 + vec2<f32>(t * 0.06, -t * 0.04));
        let warp_d = d_surf + (warp_f - 0.5) * 620.0;

        // 1. Живая кружевная кромка прямо у пляжа (плавно растворяется на песке).
        let rim_band = (1.0 - smoothstep(10.0, 280.0 + warp_f * 180.0, d_surf))
            * smoothstep(0.08, 0.56, shore_alpha);
        let edge_rim = rim_band * (0.35 + 0.65 * lace) * smoothstep(0.18, 0.72, lace + 0.16);

        // 2. 2–3 плавно накатывающие К БЕРЕГУ волны (знак `+ t`: гребень идёт к d_surf = 0!).
        let surf_zone = smoothstep(55.0, 280.0, d_surf)
            * (1.0 - smoothstep(1050.0, 2550.0 + warp_f * 500.0, d_surf))
            * smoothstep(0.18, 0.70, shore_alpha);
        let surf_ph1 = warp_d * 0.0082 + t * 1.48;
        let surf_ph2 = warp_d * 0.0056 + t * 1.05 + 2.35;
        let s_wave1 = pow(sin(surf_ph1) * 0.5 + 0.5, 3.2);
        let s_wave2 = pow(sin(surf_ph2) * 0.5 + 0.5, 3.8) * 0.72;
        let surf_break = smoothstep(0.18, 0.78, warp_f * 0.55 + lace * 0.65);
        let surf_foam = surf_zone * clamp(s_wave1 + s_wave2, 0.0, 1.0) * (0.28 + 0.72 * lace) * surf_break;

        // 3. Редкие, резкие, кружевные белые прожилки на пиках самых высоких волн в открытом море.
        let crest_peak = smoothstep(0.70, 0.89, crest);
        let sharp_lace = smoothstep(0.58, 0.84, lace);
        let open_caps = crest_peak * sharp_lace * smoothstep(0.09, 0.25, depth_norm) * 0.52;

        let foam = clamp((edge_rim * 0.90 + surf_foam * 0.92 + open_caps) * foam_ctrl, 0.0, 1.0)
            * (1.0 - paper_t * 0.74);

        let foam_day = vec3<f32>(0.84, 0.91, 0.94);
        let foam_twi = vec3<f32>(0.92, 0.70, 0.56);
        let foam_night = vec3<f32>(0.26, 0.36, 0.50);
        let foam_base = mix(mix(foam_day, foam_twi, twi * 0.54), foam_night, night);
        let foam_lit = foam_base * mix(vec3<f32>(0.44, 0.52, 0.68), vec3<f32>(1.0), terrain_shadow)
            * (0.80 + 0.20 * cloud);
        water_col = mix(water_col, foam_lit, foam * 0.82);
    }

    // --- Бумажная морская карта (только в режиме отдаления paper_t!) ---
    if (paper_t > 0.01) {
        let paper_sea = mix(vec3<f32>(0.12, 0.22, 0.27), vec3<f32>(0.05, 0.10, 0.15), d_curve);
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
        var map_sea = mix(paper_sea, vec3<f32>(0.21, 0.31, 0.37), coast_rings * 0.34);
        map_sea = mix(map_sea, vec3<f32>(0.18, 0.27, 0.33), grid_line * 0.22);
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
        mix(vec3<f32>(0.14, 0.22, 0.32), vec3<f32>(0.22, 0.15, 0.13), twi * 0.62),
        vec3<f32>(0.025, 0.042, 0.082),
        night,
    );
    water_col = mix(water_col, haze_col, fog_factor);

    let shallow_a = clamp(u_style.water_shallow_alpha, 0.0, 1.0);
    let base_alpha = clamp(
        mix(shallow_a, 0.97, smoothstep(0.0, 0.22, depth_norm)) + fresnel * 0.08,
        0.0,
        0.98,
    );
    let alpha = base_alpha * shore_alpha;
    return vec4<f32>(finalize_color(water_col, in.screen_uv, in.clip_pos.xy), alpha);
}
