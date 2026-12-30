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

// Должно совпадать с height.rs::visual_height_norm.
fn visual_height_norm(h_norm: f32, sea_norm: f32) -> f32 {
    if (h_norm <= sea_norm) {
        return h_norm;
    }
    let span = max(1.0 - sea_norm, 0.0001);
    let t = clamp((h_norm - sea_norm) / span, 0.0, 1.0);
    let curved = t * 0.72 + pow(t, 2.35) * 0.92;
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

    let hx0 = mix(h00, h10, tx);
    let hx1 = mix(h01, h11, tx);
    return mix(hx0, hx1, ty);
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

// Честная мировая нормаль и кривизна/AO через центральные разности.
fn sample_world_normal_and_ao(uv: vec2<f32>, hc_world_y: f32) -> vec4<f32> {
    let inv_w = 1.0 / max(f32(u_cam.map_width), 1.0);
    let inv_h = 1.0 / max(f32(u_cam.map_height), 1.0);
    let step = 1.5;

    let hl = sample_visual_world_y(uv + vec2<f32>(-step * inv_w, 0.0));
    let hr = sample_visual_world_y(uv + vec2<f32>(step * inv_w, 0.0));
    let hu = sample_visual_world_y(uv + vec2<f32>(0.0, -step * inv_h));
    let hd = sample_visual_world_y(uv + vec2<f32>(0.0, step * inv_h));

    // Разность высот в мировых единицах / шаг в тех же мировых единицах (2 * step).
    let n = normalize(vec3<f32>(hl - hr, step * 2.0, hu - hd));

    let avg_nb = (hl + hr + hu + hd) * 0.25;
    let curv = clamp((hc_world_y - avg_nb) / 1.45, -1.0, 1.0);
    let ao = clamp(1.0 + curv * 0.44 * u_style.ao_strength, 0.42, 1.18);
    return vec4<f32>(n, ao);
}

// Короткий направленный raymarch теней (8 шагов в сторону солнца по visual_height).
fn compute_terrain_shadow(uv: vec2<f32>, origin_y: f32, sun_dir: vec3<f32>) -> f32 {
    let inv_w = 1.0 / max(f32(u_cam.map_width), 1.0);
    let inv_h = 1.0 / max(f32(u_cam.map_height), 1.0);
    let dir_xz = sun_dir.xz;
    let dir_len = length(dir_xz);
    if (dir_len < 0.001 || sun_dir.y <= 0.02) {
        return 0.35;
    }
    let ray_xz = dir_xz / dir_len;
    let slope_y = sun_dir.y / dir_len;

    let dists = array<f32, 8>(2.2, 5.2, 9.5, 15.0, 22.0, 31.0, 42.0, 56.0);
    var shadow_occ = 0.0;
    for (var i = 0u; i < 8u; i = i + 1u) {
        let d = dists[i];
        let suv = uv + vec2<f32>(ray_xz.x * d * inv_w, ray_xz.y * d * inv_h);
        if (suv.x < 0.0 || suv.x > 1.0 || suv.y < 0.0 || suv.y > 1.0) {
            break;
        }
        let sample_y = sample_visual_world_y(suv);
        let ray_y = origin_y + d * slope_y;
        let occ = (sample_y - ray_y) / (0.85 + d * 0.08);
        if (occ > 0.0) {
            shadow_occ = max(shadow_occ, clamp(occ, 0.0, 1.0));
        }
    }
    return mix(1.0, 0.24, shadow_occ);
}

fn macro_noise(p: vec2<f32>) -> f32 {
    let n1 = sin(p.x * 0.017 + p.y * 0.011) * cos(p.y * 0.019 - p.x * 0.008);
    let n2 = sin(p.x * 0.043 - p.y * 0.031 + 1.4) * cos(p.y * 0.037 + p.x * 0.023 - 0.7);
    let n3 = sin(p.x * 0.091 + p.y * 0.067 - 2.1);
    return n1 * 0.50 + n2 * 0.34 + n3 * 0.16;
}

fn sample_biome_antitiled(uv_base: vec2<f32>, layer: i32) -> vec4<f32> {
    let s1 = textureSample(t_biome_albedo, s_biome, uv_base * 0.038, layer);
    let rot = mat2x2<f32>(0.7986, -0.6018, 0.6018, 0.7986);
    let uv2 = (rot * uv_base) * 0.014 + vec2<f32>(0.31, 0.57);
    let s2 = textureSample(t_biome_albedo, s_biome, uv2, layer);
    let blend_w = 0.5 + 0.5 * macro_noise(uv_base * 0.7);
    let mixed = mix(s1, s2, 0.32 + 0.28 * blend_w);
    return vec4<f32>(srgb_to_linear(mixed.rgb), mixed.a);
}

fn sample_biome_normal_antitiled(uv_base: vec2<f32>, layer: i32) -> vec3<f32> {
    let n1 = textureSample(t_biome_normal, s_biome, uv_base * 0.038, layer).rgb * 2.0 - 1.0;
    let rot = mat2x2<f32>(0.7986, -0.6018, 0.6018, 0.7986);
    let uv2 = (rot * uv_base) * 0.014 + vec2<f32>(0.31, 0.57);
    let n2 = textureSample(t_biome_normal, s_biome, uv2, layer).rgb * 2.0 - 1.0;
    return normalize(mix(n1, n2, 0.42));
}

fn sample_rock_triplanar(world_pos: vec3<f32>, n_geom: vec3<f32>) -> vec4<f32> {
    let w = pow(abs(n_geom), vec3<f32>(4.0));
    let wsum = max(w.x + w.y + w.z, 1e-4);
    let nw = w / wsum;
    let scale = 0.042;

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
    var out: VertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.normal = in.normal;
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let sun_dir = sun_direction();
    let paper_t = compute_paper_blend();

    // Чистый матовый срез диорамы по 4 бортам (без растянутых текстур поверхности).
    if (abs(in.normal.y) < 0.05) {
        let n = normalize(in.normal);
        let depth_t = clamp((in.world_pos.y + 4.0) / 36.0, 0.0, 1.0);
        let bottom_col = vec3<f32>(0.010, 0.013, 0.018);
        let top_col = vec3<f32>(0.044, 0.046, 0.050);
        let band = 0.94 + 0.06 * sin(in.world_pos.y * 0.48);
        let wall_base = mix(bottom_col, top_col, pow(depth_t, 0.72)) * band;
        let ndl = max(dot(n, sun_dir), 0.0);
        let lit = wall_base * (0.48 + ndl * 0.42 * u_style.sun_intensity);
        return vec4<f32>(finalize_color(lit), 1.0);
    }

    let wf = f32(u_cam.map_width);
    let hf = f32(u_cam.map_height);
    let max_x = i32(u_cam.map_width) - 1;
    let max_y = i32(u_cam.map_height) - 1;
    let px = clamp(i32(in.uv.x * wf), 0, max_x);
    let py = clamp(i32(in.uv.y * hf), 0, max_y);

    let pid = textureLoad(t_provinces, vec2<i32>(px, py), 0).r;
    let pdata = b_provinces[pid];
    let owner = pdata.info.x;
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
    var albedo_lin = vec3<f32>(0.02, 0.08, 0.14);
    var detail_n = vec3<f32>(0.0, 0.0, 1.0);
    var tex_height = 0.5;
    var spec_weight = 0.04;
    var shadow = 1.0;

    if (is_sea) {
        let depth = clamp((sea_f - h_raw) / max(sea_f, 1.0), 0.0, 1.0);
        albedo_lin = mix(vec3<f32>(0.032, 0.12, 0.16), vec3<f32>(0.008, 0.028, 0.062), pow(depth, 0.7));
        spec_weight = 0.01;
    } else {
        let elev = clamp((h_raw - sea_f) / max(65535.0 - sea_f, 1.0), 0.0, 1.0);
        shadow = compute_terrain_shadow(in.uv, world_y, sun_dir);

        let s_plains = sample_biome_antitiled(in.world_pos.xz, 0);
        let s_swamp = sample_biome_antitiled(in.world_pos.xz, 1);
        let s_hills = sample_biome_antitiled(in.world_pos.xz, 2);
        let s_rock = sample_rock_triplanar(in.world_pos, n_geom);
        let s_shore = sample_biome_antitiled(in.world_pos.xz, 4);

        // Живая калибровка природных биомов в линейном пространстве.
        let plains_lush = mix(vec3<f32>(0.082, 0.142, 0.048), vec3<f32>(0.152, 0.168, 0.064), smoothstep(0.05, 0.36, elev));
        let plains_col = mix(s_plains.rgb, plains_lush, 0.55);

        let swamp_col = mix(s_swamp.rgb, vec3<f32>(0.048, 0.072, 0.040), 0.58);
        let hills_col = mix(s_hills.rgb, vec3<f32>(0.175, 0.145, 0.072), 0.45);

        // Геологические горизонтальные слои (strata) на крутых скалах.
        let strata_wave = sin(world_y * 0.58 + m_noise * 3.4);
        let strata_band = 0.74 + 0.26 * smoothstep(-0.35, 0.55, strata_wave);
        let slate_base = vec3<f32>(0.088, 0.086, 0.092);
        let rock_col = mix(s_rock.rgb * 0.78, slate_base, 0.42) * strata_band;

        let shore_col = mix(s_shore.rgb, vec3<f32>(0.24, 0.20, 0.13), 0.38);

        let shore_w = (1.0 - smoothstep(0.0, 1950.0, max(h_raw - sea_f, 0.0))) * 1.45;
        let rock_w = smoothstep(0.18, 0.42, slope) * 2.2
            + select(0.0, 0.85, terrain == 3u)
            + smoothstep(0.46, 0.72, elev) * 0.75;
        let swamp_w = select(0.0, 1.35, terrain == 4u) * (1.0 - smoothstep(0.08, 0.26, slope));
        let hills_w = select(0.0, 1.15, terrain == 2u) + smoothstep(0.18, 0.46, elev) * 0.48;
        let plains_w = select(0.25, 1.20, terrain == 1u) * (1.0 - smoothstep(0.32, 0.58, elev));

        let hc = max(u_style.relief_contrast, 0.2);
        let w0 = plains_w * (0.25 + s_plains.a * hc);
        let w1 = swamp_w * (0.25 + s_swamp.a * hc);
        let w2 = hills_w * (0.25 + s_hills.a * hc);
        let w3 = rock_w * (0.25 + s_rock.a * hc);
        let w4 = shore_w * (0.28 + s_shore.a * hc);
        let wsum = max(w0 + w1 + w2 + w3 + w4, 1e-4);

        albedo_lin = (plains_col * w0 + swamp_col * w1 + hills_col * w2 + rock_col * w3 + shore_col * w4) / wsum;
        tex_height = (s_plains.a * w0 + s_swamp.a * w1 + s_hills.a * w2 + s_rock.a * w3 + s_shore.a * w4) / wsum;

        let n_plains = sample_biome_normal_antitiled(in.world_pos.xz, 0);
        let n_swamp = sample_biome_normal_antitiled(in.world_pos.xz, 1);
        let n_hills = sample_biome_normal_antitiled(in.world_pos.xz, 2);
        let n_rock = sample_biome_normal_antitiled(in.world_pos.xz, 3);
        let n_shore = sample_biome_normal_antitiled(in.world_pos.xz, 4);
        detail_n = normalize((n_plains * w0 + n_swamp * w1 + n_hills * w2 + n_rock * w3 + n_shore * w4) / wsum);

        // Макро-вариация фактуры (~±12%), чтобы континенты не смотрелись однотонными.
        albedo_lin *= 1.0 + m_noise * 0.12;

        // Узкая полоса мокрой потемневшей земли чуть выше sea_level.
        let wet_rim = 1.0 - smoothstep(0.0, 950.0, max(h_raw - sea_f, 0.0));
        albedo_lin = mix(albedo_lin, albedo_lin * 0.56, wet_rim * 0.72);

        // Снежная шапка с маской наклона (сходит с почти вертикальных стен).
        let snow_mask = smoothstep(0.56, 0.76, elev) * (1.0 - smoothstep(0.28, 0.54, slope));
        albedo_lin = mix(albedo_lin, vec3<f32>(0.68, 0.73, 0.80), snow_mask * 0.88 * (1.0 - paper_t * 0.55));

        spec_weight = clamp((w3 * 0.22 + w4 * 0.30 + w1 * 0.24) / wsum + wet_rim * 0.28, 0.04, 0.52);

        // Тонкие топографические линии (изолинии) на холмах и горах.
        let contour_dist = abs(fract(world_y * 0.16) - 0.5);
        let contour_aa = max(fwidth(world_y * 0.16) * 1.15, 0.015);
        let contour_line = 1.0 - smoothstep(0.03 - contour_aa, 0.03 + contour_aa, contour_dist);
        let contour_mask = smoothstep(0.14, 0.34, elev) * mix(0.10, 0.28, paper_t);
        albedo_lin = mix(albedo_lin, vec3<f32>(0.025, 0.020, 0.016), contour_line * contour_mask);

        // Режим карты: 0 = Ландшафт, 1 = Смешанный (пограничная полоса), 2 = Политика.
        let pol_lin = srgb_to_linear(pdata.color.rgb);
        let mode_id = i32(round(u_style.map_mode));
        var pol_strength = 0.0;
        if (mode_id == 1) {
            let border_band = sample_border_band_bilinear(in.uv);
            let inner_wash = 0.14;
            let base_band = mix(inner_wash, 0.92, pow(border_band, 0.65));
            pol_strength = u_style.political_opacity * base_band;
            pol_strength = mix(pol_strength, max(pol_strength, 0.52 * mix(0.45, 1.0, border_band)), paper_t);
        } else if (mode_id >= 2) {
            pol_strength = mix(u_style.political_opacity, max(u_style.political_opacity, 0.78), paper_t);
        }

        if (pol_strength > 0.001) {
            let ov = overlay_blend(clamp(albedo_lin * 1.35, vec3<f32>(0.0), vec3<f32>(1.0)), pol_lin);
            let blended = mix(pol_lin * mix(0.75, 1.22, tex_height), ov, 0.42);
            albedo_lin = mix(albedo_lin, blended, clamp(pol_strength, 0.0, 0.92));
        }
    }

    // Тонкая внутренняя граница между провинциями одного владельца + чёткий контур выделения.
    let uv_grad = max(fwidth(in.uv.x) * wf, fwidth(in.uv.y) * hf);
    let aa_fade = clamp(1.25 / max(uv_grad, 0.65), 0.28, 0.92);

    let id_l = textureLoad(t_provinces, vec2<i32>(max(px - 1, 0), py), 0).r;
    let id_r = textureLoad(t_provinces, vec2<i32>(min(px + 1, max_x), py), 0).r;
    let id_u = textureLoad(t_provinces, vec2<i32>(px, max(py - 1, 0)), 0).r;
    let id_d = textureLoad(t_provinces, vec2<i32>(px, min(py + 1, max_y)), 0).r;

    var inner_edge = false;
    var sel_rim = false;
    var hov_rim = false;
    let neighbors = array<u32, 4>(id_l, id_r, id_u, id_d);
    for (var i = 0u; i < 4u; i = i + 1u) {
        let nid = neighbors[i];
        if (nid != pid) {
            if (pid == u_cam.selected_id) {
                sel_rim = true;
            }
            if (pid == u_cam.hovered_id) {
                hov_rim = true;
            }
            let ndata = b_provinces[nid];
            let n_sea = ndata.info.y == 1u;
            if (n_sea == is_sea && (is_sea || ndata.info.x == owner)) {
                inner_edge = true;
            }
        }
    }

    if (inner_edge) {
        if (is_sea) {
            albedo_lin = mix(albedo_lin, vec3<f32>(0.05, 0.12, 0.17), 0.22 * aa_fade);
        } else {
            albedo_lin = mix(albedo_lin, vec3<f32>(0.025, 0.022, 0.020), 0.34 * aa_fade);
        }
    }

    if (pid == u_cam.selected_id) {
        let gold = srgb_to_linear(vec3<f32>(1.0, 0.88, 0.40));
        albedo_lin = mix(albedo_lin, gold, select(0.20, 0.72, sel_rim));
    } else if (pid == u_cam.hovered_id) {
        let glow = vec3<f32>(0.94, 0.92, 0.85);
        albedo_lin = mix(albedo_lin, glow, select(0.08, 0.45, hov_rim));
    }

    // Финальная нормаль с учётом detail-нормалей.
    let detail_strength = (0.50 * u_style.relief_contrast) * (1.0 - paper_t * 0.85);
    let n = normalize(vec3<f32>(
        n_geom.x + detail_n.x * detail_strength,
        n_geom.y,
        n_geom.z + detail_n.y * detail_strength,
    ));

    // Контрастное освещение: тёплое солнце + холодный небесный fill + raymarch тени.
    let view_dir = normalize(u_cam.camera_pos.xyz - in.world_pos);
    let half_vec = normalize(sun_dir + view_dir);
    let ndl = max(dot(n, sun_dir), 0.0);
    let sun_col = vec3<f32>(1.00, 0.86, 0.68) * u_style.sun_intensity;
    let sky_fill = vec3<f32>(0.18, 0.27, 0.44);
    let ground_fill = vec3<f32>(0.08, 0.075, 0.07);
    let hemi = mix(ground_fill, sky_fill, clamp(n.y * 0.5 + 0.5, 0.0, 1.0));

    let shininess = mix(16.0, 48.0, tex_height);
    let spec = pow(max(dot(n, half_vec), 0.0), shininess) * spec_weight * u_style.sun_intensity * shadow * (1.0 - paper_t);

    let lit_3d = albedo_lin * (hemi + sun_col * ndl * shadow * 1.15) * ao + sun_col * spec * 0.45;

    // Пергаментный стиль бумажной карты при отдалении.
    let parchment_grain = 0.94 + 0.06 * macro_noise(in.world_pos.xz * 2.2);
    let paper_col = albedo_lin
        * vec3<f32>(1.10, 1.03, 0.92)
        * mix(0.68, 1.05, clamp(n_geom.y * 0.5 + 0.5, 0.0, 1.0))
        * parchment_grain
        * mix(1.0, ao, 0.42);
    var final_lin = mix(lit_3d, paper_col, paper_t);

    // Воздушная дымка (нормализованный слайдер fog_strength: 0..1 → 0..0.0014).
    let frag_dist = length(u_cam.camera_pos.xyz - in.world_pos);
    let fog_density = u_style.fog_strength * 0.0014;
    let fog_factor = (1.0 - exp(-frag_dist * fog_density)) * (1.0 - paper_t * 0.78);
    let haze_col = vec3<f32>(0.24, 0.31, 0.42);
    final_lin = mix(final_lin, haze_col, clamp(fog_factor, 0.0, 0.58));

    return vec4<f32>(finalize_color(final_lin), 1.0);
}
