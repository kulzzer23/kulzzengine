struct CameraUniform {
    view_proj: mat4x4<f32>,
    hovered_id: u32,
    selected_id: u32,
    map_width: u32,
    map_height: u32,
};

struct ProvinceData {
    color: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_cam: CameraUniform;

@group(0) @binding(1)
var t_provinces: texture_2d<u32>;

@group(0) @binding(2)
var<storage, read> b_provinces: array<ProvinceData>;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(in.pos, 1.0);
    out.normal = in.normal;
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let px = clamp(i32(in.uv.x * f32(u_cam.map_width)), 0, i32(u_cam.map_width) - 1);
    let py = clamp(i32(in.uv.y * f32(u_cam.map_height)), 0, i32(u_cam.map_height) - 1);

    let pid = textureLoad(t_provinces, vec2<i32>(px, py), 0).r;
    var base_color = b_provinces[pid].color.rgb;

    // Внутренние границы провинций и контрастные границы владельцев
    let grid_pos = in.uv * vec2<f32>(f32(u_cam.map_width), f32(u_cam.map_height));
    let cell_uv = fract(grid_pos);
    let max_x = i32(u_cam.map_width) - 1;
    let max_y = i32(u_cam.map_height) - 1;

    let internal_w = 0.04;
    let owner_w = 0.08;

    var is_owner_border = false;
    var is_internal_border = false;

    if (px > 0 && cell_uv.x < owner_w) {
        let nid = textureLoad(t_provinces, vec2<i32>(px - 1, py), 0).r;
        if (nid != pid) {
            if (length(b_provinces[nid].color.rgb - base_color) > 0.001) {
                is_owner_border = true;
            } else if (cell_uv.x < internal_w) {
                is_internal_border = true;
            }
        }
    }
    if (px < max_x && cell_uv.x > 1.0 - owner_w) {
        let nid = textureLoad(t_provinces, vec2<i32>(px + 1, py), 0).r;
        if (nid != pid) {
            if (length(b_provinces[nid].color.rgb - base_color) > 0.001) {
                is_owner_border = true;
            } else if (cell_uv.x > 1.0 - internal_w) {
                is_internal_border = true;
            }
        }
    }
    if (py > 0 && cell_uv.y < owner_w) {
        let nid = textureLoad(t_provinces, vec2<i32>(px, py - 1), 0).r;
        if (nid != pid) {
            if (length(b_provinces[nid].color.rgb - base_color) > 0.001) {
                is_owner_border = true;
            } else if (cell_uv.y < internal_w) {
                is_internal_border = true;
            }
        }
    }
    if (py < max_y && cell_uv.y > 1.0 - owner_w) {
        let nid = textureLoad(t_provinces, vec2<i32>(px, py + 1), 0).r;
        if (nid != pid) {
            if (length(b_provinces[nid].color.rgb - base_color) > 0.001) {
                is_owner_border = true;
            } else if (cell_uv.y > 1.0 - internal_w) {
                is_internal_border = true;
            }
        }
    }

    if (is_owner_border) {
        base_color = base_color * 0.25;
    } else if (is_internal_border) {
        base_color = base_color * 0.65;
    }

    if (pid == u_cam.selected_id) {
        base_color = mix(base_color, vec3<f32>(1.0, 0.92, 0.4), 0.45);
    } else if (pid == u_cam.hovered_id) {
        base_color = mix(base_color, vec3<f32>(1.0, 1.0, 1.0), 0.22);
    }

    let light_dir = normalize(vec3<f32>(0.45, 0.85, 0.3));
    let n = normalize(in.normal);
    let diff = max(dot(n, light_dir), 0.25);

    return vec4<f32>(base_color * diff, 1.0);
}