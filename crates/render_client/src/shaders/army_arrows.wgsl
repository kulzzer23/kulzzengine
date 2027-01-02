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

@group(0) @binding(0)
var<uniform> u_cam: CameraUniform;

struct ArrowVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) progress: f32,
};

struct ArrowVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) progress: f32,
};

@vertex
fn vs_arrow(in: ArrowVertexIn) -> ArrowVertexOut {
    var out: ArrowVertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(in.pos, 1.0);
    out.color = in.color;
    out.progress = in.progress;
    return out;
}

@fragment
fn fs_arrow(in: ArrowVertexOut) -> @location(0) vec4<f32> {
    if (in.color.a < 0.01) {
        discard;
    }
    let accent = 0.5 + 0.5 * sin(in.progress * 18.0 - u_cam.elapsed_secs * 4.0);
    let accent_strength = smoothstep(0.88, 1.0, accent);
    let rgb = mix(in.color.rgb, vec3<f32>(1.0, 0.86, 0.38), accent_strength * 0.38);
    return vec4<f32>(rgb, in.color.a);
}
