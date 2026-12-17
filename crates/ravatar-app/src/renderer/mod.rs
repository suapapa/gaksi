use anyhow::Result;
use ravatar_core::CharacterModel;
use ravatar_rig::RigSimulation;

/// Thin adapter around [`ravatar_render::AvatarRenderer`] accepting [`CharacterModel`].
pub struct AvatarRenderer(ravatar_render::AvatarRenderer);

impl AvatarRenderer {
    /// Creates GPU textures, static index buffers, uniform buffers, and WGSL pipelines.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &CharacterModel,
        sim: &RigSimulation,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        Self(ravatar_render::AvatarRenderer::new(
            device,
            queue,
            &model.parts,
            sim,
            target_format,
        ))
    }

    /// Replaces GPU part textures and mesh buffers for a newly loaded character without rebuilding pipelines.
    pub fn load_model(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &CharacterModel,
        sim: &RigSimulation,
    ) {
        self.0.load_parts(device, queue, &model.parts, sim);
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
        self.0
            .render_to_view(queue, encoder, target_view, viewport_logical, sim, insets);
    }

    /// Renders `sim` offscreen to a straight-alpha RGBA8 buffer (`width * height * 4` bytes).
    pub fn render_offscreen_rgba8(
        model: &CharacterModel,
        sim: &mut RigSimulation,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        ravatar_render::AvatarRenderer::render_offscreen_parts_rgba8(
            &model.parts,
            sim,
            width,
            height,
        )
    }
}
