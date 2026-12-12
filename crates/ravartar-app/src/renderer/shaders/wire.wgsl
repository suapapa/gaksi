struct WireUniforms {
    view: vec4<f32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: WireUniforms;

struct VertexInput {
    @location(0) pos: vec2<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> @builtin(position) vec4<f32> {
    return vec4<f32>(
        in.pos.x * u.view.x + u.view.z,
        in.pos.y * u.view.y + u.view.w,
        0.0,
        1.0,
    );
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(u.color.rgb * u.color.a, u.color.a);
}
