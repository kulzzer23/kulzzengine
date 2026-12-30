struct CameraUniform {
    view_proj: mat4x4<f32>,
    hovered_id: u32,
    selected_id: u32,
    map_width: u32,
    map_height: u32,
    sea_level: u32,
    height_scale: f32,
    _pad: vec2<u32>,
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
    let max_x = i32(u_cam.map_width) - 1;
    let max_y = i32(u_cam.map_height) - 1;
    let px = clamp(i32(in.uv.x * f32(u_cam.map_width)), 0, max_x);
    let py = clamp(i32(in.uv.y * f32(u_cam.map_height)), 0, max_y);

    let pid = textureLoad(t_provinces, vec2<i32>(px, py), 0).r;
    let pdata = b_provinces[pid];
    let owner = pdata.info.x;
    let is_sea = pdata.info.y == 1u;
    let terrain = pdata.info.z;

    let h_raw = f32(textureLoad(t_height, vec2<i32>(px, py), 0).r);
    let sea_f = f32(u_cam.sea_level);

    var base_color = pdata.color.rgb;
    if (is_sea) {
        let depth = clamp((sea_f - h_raw) / max(sea_f, 1.0), 0.0, 1.0);
        base_color = mix(vec3<f32>(0.14, 0.34, 0.44), vec3<f32>(0.05, 0.14, 0.24), depth);
    } else {
        // Лёгкий рельефный оттенок (горы, холмы, болота) поверх политического цвета.
        let elev = clamp((h_raw - sea_f) / max(65535.0 - sea_f, 1.0), 0.0, 1.0);
        if (terrain == 3u) {
            base_color = mix(base_color, vec3<f32>(0.42, 0.40, 0.39), 0.38);
        } else if (terrain == 4u) {
            base_color = mix(base_color, vec3<f32>(0.24, 0.32, 0.24), 0.28);
        } else {
            base_color = mix(base_color, vec3<f32>(0.78, 0.76, 0.70), elev * 0.18);
        }
    }

    // Честное попиксельное сравнение R16Uint с 4 соседями (без переворота осей).
    let id_l = textureLoad(t_provinces, vec2<i32>(max(px - 1, 0), py), 0).r;
    let id_r = textureLoad(t_provinces, vec2<i32>(min(px + 1, max_x), py), 0).r;
    let id_u = textureLoad(t_provinces, vec2<i32>(px, max(py - 1, 0)), 0).r;
    let id_d = textureLoad(t_provinces, vec2<i32>(px, min(py + 1, max_y)), 0).r;

    var border_kind = 0u; // 0 = нет, 1 = внутренняя, 2 = берег, 3 = межгосударственная
    let neighbors = array<u32, 4>(id_l, id_r, id_u, id_d);
    for (var i = 0u; i < 4u; i = i + 1u) {
        let nid = neighbors[i];
        if (nid != pid) {
            let ndata = b_provinces[nid];
            let n_sea = ndata.info.y == 1u;
            if (n_sea != is_sea) {
                border_kind = max(border_kind, 2u);
            } else if (!is_sea && ndata.info.x != owner) {
                border_kind = max(border_kind, 3u);
            } else {
                border_kind = max(border_kind, 1u);
            }
        }
    }

    if (border_kind == 3u) {
        base_color = mix(base_color, vec3<f32>(0.06, 0.05, 0.05), 0.78);
    } else if (border_kind == 2u) {
        base_color = mix(base_color, vec3<f32>(0.10, 0.16, 0.18), 0.62);
    } else if (border_kind == 1u) {
        if (is_sea) {
            base_color = mix(base_color, vec3<f32>(0.24, 0.44, 0.56), 0.25);
        } else {
            base_color = mix(base_color, vec3<f32>(0.12, 0.12, 0.14), 0.36);
        }
    }

    if (pid == u_cam.selected_id) {
        base_color = mix(base_color, vec3<f32>(1.0, 0.90, 0.35), 0.48);
    } else if (pid == u_cam.hovered_id) {
        base_color = mix(base_color, vec3<f32>(1.0, 1.0, 1.0), 0.24);
    }

    let light_dir = normalize(vec3<f32>(0.42, 0.86, 0.28));
    let n = normalize(in.normal);
    let diff = max(dot(n, light_dir), 0.30);

    return vec4<f32>(base_color * diff, 1.0);
}

@vertex
fn vs_water(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(in.pos, 1.0);
    out.normal = in.normal;
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_water(in: VertexOut) -> @location(0) vec4<f32> {
    let max_x = i32(u_cam.map_width) - 1;
    let max_y = i32(u_cam.map_height) - 1;
    let px = clamp(i32(in.uv.x * f32(u_cam.map_width)), 0, max_x);
    let py = clamp(i32(in.uv.y * f32(u_cam.map_height)), 0, max_y);

    let h_raw = f32(textureLoad(t_height, vec2<i32>(px, py), 0).r);
    let sea_f = f32(u_cam.sea_level);
    let depth = clamp((sea_f - h_raw) / max(sea_f, 1.0), 0.0, 1.0);

    let shallow = vec3<f32>(0.22, 0.56, 0.66);
    let deep = vec3<f32>(0.05, 0.16, 0.28);
    var color = mix(shallow, deep, pow(depth, 0.65));

    // Лёгкая прибрежная кайма у самой воды.
    if (sea_f - h_raw < 900.0) {
        color = mix(color, vec3<f32>(0.68, 0.84, 0.88), 0.35);
    }

    let pid = textureLoad(t_provinces, vec2<i32>(px, py), 0).r;
    if (pid == u_cam.selected_id) {
        color = mix(color, vec3<f32>(1.0, 0.90, 0.35), 0.35);
    } else if (pid == u_cam.hovered_id) {
        color = mix(color, vec3<f32>(1.0, 1.0, 1.0), 0.20);
    }

    let alpha = mix(0.55, 0.86, depth);
    return vec4<f32>(color, alpha);
}
