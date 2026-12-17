struct PartUniforms {
    view: vec4<f32>,
    // xy = left cheek center, zw = right cheek center
    cheek: vec4<f32>,
    // xy = left cheek radii (rx, ry), zw = right cheek radii (rx, ry)
    cheek_radii: vec4<f32>,
    // xyz = blush RGB color, w = gaussian softness factor
    blush_style: vec4<f32>,
    tint_and_amt: vec4<f32>,
    // x = use_mask, y = alpha_mul, z = blush, w = cheek_angle_rad
    flags: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: PartUniforms;
@group(0) @binding(1) var t_tex: texture_2d<f32>;
@group(0) @binding(2) var t_mask: texture_2d<f32>;
@group(0) @binding(3) var s_linear: sampler;

struct VertexInput {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) muv: vec2<f32>,
    @location(3) rest: vec2<f32>,
    @location(4) alpha: f32,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) muv: vec2<f32>,
    @location(2) rest: vec2<f32>,
    @location(3) alpha: f32,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_pos = vec4<f32>(
        in.pos.x * u.view.x + u.view.z,
        in.pos.y * u.view.y + u.view.w,
        0.0,
        1.0,
    );
    out.uv = in.uv;
    out.muv = in.muv;
    out.rest = in.rest;
    out.alpha = in.alpha;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    var c = textureSample(t_tex, s_linear, in.uv);
    // Sample mask unconditionally before non-uniform branch to obey WGSL uniformity rules.
    let m = textureSample(t_mask, s_linear, in.muv);
    if (u.flags.x > 0.5) {
        var inside = clamp((m.a - 0.22) / 0.68, 0.0, 1.0);
        let mr = m.rgb / max(m.a, 0.001);
        let luma = dot(mr, vec3<f32>(0.299, 0.587, 0.114));
        let behind = clamp((luma - 0.45) / 0.20, 0.0, 1.0);
        if (in.muv.x < 0.0 || in.muv.y < 0.0 || in.muv.x > 1.0 || in.muv.y > 1.0) {
            inside = 0.0;
        }
        c *= inside * behind;
    }
    if (u.flags.z > 0.0) {
        let theta = u.flags.w;
        let ca = cos(theta);
        let sa = sin(theta);
        let p1 = in.rest - u.cheek.xy;
        let q1 = vec2<f32>(p1.x * ca - p1.y * sa, p1.x * sa + p1.y * ca)
            / max(u.cheek_radii.xy, vec2<f32>(1.0));
        let p2 = in.rest - u.cheek.zw;
        let q2 = vec2<f32>(p2.x * ca + p2.y * sa, -p2.x * sa + p2.y * ca)
            / max(u.cheek_radii.zw, vec2<f32>(1.0));
        let d1_sq = dot(q1, q1);
        let d2_sq = dot(q2, q2);
        let softness = max(u.blush_style.w, 0.1);
        let b = (exp(-d1_sq * softness) + exp(-d2_sq * softness)) * u.flags.z * 0.42;
        c = vec4<f32>(
            mix(c.rgb, u.blush_style.rgb * c.a, clamp(b, 0.0, 1.0)),
            c.a,
        );
    }
    let rgb = mix(c.rgb, u.tint_and_amt.rgb * c.a, u.tint_and_amt.w);
    return vec4<f32>(rgb, c.a) * u.flags.y * in.alpha;
}
