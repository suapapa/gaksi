struct SceneUniforms {
    view_proj: mat4x4<f32>,
    view_mat: mat4x4<f32>,
    camera_pos_time: vec4<f32>,
    light_dir_intensity: vec4<f32>,
    light_color_ambient: vec4<f32>,
    params: vec4<f32>,
    blush_color_intensity: vec4<f32>,
    blush_uv_rect: vec4<f32>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniforms;

struct VertexInput {
    @location(0) position: vec3<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> @builtin(position) vec4<f32> {
    return scene.view_proj * vec4<f32>(in.position, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    let color = vec3<f32>(0.45, 0.92, 1.0);
    let alpha = 0.55;
    return vec4<f32>(color * alpha, alpha);
}
