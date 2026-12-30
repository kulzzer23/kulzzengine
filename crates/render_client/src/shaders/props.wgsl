struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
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

@group(0) @binding(4)
var<uniform> u_style: RenderStyleParams;

struct PropVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) ao_factor: f32,
    @location(3) inst_pos_scale: vec4<f32>,
    @location(4) inst_color_rot: vec4<f32>,
};

struct PropVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) ao_factor: f32,
    @location(4) local_rad: f32,
};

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

@vertex
fn vs_prop(in: PropVertexIn) -> PropVertexOut {
    let paper_t = compute_paper_blend();
    // Плавное уменьшение и исчезновение деревьев/камней при переходе в бумажную карту.
    let vis_scale = clamp(1.0 - paper_t * 1.15, 0.0, 1.0);
    let s = in.inst_pos_scale.w * vis_scale;

    let ang = in.inst_color_rot.w;
    let ca = cos(ang);
    let sa = sin(ang);
    let rx = in.pos.x * ca - in.pos.z * sa;
    let rz = in.pos.x * sa + in.pos.z * ca;
    let nx = in.normal.x * ca - in.normal.z * sa;
    let nz = in.normal.x * sa + in.normal.z * ca;

    let world_pos = in.inst_pos_scale.xyz + vec3<f32>(rx * s, in.pos.y * s, rz * s);

    var out: PropVertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.normal = normalize(vec3<f32>(nx, in.normal.y, nz));
    out.color = in.inst_color_rot.rgb;
    out.ao_factor = in.ao_factor;
    out.local_rad = length(in.pos.xz);
    return out;
}

@fragment
fn fs_prop(in: PropVertexOut) -> @location(0) vec4<f32> {
    let paper_t = compute_paper_blend();
    if (paper_t > 0.90) {
        discard;
    }

    let sun_dir = sun_direction();
    let n = normalize(in.normal);
    let ndl = max(dot(n, sun_dir), 0.0);
    let sun_col = vec3<f32>(1.00, 0.88, 0.72) * u_style.sun_intensity;
    let sky_fill = vec3<f32>(0.24, 0.34, 0.50);
    let ground_fill = vec3<f32>(0.10, 0.09, 0.08);
    let hemi = mix(ground_fill, sky_fill, clamp(n.y * 0.5 + 0.5, 0.0, 1.0)) * 0.62;

    var lit = in.color * (hemi + sun_col * ndl * 0.78) * mix(1.0, in.ao_factor, max(u_style.ao_strength, 0.35));

    let frag_dist = length(u_cam.camera_pos.xyz - in.world_pos);
    let fog_density = u_style.fog_strength * 0.0014;
    let fog_factor = (1.0 - exp(-frag_dist * fog_density)) * (1.0 - paper_t * 0.75);
    let haze_col = vec3<f32>(0.24, 0.31, 0.42);
    lit = mix(lit, haze_col, clamp(fog_factor, 0.0, 0.58));

    let mapped = aces_filmic(lit);
    let final_col = select(linear_to_srgb(mapped), mapped, u_style.is_srgb_surface >= 0.5);
    return vec4<f32>(final_col, 1.0);
}

@vertex
fn vs_marker(in: PropVertexIn) -> PropVertexOut {
    let paper_t = compute_paper_blend();
    // При сильном отдалении маркеры чуть сжимаются, но остаются читаемыми.
    let s = in.inst_pos_scale.w * mix(1.0, 0.78, paper_t);
    let world_pos = in.inst_pos_scale.xyz + vec3<f32>(in.pos.x * s, in.pos.y, in.pos.z * s);

    var out: PropVertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.normal = vec3<f32>(0.0, 1.0, 0.0);
    out.color = in.inst_color_rot.rgb;
    out.ao_factor = in.ao_factor;
    out.local_rad = length(in.pos.xz);
    return out;
}

@fragment
fn fs_marker(in: PropVertexOut) -> @location(0) vec4<f32> {
    let r = in.local_rad;
    let aa = max(fwidth(r) * 1.2, 0.04);
    let outer_alpha = 1.0 - smoothstep(0.96 - aa, 0.96 + aa, r);
    if (outer_alpha < 0.02) {
        discard;
    }

    // Тёмная обводка + светлая/латунная сердцевина.
    let core_mix = 1.0 - smoothstep(0.56 - aa, 0.56 + aa, r);
    let rim_col = vec3<f32>(0.02, 0.02, 0.025);
    let core_col = in.color * 0.72;
    let col = mix(rim_col, core_col, core_mix);

    let paper_t = compute_paper_blend();
    let alpha = outer_alpha * mix(0.92, 0.62, paper_t);

    let mapped = aces_filmic(col);
    let final_col = select(linear_to_srgb(mapped), mapped, u_style.is_srgb_surface >= 0.5);
    return vec4<f32>(final_col, alpha);
}
