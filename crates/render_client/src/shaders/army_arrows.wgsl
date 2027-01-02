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
};

struct ArrowVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_arrow(in: ArrowVertexIn) -> ArrowVertexOut {
    var out: ArrowVertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(in.pos, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_arrow(in: ArrowVertexOut) -> @location(0) vec4<f32> {
    if (in.color.a < 0.01) {
        discard;
    }
    return in.color;
}
