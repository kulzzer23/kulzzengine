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

@group(0) @binding(4)
var<uniform> u_style: RenderStyleParams;

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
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

@vertex
fn vs_backdrop(@builtin(vertex_index) vid: u32) -> VertexOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = positions[vid];
    var out: VertexOut;
    out.clip_pos = vec4<f32>(p, 0.9999, 1.0);
    out.uv = p * 0.5 + vec2<f32>(0.5);
    return out;
}

@fragment
fn fs_backdrop(in: VertexOut) -> @location(0) vec4<f32> {
    // Спокойный атмосферный градиент от тёмно-графитового по краям к холодному горизонту/центру.
    let d = in.uv - vec2<f32>(0.5, 0.58);
    let rad = clamp(length(d * vec2<f32>(1.25, 1.15)), 0.0, 1.0);
    let night = u_style.night_factor;
    let twi = u_style.twilight_factor;
    let day_center = vec3<f32>(0.042, 0.058, 0.082);
    let night_center = vec3<f32>(0.009, 0.014, 0.032);
    let center_col = mix(day_center, night_center, night);
    let edge_col = mix(vec3<f32>(0.011, 0.015, 0.022), vec3<f32>(0.003, 0.005, 0.012), night);
    var col = mix(center_col, edge_col, pow(rad, 1.35));

    let horizon = exp(-pow((in.uv.y - 0.62) * 3.4, 2.0));
    let hor_tint = mix(vec3<f32>(0.014, 0.018, 0.024), vec3<f32>(0.095, 0.042, 0.024), twi);
    col += hor_tint * horizon * mix(0.22, 0.85, twi);

    let mapped = aces_filmic(col);
    let final_col = select(linear_to_srgb(mapped), mapped, u_style.is_srgb_surface >= 0.5);
    return vec4<f32>(final_col, 1.0);
}
