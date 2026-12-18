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

struct MaterialUniforms {
    lit_color: vec4<f32>,
    shade_color_shift: vec4<f32>,
    toon_gi_cutoff_mode: vec4<f32>,
    rim_color_power: vec4<f32>,
    rim_flags: vec4<f32>,
    emissive_and_flag: vec4<f32>,
    matcap_and_flag: vec4<f32>,
    outline_color_width: vec4<f32>,
    outline_and_flags: vec4<f32>,
    uv_offset_scale: vec4<f32>,
    uv_anim: vec4<f32>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniforms;
@group(1) @binding(0) var<uniform> mat: MaterialUniforms;
@group(1) @binding(1) var base_tex: texture_2d<f32>;
@group(1) @binding(2) var shade_tex: texture_2d<f32>;
@group(1) @binding(3) var matcap_tex: texture_2d<f32>;
@group(1) @binding(4) var emissive_tex: texture_2d<f32>;
@group(1) @binding(5) var tex_sampler: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) outline_normal: vec3<f32>,
    @location(3) uv0: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_pos = scene.view_proj * vec4<f32>(in.position, 1.0);
    out.world_pos = in.position;
    let n_len = length(in.normal);
    out.world_normal = select(vec3<f32>(0.0, 1.0, 0.0), in.normal / n_len, n_len > 1e-5);
    out.uv = in.uv0;
    return out;
}

@fragment
fn fs_main(in: VertexOutput, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let uv = in.uv * mat.uv_offset_scale.zw + mat.uv_offset_scale.xy;
    let base_sample = textureSample(base_tex, tex_sampler, uv);
    let emissive_sample = textureSample(emissive_tex, tex_sampler, uv);

    let alpha_mode = i32(mat.toon_gi_cutoff_mode.w + 0.5);
    let tex_alpha = mix(1.0, base_sample.a, mat.rim_flags.z);
    var alpha = clamp(mat.lit_color.a * tex_alpha, 0.0, 1.0);
    if (alpha_mode == 0) {
        alpha = 1.0;
    } else if (alpha_mode == 1) {
        if (alpha < mat.toon_gi_cutoff_mode.z) {
            discard;
        }
        alpha = 1.0;
    }

    let base_rgb = mix(vec3<f32>(1.0), srgb_to_linear(base_sample.rgb), mat.rim_flags.z) * mat.lit_color.rgb;
    var n = normalize(in.world_normal);
    if (!is_front) {
        n = -n;
    }

    var linear_rgb = base_rgb;
    if (mat.outline_and_flags.z < 0.5) {
        let light_dir = normalize(scene.light_dir_intensity.xyz);
        let ndotl = max(dot(n, light_dir), 0.0);
        let hemi = 0.5 + 0.5 * n.y;
        let light = scene.light_color_ambient.rgb * (ndotl * scene.light_dir_intensity.w)
            + vec3<f32>(scene.light_color_ambient.w * mix(0.35, 0.85, hemi));
        let view_dir = normalize(scene.camera_pos_time.xyz - in.world_pos);
        let half_v = normalize(light_dir + view_dir);
        let spec = pow(max(dot(n, half_v), 0.0), 32.0) * 0.18 * scene.light_dir_intensity.w;
        linear_rgb = base_rgb * light + vec3<f32>(spec);
    }

    let em_tex = mix(vec3<f32>(1.0), srgb_to_linear(emissive_sample.rgb), mat.emissive_and_flag.w);
    linear_rgb += mat.emissive_and_flag.rgb * em_tex;

    let out_srgb = linear_to_srgb(clamp(linear_rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
    return vec4<f32>(out_srgb * alpha, alpha);
}
