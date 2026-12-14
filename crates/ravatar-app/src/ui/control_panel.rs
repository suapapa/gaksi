use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
use egui::{Color32, FontData, FontDefinitions, FontFamily, RichText, Stroke, Vec2};
use ravatar_core::{
    ApiConfig, CharacterEntry, CharacterModel, RigCommand, WindowDragMode, WindowPatch, WindowState,
};
use ravatar_rig::{
    BackgroundMode, ExpressionId, MotionId, ParamKey, RigMode, RigSimulation, SettingKey,
};
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

use crate::i18n::{
    Lang, bg_label, character_display_name, expr_label, motion_label, param_label, role_label,
    setting_label, tr,
};

const BG_PANEL: Color32 = Color32::from_rgb(28, 28, 30);
const BG_CARD: Color32 = Color32::from_rgb(44, 44, 46);
const BG_CONTROL: Color32 = Color32::from_rgb(58, 58, 60);
const BG_CONTROL_HOVER: Color32 = Color32::from_rgb(72, 72, 74);
const BG_SELECTED: Color32 = Color32::from_rgb(232, 232, 234);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(245, 245, 247);
const TEXT_MUTED: Color32 = Color32::from_rgb(161, 161, 166);
const TEXT_ON_SELECTED: Color32 = Color32::from_rgb(28, 28, 30);
const STROKE_SUBTLE: Color32 = Color32::from_rgb(72, 72, 74);
const SLIDER_FILL: Color32 = Color32::from_rgb(142, 142, 147);
const TEXT_SUCCESS: Color32 = Color32::from_rgb(74, 222, 128);
const TEXT_WARN: Color32 = Color32::from_rgb(251, 191, 36);
const TEXT_ERROR: Color32 = Color32::from_rgb(248, 113, 113);

/// Top-level tab shown in the Control Panel window.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PanelTab {
    #[default]
    Controls,
    Settings,
}

/// Feedback banner shown in the Settings tab after applying or failing server updates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerNotice {
    Saved,
    Error(String),
}

/// Runtime server, config, and version status displayed in the Control Panel and Settings tabs.
pub struct RuntimeServerStatus<'a> {
    pub api_url: Option<&'a str>,
    pub grpc_addr: Option<&'a str>,
    pub active_api: &'a ApiConfig,
    pub env_token_override: bool,
    pub config_path: Option<&'a Path>,
    pub user_characters_dir: Option<&'a Path>,
    pub version: &'a str,
    pub notice: Option<&'a ServerNotice>,
    pub character_error: Option<&'a str>,
}

/// UI events returned by [`ControlPanelWindow::render`] for the main event loop.
#[derive(Default)]
pub struct ControlPanelOutput {
    pub commands: Vec<RigCommand>,
    pub copy_text: Option<String>,
    pub refresh_characters: bool,
    pub load_character_path: Option<String>,
    pub apply_api_config: Option<ApiConfig>,
    pub open_characters_dir: bool,
    pub reveal_config_file: bool,
}

#[derive(Clone, Debug)]
struct SettingsDraft {
    rest_enabled: bool,
    rest_bind_addr: String,
    rest_cors: bool,
    api_token: String,
    show_token: bool,
    grpc_enabled: bool,
    grpc_bind_addr: String,
    character_path: String,
    last_synced_char_dir: String,
}

impl SettingsDraft {
    fn from_api(api: &ApiConfig, char_dir: &Path) -> Self {
        let dir_str = char_dir.to_string_lossy().into_owned();
        Self {
            rest_enabled: api.enabled,
            rest_bind_addr: api.bind_addr.clone(),
            rest_cors: api.cors_enabled,
            api_token: api.api_token.clone().unwrap_or_default(),
            show_token: false,
            grpc_enabled: api.grpc_enabled,
            grpc_bind_addr: api.grpc_bind_addr.clone(),
            character_path: dir_str.clone(),
            last_synced_char_dir: dir_str,
        }
    }

    fn sync_character_dir(&mut self, char_dir: &Path) {
        let dir_str = char_dir.to_string_lossy();
        if self.last_synced_char_dir != dir_str {
            self.character_path = dir_str.into_owned();
            self.last_synced_char_dir = self.character_path.clone();
        }
    }

    fn reset_api_defaults(&mut self) {
        let def = ApiConfig::default();
        self.rest_enabled = def.enabled;
        self.rest_bind_addr = def.bind_addr;
        self.rest_cors = def.cors_enabled;
        self.api_token.clear();
        self.grpc_enabled = def.grpc_enabled;
        self.grpc_bind_addr = def.grpc_bind_addr;
    }

    fn to_api_config(&self) -> ApiConfig {
        let trimmed_token = self.api_token.trim();
        ApiConfig {
            enabled: self.rest_enabled,
            bind_addr: self.rest_bind_addr.trim().to_owned(),
            cors_enabled: self.rest_cors,
            api_token: (!trimmed_token.is_empty()).then(|| trimmed_token.to_owned()),
            grpc_enabled: self.grpc_enabled,
            grpc_bind_addr: self.grpc_bind_addr.trim().to_owned(),
        }
    }

    fn has_pending_api_changes(&self, active: &ApiConfig) -> bool {
        self.to_api_config() != *active
    }
}

/// Secondary native `egui` control window sharing the main `wgpu::Device`.
pub struct ControlPanelWindow {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    active_tab: PanelTab,
    draft: SettingsDraft,
    copied_item: Option<(String, Instant)>,
}

impl ControlPanelWindow {
    /// Creates and shows the Control Panel window.
    #[expect(
        clippy::too_many_arguments,
        reason = "initializes wgpu surface, egui state, initial tab, and settings draft"
    )]
    pub fn new(
        event_loop: &ActiveEventLoop,
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        lang: Lang,
        initial_tab: PanelTab,
        initial_api: &ApiConfig,
        initial_char_dir: &Path,
    ) -> Result<Self> {
        let attrs = WindowAttributes::default()
            .with_title(tr(lang, "app_title"))
            .with_inner_size(LogicalSize::new(420.0_f64, 840.0_f64))
            .with_min_inner_size(LogicalSize::new(360.0_f64, 520.0_f64));
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .context("create control panel window")?,
        );

        let surface = instance
            .create_surface(Arc::clone(&window))
            .context("create control panel wgpu surface")?;
        let caps = surface.get_capabilities(adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);

        let phys_size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: phys_size.width.max(1),
            height: phys_size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: wgpu::CompositeAlphaMode::Opaque,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(device, &config);

        let egui_ctx = egui::Context::default();
        configure_cjk_fonts(&egui_ctx);
        configure_theme(&egui_ctx);

        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let egui_renderer = egui_wgpu::Renderer::new(
            device,
            format,
            egui_wgpu::RendererOptions {
                msaa_samples: 1,
                depth_stencil_format: None,
                dithering: true,
                predictable_texture_filtering: false,
            },
        );

        Ok(Self {
            window,
            surface,
            config,
            egui_ctx,
            egui_state,
            egui_renderer,
            active_tab: initial_tab,
            draft: SettingsDraft::from_api(initial_api, initial_char_dir),
            copied_item: None,
        })
    }

    /// Switches the active tab (`Controls` vs `Settings`).
    pub fn set_tab(&mut self, tab: PanelTab) {
        self.active_tab = tab;
        self.window.request_redraw();
    }

    /// Returns true while an `egui` text field has focus so avatar shortcuts stay suppressed.
    #[must_use]
    pub fn wants_keyboard_input(&self) -> bool {
        self.egui_ctx.egui_wants_keyboard_input()
    }

    /// Returns the underlying `winit` window reference.
    #[must_use]
    pub fn window(&self) -> &Window {
        &self.window
    }

    /// Resizes the backing `wgpu::Surface` to match new physical pixel bounds.
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(device, &self.config);
    }

    /// Forwards a `winit` `WindowEvent` to `egui_winit`.
    pub fn on_window_event(&mut self, event: &WindowEvent) -> bool {
        let resp = self.egui_state.on_window_event(&self.window, event);
        if resp.repaint {
            self.window.request_redraw();
        }
        resp.consumed
    }

    /// Runs the control panel UI and renders it to the panel surface.
    #[expect(
        clippy::too_many_arguments,
        reason = "needs GPU handles and full live rig state for panel rendering"
    )]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &CharacterModel,
        characters: &[CharacterEntry],
        sim: &RigSimulation,
        win_state: &WindowState,
        lang: Lang,
        fps: f32,
        status: &RuntimeServerStatus<'_>,
    ) -> Result<ControlPanelOutput> {
        let mut out = ControlPanelOutput::default();
        self.window.set_title(tr(lang, "app_title"));
        self.draft.sync_character_dir(&model.dir);

        let raw_input = self.egui_state.take_egui_input(&self.window);
        let copied_active = self
            .copied_item
            .as_ref()
            .and_then(|(val, until)| (Instant::now() < *until).then(|| val.clone()));
        let mut mark_copied: Option<String> = None;

        let full_output = self.egui_ctx.run_ui(raw_input, |ui| {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::central_panel(ui.style())
                        .fill(BG_PANEL)
                        .inner_margin(14.0),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let tab_w = ((ui.available_width() - 8.0) / 2.0).max(100.0);
                        if ui
                            .add_sized(
                                [tab_w, 30.0],
                                chip_button(
                                    tr(lang, "tab_controls"),
                                    self.active_tab == PanelTab::Controls,
                                ),
                            )
                            .clicked()
                        {
                            self.active_tab = PanelTab::Controls;
                        }
                        if ui
                            .add_sized(
                                [tab_w, 30.0],
                                chip_button(
                                    tr(lang, "tab_settings"),
                                    self.active_tab == PanelTab::Settings,
                                ),
                            )
                            .clicked()
                        {
                            self.active_tab = PanelTab::Settings;
                        }
                    });
                    ui.add_space(6.0);

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            let content_width = ui.available_width();
                            ui.set_width(content_width);
                            ui.set_max_width(content_width);

                            match self.active_tab {
                                PanelTab::Controls => {
                                    draw_header(ui, model, lang, fps, sim);
                                    draw_expressions(ui, sim, lang, &mut out);
                                    draw_motions(ui, sim, lang, &mut out);
                                    draw_behavior(ui, sim, lang, &mut out);
                                    draw_parameters(ui, sim, lang, &mut out);
                                    draw_parts(ui, sim, lang, &mut out);
                                    draw_footer(ui, lang, &mut out);
                                }
                                PanelTab::Settings => {
                                    draw_settings(
                                        ui,
                                        model,
                                        characters,
                                        sim,
                                        win_state,
                                        lang,
                                        status,
                                        &mut self.draft,
                                        copied_active.as_deref(),
                                        &mut out,
                                        &mut mark_copied,
                                    );
                                }
                            }
                            ui.add_space(8.0);
                        });
                });
        });

        if let Some(copied_val) = mark_copied {
            self.copied_item = Some((
                copied_val,
                Instant::now() + std::time::Duration::from_secs(2),
            ));
        }

        self.egui_state
            .handle_platform_output(&self.window, full_output.platform_output);

        let mut textures_delta = full_output.textures_delta;
        for (id, deltas) in &textures_delta.set {
            for delta in deltas {
                self.egui_renderer.update_texture(device, queue, *id, delta);
            }
        }
        let free_textures = textures_delta.free.clone();
        textures_delta.clear();

        let paint_jobs = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(device, &self.config);
                for id in &free_textures {
                    self.egui_renderer.free_texture(id);
                }
                return Ok(out);
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                for id in &free_textures {
                    self.egui_renderer.free_texture(id);
                }
                return Ok(out);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                for id in &free_textures {
                    self.egui_renderer.free_texture(id);
                }
                anyhow::bail!("control panel surface validation error");
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ravatar-panel-encoder"),
        });
        let extra_cmds = self.egui_renderer.update_buffers(
            device,
            queue,
            &mut encoder,
            &paint_jobs,
            &screen_descriptor,
        );

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ravatar-panel-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 28.0 / 255.0,
                            g: 28.0 / 255.0,
                            b: 30.0 / 255.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut rpass = pass.forget_lifetime();
            self.egui_renderer
                .render(&mut rpass, &paint_jobs, &screen_descriptor);
        }

        let mut submissions = Vec::with_capacity(extra_cmds.len() + 1);
        submissions.extend(extra_cmds);
        submissions.push(encoder.finish());
        queue.submit(submissions);
        queue.present(frame);

        for id in &free_textures {
            self.egui_renderer.free_texture(id);
        }

        Ok(out)
    }
}

fn draw_header(
    ui: &mut egui::Ui,
    model: &CharacterModel,
    lang: Lang,
    fps: f32,
    sim: &RigSimulation,
) {
    section_card(ui, None, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(lang, "app_title"))
                    .size(13.0)
                    .color(TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{fps:>3.0} FPS"))
                        .monospace()
                        .small()
                        .color(TEXT_MUTED),
                );
            });
        });

        let char_name = resolve_char_name(model, lang);
        let char_intro = resolve_char_intro(model, lang);
        ui.label(
            RichText::new(char_name)
                .size(20.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        if !char_intro.is_empty() {
            ui.label(RichText::new(char_intro).small().color(TEXT_MUTED));
        }

        let motion_name = if sim.talking {
            motion_label(lang, MotionId::Talk)
        } else if let Some(active) = sim.active_motion {
            motion_label(lang, active.id)
        } else {
            "—"
        };
        ui.label(
            RichText::new(format!(
                "{} · {}    {} · {}",
                tr(lang, "sec_expr"),
                expr_label(lang, sim.expr),
                tr(lang, "sec_motion"),
                motion_name
            ))
            .small()
            .color(TEXT_MUTED),
        );
        ui.label(
            RichText::new(tr(lang, "credit"))
                .size(10.0)
                .color(TEXT_MUTED),
        );
    });
}

fn draw_overlay(
    ui: &mut egui::Ui,
    sim: &RigSimulation,
    win_state: &WindowState,
    lang: Lang,
    out: &mut ControlPanelOutput,
) {
    section_card(ui, Some(tr(lang, "sec_overlay")), |ui| {
        group_label(ui, tr(lang, "ov_group_display"));
        overlay_toggle(
            ui,
            win_state.visible,
            tr(lang, "ov_show_avatar"),
            true,
            |value| {
                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                    visible: Some(value),
                    ..Default::default()
                }));
            },
        );
        overlay_toggle(
            ui,
            win_state.always_on_top,
            tr(lang, "ov_always_on_top"),
            true,
            |value| {
                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                    always_on_top: Some(value),
                    ..Default::default()
                }));
            },
        );
        overlay_toggle(
            ui,
            win_state.transparent_overlay,
            tr(lang, "ov_transparent"),
            true,
            |value| {
                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                    transparent_overlay: Some(value),
                    ..Default::default()
                }));
            },
        );

        ui.add_space(2.0);
        ui.label(RichText::new(tr(lang, "tb_bg")).small().color(TEXT_MUTED));
        ui.horizontal_wrapped(|ui| {
            for bg in BackgroundMode::ALL {
                if selectable_chip(ui, bg_label(lang, bg), sim.bg == bg).clicked() {
                    out.commands.push(RigCommand::PatchToggles {
                        mode: None,
                        blink: None,
                        breath: None,
                        physics: None,
                        idle: None,
                        wire: None,
                        layers: None,
                        bg: Some(bg),
                        global_cursor: None,
                    });
                }
            }
        });

        ui.add_space(2.0);
        ui.label(RichText::new(tr(lang, "ov_size")).small().color(TEXT_MUTED));
        ui.horizontal_wrapped(|ui| {
            for (label_key, w, h) in [
                ("ov_compact", 400u32, 530u32),
                ("ov_default", 520u32, 680u32),
                ("ov_large", 720u32, 960u32),
            ] {
                let active = win_state.width == w && win_state.height == h;
                if selectable_chip(ui, tr(lang, label_key), active).clicked() {
                    out.commands.push(RigCommand::PatchWindow(WindowPatch {
                        width: Some(w),
                        height: Some(h),
                        ..Default::default()
                    }));
                }
            }
        });

        ui.add_space(4.0);
        group_label(ui, tr(lang, "ov_group_input"));
        overlay_toggle(
            ui,
            win_state.click_through,
            tr(lang, "ov_click_through"),
            true,
            |value| {
                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                    click_through: Some(value),
                    ..Default::default()
                }));
            },
        );
        overlay_toggle(
            ui,
            win_state.ignore_mouse_follow,
            tr(lang, "ov_ignore_mouse_follow"),
            true,
            |value| {
                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                    ignore_mouse_follow: Some(value),
                    ..Default::default()
                }));
            },
        );
        overlay_toggle(
            ui,
            win_state.global_cursor,
            tr(lang, "ov_global_cursor"),
            !win_state.ignore_mouse_follow,
            |value| {
                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                    global_cursor: Some(value),
                    ..Default::default()
                }));
            },
        );
        overlay_toggle(
            ui,
            win_state.ignore_keyboard,
            tr(lang, "ov_ignore_keyboard"),
            true,
            |value| {
                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                    ignore_keyboard: Some(value),
                    ..Default::default()
                }));
            },
        );

        ui.add_space(2.0);
        ui.label(
            RichText::new(tr(lang, "set_drag_mode"))
                .small()
                .color(TEXT_MUTED),
        );
        ui.horizontal_wrapped(|ui| {
            for (mode, label_key) in [
                (WindowDragMode::Window, "drag_window"),
                (WindowDragMode::Pan, "drag_pan"),
            ] {
                if selectable_chip(ui, tr(lang, label_key), win_state.window_drag_mode == mode)
                    .clicked()
                {
                    out.commands.push(RigCommand::PatchWindow(WindowPatch {
                        window_drag_mode: Some(mode),
                        ..Default::default()
                    }));
                }
            }
        });
    });
}

fn draw_expressions(
    ui: &mut egui::Ui,
    sim: &RigSimulation,
    lang: Lang,
    out: &mut ControlPanelOutput,
) {
    section_card(ui, Some(tr(lang, "sec_expr")), |ui| {
        let gap = 6.0;
        let columns = 4.0;
        let width = ((ui.available_width() - gap * (columns - 1.0)) / columns).max(64.0);
        egui::Grid::new("expression_grid")
            .num_columns(4)
            .spacing([gap, gap])
            .show(ui, |ui| {
                for (index, expr) in ExpressionId::ALL.into_iter().enumerate() {
                    let active = sim.expr == expr;
                    if ui
                        .add_sized([width, 28.0], chip_button(expr_label(lang, expr), active))
                        .clicked()
                    {
                        // Pins freeze the face, so a chosen expression takes the parameters back.
                        out.commands.push(RigCommand::ClearPins { keys: None });
                        out.commands.push(RigCommand::SetExpression {
                            expr,
                            duration_ms: None,
                        });
                    }
                    if index % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
    });
}

fn draw_motions(ui: &mut egui::Ui, sim: &RigSimulation, lang: Lang, out: &mut ControlPanelOutput) {
    section_card(ui, Some(tr(lang, "sec_motion")), |ui| {
        ui.horizontal_wrapped(|ui| {
            for motion in MotionId::ALL {
                let active = if motion == MotionId::Talk {
                    sim.talking
                } else {
                    sim.active_motion.is_some_and(|m| m.id == motion)
                };
                if selectable_chip(ui, motion_label(lang, motion), active).clicked() {
                    out.commands.push(RigCommand::ClearPins { keys: None });
                    out.commands.push(RigCommand::PlayMotion { motion });
                }
            }
        });
    });
}

fn draw_behavior(ui: &mut egui::Ui, sim: &RigSimulation, lang: Lang, out: &mut ControlPanelOutput) {
    section_card(ui, Some(tr(lang, "sec_behavior")), |ui| {
        ui.horizontal_wrapped(|ui| {
            let follow_on = sim.mode == RigMode::Follow;
            if selectable_chip(ui, tr(lang, "tb_follow"), follow_on).clicked() {
                out.commands.push(RigCommand::PatchToggles {
                    mode: Some(if follow_on {
                        RigMode::Idle
                    } else {
                        RigMode::Follow
                    }),
                    blink: None,
                    breath: None,
                    physics: None,
                    idle: None,
                    wire: None,
                    layers: None,
                    bg: None,
                    global_cursor: None,
                });
            }
            toggle_flag(ui, tr(lang, "tb_blink"), sim.auto.blink, out, |on| {
                RigCommand::PatchToggles {
                    mode: None,
                    blink: Some(on),
                    breath: None,
                    physics: None,
                    idle: None,
                    wire: None,
                    layers: None,
                    bg: None,
                    global_cursor: None,
                }
            });
            toggle_flag(ui, tr(lang, "tb_breath"), sim.auto.breath, out, |on| {
                RigCommand::PatchToggles {
                    mode: None,
                    blink: None,
                    breath: Some(on),
                    physics: None,
                    idle: None,
                    wire: None,
                    layers: None,
                    bg: None,
                    global_cursor: None,
                }
            });
            toggle_flag(ui, tr(lang, "tb_physics"), sim.auto.physics, out, |on| {
                RigCommand::PatchToggles {
                    mode: None,
                    blink: None,
                    breath: None,
                    physics: Some(on),
                    idle: None,
                    wire: None,
                    layers: None,
                    bg: None,
                    global_cursor: None,
                }
            });
            toggle_flag(ui, tr(lang, "tb_wire"), sim.wire, out, |on| {
                RigCommand::PatchToggles {
                    mode: None,
                    blink: None,
                    breath: None,
                    physics: None,
                    idle: None,
                    wire: Some(on),
                    layers: None,
                    bg: None,
                    global_cursor: None,
                }
            });
            let layers_on = sim.explode_target > 0.5;
            toggle_flag(ui, tr(lang, "tb_layers"), layers_on, out, |on| {
                RigCommand::PatchToggles {
                    mode: None,
                    blink: None,
                    breath: None,
                    physics: None,
                    idle: None,
                    wire: None,
                    layers: Some(on),
                    bg: None,
                    global_cursor: None,
                }
            });
            if ui.add(quiet_button(tr(lang, "tb_view"))).clicked() {
                out.commands.push(RigCommand::Reset {
                    view: true,
                    params: false,
                });
            }
        });
    });
}

fn draw_parameters(
    ui: &mut egui::Ui,
    sim: &RigSimulation,
    lang: Lang,
    out: &mut ControlPanelOutput,
) {
    section_card(ui, Some(tr(lang, "params")), |ui| {
        ui.label(
            RichText::new(tr(lang, "pin_hint"))
                .small()
                .color(TEXT_MUTED),
        );

        group_label(ui, tr(lang, "g_angle"));
        for key in [ParamKey::Ax, ParamKey::Ay, ParamKey::Az] {
            param_slider_row(ui, sim, lang, key, &mut out.commands);
        }

        ui.add_space(4.0);
        group_label(ui, tr(lang, "g_face"));
        for key in [
            ParamKey::EyeL,
            ParamKey::EyeR,
            ParamKey::Ebx,
            ParamKey::Eby,
            ParamKey::BrowY,
            ParamKey::BrowA,
            ParamKey::MOpen,
            ParamKey::MForm,
            ParamKey::Cheek,
        ] {
            if key == ParamKey::MOpen && !sim.metrics.has_open {
                continue;
            }
            param_slider_row(ui, sim, lang, key, &mut out.commands);
        }

        ui.add_space(4.0);
        group_label(ui, tr(lang, "g_body"));
        for key in [ParamKey::Bx, ParamKey::Bz] {
            param_slider_row(ui, sim, lang, key, &mut out.commands);
        }
        for key in [
            SettingKey::Breath,
            SettingKey::Physics,
            SettingKey::Hair,
            SettingKey::Wind,
        ] {
            setting_slider_row(ui, sim, lang, key, &mut out.commands);
        }
    });
}

fn draw_parts(ui: &mut egui::Ui, sim: &RigSimulation, lang: Lang, out: &mut ControlPanelOutput) {
    section_card(ui, Some(tr(lang, "g_parts")), |ui| {
        for part in sim.parts.iter().rev() {
            let label = part
                .spec
                .label
                .as_ref()
                .and_then(|l| l.pick(lang.code()))
                .unwrap_or_else(|| role_label(lang, &part.spec.role));
            let mut visible = part.visible;
            ui.horizontal(|ui| {
                if ui.checkbox(&mut visible, label).changed() {
                    out.commands.push(RigCommand::SetPartVisible {
                        part_id: part.spec.id.clone(),
                        visible,
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_sized(
                        [72.0, 18.0],
                        egui::Label::new(
                            RichText::new(format!(
                                "{}×{}",
                                part.spec.crop.w.round() as i32,
                                part.spec.crop.h.round() as i32
                            ))
                            .monospace()
                            .small()
                            .color(TEXT_MUTED),
                        ),
                    );
                });
            });
        }
    });
}

fn draw_footer(ui: &mut egui::Ui, lang: Lang, out: &mut ControlPanelOutput) {
    ui.horizontal(|ui| {
        if ui.add(quiet_button(tr(lang, "reset_all"))).clicked() {
            out.commands.push(RigCommand::Reset {
                view: true,
                params: true,
            });
        }
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders all CLI-equivalent settings cards in one cohesive Settings tab"
)]
fn draw_settings(
    ui: &mut egui::Ui,
    model: &CharacterModel,
    characters: &[CharacterEntry],
    sim: &RigSimulation,
    win_state: &WindowState,
    lang: Lang,
    status: &RuntimeServerStatus<'_>,
    draft: &mut SettingsDraft,
    copied_active: Option<&str>,
    out: &mut ControlPanelOutput,
    mark_copied: &mut Option<String>,
) {
    // 1. General & Startup
    section_card(ui, Some(tr(lang, "sec_startup")), |ui| {
        ui.label(
            RichText::new(tr(lang, "set_language"))
                .small()
                .color(TEXT_MUTED),
        );
        ui.horizontal_wrapped(|ui| {
            for candidate in Lang::ALL {
                if selectable_chip(ui, candidate.button_label(), candidate == lang).clicked() {
                    out.commands
                        .push(RigCommand::SetLanguage(candidate.code().to_owned()));
                }
            }
        });

        ui.add_space(2.0);
        overlay_toggle(
            ui,
            win_state.open_control_panel_on_startup,
            tr(lang, "set_open_panel_startup"),
            true,
            |value| {
                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                    open_control_panel_on_startup: Some(value),
                    ..Default::default()
                }));
            },
        );
    });

    // 2. Overlay & Window
    draw_overlay(ui, sim, win_state, lang, out);

    // 3. Character selection & custom path
    section_card(ui, Some(tr(lang, "sec_character")), |ui| {
        let char_name = resolve_char_name(model, lang);
        ui.horizontal(|ui| {
            let combo_width = (ui.available_width() - 36.0).max(120.0);
            egui::ComboBox::from_id_salt("settings_character_selector")
                .selected_text(char_name)
                .width(combo_width)
                .show_ui(ui, |ui| {
                    for entry in characters {
                        let label = character_display_name(&entry.slug, entry.name.as_ref(), lang);
                        let selected = entry.slug == model.slug
                            && (entry.dir == model.dir
                                || std::fs::canonicalize(&entry.dir).ok()
                                    == std::fs::canonicalize(&model.dir).ok());
                        if ui.selectable_label(selected, label).clicked() && !selected {
                            out.commands.push(RigCommand::SwitchCharacter {
                                character: entry.dir.to_string_lossy().into_owned(),
                            });
                        }
                    }
                });
            if ui
                .add(quiet_button("↻"))
                .on_hover_text(tr(lang, "refresh_characters"))
                .clicked()
            {
                out.refresh_characters = true;
            }
        });

        ui.add_space(2.0);
        ui.label(
            RichText::new(tr(lang, "set_character_path"))
                .small()
                .color(TEXT_MUTED),
        );
        let mut submit_char = false;
        ui.horizontal(|ui| {
            let btn_w = 72.0;
            let edit_w = (ui.available_width() - btn_w - 8.0).max(120.0);
            let resp = ui.add_sized(
                [edit_w, 26.0],
                egui::TextEdit::singleline(&mut draft.character_path)
                    .hint_text(tr(lang, "set_character_path_hint")),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit_char = true;
            }
            if ui
                .add_sized([btn_w, 26.0], quiet_button(tr(lang, "btn_load_character")))
                .clicked()
            {
                submit_char = true;
            }
        });
        if submit_char {
            let trimmed = draft.character_path.trim();
            if !trimmed.is_empty() {
                out.load_character_path = Some(trimmed.to_owned());
            }
        }
        if let Some(err) = status.character_error {
            ui.label(RichText::new(err).small().color(TEXT_ERROR));
        }

        if let Some(user_dir) = status.user_characters_dir {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(lang, "set_user_chars_dir"))
                        .small()
                        .color(TEXT_MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(quiet_button(tr(lang, "btn_open_folder"))).clicked() {
                        out.open_characters_dir = true;
                    }
                });
            });
            ui.label(
                RichText::new(user_dir.to_string_lossy())
                    .monospace()
                    .size(11.0)
                    .color(TEXT_MUTED),
            );
        }
    });

    // 4. API Servers (REST, gRPC, Shared Auth, Apply/Save & Status)
    section_card(ui, Some(tr(lang, "sec_api_server")), |ui| {
        group_label(ui, tr(lang, "sec_rest_api"));
        draw_server_status_row(ui, lang, status.api_url, copied_active, out, mark_copied);
        overlay_toggle(
            ui,
            draft.rest_enabled,
            tr(lang, "set_rest_enabled"),
            true,
            |v| draft.rest_enabled = v,
        );

        ui.label(
            RichText::new(tr(lang, "set_bind_addr"))
                .small()
                .color(TEXT_MUTED),
        );
        ui.add_enabled(
            draft.rest_enabled,
            egui::TextEdit::singleline(&mut draft.rest_bind_addr)
                .desired_width(f32::INFINITY)
                .hint_text("127.0.0.1:7780"),
        );

        overlay_toggle(
            ui,
            draft.rest_cors,
            tr(lang, "set_api_cors"),
            draft.rest_enabled,
            |v| draft.rest_cors = v,
        );

        ui.add_space(4.0);
        group_label(ui, tr(lang, "sec_grpc_api"));
        draw_server_status_row(ui, lang, status.grpc_addr, copied_active, out, mark_copied);
        overlay_toggle(
            ui,
            draft.grpc_enabled,
            tr(lang, "set_grpc_enabled"),
            true,
            |v| draft.grpc_enabled = v,
        );

        ui.label(
            RichText::new(tr(lang, "set_grpc_bind_addr"))
                .small()
                .color(TEXT_MUTED),
        );
        ui.add_enabled(
            draft.grpc_enabled,
            egui::TextEdit::singleline(&mut draft.grpc_bind_addr)
                .desired_width(f32::INFINITY)
                .hint_text("127.0.0.1:7781"),
        );

        ui.add_space(4.0);
        group_label(ui, tr(lang, "set_api_auth_group"));
        ui.label(
            RichText::new(tr(lang, "set_api_token"))
                .small()
                .color(TEXT_MUTED),
        );
        ui.horizontal(|ui| {
            let toggle_w = 58.0;
            let edit_w = (ui.available_width() - toggle_w - 8.0).max(120.0);
            ui.add_sized(
                [edit_w, 26.0],
                egui::TextEdit::singleline(&mut draft.api_token)
                    .hint_text(tr(lang, "set_api_token_hint"))
                    .password(!draft.show_token),
            );
            let eye_label = if draft.show_token {
                tr(lang, "btn_hide")
            } else {
                tr(lang, "btn_show")
            };
            if ui
                .add_sized([toggle_w, 26.0], quiet_button(eye_label))
                .clicked()
            {
                draft.show_token = !draft.show_token;
            }
        });
        if status.env_token_override {
            ui.label(
                RichText::new(tr(lang, "set_env_token_override"))
                    .small()
                    .color(TEXT_WARN),
            );
        }

        ui.add_space(4.0);
        let non_loopback_exposed = ((draft.rest_enabled && is_non_loopback(&draft.rest_bind_addr))
            || (draft.grpc_enabled && is_non_loopback(&draft.grpc_bind_addr)))
            && draft.api_token.trim().is_empty()
            && !status.env_token_override;
        if non_loopback_exposed {
            ui.label(
                RichText::new(tr(lang, "warn_non_loopback_no_token"))
                    .small()
                    .color(TEXT_WARN),
            );
        }

        if draft.has_pending_api_changes(status.active_api) {
            ui.label(
                RichText::new(tr(lang, "settings_unsaved_hint"))
                    .small()
                    .color(TEXT_WARN),
            );
        }

        ui.horizontal(|ui| {
            if ui
                .add_sized([132.0, 30.0], chip_button(tr(lang, "btn_apply_save"), true))
                .clicked()
            {
                out.apply_api_config = Some(draft.to_api_config());
            }
            if ui
                .add_sized([120.0, 30.0], quiet_button(tr(lang, "btn_reset_defaults")))
                .clicked()
            {
                draft.reset_api_defaults();
                out.apply_api_config = Some(ApiConfig::default());
            }
        });

        if let Some(notice) = status.notice {
            match notice {
                ServerNotice::Saved => {
                    ui.label(
                        RichText::new(tr(lang, "settings_saved"))
                            .small()
                            .color(TEXT_SUCCESS),
                    );
                }
                ServerNotice::Error(err) => {
                    ui.label(RichText::new(err).small().color(TEXT_ERROR));
                }
            }
        }
    });

    // 5. App Info
    section_card(ui, Some(tr(lang, "sec_app_info")), |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(lang, "set_version"))
                    .small()
                    .color(TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(status.version)
                        .monospace()
                        .small()
                        .color(TEXT_PRIMARY),
                );
            });
        });

        if let Some(cfg_path) = status.config_path {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(lang, "set_config_file"))
                        .small()
                        .color(TEXT_MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(quiet_button(tr(lang, "btn_reveal_file"))).clicked() {
                        out.reveal_config_file = true;
                    }
                });
            });
            ui.label(
                RichText::new(cfg_path.to_string_lossy())
                    .monospace()
                    .size(11.0)
                    .color(TEXT_MUTED),
            );
        }
    });
}

fn draw_server_status_row(
    ui: &mut egui::Ui,
    lang: Lang,
    addr: Option<&str>,
    copied_active: Option<&str>,
    out: &mut ControlPanelOutput,
    mark_copied: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        if let Some(endpoint) = addr {
            ui.label(
                RichText::new(format!("● {}", tr(lang, "status_running")))
                    .small()
                    .color(TEXT_SUCCESS),
            );
            ui.label(
                RichText::new(endpoint)
                    .monospace()
                    .small()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn_text = if copied_active == Some(endpoint) {
                    tr(lang, "copied")
                } else {
                    tr(lang, "copy_addr")
                };
                if ui.add(quiet_button(btn_text)).clicked() {
                    out.copy_text = Some(endpoint.to_owned());
                    *mark_copied = Some(endpoint.to_owned());
                }
            });
        } else {
            ui.label(
                RichText::new(format!("○ {}", tr(lang, "status_stopped")))
                    .small()
                    .color(TEXT_MUTED),
            );
        }
    });
}

fn is_non_loopback(raw: &str) -> bool {
    raw.trim()
        .parse::<SocketAddr>()
        .is_ok_and(|addr| !addr.ip().is_loopback())
}

fn overlay_toggle(
    ui: &mut egui::Ui,
    current: bool,
    label: &str,
    enabled: bool,
    mut on_change: impl FnMut(bool),
) {
    let mut value = current;
    if ui
        .add_enabled(enabled, egui::Checkbox::new(&mut value, label))
        .changed()
    {
        on_change(value);
    }
}

fn toggle_flag(
    ui: &mut egui::Ui,
    label: &str,
    current: bool,
    out: &mut ControlPanelOutput,
    command: impl FnOnce(bool) -> RigCommand,
) {
    if selectable_chip(ui, label, current).clicked() {
        out.commands.push(command(!current));
    }
}

fn section_card(ui: &mut egui::Ui, title: Option<&str>, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0, Color32::from_rgb(58, 58, 60)))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            let card_width = ui.available_width();
            ui.set_width(card_width);
            ui.set_max_width(card_width);
            if let Some(title) = title {
                ui.label(RichText::new(title).size(12.0).strong().color(TEXT_MUTED));
                ui.add_space(2.0);
            }
            add_contents(ui);
        });
}

fn group_label(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).small().strong().color(TEXT_PRIMARY));
}

fn chip_button(label: &str, active: bool) -> egui::Button<'_> {
    if active {
        egui::Button::new(RichText::new(label).color(TEXT_ON_SELECTED).strong())
            .fill(BG_SELECTED)
            .stroke(Stroke::new(1.0, BG_SELECTED))
            .corner_radius(6.0)
    } else {
        egui::Button::new(RichText::new(label).color(TEXT_PRIMARY))
            .fill(BG_CONTROL)
            .stroke(Stroke::new(1.0, STROKE_SUBTLE))
            .corner_radius(6.0)
    }
}

fn selectable_chip(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    ui.add(chip_button(label, active))
}

fn quiet_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(TEXT_PRIMARY))
        .fill(BG_CONTROL)
        .stroke(Stroke::new(1.0, STROKE_SUBTLE))
        .corner_radius(6.0)
}

fn add_stable_slider(
    ui: &mut egui::Ui,
    val: &mut f64,
    lo: f64,
    hi: f64,
    decimals: usize,
) -> egui::Response {
    const VALUE_WIDTH: f32 = 56.0;
    let spacing = ui.spacing().item_spacing.x;
    let slider_width = (ui.available_width() - VALUE_WIDTH - spacing).clamp(64.0, 280.0);
    ui.spacing_mut().slider_width = slider_width;
    let slider_resp = ui.add(
        egui::Slider::new(val, lo..=hi)
            .step_by(0.01)
            .show_value(false)
            .clamping(egui::SliderClamping::Edits),
    );
    let text = if decimals == 1 {
        format!("{val:.1}")
    } else {
        format!("{val:.2}")
    };
    ui.add_sized(
        [VALUE_WIDTH, 22.0],
        egui::Label::new(RichText::new(text).monospace().small().color(TEXT_PRIMARY)),
    );
    slider_resp
}

fn slider_edited_by_user(response: &egui::Response) -> bool {
    response.changed()
        && (response.dragged()
            || response.drag_stopped()
            || response.clicked()
            || response.has_focus()
            || response.lost_focus()
            || response.is_pointer_button_down_on())
}

fn param_slider_row(
    ui: &mut egui::Ui,
    sim: &RigSimulation,
    lang: Lang,
    key: ParamKey,
    commands: &mut Vec<RigCommand>,
) {
    let (lo, hi) = key.range();
    let is_pinned = sim.pins.contains_key(&key);
    let raw_val = match key {
        ParamKey::EyeL | ParamKey::EyeR => sim.params.get(key) * sim.blink_f,
        _ => sim.params.get(key),
    };
    let mut val = raw_val.clamp(lo, hi);

    let row_resp = ui
        .horizontal(|ui| {
            let label = if is_pinned {
                format!("📌 {}", param_label(lang, key))
            } else {
                param_label(lang, key).to_owned()
            };
            let text = RichText::new(label).small().color(if is_pinned {
                TEXT_PRIMARY
            } else {
                TEXT_MUTED
            });
            let lbl_resp = ui.add_sized(
                [132.0, 18.0],
                egui::Label::new(text).sense(egui::Sense::click()),
            );

            let decimals = if key == ParamKey::Az { 1 } else { 2 };
            let slider_resp = add_stable_slider(ui, &mut val, lo, hi, decimals);
            if slider_edited_by_user(&slider_resp) {
                commands.push(RigCommand::PatchParams {
                    updates: vec![(key, Some(val))],
                    pin: Some(true),
                    mode: None,
                });
            }
            lbl_resp.double_clicked() || slider_resp.double_clicked()
        })
        .inner;

    if row_resp && is_pinned {
        commands.push(RigCommand::ClearPins {
            keys: Some(vec![key]),
        });
    }
}

fn setting_slider_row(
    ui: &mut egui::Ui,
    sim: &RigSimulation,
    lang: Lang,
    key: SettingKey,
    commands: &mut Vec<RigCommand>,
) {
    let (lo, hi) = key.slider_range();
    let mut val = sim.settings.get(key).clamp(lo, hi);

    let dbl_clicked = ui
        .horizontal(|ui| {
            let lbl_resp = ui.add_sized(
                [132.0, 18.0],
                egui::Label::new(
                    RichText::new(setting_label(lang, key))
                        .small()
                        .color(TEXT_MUTED),
                )
                .sense(egui::Sense::click()),
            );
            let slider_resp = add_stable_slider(ui, &mut val, lo, hi, 2);
            if slider_edited_by_user(&slider_resp) {
                commands.push(RigCommand::PatchSettings {
                    updates: vec![(key, val)],
                });
            }
            lbl_resp.double_clicked() || slider_resp.double_clicked()
        })
        .inner;

    if dbl_clicked {
        commands.push(RigCommand::PatchSettings {
            updates: vec![(key, key.default_value())],
        });
    }
}

fn resolve_char_name(model: &CharacterModel, lang: Lang) -> &str {
    character_display_name(&model.slug, model.spec.meta.name.as_ref(), lang)
}

fn resolve_char_intro(model: &CharacterModel, lang: Lang) -> &str {
    if lang == Lang::Ko
        && model
            .spec
            .meta
            .intro
            .as_ref()
            .and_then(|n| n.ko.as_deref())
            .is_none()
        && model.slug == "rs-homin-bob"
    {
        return tr(Lang::Ko, "bob_intro");
    }
    model
        .spec
        .meta
        .intro
        .as_ref()
        .and_then(|n| n.pick(lang.code()))
        .unwrap_or("")
}

fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = Color32::from_rgb(36, 36, 38);
    visuals.faint_bg_color = BG_CONTROL;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.selection.bg_fill = Color32::from_rgb(90, 90, 94);
    visuals.selection.stroke = Stroke::new(1.0, BG_SELECTED);
    visuals.hyperlink_color = TEXT_PRIMARY;
    visuals.slider_trailing_fill = true;
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, STROKE_SUBTLE);
    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.weak_bg_fill = BG_CONTROL;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, STROKE_SUBTLE);
    visuals.widgets.hovered.bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(99, 99, 102));
    visuals.widgets.active.bg_fill = SLIDER_FILL;
    visuals.widgets.active.weak_bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.open.bg_fill = BG_CONTROL;
    visuals.widgets.open.weak_bg_fill = BG_CONTROL;
    visuals.window_stroke = Stroke::new(1.0, STROKE_SUBTLE);
    visuals.window_corner_radius = 8.0.into();
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.interact_size.y = 24.0;
        style.spacing.slider_width = 160.0;
    });
}

fn configure_cjk_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let candidates = [
        (
            "apple_sd_gothic",
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        ),
        (
            "apple_gothic",
            "/System/Library/Fonts/Supplemental/AppleGothic.ttf",
        ),
        ("hiragino_gb", "/System/Library/Fonts/Hiragino Sans GB.ttc"),
        ("stheiti", "/System/Library/Fonts/STHeiti Light.ttc"),
    ];

    for (name, path) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push(name.to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push(name.to_owned());
        }
    }
    ctx.set_fonts(fonts);
}
