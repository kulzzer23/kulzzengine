struct UiUniform {
    screen_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u_ui: UiUniform;

@group(1) @binding(0)
var u_tex: texture_2d<f32>;
@group(1) @binding(1)
var u_sampler: sampler;

struct UiInstance {
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) color_top: vec4<f32>,
    @location(3) color_bot: vec4<f32>,
    @location(4) border_color: vec4<f32>,
    @location(5) params: vec4<f32>,
    @location(6) extra: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color_top: vec4<f32>,
    @location(4) color_bot: vec4<f32>,
    @location(5) border_color: vec4<f32>,
    @location(6) params: vec4<f32>,
    @location(7) extra: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: UiInstance) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let kind = u32(inst.extra.w + 0.5);
    let shadow_pad = select(0.0, inst.extra.x, kind == 0u);

    let full_origin = inst.rect.xy - vec2<f32>(shadow_pad, shadow_pad);
    let full_size = inst.rect.zw + vec2<f32>(shadow_pad * 2.0, shadow_pad * 2.0);
    let px = full_origin + c * full_size;

    let ndc_x = (px.x / max(u_ui.screen_size.x, 1.0)) * 2.0 - 1.0;
    let ndc_y = 1.0 - (px.y / max(u_ui.screen_size.y, 1.0)) * 2.0;

    let center = inst.rect.xy + inst.rect.zw * 0.5;
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.local_pos = px - center;
    out.half_size = inst.rect.zw * 0.5;
    out.uv = mix(inst.uv.xy, inst.uv.zw, c);
    out.color_top = inst.color_top;
    out.color_bot = inst.color_bot;
    out.border_color = inst.border_color;
    out.params = inst.params;
    out.extra = inst.extra;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

fn remap_3slice_u(u: f32, rect_w: f32, rect_h: f32, cap_u: f32, center_half: f32) -> f32 {
    let h = max(rect_h, 1.0);
    let cap_w = min(h * 1.1, rect_w * 0.28);
    let center_w = min(h * 1.2, max(rect_w - cap_w * 2.0, 0.0));
    let stretch_w = max((rect_w - cap_w * 2.0 - center_w) * 0.5, 0.0);

    let px = clamp(u, 0.0, 1.0) * rect_w;
    let x1 = cap_w;
    let x2 = x1 + stretch_w;
    let x3 = x2 + center_w;
    let x4 = x3 + stretch_w;

    let uc0 = max(0.5 - center_half, cap_u + 0.02);
    let uc1 = min(0.5 + center_half, 1.0 - cap_u - 0.02);

    if px <= x1 {
        return (px / max(cap_w, 1.0)) * cap_u;
    } else if px <= x2 {
        return mix(cap_u, uc0, (px - x1) / max(stretch_w, 1.0));
    } else if px <= x3 {
        return mix(uc0, uc1, (px - x2) / max(center_w, 1.0));
    } else if px <= x4 {
        return mix(uc1, 1.0 - cap_u, (px - x3) / max(stretch_w, 1.0));
    } else {
        return mix(1.0 - cap_u, 1.0, (px - x4) / max(cap_w, 1.0));
    }
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let kind = u32(in.extra.w + 0.5);

    if kind == 0u {
        let radius = min(in.params.x, min(in.half_size.x, in.half_size.y));
        let border_w = in.params.z;
        let bevel = in.params.w;
        let shadow_sz = in.extra.x;
        let shadow_a = in.extra.y;

        let d = sd_rounded_box(in.local_pos, in.half_size, radius);
        let aa = max(fwidth(d), 0.75);
        let fill_mask = 1.0 - smoothstep(-aa, aa, d);

        let ty = clamp((in.local_pos.y + in.half_size.y) / max(in.half_size.y * 2.0, 1.0), 0.0, 1.0);
        var col = mix(in.color_top, in.color_bot, ty);

        if bevel > 0.5 {
            let dist_top = in.local_pos.y + in.half_size.y;
            let dist_bot = in.half_size.y - in.local_pos.y;
            if dist_top < 2.2 {
                col = mix(col, vec4<f32>(0.94, 0.83, 0.55, col.a), 0.35);
            } else if dist_bot < 2.2 {
                col = mix(col, vec4<f32>(0.04, 0.05, 0.07, col.a), 0.55);
            }
        }

        if border_w > 0.0 {
            let inner_d = d + border_w;
            let border_mask = (1.0 - smoothstep(-aa, aa, d)) * smoothstep(-aa, aa, inner_d);
            col = mix(col, in.border_color, border_mask * in.border_color.a);
        }

        var out_col = vec4<f32>(col.rgb, col.a * fill_mask);
        if shadow_sz > 0.0 && d > 0.0 {
            let sh = exp(-d * 2.4 / max(shadow_sz, 1.0)) * shadow_a;
            out_col = vec4<f32>(0.02, 0.03, 0.05, max(out_col.a, sh));
        }
        return out_col;
    }

    if kind == 1u {
        let tex_col = textureSample(u_tex, u_sampler, in.uv);
        let n = in.local_pos / max(in.half_size, vec2<f32>(1.0, 1.0));
        let vig = clamp(dot(n, n) * 0.5 * in.params.w, 0.0, 0.55);
        let rgb = tex_col.rgb * in.color_top.rgb * (1.0 - vig);
        return vec4<f32>(rgb, tex_col.a * in.color_top.a);
    }

    if kind == 2u {
        let u_mapped = remap_3slice_u(
            in.uv.x,
            in.half_size.x * 2.0,
            in.half_size.y * 2.0,
            in.params.x,
            in.params.y,
        );
        let tex_col = textureSample(u_tex, u_sampler, vec2<f32>(u_mapped, in.uv.y));
        return tex_col * in.color_top;
    }

    if kind == 3u {
        let tex_col = textureSample(u_tex, u_sampler, in.uv);
        var mask = 1.0;
        if in.extra.z > 0.5 {
            let r = min(in.half_size.x, in.half_size.y);
            let d = length(in.local_pos) - r;
            let aa = max(fwidth(d), 0.75);
            mask = 1.0 - smoothstep(-aa, aa, d);
        }
        return vec4<f32>(tex_col.rgb * in.color_top.rgb, tex_col.a * in.color_top.a * mask);
    }

    if kind == 4u {
        let alpha = textureSample(u_tex, u_sampler, in.uv).r;
        return vec4<f32>(in.color_top.rgb, in.color_top.a * alpha);
    }

    // kind == 5u: CoatOfArms
    let r = min(in.half_size.x, in.half_size.y);
    let d = select(
        sd_rounded_box(in.local_pos, in.half_size, 3.0),
        length(in.local_pos) - r,
        in.extra.w > 5.0 || in.params.w > 0.5 || true,
    );
    let cid = u32(in.extra.z + 0.5);
    let is_circle = in.extra.z >= 0.0 && (in.half_size.x > 0.0);
    let shape_d = select(
        sd_rounded_box(in.local_pos, in.half_size, 3.0),
        length(in.local_pos) - r,
        in.half_size.x / max(in.half_size.y, 1.0) > 0.88,
    );
    let aa = max(fwidth(shape_d), 0.75);
    let mask = 1.0 - smoothstep(-aa, aa, shape_d);

    let luma = dot(in.color_top.rgb, vec3<f32>(0.299, 0.587, 0.114));
    let charge = select(vec3<f32>(0.91, 0.79, 0.49), vec3<f32>(0.10, 0.13, 0.18), luma > 0.52);
    var rgb = in.color_top.rgb;
    let np = in.local_pos / max(in.half_size, vec2<f32>(1.0, 1.0));
    let div_mode = cid % 5u;
    if div_mode == 0u && np.x > 0.0 {
        rgb = rgb * 0.45;
    } else if div_mode == 1u && abs(np.y) < 0.22 {
        rgb = charge;
    } else if div_mode == 2u && (abs(np.x) < 0.18 || abs(np.y) < 0.18) {
        rgb = charge;
    } else if div_mode == 3u && abs(np.x - np.y) < 0.24 {
        rgb = charge;
    } else if div_mode == 4u && abs(abs(np.x) - (np.y + 0.35)) < 0.18 {
        rgb = charge;
    }

    let gloss = clamp(0.18 * (1.0 - (np.y + 1.0) * 0.5), 0.0, 0.18);
    rgb = rgb + vec3<f32>(gloss, gloss, gloss);

    let border_m = (1.0 - smoothstep(-aa, aa, shape_d)) * smoothstep(-aa, aa, shape_d + 2.0);
    rgb = mix(rgb, in.border_color.rgb, border_m);
    let _unused = is_circle;
    let _unused_d = d;
    return vec4<f32>(rgb, mask);
}
