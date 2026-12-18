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
    @location(0) world_normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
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
    let mode = i32(mat.outline_and_flags.x + 0.5);
    let width = mat.outline_color_width.w * scene.params.x;
    let n_len = length(in.outline_normal);
    let n = select(vec3<f32>(0.0, 1.0, 0.0), in.outline_normal / n_len, n_len > 1e-5);

    if (mode == 1) {
        // WorldCoordinates extrusion
        let extruded = in.position + n * width;
        out.clip_pos = scene.view_proj * vec4<f32>(extruded, 1.0);
    } else if (mode == 2) {
        // ScreenCoordinates extrusion
        var clip = scene.view_proj * vec4<f32>(in.position, 1.0);
        let clip_n = (scene.view_proj * vec4<f32>(n, 0.0)).xy;
        let len_xy = max(length(clip_n), 1e-4);
        let vp_h = max(scene.params.y, 100.0);
        clip.x += (clip_n.x / len_xy) * width * clip.w * 2.0 / vp_h;
        clip.y += (clip_n.y / len_xy) * width * clip.w * 2.0 / vp_h;
        out.clip_pos = clip;
    } else {
        out.clip_pos = scene.view_proj * vec4<f32>(in.position, 1.0);
    }
    out.world_normal = n;
    out.uv = in.uv0;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv * mat.uv_offset_scale.zw + mat.uv_offset_scale.xy;
    let base_sample = textureSample(base_tex, tex_sampler, uv);
    let alpha_mode = i32(mat.toon_gi_cutoff_mode.w + 0.5);
    let tex_alpha = mix(1.0, base_sample.a, mat.rim_flags.z);
    let alpha = clamp(mat.lit_color.a * tex_alpha, 0.0, 1.0);
    if (alpha_mode == 1 && alpha < mat.toon_gi_cutoff_mode.z) {
        discard;
    } else if (alpha_mode == 2 && alpha < 0.5) {
        discard;
    }

    let base_rgb = mix(vec3<f32>(1.0), srgb_to_linear(base_sample.rgb), mat.rim_flags.z);
    let lit_col = base_rgb * mat.lit_color.rgb;
    let light_dir = normalize(scene.light_dir_intensity.xyz);
    let light_col = scene.light_color_ambient.rgb * scene.light_dir_intensity.w + vec3<f32>(scene.light_color_ambient.w * 0.5);
    let ndotl = clamp(dot(normalize(in.world_normal), light_dir) * 0.5 + 0.5, 0.25, 1.0);
    let lit_outline = lit_col * light_col * ndotl;
    let mixed = mix(mat.outline_color_width.rgb, lit_outline * mat.outline_color_width.rgb * 2.0, clamp(mat.outline_and_flags.y, 0.0, 1.0));
    let out_srgb = linear_to_srgb(clamp(mixed, vec3<f32>(0.0), vec3<f32>(1.0)));
    return vec4<f32>(out_srgb, 1.0);
}
