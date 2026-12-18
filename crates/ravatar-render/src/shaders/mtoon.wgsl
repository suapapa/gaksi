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
    let time = scene.camera_pos_time.w;
    let rot = mat.uv_anim.w + mat.uv_anim.z * time;
    let c_r = cos(rot);
    let s_r = sin(rot);
    let uv_scaled = in.uv * mat.uv_offset_scale.zw;
    let uv_rot = vec2<f32>(
        uv_scaled.x * c_r - uv_scaled.y * s_r,
        uv_scaled.x * s_r + uv_scaled.y * c_r,
    );
    let uv = uv_rot + mat.uv_offset_scale.xy + mat.uv_anim.xy * time;

    // Sample all textures in uniform control flow before any alpha discard.
    let base_sample = textureSample(base_tex, tex_sampler, uv);
    let shade_sample = textureSample(shade_tex, tex_sampler, uv);
    let emissive_sample = textureSample(emissive_tex, tex_sampler, uv);

    var n = normalize(in.world_normal);
    if (!is_front) {
        n = -n;
    }
    let view_n = normalize((scene.view_mat * vec4<f32>(n, 0.0)).xyz);
    let matcap_uv = clamp(view_n.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5, 0.5), vec2<f32>(0.0), vec2<f32>(1.0));
    let matcap_sample = textureSample(matcap_tex, tex_sampler, matcap_uv);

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

    let base_rgb = mix(vec3<f32>(1.0), srgb_to_linear(base_sample.rgb), mat.rim_flags.z);
    let lit_col = base_rgb * mat.lit_color.rgb;
    let shade_tex_rgb = mix(base_rgb, srgb_to_linear(shade_sample.rgb), mat.rim_flags.w);
    let shade_col = shade_tex_rgb * mat.shade_color_shift.rgb;

    let light_dir = normalize(scene.light_dir_intensity.xyz);
    let light_col = scene.light_color_ambient.rgb * scene.light_dir_intensity.w;
    let ambient = scene.light_color_ambient.w;

    let ndotl = dot(n, light_dir);
    let shift = mat.shade_color_shift.w;
    let toony = clamp(mat.toon_gi_cutoff_mode.x, 0.0, 1.0);
    let feather = max(1.0 - toony, 0.002);
    let shading = smoothstep(-feather, feather, ndotl + shift);

    var linear_rgb = mix(shade_col, lit_col, shading);
    let gi_eq = clamp(mat.toon_gi_cutoff_mode.y, 0.0, 1.0);
    let direct_light = light_col * (0.85 + 0.15 * shading) + vec3<f32>(ambient * 0.25);
    let uniform_light = light_col * 0.88 + vec3<f32>(ambient * 0.25);
    let light_term = mix(direct_light, uniform_light, gi_eq);
    linear_rgb *= min(light_term, vec3<f32>(1.12));
    if (mat.outline_and_flags.z > 0.5) {
        linear_rgb = lit_col;
    }

    // Parametric rim light
    let view_dir = normalize(scene.camera_pos_time.xyz - in.world_pos);
    let ndotv = clamp(dot(n, view_dir), 0.0, 1.0);
    let rim_raw = pow(clamp(1.0 - ndotv + mat.rim_flags.x, 0.0, 1.0), max(mat.rim_color_power.w, 0.5));
    let rim_light = mix(vec3<f32>(1.0), light_col * max(shading, 0.25), mat.rim_flags.y);
    linear_rgb += mat.rim_color_power.rgb * rim_raw * rim_light;

    // MatCap additive reflection
    let matcap_col = srgb_to_linear(matcap_sample.rgb) * mat.matcap_and_flag.rgb * mat.matcap_and_flag.w;
    linear_rgb += matcap_col;

    // Emissive
    let em_tex = mix(vec3<f32>(1.0), srgb_to_linear(emissive_sample.rgb), mat.emissive_and_flag.w);
    linear_rgb += mat.emissive_and_flag.rgb * em_tex;

    // Ravatar procedural cheek blush on face skin materials
    let blush_amt = scene.params.z * scene.params.w * mat.outline_and_flags.w * scene.blush_color_intensity.w;
    if (blush_amt > 0.001) {
        let rect = scene.blush_uv_rect;
        let center_y = rect.y + rect.w * 0.5;
        let left_x = rect.x + rect.z * 0.18;
        let right_x = rect.x + rect.z * 0.82;
        let rx = max(rect.z * 0.22, 0.03);
        let ry = max(rect.w * 0.55, 0.025);
        let d_l = length(vec2<f32>((in.uv.x - left_x) / rx, (in.uv.y - center_y) / ry));
        let d_r = length(vec2<f32>((in.uv.x - right_x) / rx, (in.uv.y - center_y) / ry));
        let mask_b = exp(-2.4 * min(d_l * d_l, d_r * d_r)) * step(min(d_l, d_r), 1.35);
        linear_rgb = mix(linear_rgb, scene.blush_color_intensity.rgb, clamp(blush_amt * mask_b * 0.58, 0.0, 0.75));
    }

    let out_srgb = linear_to_srgb(clamp(linear_rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
    return vec4<f32>(out_srgb * alpha, alpha);
}
