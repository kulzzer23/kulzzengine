struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>, // xyz = eye, w = distance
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
    map_mode: f32, // 0 = landscape, 1 = mixed (border tint), 2 = political
    is_srgb_surface: f32,
    night_factor: f32,
    twilight_factor: f32,
    _pad0: f32,
    _pad1: f32,
};


@group(0) @binding(0) var<uniform> cam:CameraUniform;
@group(0) @binding(4) var<uniform> style:RenderStyleParams;
@group(1) @binding(0) var albedo:texture_2d_array<f32>;
@group(1) @binding(1) var relief:texture_2d_array<f32>;
@group(1) @binding(2) var filt:sampler;
struct V {
    @builtin(position) clip:vec4f,
    @location(0) world:vec3f,
    @location(1) uv:vec2f,
    @location(2) color:vec3f,
    @location(3) @interpolate(flat) layer:u32,
    @location(4) normal:vec3f,
    @location(5) material:vec2f,
}
@vertex fn vs(@location(0) p:vec3f,@location(1) uv:vec2f,@location(2) color:vec3f,@location(3) layer:u32,@location(4) norm:vec3f,@location(5) mat:vec2f)->V {
    var w=p;
    if layer==9u {
        let pivot=vec2f(-70.,f32(cam.map_height)*0.42);
        let xy=w.xz-pivot;
        let t=cam.elapsed_secs*0.15;
        let r=pivot+vec2f(cos(t)*xy.x-sin(t)*xy.y,sin(t)*xy.x+cos(t)*xy.y);
        w=vec3f(r.x,p.y,r.y);
    }
    return V(cam.view_proj*vec4f(w,1.),w,uv,color,layer,norm,mat);
}
@fragment fn fs(i:V)->@location(0) vec4f {
    let k=i32(select(min(i.layer,6u),i.layer-3u,i.layer>=10u));
    let tex=textureSample(albedo,filt,i.uv,k);
    let bump=textureSample(relief,filt,i.uv,k).xy*2.-1.;
    let view=normalize(cam.camera_pos.xyz-i.world);
    let dx=dpdx(i.world); let dy=dpdy(i.world);
    let ux=dpdx(i.uv); let uy=dpdy(i.uv);
    let geom=normalize(cross(dx,dy));
    var n=select(-geom,geom,dot(view,geom)>0.);
    if dot(i.normal,i.normal)>0.001 {n=normalize(i.normal);}
    let base=select(i.color,tex.rgb*i.color,i.layer<7u || i.layer>=10u);
    if i.layer<7u {
        if tex.a<0.44 {discard;}
        let sign_uv=sign(ux.x*uy.y-ux.y*uy.x);
        n=normalize(n+0.65*sign_uv*(bump.x*normalize(dx*uy.y-dy*ux.y+vec3f(1e-8))+bump.y*normalize(dy*ux.x-dx*uy.x+vec3f(1e-8))));
    }
    let sun=vec3f(cos(style.sun_azimuth)*cos(style.sun_elevation),sin(style.sun_elevation),sin(style.sun_azimuth)*cos(style.sun_elevation));
    let lamp=vec3f(-70.,13.,f32(cam.map_height)*0.085)-i.world;
    let glow=clamp(style.night_factor+0.6*style.twilight_factor,0.,1.)*(0.96+0.04*sin(cam.elapsed_secs*3.1));
    let local=glow/(1.+dot(lamp,lamp)/1800.);
    let rough=clamp(i.material.x,0.06,1.);
    let spec=pow(max(dot(n,normalize(sun+view)),0.),2./(rough*rough));
    var lit=base*(vec3f(0.24,0.28,0.34)*(0.8+0.2*n.y)+style.sun_intensity*max(dot(n,sun),0.))+spec*mix(vec3f(0.06),base,i.material.y)*style.sun_intensity;
    lit*=mix(vec3f(1.),vec3f(0.10,0.16,0.28),style.night_factor);
    lit+=vec3f(1.,0.46,0.11)*(local*(0.12+max(dot(n,normalize(lamp)),0.))*base*4.5+select(0.,glow*2.,i.layer==8u));
    let paper=select(smoothstep(style.paper_map_start_dist,style.paper_map_full_dist,cam.camera_pos.w),style.paper_map_blend_override,style.paper_map_blend_override>=0.);
    lit=mix(lit,vec3f(0.82,0.72,0.55)*(0.10+dot(base,vec3f(0.21,0.72,0.07))*0.7),paper*0.72);
    if i.layer==0u {
        let size=vec2f(f32(cam.map_width),f32(cam.map_height));
        let rim=length(max(abs(i.world.xz-size*0.5)-size*0.5,vec2f(0.)));
        lit*=mix(0.48,1.,smoothstep(18.,31.,rim));
        let edge=length((i.world.xz/vec2f(f32(cam.map_width),f32(cam.map_height))-0.5)*1.3);
        lit=mix(lit,vec3f(0.004,0.005,0.006),smoothstep(0.8,2.4,edge));
    }
    let mapped=clamp(lit*(2.51*lit+0.03)/(lit*(2.43*lit+0.59)+0.14),vec3f(0.),vec3f(1.));
    return vec4f(select(pow(mapped,vec3f(1./2.2)),mapped,style.is_srgb_surface>0.5),1.);
}

struct Edge {
    @builtin(position) clip:vec4f,
    @location(0) world:vec3f,
    @location(1) normal:vec3f,
}
@vertex fn vs_edge(@location(0) pos:vec3f,@location(1) normal:vec3f)->Edge {
    return Edge(cam.view_proj*vec4f(pos,1.),pos,normal);
}
@fragment fn fs_edge(i:Edge)->@location(0) vec4f {
    let light=vec3f(-70.,13.,f32(cam.map_height)*0.085)-i.world;
    let strength=clamp(style.night_factor+0.6*style.twilight_factor,0.,1.);
    let falloff=1.-smoothstep(20.,125.,length(light));
    let incidence=max(dot(normalize(light),normalize(i.normal)),0.);
    return vec4f(vec3f(0.30,0.13,0.035)*strength*falloff*incidence*(1.-0.8*clamp(style.paper_map_blend_override,0.,1.)),0.);
}
