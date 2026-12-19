struct BgUniforms {
    // x = width, y = height, z = mode (1 = dark, 2 = studio, 3 = green), w = unused
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: BgUniforms;

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VertexOutput {
    var pos = vec2<f32>(-1.0, -1.0);
    if (vid == 1u) {
        pos = vec2<f32>(3.0, -1.0);
    } else if (vid == 2u) {
        pos = vec2<f32>(-1.0, 3.0);
    }
    var out: VertexOutput;
    out.clip_pos = vec4<f32>(pos, 0.0, 1.0);
    out.uv = vec2<f32>((pos.x + 1.0) * 0.5, (1.0 - pos.y) * 0.5);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let mode = u32(u.params.z + 0.5);
    if (mode == 3u) {
        // #00b140
        return vec4<f32>(0.0, 0.6941, 0.2510, 1.0);
    }
    if (mode == 2u) {
        let d = length((in.uv - vec2<f32>(0.5, 0.2)) * vec2<f32>(1.0, 1.25));
        let c0 = vec3<f32>(0.9922, 0.9882, 1.0000);
        let c1 = vec3<f32>(0.9255, 0.9098, 0.9451);
        let c2 = vec3<f32>(0.8667, 0.8392, 0.8941);
        let t1 = clamp(d / 0.55, 0.0, 1.0);
        let t2 = clamp((d - 0.55) / 0.45, 0.0, 1.0);
        let rgb = select(mix(c0, c1, t1), mix(c1, c2, t2), d > 0.55);
        return vec4<f32>(rgb, 1.0);
    }
    // mode == 1 (dark)
    let d = length((in.uv - vec2<f32>(0.5, 0.3)) * vec2<f32>(1.1, 1.25));
    let c0 = vec3<f32>(0.2275, 0.1333, 0.2118);
    let c1 = vec3<f32>(0.1412, 0.0902, 0.1608);
    let c2 = vec3<f32>(0.0824, 0.0588, 0.1098);
    let t1 = clamp(d / 0.45, 0.0, 1.0);
    let t2 = clamp((d - 0.45) / 0.55, 0.0, 1.0);
    var rgb = select(mix(c0, c1, t1), mix(c1, c2, t2), d > 0.45);
    let px = in.uv * u.params.xy;
    let gx = px.x - floor(px.x / 40.0) * 40.0;
    let gy = px.y - floor(px.y / 40.0) * 40.0;
    if (gx < 1.0 || gy < 1.0) {
        rgb = mix(rgb, vec3<f32>(1.0), 0.025);
    }
    return vec4<f32>(rgb, 1.0);
}
