//! WebGPU/WebGL2 3D MToon, inverted-hull outline, PBR fallback, and wireframe renderer
//! for VRM 1.0 / normalized VRM 0.x characters.

use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec3};
use ravatar_model::LoadedVrmPackage;
use ravatar_rig::BackgroundMode;
use ravatar_vrm::{
    AlphaMode, OutlineWidthMode, VrmMaterial, VrmModelData, VrmSimulation, VrmTextureRef,
};
use wgpu::util::DeviceExt;

const MTOON_WGSL: &str = include_str!("shaders/mtoon.wgsl");
const MTOON_OUTLINE_WGSL: &str = include_str!("shaders/mtoon_outline.wgsl");
const PBR_FALLBACK_WGSL: &str = include_str!("shaders/pbr_fallback.wgsl");
const WIRE3D_WGSL: &str = include_str!("shaders/wire3d.wgsl");
const BG_WGSL: &str = include_str!("shaders/bg.wgsl");

/// Interleaved per-vertex attributes uploaded each frame after CPU morph + LBS skinning.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct VrmRenderVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub outline_normal: [f32; 3],
    pub uv0: [f32; 2],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct SceneUniforms {
    view_proj: [[f32; 4]; 4],
    view_mat: [[f32; 4]; 4],
    camera_pos_time: [f32; 4],
    light_dir_intensity: [f32; 4],
    light_color_ambient: [f32; 4],
    params: [f32; 4],
    blush_color_intensity: [f32; 4],
    blush_uv_rect: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct MaterialUniforms {
    lit_color: [f32; 4],
    shade_color_shift: [f32; 4],
    toon_gi_cutoff_mode: [f32; 4],
    rim_color_power: [f32; 4],
    rim_flags: [f32; 4],
    emissive_and_flag: [f32; 4],
    matcap_and_flag: [f32; 4],
    outline_color_width: [f32; 4],
    outline_and_flags: [f32; 4],
    uv_offset_scale: [f32; 4],
    uv_anim: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct BgUniforms {
    params: [f32; 4],
}

struct GpuMaterial {
    bind_group: wgpu::BindGroup,
    is_mtoon: bool,
    alpha_mode: AlphaMode,
    double_sided: bool,
    has_outline: bool,
    render_queue_offset: i32,
}

struct DrawPrimitive {
    node_idx: usize,
    mesh_idx: usize,
    prim_idx: usize,
    skin_idx: Option<usize>,
    material_idx: usize,
    vertex_buffer: wgpu::Buffer,
    tri_index_buffer: wgpu::Buffer,
    tri_count: u32,
    line_index_buffer: wgpu::Buffer,
    line_count: u32,
}

struct OffscreenAttachments {
    width: u32,
    height: u32,
    msaa_view: Option<wgpu::TextureView>,
    depth_view: wgpu::TextureView,
}

/// WebGPU/WebGL2 3D MToon renderer with optional 4x MSAA, `Depth32Float`, inverted-hull outlines,
/// and premultiplied transparent overlay output.
pub struct Vrm3DRenderer {
    target_format: wgpu::TextureFormat,
    sample_count: u32,
    mtoon_opaque_cull: wgpu::RenderPipeline,
    mtoon_opaque_double: wgpu::RenderPipeline,
    mtoon_blend_cull: wgpu::RenderPipeline,
    mtoon_blend_double: wgpu::RenderPipeline,
    mtoon_outline: wgpu::RenderPipeline,
    pbr_opaque_cull: wgpu::RenderPipeline,
    pbr_opaque_double: wgpu::RenderPipeline,
    pbr_blend_cull: wgpu::RenderPipeline,
    pbr_blend_double: wgpu::RenderPipeline,
    wire_pipeline: wgpu::RenderPipeline,
    bg_pipeline: wgpu::RenderPipeline,
    material_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white_view: wgpu::TextureView,
    black_view: wgpu::TextureView,
    scene_uniform_buffer: wgpu::Buffer,
    scene_bind_group: wgpu::BindGroup,
    bg_uniform_buffer: wgpu::Buffer,
    bg_bind_group: wgpu::BindGroup,
    materials: Vec<GpuMaterial>,
    primitives: Vec<DrawPrimitive>,
    loaded_model: Option<Arc<VrmModelData>>,
    attachments: Option<OffscreenAttachments>,
    vertex_scratch: Vec<VrmRenderVertex>,
    opaque_order_scratch: Vec<(usize, i32)>,
    blend_order_scratch: Vec<(usize, f32, i32)>,
}

impl Vrm3DRenderer {
    /// Creates all 3D WGSL pipelines without loading a VRM asset yet.
    ///
    /// Pass `sample_count = 4` for 4x MSAA when supported by the adapter/surface, or `1` fallback.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        let sample_count = if sample_count >= 4 { 4 } else { 1 };
        let mtoon_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ravatar-mtoon-shader"),
            source: wgpu::ShaderSource::Wgsl(MTOON_WGSL.into()),
        });
        let outline_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ravatar-mtoon-outline-shader"),
            source: wgpu::ShaderSource::Wgsl(MTOON_OUTLINE_WGSL.into()),
        });
        let pbr_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ravatar-pbr-fallback-shader"),
            source: wgpu::ShaderSource::Wgsl(PBR_FALLBACK_WGSL.into()),
        });
        let wire_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ravatar-wire3d-shader"),
            source: wgpu::ShaderSource::Wgsl(WIRE3D_WGSL.into()),
        });
        let bg_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ravatar-bg3d-shader"),
            source: wgpu::ShaderSource::Wgsl(BG_WGSL.into()),
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ravatar-3d-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let white_view =
            create_solid_texture(device, queue, "ravatar-white-1x1", [255, 255, 255, 255]);
        let black_view = create_solid_texture(device, queue, "ravatar-black-1x1", [0, 0, 0, 255]);

        let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ravatar-3d-scene-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(
                        std::mem::size_of::<SceneUniforms>() as u64,
                    ),
                },
                count: None,
            }],
        });

        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let material_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ravatar-3d-mat-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(std::mem::size_of::<
                            MaterialUniforms,
                        >()
                            as u64),
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                tex_entry(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let bg_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ravatar-3d-bg-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(
                        std::mem::size_of::<BgUniforms>() as u64
                    ),
                },
                count: None,
            }],
        });

        let full_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ravatar-3d-full-layout"),
            bind_group_layouts: &[Some(&scene_bgl), Some(&material_bgl)],
            immediate_size: 0,
        });
        let wire_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ravatar-3d-wire-layout"),
            bind_group_layouts: &[Some(&scene_bgl)],
            immediate_size: 0,
        });
        let bg_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ravatar-3d-bg-layout"),
            bind_group_layouts: &[Some(&bg_bgl)],
            immediate_size: 0,
        });

        const VRM_ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
            0 => Float32x3,
            1 => Float32x3,
            2 => Float32x3,
            3 => Float32x2,
        ];
        const WIRE_ATTRS: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![
            0 => Float32x3,
        ];

        let mtoon_opaque_cull = create_3d_pipeline(
            device,
            "mtoon-opaque-cull",
            &full_layout,
            &mtoon_shader,
            &VRM_ATTRS,
            target_format,
            sample_count,
            Some(wgpu::Face::Back),
            true,
            false,
        );
        let mtoon_opaque_double = create_3d_pipeline(
            device,
            "mtoon-opaque-double",
            &full_layout,
            &mtoon_shader,
            &VRM_ATTRS,
            target_format,
            sample_count,
            None,
            true,
            false,
        );
        let mtoon_blend_cull = create_3d_pipeline(
            device,
            "mtoon-blend-cull",
            &full_layout,
            &mtoon_shader,
            &VRM_ATTRS,
            target_format,
            sample_count,
            Some(wgpu::Face::Back),
            false,
            false,
        );
        let mtoon_blend_double = create_3d_pipeline(
            device,
            "mtoon-blend-double",
            &full_layout,
            &mtoon_shader,
            &VRM_ATTRS,
            target_format,
            sample_count,
            None,
            false,
            false,
        );
        let mtoon_outline = create_3d_pipeline(
            device,
            "mtoon-outline",
            &full_layout,
            &outline_shader,
            &VRM_ATTRS,
            target_format,
            sample_count,
            Some(wgpu::Face::Front),
            true,
            false,
        );

        let pbr_opaque_cull = create_3d_pipeline(
            device,
            "pbr-opaque-cull",
            &full_layout,
            &pbr_shader,
            &VRM_ATTRS,
            target_format,
            sample_count,
            Some(wgpu::Face::Back),
            true,
            false,
        );
        let pbr_opaque_double = create_3d_pipeline(
            device,
            "pbr-opaque-double",
            &full_layout,
            &pbr_shader,
            &VRM_ATTRS,
            target_format,
            sample_count,
            None,
            true,
            false,
        );
        let pbr_blend_cull = create_3d_pipeline(
            device,
            "pbr-blend-cull",
            &full_layout,
            &pbr_shader,
            &VRM_ATTRS,
            target_format,
            sample_count,
            Some(wgpu::Face::Back),
            false,
            false,
        );
        let pbr_blend_double = create_3d_pipeline(
            device,
            "pbr-blend-double",
            &full_layout,
            &pbr_shader,
            &VRM_ATTRS,
            target_format,
            sample_count,
            None,
            false,
            false,
        );
        let wire_pipeline = create_3d_pipeline(
            device,
            "wire3d",
            &wire_layout,
            &wire_shader,
            &WIRE_ATTRS,
            target_format,
            sample_count,
            None,
            false,
            true,
        );

        let bg_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ravatar-3d-bg-pipeline"),
            layout: Some(&bg_layout),
            vertex: wgpu::VertexState {
                module: &bg_shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &bg_shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let scene_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ravatar-3d-scene-uni"),
            contents: bytemuck::bytes_of(&SceneUniforms::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ravatar-3d-scene-bg"),
            layout: &scene_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene_uniform_buffer.as_entire_binding(),
            }],
        });

        let bg_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ravatar-3d-bg-uni"),
            contents: bytemuck::bytes_of(&BgUniforms {
                params: [520.0, 680.0, 0.0, 0.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bg_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ravatar-3d-bg-bg"),
            layout: &bg_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: bg_uniform_buffer.as_entire_binding(),
            }],
        });

        Self {
            target_format,
            sample_count,
            mtoon_opaque_cull,
            mtoon_opaque_double,
            mtoon_blend_cull,
            mtoon_blend_double,
            mtoon_outline,
            pbr_opaque_cull,
            pbr_opaque_double,
            pbr_blend_cull,
            pbr_blend_double,
            wire_pipeline,
            bg_pipeline,
            material_bgl,
            sampler,
            white_view,
            black_view,
            scene_uniform_buffer,
            scene_bind_group,
            bg_uniform_buffer,
            bg_bind_group,
            materials: Vec::new(),
            primitives: Vec::new(),
            loaded_model: None,
            attachments: None,
            vertex_scratch: Vec::new(),
            opaque_order_scratch: Vec::new(),
            blend_order_scratch: Vec::new(),
        }
    }

    /// Uploads VRM textures, materials, and mesh index/vertex buffers onto the GPU.
    pub fn load_vrm(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, pkg: &LoadedVrmPackage) {
        let mut tex_views = Vec::with_capacity(pkg.images.len());
        for (idx, img) in pkg.images.iter().enumerate() {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&format!("vrm-img-{idx}")),
                size: wgpu::Extent3d {
                    width: img.width.max(1),
                    height: img.height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &img.straight_rgba8,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * img.width.max(1)),
                    rows_per_image: Some(img.height.max(1)),
                },
                wgpu::Extent3d {
                    width: img.width.max(1),
                    height: img.height.max(1),
                    depth_or_array_layers: 1,
                },
            );
            tex_views.push(tex.create_view(&wgpu::TextureViewDescriptor::default()));
        }

        let resolve_tex = |tref: Option<VrmTextureRef>| -> Option<&wgpu::TextureView> {
            let t = tref?;
            let tex = pkg.model.textures.get(t.texture_index)?;
            tex_views.get(tex.image_index)
        };

        self.materials.clear();
        for (m_idx, mat) in pkg.model.materials.iter().enumerate() {
            self.materials.push(build_gpu_material(
                device,
                &self.material_bgl,
                &self.sampler,
                &self.white_view,
                &self.black_view,
                resolve_tex,
                mat,
                m_idx,
            ));
        }
        if self.materials.is_empty() {
            let default_mat = VrmMaterial::default();
            self.materials.push(build_gpu_material(
                device,
                &self.material_bgl,
                &self.sampler,
                &self.white_view,
                &self.black_view,
                resolve_tex,
                &default_mat,
                0,
            ));
        }

        self.primitives.clear();
        let mut max_verts = 0usize;

        for (node_idx, node) in pkg.model.nodes.iter().enumerate() {
            let Some(mesh_idx) = node.mesh else {
                continue;
            };
            let Some(mesh) = pkg.model.meshes.get(mesh_idx) else {
                continue;
            };
            for (prim_idx, prim) in mesh.primitives.iter().enumerate() {
                if prim.vertices.is_empty() || prim.indices.is_empty() {
                    continue;
                }
                max_verts = max_verts.max(prim.vertices.len());
                let initial_verts: Vec<VrmRenderVertex> = prim
                    .vertices
                    .iter()
                    .map(|v| VrmRenderVertex {
                        position: v.position,
                        normal: v.normal,
                        outline_normal: v.outline_normal,
                        uv0: v.uv0,
                    })
                    .collect();
                let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(&format!("vrm-vb-{node_idx}-{prim_idx}")),
                    contents: bytemuck::cast_slice(&initial_verts),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                });
                let tri_index_buffer =
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(&format!("vrm-tri-{node_idx}-{prim_idx}")),
                        contents: bytemuck::cast_slice(&prim.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    });
                let line_indices = build_wire_indices(&prim.indices);
                let line_index_buffer =
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(&format!("vrm-line-{node_idx}-{prim_idx}")),
                        contents: bytemuck::cast_slice(&line_indices),
                        usage: wgpu::BufferUsages::INDEX,
                    });

                let material_idx = prim
                    .material
                    .filter(|&m| m < self.materials.len())
                    .unwrap_or(0);

                self.primitives.push(DrawPrimitive {
                    node_idx,
                    mesh_idx,
                    prim_idx,
                    skin_idx: node.skin,
                    material_idx,
                    vertex_buffer,
                    tri_index_buffer,
                    tri_count: prim.indices.len() as u32,
                    line_index_buffer,
                    line_count: line_indices.len() as u32,
                });
            }
        }

        if self.vertex_scratch.capacity() < max_verts {
            self.vertex_scratch
                .reserve(max_verts - self.vertex_scratch.capacity());
        }
        self.loaded_model = Some(Arc::new(pkg.model.clone()));
    }

    /// Evaluates CPU morphs + LBS skinning and renders the active 3D VRM frame into `target_view`.
    #[expect(
        clippy::too_many_arguments,
        reason = "Render pass takes explicit device, queue, encoder, target view, pixel size, background, and simulation"
    )]
    pub fn render_to_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_size: [u32; 2],
        bg: BackgroundMode,
        sim: &VrmSimulation,
    ) {
        let width = target_size[0].max(1);
        let height = target_size[1].max(1);
        self.ensure_attachments(device, width, height);

        let frame = sim.frame();
        let eye = sim.camera.eye_position();
        let view_proj = frame.camera_proj * frame.camera_view;

        let blush_spec = sim.spec.as_ref().map(|s| s.blush).unwrap_or_default();
        let blush_rect = blush_spec.uv_rect.unwrap_or([0.28, 0.54, 0.44, 0.14]);
        let blush_lin = [
            blush_spec.color[0].max(0.0).powf(2.2),
            blush_spec.color[1].max(0.0).powf(2.2),
            blush_spec.color[2].max(0.0).powf(2.2),
        ];

        let scene_u = SceneUniforms {
            view_proj: view_proj.to_cols_array_2d(),
            view_mat: frame.camera_view.to_cols_array_2d(),
            camera_pos_time: [eye.x, eye.y, eye.z, sim.t],
            light_dir_intensity: [
                frame.light_dir.x,
                frame.light_dir.y,
                frame.light_dir.z,
                sim.lighting.key_intensity,
            ],
            light_color_ambient: [
                sim.lighting.key_color[0],
                sim.lighting.key_color[1],
                sim.lighting.key_color[2],
                sim.lighting.ambient_intensity,
            ],
            params: [
                sim.lighting.outline_width_scale,
                height as f32,
                frame.cheek_blush,
                if blush_spec.enabled { 1.0 } else { 0.0 },
            ],
            blush_color_intensity: [
                blush_lin[0],
                blush_lin[1],
                blush_lin[2],
                blush_spec.intensity,
            ],
            blush_uv_rect: blush_rect,
        };
        queue.write_buffer(&self.scene_uniform_buffer, 0, bytemuck::bytes_of(&scene_u));

        if bg != BackgroundMode::Transparent {
            queue.write_buffer(
                &self.bg_uniform_buffer,
                0,
                bytemuck::bytes_of(&BgUniforms {
                    params: [width as f32, height as f32, bg_mode_float(bg), 0.0],
                }),
            );
        }

        self.opaque_order_scratch.clear();
        self.blend_order_scratch.clear();
        if let Some(model) = &self.loaded_model {
            for (draw_idx, dp) in self.primitives.iter().enumerate() {
                if frame
                    .hidden_nodes
                    .get(dp.node_idx)
                    .copied()
                    .unwrap_or(false)
                {
                    continue;
                }
                let prim = &model.meshes[dp.mesh_idx].primitives[dp.prim_idx];
                let morph_weights = frame
                    .mesh_morph_weights
                    .get(dp.mesh_idx)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let skin_mats = dp
                    .skin_idx
                    .and_then(|s| frame.skin_matrices.get(s))
                    .map(Vec::as_slice);
                let rigid_mat = frame
                    .node_world_transforms
                    .get(dp.node_idx)
                    .copied()
                    .unwrap_or(Mat4::IDENTITY);
                let explode_off = frame
                    .explode_offsets
                    .get(dp.node_idx)
                    .copied()
                    .unwrap_or(Vec3::ZERO);

                self.vertex_scratch.clear();
                let mut centroid = Vec3::ZERO;

                for (v_idx, v) in prim.vertices.iter().enumerate() {
                    let mut p = Vec3::from_array(v.position);
                    let mut n = Vec3::from_array(v.normal);
                    let mut on = Vec3::from_array(v.outline_normal);

                    for (t_idx, &w) in morph_weights.iter().enumerate() {
                        if w.abs() <= 1e-4 {
                            continue;
                        }
                        if let Some(mt) = prim.morph_targets.get(t_idx) {
                            if let Some(&dp_v) = mt.position_deltas.get(v_idx) {
                                p += Vec3::from_array(dp_v) * w;
                            }
                            if let Some(&dn_v) = mt.normal_deltas.get(v_idx) {
                                n += Vec3::from_array(dn_v) * w;
                                on += Vec3::from_array(dn_v) * w;
                            }
                        }
                    }

                    let mat = match skin_mats {
                        Some(mats) => blend_skin_matrix(mats, v.joints_0, v.weights_0),
                        None => rigid_mat,
                    };
                    let world_p = mat.transform_point3(p) + explode_off;
                    let n_mat = normal_matrix(mat);
                    let world_n = (n_mat * n).normalize_or(Vec3::Y);
                    let world_on = (n_mat * on).normalize_or(world_n);

                    centroid += world_p;
                    self.vertex_scratch.push(VrmRenderVertex {
                        position: world_p.to_array(),
                        normal: world_n.to_array(),
                        outline_normal: world_on.to_array(),
                        uv0: v.uv0,
                    });
                }

                queue.write_buffer(
                    &dp.vertex_buffer,
                    0,
                    bytemuck::cast_slice(&self.vertex_scratch),
                );

                let gmat = &self.materials[dp.material_idx];
                if matches!(gmat.alpha_mode, AlphaMode::Blend) {
                    let count = self.vertex_scratch.len().max(1) as f32;
                    let dist_sq = (centroid / count - eye).length_squared();
                    self.blend_order_scratch
                        .push((draw_idx, dist_sq, gmat.render_queue_offset));
                } else {
                    self.opaque_order_scratch
                        .push((draw_idx, gmat.render_queue_offset));
                }
            }
        }

        self.opaque_order_scratch
            .sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        self.blend_order_scratch
            .sort_by(|a, b| a.2.cmp(&b.2).then_with(|| b.1.total_cmp(&a.1)));

        let Some(att) = &self.attachments else {
            return;
        };

        let (color_view, resolve_target) = match &att.msaa_view {
            Some(msaa) => (msaa, Some(target_view)),
            None => (target_view, None),
        };

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ravatar-3d-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color_view,
                depth_slice: None,
                resolve_target,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: if resolve_target.is_some() {
                        wgpu::StoreOp::Discard
                    } else {
                        wgpu::StoreOp::Store
                    },
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &att.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        if bg != BackgroundMode::Transparent {
            pass.set_pipeline(&self.bg_pipeline);
            pass.set_bind_group(0, &self.bg_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        // Pass 1: Sorted Opaque & Mask primitives
        for &(draw_idx, _) in &self.opaque_order_scratch {
            let dp = &self.primitives[draw_idx];
            let mat = &self.materials[dp.material_idx];
            let pipeline = match (mat.is_mtoon, mat.double_sided) {
                (true, false) => &self.mtoon_opaque_cull,
                (true, true) => &self.mtoon_opaque_double,
                (false, false) => &self.pbr_opaque_cull,
                (false, true) => &self.pbr_opaque_double,
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.scene_bind_group, &[]);
            pass.set_bind_group(1, &mat.bind_group, &[]);
            pass.set_vertex_buffer(0, dp.vertex_buffer.slice(..));
            pass.set_index_buffer(dp.tri_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..dp.tri_count, 0, 0..1);

            if mat.has_outline && sim.lighting.outline_width_scale > 0.001 {
                pass.set_pipeline(&self.mtoon_outline);
                pass.set_bind_group(0, &self.scene_bind_group, &[]);
                pass.set_bind_group(1, &mat.bind_group, &[]);
                pass.set_vertex_buffer(0, dp.vertex_buffer.slice(..));
                pass.set_index_buffer(dp.tri_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..dp.tri_count, 0, 0..1);
            }
        }

        // Pass 2: Sorted Blend primitives (back-to-front)
        for &(draw_idx, _, _) in &self.blend_order_scratch {
            let dp = &self.primitives[draw_idx];
            let mat = &self.materials[dp.material_idx];
            let pipeline = match (mat.is_mtoon, mat.double_sided) {
                (true, false) => &self.mtoon_blend_cull,
                (true, true) => &self.mtoon_blend_double,
                (false, false) => &self.pbr_blend_cull,
                (false, true) => &self.pbr_blend_double,
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.scene_bind_group, &[]);
            pass.set_bind_group(1, &mat.bind_group, &[]);
            pass.set_vertex_buffer(0, dp.vertex_buffer.slice(..));
            pass.set_index_buffer(dp.tri_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..dp.tri_count, 0, 0..1);
        }

        // Pass 3: Optional 3D wireframe overlay
        if sim.wire {
            pass.set_pipeline(&self.wire_pipeline);
            pass.set_bind_group(0, &self.scene_bind_group, &[]);
            for dp in &self.primitives {
                if frame
                    .hidden_nodes
                    .get(dp.node_idx)
                    .copied()
                    .unwrap_or(false)
                {
                    continue;
                }
                pass.set_vertex_buffer(0, dp.vertex_buffer.slice(..));
                pass.set_index_buffer(dp.line_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..dp.line_count, 0, 0..1);
            }
        }
    }

    fn ensure_attachments(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if let Some(att) = &self.attachments
            && att.width == width
            && att.height == height
        {
            return;
        }
        let msaa_view = if self.sample_count > 1 {
            let msaa_tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("ravatar-3d-msaa-color"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: self.sample_count,
                dimension: wgpu::TextureDimension::D2,
                format: self.target_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            Some(msaa_tex.create_view(&wgpu::TextureViewDescriptor::default()))
        } else {
            None
        };

        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ravatar-3d-depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: self.sample_count,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

        self.attachments = Some(OffscreenAttachments {
            width,
            height,
            msaa_view,
            depth_view,
        });
    }

    /// Renders `sim` offscreen with `4x MSAA` + `Depth32Float` to a straight-alpha RGBA8 buffer.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render_offscreen_vrm_rgba8(
        pkg: &LoadedVrmPackage,
        sim: &VrmSimulation,
        width: u32,
        height: u32,
        bg: BackgroundMode,
    ) -> Result<Vec<u8>> {
        let width = width.max(1);
        let height = height.max(1);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .context("failed to acquire offscreen wgpu adapter")?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .context("failed to acquire offscreen wgpu device")?;

        let target_format = wgpu::TextureFormat::Rgba8Unorm;
        let supports_4x = adapter
            .get_texture_format_features(target_format)
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4);
        let sample_count = if supports_4x { 4 } else { 1 };

        let mut renderer = Self::new(&device, &queue, target_format, sample_count);
        renderer.load_vrm(&device, &queue, pkg);

        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ravatar-3d-offscreen-target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());

        let unpadded_bpr = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ravatar-3d-offscreen-readback"),
            size: u64::from(padded_bpr) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ravatar-3d-offscreen-encoder"),
        });
        renderer.render_to_view(
            &device,
            &queue,
            &mut encoder,
            &view,
            [width, height],
            bg,
            sim,
        );
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .context("device poll failed during offscreen readback")?;
        rx.recv()
            .context("readback channel dropped")?
            .context("failed to map offscreen buffer")?;

        let mapped = slice
            .get_mapped_range()
            .context("failed to obtain mapped readback buffer view")?;
        let mut out = Vec::with_capacity((unpadded_bpr * height) as usize);
        for row in 0..height {
            let start = (row * padded_bpr) as usize;
            let end = start + unpadded_bpr as usize;
            out.extend_from_slice(&mapped[start..end]);
        }
        drop(mapped);
        readback.unmap();

        crate::unpremultiply_rgba8(&mut out);
        Ok(out)
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Shared render pipeline constructor avoiding duplicated pipeline boilerplate"
)]
fn create_3d_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    attrs: &[wgpu::VertexAttribute],
    target_format: wgpu::TextureFormat,
    sample_count: u32,
    cull_mode: Option<wgpu::Face>,
    depth_write_enabled: bool,
    is_line_list: bool,
) -> wgpu::RenderPipeline {
    let premul_blend = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<VrmRenderVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: attrs,
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: if is_line_list {
                wgpu::PrimitiveTopology::LineList
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            cull_mode,
            front_face: wgpu::FrontFace::Ccw,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(depth_write_enabled),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: Some(premul_blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_solid_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    rgba: [u8; 4],
) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

#[expect(
    clippy::too_many_arguments,
    reason = "Material bind-group builder takes shared fallback views and resolved texture closure"
)]
fn build_gpu_material<'a, F>(
    device: &wgpu::Device,
    material_bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    white_view: &'a wgpu::TextureView,
    black_view: &'a wgpu::TextureView,
    resolve_tex: F,
    mat: &VrmMaterial,
    idx: usize,
) -> GpuMaterial
where
    F: Fn(Option<VrmTextureRef>) -> Option<&'a wgpu::TextureView>,
{
    let base_view = resolve_tex(mat.base_color_texture);
    let shade_view = resolve_tex(mat.mtoon.shade_texture);
    let matcap_view = resolve_tex(mat.mtoon.matcap_texture);
    let emissive_view = resolve_tex(mat.emissive_texture);

    let (alpha_cutoff, alpha_mode_f) = match mat.alpha_mode {
        AlphaMode::Opaque => (0.5, 0.0),
        AlphaMode::Mask { cutoff } => (cutoff, 1.0),
        AlphaMode::Blend => (0.5, 2.0),
    };
    let outline_mode_f = match mat.mtoon.outline_width_mode {
        OutlineWidthMode::None => 0.0,
        OutlineWidthMode::WorldCoordinates => 1.0,
        OutlineWidthMode::ScreenCoordinates => 2.0,
    };

    let lower_name = mat.name.to_ascii_lowercase();
    let allow_blush = if (lower_name.contains("face")
        && !lower_name.contains("brow")
        && !lower_name.contains("lash")
        && !lower_name.contains("line")
        && !lower_name.contains("mouth")
        && !lower_name.contains("eye"))
        || lower_name == "mat_face_skin"
    {
        1.0
    } else {
        0.0
    };

    let uv_ref = mat.base_color_texture.unwrap_or(VrmTextureRef {
        texture_index: 0,
        tex_coord: 0,
        offset: [0.0, 0.0],
        scale: [1.0, 1.0],
        rotation: 0.0,
    });

    let uni = MaterialUniforms {
        lit_color: mat.base_color_factor,
        shade_color_shift: [
            mat.mtoon.shade_color[0],
            mat.mtoon.shade_color[1],
            mat.mtoon.shade_color[2],
            mat.mtoon.shading_shift_factor,
        ],
        toon_gi_cutoff_mode: [
            mat.mtoon.shading_toony_factor,
            mat.mtoon.gi_equalization_factor,
            alpha_cutoff,
            alpha_mode_f,
        ],
        rim_color_power: [
            mat.mtoon.parametric_rim_color[0],
            mat.mtoon.parametric_rim_color[1],
            mat.mtoon.parametric_rim_color[2],
            mat.mtoon.parametric_rim_fresnel_power,
        ],
        rim_flags: [
            mat.mtoon.parametric_rim_lift,
            mat.mtoon.rim_lighting_mix_factor,
            if base_view.is_some() { 1.0 } else { 0.0 },
            if shade_view.is_some() { 1.0 } else { 0.0 },
        ],
        emissive_and_flag: [
            mat.emissive_factor[0] * mat.emissive_strength,
            mat.emissive_factor[1] * mat.emissive_strength,
            mat.emissive_factor[2] * mat.emissive_strength,
            if emissive_view.is_some() { 1.0 } else { 0.0 },
        ],
        matcap_and_flag: [
            mat.mtoon.matcap_factor[0],
            mat.mtoon.matcap_factor[1],
            mat.mtoon.matcap_factor[2],
            if matcap_view.is_some() { 1.0 } else { 0.0 },
        ],
        outline_color_width: [
            mat.mtoon.outline_color[0],
            mat.mtoon.outline_color[1],
            mat.mtoon.outline_color[2],
            mat.mtoon.outline_width_factor,
        ],
        outline_and_flags: [
            outline_mode_f,
            mat.mtoon.outline_lighting_mix_factor,
            if mat.unlit { 1.0 } else { 0.0 },
            allow_blush,
        ],
        uv_offset_scale: [
            uv_ref.offset[0],
            uv_ref.offset[1],
            uv_ref.scale[0],
            uv_ref.scale[1],
        ],
        uv_anim: [
            mat.mtoon.uv_animation_scroll_x_speed,
            mat.mtoon.uv_animation_scroll_y_speed,
            mat.mtoon.uv_animation_rotation_speed,
            uv_ref.rotation,
        ],
    };

    let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(&format!("vrm-mat-uni-{idx}")),
        contents: bytemuck::bytes_of(&uni),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(&format!("vrm-mat-bg-{idx}")),
        layout: material_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(base_view.unwrap_or(white_view)),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(shade_view.unwrap_or(white_view)),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(matcap_view.unwrap_or(black_view)),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(emissive_view.unwrap_or(black_view)),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });

    GpuMaterial {
        bind_group,
        is_mtoon: mat.mtoon.is_mtoon,
        alpha_mode: mat.alpha_mode,
        double_sided: mat.double_sided,
        has_outline: mat.mtoon.is_mtoon
            && mat.mtoon.outline_width_mode != OutlineWidthMode::None
            && mat.mtoon.outline_width_factor > 0.0,
        render_queue_offset: mat.mtoon.render_queue_offset,
    }
}

fn build_wire_indices(tri_indices: &[u32]) -> Vec<u32> {
    let mut lines = Vec::with_capacity(tri_indices.len() * 2);
    for tri in tri_indices.as_chunks::<3>().0 {
        lines.extend_from_slice(&[tri[0], tri[1], tri[1], tri[2], tri[2], tri[0]]);
    }
    lines
}

fn blend_skin_matrix(mats: &[Mat4], joints: [u32; 4], weights: [f32; 4]) -> Mat4 {
    let mut acc = Mat4::ZERO;
    let mut total_w = 0.0_f32;
    for k in 0..4 {
        let w = weights[k];
        if w > 1e-6
            && let Some(&m) = mats.get(joints[k] as usize)
        {
            acc += m * w;
            total_w += w;
        }
    }
    if total_w > 1e-5 { acc } else { Mat4::IDENTITY }
}

fn normal_matrix(mat: Mat4) -> Mat3 {
    let upper = Mat3::from_mat4(mat);
    let det = upper.determinant();
    if det.is_finite() && det.abs() > 1e-8 {
        upper.inverse().transpose()
    } else {
        Mat3::IDENTITY
    }
}

fn bg_mode_float(bg: BackgroundMode) -> f32 {
    match bg {
        BackgroundMode::Transparent => 0.0,
        BackgroundMode::Dark => 1.0,
        BackgroundMode::Studio => 2.0,
        BackgroundMode::Green => 3.0,
    }
}
