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

struct BorderVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) side_dir: vec2<f32>,
    @location(2) across: f32,
    @location(3) base_half_width: f32,
    @location(4) color: vec4<f32>,
};

struct BorderVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) across: f32,
    @location(2) color: vec4<f32>,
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
fn vs_border(in: BorderVertexIn) -> BorderVertexOut {
    // Компенсация ширины по дистанции камеры: стабильно ~2.2..3.5 экранных px.
    let cam_dist = length(u_cam.camera_pos.xyz - in.pos);
    let dist_scale = clamp(cam_dist * 0.0028, 0.52, 2.95);
    let half_w = in.base_half_width * dist_scale;

    let world_pos = vec3<f32>(
        in.pos.x + in.side_dir.x * half_w,
        in.pos.y,
        in.pos.z + in.side_dir.y * half_w,
    );

    var out: BorderVertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.across = in.across;
    out.color = in.color;
    return out;
}

@fragment
fn fs_border(in: BorderVertexOut) -> @location(0) vec4<f32> {
    // В режиме «Ландшафт» (map_mode < 0.5) внешние политические границы почти полностью скрываем.
    let mode_alpha = select(1.0, 0.14, u_style.map_mode < 0.5);

    let d = abs(in.across);
    let aa = max(fwidth(in.across) * 1.15, 0.03);

    // Мягкий двойной штрих: тёмно-угольная сердцевина + тонкий полупрозрачный ореол.
    let core_mask = 1.0 - smoothstep(0.36 - aa, 0.36 + aa, d);
    let halo_mask = 1.0 - smoothstep(0.96 - aa, 0.96 + aa, d);

    let core_col = srgb_to_linear(in.color.rgb);
    let halo_col = vec3<f32>(0.015, 0.018, 0.022);
    let mixed_lin = mix(halo_col, core_col, core_mask);

    let alpha = clamp((core_mask * 0.95 + halo_mask * 0.28) * in.color.a * mode_alpha, 0.0, 1.0);
    if (alpha < 0.01) {
        discard;
    }

    let frag_dist = length(u_cam.camera_pos.xyz - in.world_pos);
    let paper_t = compute_paper_blend();
    let fog_density = u_style.fog_strength * 0.0014;
    let fog_factor = (1.0 - exp(-frag_dist * fog_density)) * (1.0 - paper_t * 0.78);
    let haze_col = vec3<f32>(0.24, 0.31, 0.42);
    let lit = mix(mixed_lin, haze_col, clamp(fog_factor * 0.45, 0.0, 0.35));

    let mapped = aces_filmic(lit);
    let final_col = select(linear_to_srgb(mapped), mapped, u_style.is_srgb_surface >= 0.5);
    return vec4<f32>(final_col, alpha);
}
