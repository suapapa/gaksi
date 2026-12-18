//! Shared `wgpu` WGSL renderer for Ravatar's Live2D-style layered avatar meshes.

#![forbid(unsafe_code)]

#[cfg(not(target_arch = "wasm32"))]
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use ravatar_model::LoadedPart;
use ravatar_rig::{BackgroundMode, PartRole, RigSimulation, role_defaults};
use wgpu::util::DeviceExt;

pub mod vrm3d;
pub use vrm3d::{Vrm3DRenderer, VrmRenderVertex};

const PART_WGSL: &str = include_str!("shaders/part.wgsl");
const WIRE_WGSL: &str = include_str!("shaders/wire.wgsl");
const BG_WGSL: &str = include_str!("shaders/bg.wgsl");

/// Interleaved per-vertex attributes uploaded to `part.wgsl` and `wire.wgsl`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct PartVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub muv: [f32; 2],
    pub rest: [f32; 2],
    pub alpha: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct PartUniforms {
    view: [f32; 4],
    cheek: [f32; 4],
    cheek_radii: [f32; 4],
    blush_style: [f32; 4],
    tint_and_amt: [f32; 4],
    flags: [f32; 4],
}

impl PartUniforms {
    fn from_metrics(
        metrics: &ravatar_rig::ModelMetrics,
        view: [f32; 4],
        tint: [f32; 3],
        use_mask: f32,
        alpha_mul: f32,
        part_blush: f32,
    ) -> Self {
        Self {
            view,
            cheek: metrics.cheek,
            cheek_radii: metrics.cheek_radii,
            blush_style: [
                metrics.blush_color[0],
                metrics.blush_color[1],
                metrics.blush_color[2],
                metrics.blush_softness,
            ],
            tint_and_amt: [tint[0], tint[1], tint[2], 0.0],
            flags: [use_mask, alpha_mul, part_blush, metrics.blush_angle],
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct WireUniforms {
    view: [f32; 4],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct BgUniforms {
    params: [f32; 4],
}

struct GpuPart {
    role: PartRole,
    tint: [f32; 3],
    vertex_buffer: wgpu::Buffer,
    tri_index_buffer: wgpu::Buffer,
    tri_count: u32,
    line_index_buffer: wgpu::Buffer,
    line_count: u32,
    uniform_buffer: wgpu::Buffer,
    wire_uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    unmasked_bind_group: Option<wgpu::BindGroup>,
    wire_bind_group: wgpu::BindGroup,
}

struct SecondaryBrows {
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// Premultiplied WebGPU renderer matching `runtime.js` WebGL 1 shaders 1:1.
pub struct AvatarRenderer {
    part_pipeline: wgpu::RenderPipeline,
    wire_pipeline: wgpu::RenderPipeline,
    bg_pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    part_bgl: wgpu::BindGroupLayout,
    wire_bgl: wgpu::BindGroupLayout,
    bg_uniform_buffer: wgpu::Buffer,
    bg_bind_group: wgpu::BindGroup,
    parts: Vec<GpuPart>,
    secondary_brows: Option<SecondaryBrows>,
    vertex_scratch: Vec<PartVertex>,
}

impl AvatarRenderer {
    /// Creates WGSL pipelines and background uniforms without uploading any character parts yet.
    #[must_use]
    pub fn new_empty(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let part_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ravatar-part-shader"),
            source: wgpu::ShaderSource::Wgsl(PART_WGSL.into()),
        });
        let wire_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ravatar-wire-shader"),
            source: wgpu::ShaderSource::Wgsl(WIRE_WGSL.into()),
        });
        let bg_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ravatar-bg-shader"),
            source: wgpu::ShaderSource::Wgsl(BG_WGSL.into()),
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ravatar-linear-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let part_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ravatar-part-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(
                            std::mem::size_of::<PartUniforms>() as u64,
                        ),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let wire_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ravatar-wire-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(
                        std::mem::size_of::<WireUniforms>() as u64,
                    ),
                },
                count: None,
            }],
        });

        let bg_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ravatar-bg-bgl"),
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

        let part_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ravatar-part-layout"),
            bind_group_layouts: &[Some(&part_bgl)],
            immediate_size: 0,
        });
        let wire_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ravatar-wire-layout"),
            bind_group_layouts: &[Some(&wire_bgl)],
            immediate_size: 0,
        });
        let bg_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ravatar-bg-layout"),
            bind_group_layouts: &[Some(&bg_bgl)],
            immediate_size: 0,
        });

        const PART_ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
            0 => Float32x2,
            1 => Float32x2,
            2 => Float32x2,
            3 => Float32x2,
            4 => Float32,
        ];
        const WIRE_ATTRS: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![
            0 => Float32x2,
        ];

        let part_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ravatar-part-pipeline"),
            layout: Some(&part_layout),
            vertex: wgpu::VertexState {
                module: &part_shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<PartVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &PART_ATTRS,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &part_shader,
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
        });

        let wire_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ravatar-wire-pipeline"),
            layout: Some(&wire_layout),
            vertex: wgpu::VertexState {
                module: &wire_shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<PartVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &WIRE_ATTRS,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &wire_shader,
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
        });

        let bg_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ravatar-bg-pipeline"),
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
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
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

        let bg_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ravatar-bg-uniforms"),
            contents: bytemuck::bytes_of(&BgUniforms {
                params: [520.0, 680.0, 0.0, 0.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bg_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ravatar-bg-bg"),
            layout: &bg_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: bg_uniform_buffer.as_entire_binding(),
            }],
        });

        Self {
            part_pipeline,
            wire_pipeline,
            bg_pipeline,
            sampler,
            part_bgl,
            wire_bgl,
            bg_uniform_buffer,
            bg_bind_group,
            parts: Vec::new(),
            secondary_brows: None,
            vertex_scratch: Vec::new(),
        }
    }

    /// Creates GPU textures, static index buffers, uniform buffers, and WGSL pipelines.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        parts: &[LoadedPart],
        sim: &RigSimulation,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let mut renderer = Self::new_empty(device, target_format);
        renderer.load_parts(device, queue, parts, sim);
        renderer
    }

    /// Replaces GPU part textures and mesh buffers for a newly loaded character without rebuilding pipelines.
    pub fn load_parts(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        parts: &[LoadedPart],
        sim: &RigSimulation,
    ) {
        let (gpu_parts, secondary_brows, max_vertices) = build_gpu_parts(
            device,
            queue,
            parts,
            sim,
            &self.sampler,
            &self.part_bgl,
            &self.wire_bgl,
        );
        self.parts = gpu_parts;
        self.secondary_brows = secondary_brows;
        if self.vertex_scratch.capacity() < max_vertices {
            self.vertex_scratch
                .reserve(max_vertices - self.vertex_scratch.capacity());
        }
    }

    /// Renders only the background pass (used before any character is loaded).
    pub fn render_background_only(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        viewport_logical: [f64; 2],
        bg: BackgroundMode,
    ) {
        let viewport = [viewport_logical[0].max(1.0), viewport_logical[1].max(1.0)];
        if bg != BackgroundMode::Transparent {
            queue.write_buffer(
                &self.bg_uniform_buffer,
                0,
                bytemuck::bytes_of(&BgUniforms {
                    params: [
                        viewport[0] as f32,
                        viewport[1] as f32,
                        bg_mode_float(bg),
                        0.0,
                    ],
                }),
            );
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ravatar-bg-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        if bg != BackgroundMode::Transparent {
            pass.set_pipeline(&self.bg_pipeline);
            pass.set_bind_group(0, &self.bg_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Deforms visible meshes, uploads vertex/uniform updates, and renders into `target_view`.
    pub fn render_to_view(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        viewport_logical: [f64; 2],
        sim: &mut RigSimulation,
        insets: [f64; 3],
    ) {
        let [vw, vh] = viewport_logical;
        sim.deform_all_visible();
        let viewport = [vw.max(1.0), vh.max(1.0)];
        let mask_iris = sim.should_mask_iris();
        let blush = sim.params.cheek as f32 * sim.metrics.blush_intensity;

        if sim.bg != BackgroundMode::Transparent {
            queue.write_buffer(
                &self.bg_uniform_buffer,
                0,
                bytemuck::bytes_of(&BgUniforms {
                    params: [
                        viewport[0] as f32,
                        viewport[1] as f32,
                        bg_mode_float(sim.bg),
                        0.0,
                    ],
                }),
            );
        }

        for (idx, (mesh, gpu)) in sim.parts.iter().zip(self.parts.iter()).enumerate() {
            if !mesh.visible {
                continue;
            }
            self.vertex_scratch.clear();
            self.vertex_scratch
                .extend(
                    mesh.rest
                        .iter()
                        .zip(mesh.deformed.iter())
                        .map(|(r, d)| PartVertex {
                            pos: d.pos,
                            uv: r.uv,
                            muv: d.muv,
                            rest: r.rest,
                            alpha: d.alpha,
                        }),
                );
            queue.write_buffer(
                &gpu.vertex_buffer,
                0,
                bytemuck::cast_slice(&self.vertex_scratch),
            );

            let view_u = sim.part_view_uniform(idx, viewport, insets);
            let use_mask = if gpu.role == PartRole::Iris && mask_iris {
                1.0
            } else {
                0.0
            };
            let part_blush = if gpu.role == PartRole::HeadBase {
                blush
            } else {
                0.0
            };
            queue.write_buffer(
                &gpu.uniform_buffer,
                0,
                bytemuck::bytes_of(&PartUniforms::from_metrics(
                    &sim.metrics,
                    view_u,
                    gpu.tint,
                    use_mask,
                    1.0,
                    part_blush,
                )),
            );

            if sim.wire {
                queue.write_buffer(
                    &gpu.wire_uniform_buffer,
                    0,
                    bytemuck::bytes_of(&WireUniforms {
                        view: view_u,
                        color: [gpu.tint[0], gpu.tint[1], gpu.tint[2], 0.55],
                    }),
                );
            }
        }

        let sec_brows_idx = sim.secondary_brows_index();
        if let (Some(sb), Some(brows_idx)) = (&self.secondary_brows, sec_brows_idx) {
            let view_u = sim.part_view_uniform(brows_idx, viewport, insets);
            let tint = self.parts[brows_idx].tint;
            queue.write_buffer(
                &sb.uniform_buffer,
                0,
                bytemuck::bytes_of(&PartUniforms::from_metrics(
                    &sim.metrics,
                    view_u,
                    tint,
                    0.0,
                    0.5,
                    0.0,
                )),
            );
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ravatar-avatar-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        if sim.bg != BackgroundMode::Transparent {
            pass.set_pipeline(&self.bg_pipeline);
            pass.set_bind_group(0, &self.bg_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        for (mesh, gpu) in sim.parts.iter().zip(self.parts.iter()) {
            if !mesh.visible {
                continue;
            }
            pass.set_pipeline(&self.part_pipeline);
            let bg = if gpu.role == PartRole::Iris && !mask_iris {
                gpu.unmasked_bind_group.as_ref().unwrap_or(&gpu.bind_group)
            } else {
                &gpu.bind_group
            };
            pass.set_bind_group(0, bg, &[]);
            pass.set_vertex_buffer(0, gpu.vertex_buffer.slice(..));
            pass.set_index_buffer(gpu.tri_index_buffer.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..gpu.tri_count, 0, 0..1);

            if sim.wire {
                pass.set_pipeline(&self.wire_pipeline);
                pass.set_bind_group(0, &gpu.wire_bind_group, &[]);
                pass.set_vertex_buffer(0, gpu.vertex_buffer.slice(..));
                pass.set_index_buffer(gpu.line_index_buffer.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..gpu.line_count, 0, 0..1);
            }
        }

        if let (Some(sb), Some(brows_idx)) = (&self.secondary_brows, sec_brows_idx) {
            let gpu = &self.parts[brows_idx];
            pass.set_pipeline(&self.part_pipeline);
            pass.set_bind_group(0, &sb.bind_group, &[]);
            pass.set_vertex_buffer(0, gpu.vertex_buffer.slice(..));
            pass.set_index_buffer(gpu.tri_index_buffer.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..gpu.tri_count, 0, 0..1);
        }
    }

    /// Renders `sim` offscreen to a straight-alpha RGBA8 buffer (`width * height * 4` bytes).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render_offscreen_parts_rgba8(
        parts: &[LoadedPart],
        sim: &mut RigSimulation,
        width: u32,
        height: u32,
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
        let mut renderer = Self::new(&device, &queue, parts, sim, target_format);

        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ravatar-offscreen-target"),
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
            label: Some("ravatar-offscreen-readback"),
            size: u64::from(padded_bpr) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ravatar-offscreen-encoder"),
        });
        renderer.render_to_view(
            &queue,
            &mut encoder,
            &view,
            [f64::from(width), f64::from(height)],
            sim,
            [0.0; 3],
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

        unpremultiply_rgba8(&mut out);
        Ok(out)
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

fn build_gpu_parts(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    loaded_parts: &[LoadedPart],
    sim: &RigSimulation,
    sampler: &wgpu::Sampler,
    part_bgl: &wgpu::BindGroupLayout,
    wire_bgl: &wgpu::BindGroupLayout,
) -> (Vec<GpuPart>, Option<SecondaryBrows>, usize) {
    // Upload every part texture first so `iris` can reference `eye_white`'s view.
    let mut texture_views = Vec::with_capacity(loaded_parts.len());
    for loaded in loaded_parts {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(&loaded.spec.id),
            size: wgpu::Extent3d {
                width: loaded.texture.width.max(1),
                height: loaded.texture.height.max(1),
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
            &loaded.texture.premul_rgba8,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * loaded.texture.width.max(1)),
                rows_per_image: Some(loaded.texture.height.max(1)),
            },
            wgpu::Extent3d {
                width: loaded.texture.width.max(1),
                height: loaded.texture.height.max(1),
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        texture_views.push(view);
    }

    let eye_white_idx = loaded_parts
        .iter()
        .position(|p| p.spec.role == PartRole::EyeWhite);
    let mut parts = Vec::with_capacity(sim.parts.len());
    let mut max_vertices = 0usize;

    for (idx, mesh) in sim.parts.iter().enumerate() {
        max_vertices = max_vertices.max(mesh.rest.len());
        let initial_verts: Vec<PartVertex> = mesh
            .rest
            .iter()
            .zip(mesh.deformed.iter())
            .map(|(r, d)| PartVertex {
                pos: d.pos,
                uv: r.uv,
                muv: d.muv,
                rest: r.rest,
                alpha: d.alpha,
            })
            .collect();

        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("{}-vb", mesh.spec.id)),
            contents: bytemuck::cast_slice(&initial_verts),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let tri_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("{}-tri", mesh.spec.id)),
            contents: bytemuck::cast_slice(&mesh.tri_indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let line_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("{}-line", mesh.spec.id)),
            contents: bytemuck::cast_slice(&mesh.line_indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("{}-uni", mesh.spec.id)),
            contents: bytemuck::bytes_of(&PartUniforms::from_metrics(
                &sim.metrics,
                [1.0, 1.0, 0.0, 0.0],
                [1.0, 1.0, 1.0],
                0.0,
                1.0,
                0.0,
            )),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let wire_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("{}-wire-uni", mesh.spec.id)),
            contents: bytemuck::bytes_of(&WireUniforms {
                view: [1.0, 1.0, 0.0, 0.0],
                color: [1.0, 1.0, 1.0, 0.55],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let self_view = &texture_views[idx];
        let mask_view = if mesh.spec.role == PartRole::Iris {
            eye_white_idx.map_or(self_view, |ewi| &texture_views[ewi])
        } else {
            self_view
        };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&format!("{}-bg", mesh.spec.id)),
            layout: part_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(self_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });

        let unmasked_bind_group = if mesh.spec.role == PartRole::Iris && eye_white_idx.is_some() {
            Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&format!("{}-unmasked-bg", mesh.spec.id)),
                layout: part_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(self_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(self_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            }))
        } else {
            None
        };

        let wire_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&format!("{}-wire-bg", mesh.spec.id)),
            layout: wire_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wire_uniform_buffer.as_entire_binding(),
            }],
        });

        let tint = role_defaults(&mesh.spec.role).color;
        parts.push(GpuPart {
            role: mesh.spec.role.clone(),
            tint,
            vertex_buffer,
            tri_index_buffer,
            tri_count: mesh.tri_indices.len() as u32,
            line_index_buffer,
            line_count: mesh.line_indices.len() as u32,
            uniform_buffer,
            wire_uniform_buffer,
            bind_group,
            unmasked_bind_group,
            wire_bind_group,
        });
    }

    let secondary_brows = sim.first_part_by_role(&PartRole::Brows).map(|part_index| {
        let brows_view = &texture_views[part_index];
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("brows-secondary-uni"),
            contents: bytemuck::bytes_of(&PartUniforms::from_metrics(
                &sim.metrics,
                [1.0, 1.0, 0.0, 0.0],
                [1.0, 1.0, 1.0],
                0.0,
                0.5,
                0.0,
            )),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("brows-secondary-bg"),
            layout: part_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(brows_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(brows_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        SecondaryBrows {
            uniform_buffer,
            bind_group,
        }
    });

    (parts, secondary_brows, max_vertices)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn unpremultiply_rgba8(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            let a_u16 = u16::from(a);
            px[0] = ((u16::from(px[0]) * 255 + a_u16 / 2) / a_u16).min(255) as u8;
            px[1] = ((u16::from(px[1]) * 255 + a_u16 / 2) / a_u16).min(255) as u8;
            px[2] = ((u16::from(px[2]) * 255 + a_u16 / 2) / a_u16).min(255) as u8;
        }
    }
}
