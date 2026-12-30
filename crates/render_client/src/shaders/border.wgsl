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
    night_factor: f32,
    twilight_factor: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(0) @binding(0)
var<uniform> u_cam: CameraUniform;

@group(0) @binding(3)
var t_height: texture_2d<u32>;

@group(0) @binding(4)
var<uniform> u_style: RenderStyleParams;

struct BorderVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) side_dir: vec2<f32>,
    @location(2) across: f32,
    @location(3) base_half_width: f32,
    @location(4) kind: f32,
    @location(5) color: vec4<f32>,
};

struct BorderVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) across: f32,
    @location(2) kind: f32,
    @location(3) color: vec4<f32>,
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

@vertex
fn vs_border(in: BorderVertexIn) -> BorderVertexOut {
    let cam_dist = length(u_cam.camera_pos.xyz - in.pos);
    let dist_scale = clamp(cam_dist * 0.0026, 0.48, 2.75);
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
    out.kind = in.kind;
    out.color = in.color;
    return out;
}

@fragment
fn fs_border(in: BorderVertexOut) -> @location(0) vec4<f32> {
    let paper_t = compute_paper_blend();
    let kind_id = i32(round(in.kind));
    let cam_dist = u_cam.camera_pos.w;

    let uv = vec2<f32>(
        in.world_pos.x / max(f32(u_cam.map_width), 1.0),
        in.world_pos.z / max(f32(u_cam.map_height), 1.0),
    );
    let h_raw = sample_height_raw_bilinear(uv);
    let sea_f = f32(u_cam.sea_level);

    // Плавный обрез концов сухопутных границ ровно по урезу воды (убирает «рожки» в море!).
    var shore_clip = 1.0;
    if (kind_id == 3 || kind_id == 1) {
        shore_clip = smoothstep(sea_f - 10.0, sea_f + 160.0, h_raw);
    }

    var mode_alpha = 1.0;
    if (kind_id == 1) {
        let zoom_fade = 1.0 - smoothstep(680.0, 1380.0, cam_dist);
        mode_alpha = zoom_fade * select(1.0, 0.45, u_style.map_mode < 0.5);
    } else if (kind_id == 2) {
        // Едва заметный берег в 3D (работает натуральная пена), чуть отчётливее в бумажной карте.
        mode_alpha = mix(0.20, 1.15, paper_t) * select(1.0, 0.30, u_style.map_mode < 0.5);
    } else {
        mode_alpha = select(1.0, 0.14, u_style.map_mode < 0.5);
    }

    let d = abs(in.across);
    let aa = max(fwidth(in.across) * 1.15, 0.03);

    var core_mask = 1.0 - smoothstep(0.38 - aa, 0.38 + aa, d);
    var halo_mask = 0.0;
    if (kind_id == 3) {
        halo_mask = (1.0 - smoothstep(0.95 - aa, 0.95 + aa, d)) * 0.22;
    } else {
        core_mask = 1.0 - smoothstep(0.60 - aa, 0.60 + aa, d);
    }

    let core_col = srgb_to_linear(in.color.rgb);
    let halo_col = vec3<f32>(0.012, 0.015, 0.020);
    let mixed_lin = mix(halo_col, core_col, core_mask);

    let alpha = clamp((core_mask + halo_mask) * in.color.a * mode_alpha * shore_clip, 0.0, 0.94);
    if (alpha < 0.01) {
        discard;
    }

    let frag_dist = length(u_cam.camera_pos.xyz - in.world_pos);
    let fog_density = u_style.fog_strength * 0.0014;
    let fog_factor = (1.0 - exp(-frag_dist * fog_density)) * (1.0 - paper_t * 0.78);
    let haze_col = vec3<f32>(0.16, 0.23, 0.34);
    let lit = mix(mixed_lin, haze_col, clamp(fog_factor * 0.42, 0.0, 0.32));

    let mapped = aces_filmic(lit);
    let final_col = select(linear_to_srgb(mapped), mapped, u_style.is_srgb_surface >= 0.5);
    return vec4<f32>(final_col, alpha);
}
