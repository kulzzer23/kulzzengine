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

@group(0) @binding(4)
var<uniform> u_style: RenderStyleParams;

@group(0) @binding(10) var forest_materials: texture_2d_array<f32>;
@group(0) @binding(7) var forest_sampler: sampler;

struct PropVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) ao_factor: f32,
    @location(5) uv: vec2<f32>,
    @location(3) inst_pos_scale: vec4<f32>,
    @location(4) inst_color_rot: vec4<f32>,
};

struct PropVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) ao_factor: f32,
    @location(4) local_uv: vec2<f32>,
    @location(5) screen_uv: vec2<f32>,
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

fn split_tone(c: vec3<f32>) -> vec3<f32> {
    let lum = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let shadow_tint = vec3<f32>(0.90, 0.96, 1.08);
    let highlight_tint = vec3<f32>(1.06, 1.01, 0.92);
    return c * mix(shadow_tint, highlight_tint, smoothstep(0.18, 0.78, lum));
}

fn cloud_shadow(p: vec2<f32>, t: f32) -> f32 {
    let q = p * 0.0055 + vec2<f32>(t * 0.022, t * 0.011);
    let c1 = sin(q.x * 1.3 + cos(q.y * 1.1) * 1.2) * cos(q.y * 1.4 - sin(q.x * 0.9) * 0.8);
    let c2 = sin(q.x * 2.7 - q.y * 1.9 + t * 0.015) * 0.5;
    let density = smoothstep(0.22, 0.92, c1 + c2);
    return mix(1.0, 0.68, density);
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
    let vis_scale = clamp(1.0 - paper_t * 1.15, 0.0, 1.0);
    let s = in.inst_pos_scale.w * vis_scale;

    let ang = in.inst_color_rot.w;
    let ca = cos(ang);
    let sa = sin(ang);

    // Лёгкий естественный наклон и живое покачивание крон на ветру.
    let height_t = clamp(in.pos.y / 3.2, 0.0, 1.0);
    let lean = sin(ang * 3.1) * 0.14 * height_t;
    let wind = sin(u_cam.elapsed_secs * 1.25 + in.inst_pos_scale.x * 0.065 + in.inst_pos_scale.z * 0.055)
        * 0.16
        * height_t
        * height_t;

    let lx = in.pos.x + lean + wind;
    let lz = in.pos.z + cos(ang * 2.7) * 0.10 * height_t + wind * 0.5;
    let rx = lx * ca - lz * sa;
    let rz = lx * sa + lz * ca;
    let nx = in.normal.x * ca - in.normal.z * sa;
    let nz = in.normal.x * sa + in.normal.z * ca;

    let world_pos = in.inst_pos_scale.xyz + vec3<f32>(rx * s, in.pos.y * s, rz * s);
    let clip = u_cam.view_proj * vec4<f32>(world_pos, 1.0);

    var out: PropVertexOut;
    out.clip_pos = clip;
    out.world_pos = world_pos;
    out.normal = normalize(vec3<f32>(nx, in.normal.y, nz));
    out.color = in.inst_color_rot.rgb;
    out.ao_factor = in.ao_factor;
    out.local_uv = in.pos.xz;
    out.screen_uv = (clip.xy / max(clip.w, 0.0001)) * 0.5 + vec2<f32>(0.5);
    if (in.ao_factor < 0.0) {
        out.local_uv = in.uv;
        let radial = length(in.pos.xz);
        let exposure = clamp(radial*0.52 + in.pos.y*0.24 - 0.25, 0.0, 1.0);
        out.color = vec3<f32>(mix(0.45,0.94,exposure)*(0.88+0.12*abs(sa)));
    }
    return out;
}

@fragment
fn fs_prop(in: PropVertexOut) -> @location(0) vec4<f32> {
    let paper_t = compute_paper_blend();
    if (paper_t > 0.90) {
        discard;
    }

    let sun_dir = sun_direction();
    let cloud = cloud_shadow(in.world_pos.xz, u_cam.elapsed_secs);
    let n = normalize(in.normal);
    let ndl = max(dot(n, sun_dir), 0.0);
    let night = u_style.night_factor;
    let twi = u_style.twilight_factor;
    let day_sun = vec3<f32>(1.08, 0.85, 0.58) * u_style.sun_intensity;
    let twi_sun = vec3<f32>(1.28, 0.52, 0.24) * u_style.sun_intensity;
    let moon_col = vec3<f32>(0.24, 0.34, 0.58) * max(u_style.sun_intensity * 0.58, 0.55);
    let sun_col = mix(mix(day_sun, twi_sun, twi), moon_col, night);
    let sky_fill = mix(vec3<f32>(0.16, 0.25, 0.40), vec3<f32>(0.032, 0.055, 0.115), night);
    let ground_fill = mix(vec3<f32>(0.08, 0.10, 0.07), vec3<f32>(0.015, 0.022, 0.035), night);
    let hemi = mix(ground_fill, sky_fill, clamp(n.y * 0.5 + 0.5, 0.0, 1.0)) * 0.92;

    // Лёгкое просвечивание солнца (subsurface glow) через верхушки крон.
    let view_dir = normalize(u_cam.camera_pos.xyz - in.world_pos);
    let sss = pow(max(dot(view_dir, -sun_dir), 0.0), 3.0) * 0.22 * clamp(in.ao_factor - 0.5, 0.0, 1.0);

    var lit = in.color
        * (hemi + sun_col * (ndl * 0.92 * cloud + sss))
        * mix(1.0, in.ao_factor, clamp(u_style.ao_strength, 0.45, 0.95));

    var coverage = 1.0;
    // Высотный туман + воздушная дымка (синхронно с map.wgsl).
    if (in.ao_factor < 0.0) {
        let leaf = textureSample(forest_materials, forest_sampler, in.local_uv, i32(round(-in.ao_factor))-1);
        let fringe = clamp(fwidth(leaf.a)*0.65, 0.06, 0.24);
        coverage = smoothstep(0.28-fringe, 0.28+fringe, leaf.a);
        if (coverage < 0.02) { discard; }
        lit = leaf.rgb * in.color * (hemi + sun_col * cloud * (0.20 + 0.64*max(dot(n,sun_dir), 0.0) + 0.16*abs(dot(n,sun_dir))));
        if (fract(-in.ao_factor + 0.01) > 0.15) {
            let layer = i32(round(-in.ao_factor))-1;
            let groove = textureSample(forest_materials, forest_sampler, in.local_uv + vec2<f32>(1.0/512.0,0.0), layer);
            let slope = dot(groove.rgb-leaf.rgb, vec3<f32>(0.21,0.72,0.07));
            let tangent = normalize(cross(n,vec3<f32>(0.001,1.0,0.0)));
            let bark_normal = normalize(n - tangent * clamp(slope*16.0,-0.48,0.48));
            lit = leaf.rgb * in.color * (hemi + sun_col*cloud*(0.19+0.81*max(dot(bark_normal,sun_dir),0.0)));
        }
    }

    let frag_dist = length(u_cam.camera_pos.xyz - in.world_pos);
    let fog_density = u_style.fog_strength * 0.0014;
    let dist_fog = 1.0 - exp(-frag_dist * fog_density);
    let height_fog = (1.0 - smoothstep(18.0, 72.0, in.world_pos.y)) * (0.45 * u_style.fog_strength);
    let fog_factor = clamp((dist_fog + height_fog * 0.65) * (1.0 - paper_t * 0.78), 0.0, 0.62);
    let haze_col = mix(
        mix(vec3<f32>(0.16, 0.23, 0.34), vec3<f32>(0.24, 0.15, 0.13), twi * 0.65),
        vec3<f32>(0.025, 0.042, 0.088),
        night,
    );
    lit = mix(lit, haze_col, fog_factor);

    var mapped = aces_filmic(lit * 1.12);
    mapped = split_tone(mapped);
    let vig = 1.0 - pow(length(in.screen_uv - vec2<f32>(0.5)) * 1.15, 2.2) * 0.22;
    mapped *= clamp(vig, 0.68, 1.0);

    let final_col = select(linear_to_srgb(mapped), mapped, u_style.is_srgb_surface >= 0.5);
    return vec4<f32>(final_col, coverage);
}

// Вытянутые направленные тени под деревьями и валунами (смещены от направления солнца).
@group(0) @binding(3) var t_height: texture_2d<u32>;

fn shadow_ground_y(xz: vec2<f32>) -> f32 {
    let edge = vec2<i32>(textureDimensions(t_height)) - 1;
    let pixel = clamp(xz - 0.5, vec2<f32>(0), vec2<f32>(edge));
    let lo = vec2<i32>(floor(pixel));
    let hi = min(lo+1, edge);
    let f = fract(pixel);
    let row0 = mix(f32(textureLoad(t_height, lo, 0).r),
                   f32(textureLoad(t_height, vec2<i32>(hi.x,lo.y), 0).r), f.x);
    let row1 = mix(f32(textureLoad(t_height, vec2<i32>(lo.x,hi.y), 0).r),
                   f32(textureLoad(t_height, hi, 0).r), f.x);
    let h = mix(row0,row1,f.y)/65535.0;
    let sea = f32(u_cam.sea_level)/65535.0;
    let t = max(0.0, h-sea)/max(0.0001,1.0-sea);
    let relief = sea + (1.0-sea)*(0.65*t + 1.15*pow(t,2.25));
    return select(h, relief, h > sea)*u_cam.height_scale;
}

@vertex
fn vs_contact_shadow(in: PropVertexIn) -> PropVertexOut {
    let paper_t = compute_paper_blend();
    let vis_scale = clamp(1.0 - paper_t * 1.25, 0.0, 1.0);
    let s = in.inst_pos_scale.w * vis_scale;

    let sun_dir = sun_direction();
    let dir_xz = normalize(-sun_dir.xz + vec2<f32>(0.0001, 0.0001));
    let perp_xz = vec2<f32>(-dir_xz.y, dir_xz.x);
    let stretch = clamp(1.05 / max(sun_dir.y, 0.26), 1.35, 3.10);

    // Ориентируем теневой эллипс вдоль направления солнечного луча.
    let lx = in.pos.x;
    let lz = in.pos.z;
    let along = lz * min(stretch, 1.55) * s;
    let across = lx * 0.88 * s;
    let offset_xz = dir_xz * (0.95 * stretch * 0.42 * s);
    let world_xz = in.inst_pos_scale.xz + offset_xz + dir_xz * along + perp_xz * across;
    let world_pos = vec3<f32>(world_xz.x, shadow_ground_y(world_xz) + 0.42, world_xz.y);

    var out: PropVertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.normal = vec3<f32>(0.0, 1.0, 0.0);
    out.color = vec3<f32>(0.008, 0.015, 0.028);
    out.ao_factor = in.ao_factor;
    out.local_uv = in.pos.xz / 2.05;
    out.screen_uv = vec2<f32>(0.5);
    return out;
}

@fragment
fn fs_contact_shadow(in: PropVertexOut) -> @location(0) vec4<f32> {
    let paper_t = compute_paper_blend();
    if (paper_t > 0.88) {
        discard;
    }
    let r = length(in.local_uv);
    let contact = exp(-24.0*dot(in.local_uv+vec2<f32>(0.0,0.20),in.local_uv+vec2<f32>(0.0,0.20)));
    let canopy = 1.0-smoothstep(0.14, 0.98, r);
    let a = (0.25*contact + 0.25*canopy)*(1.0-paper_t);
    if (a < 0.01) {
        discard;
    }
    return vec4<f32>(in.color, a);
}

@vertex
fn vs_marker(in: PropVertexIn) -> PropVertexOut {
    let paper_t = compute_paper_blend();
    let s = in.inst_pos_scale.w * mix(1.0, 0.78, paper_t);
    let world_pos = in.inst_pos_scale.xyz + vec3<f32>(in.pos.x * s, in.pos.y, in.pos.z * s);

    var out: PropVertexOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.normal = vec3<f32>(0.0, 1.0, 0.0);
    out.color = in.inst_color_rot.rgb;
    out.ao_factor = in.ao_factor;
    out.local_uv = in.pos.xz;
    out.screen_uv = vec2<f32>(0.5);
    return out;
}

@fragment
fn fs_marker(in: PropVertexOut) -> @location(0) vec4<f32> {
    let r = length(in.local_uv);
    let aa = max(fwidth(r) * 1.25, 0.045);
    let outer_alpha = 1.0 - smoothstep(0.96 - aa, 0.96 + aa, r);
    if (outer_alpha < 0.02) {
        discard;
    }

    let core_mix = 1.0 - smoothstep(0.54 - aa, 0.54 + aa, r);
    let rim_col = vec3<f32>(0.016, 0.016, 0.020);
    // Ночью маркеры городов мягко светятся тёплым янтарным фонарём!
    let lantern_boost = mix(0.72, 1.85, clamp(u_style.night_factor * 0.85 + u_style.twilight_factor * 0.45, 0.0, 1.0));
    let core_col = mix(in.color, vec3<f32>(1.0, 0.72, 0.28), u_style.night_factor * 0.65) * lantern_boost;
    let col = mix(rim_col, core_col, core_mix);

    let paper_t = compute_paper_blend();
    let alpha = outer_alpha * mix(0.88, 0.58, paper_t);

    let mapped = aces_filmic(col);
    let final_col = select(linear_to_srgb(mapped), mapped, u_style.is_srgb_surface >= 0.5);
    return vec4<f32>(final_col, alpha);
}
