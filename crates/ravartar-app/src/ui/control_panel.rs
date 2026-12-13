use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
use egui::{Color32, FontData, FontDefinitions, FontFamily, RichText, Stroke, Vec2};
use ravartar_core::{CharacterEntry, CharacterModel, RigCommand, WindowPatch, WindowState};
use ravartar_rig::{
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

const ACCENT: Color32 = Color32::from_rgb(255, 125, 157);
const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(255, 125, 157, 42);
const BG_PANEL: Color32 = Color32::from_rgb(22, 16, 28);
const BG_CARD: Color32 = Color32::from_rgb(34, 24, 42);
const TEXT_MUTED: Color32 = Color32::from_rgb(183, 171, 192);

/// UI events returned by [`ControlPanelWindow::render`] for the main event loop.
#[derive(Default)]
pub struct ControlPanelOutput {
    pub commands: Vec<RigCommand>,
    pub copy_api_url: bool,
    pub refresh_characters: bool,
}

/// Secondary native `egui` control window sharing the main `wgpu::Device`.
pub struct ControlPanelWindow {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    copied_until: Option<Instant>,
}

impl ControlPanelWindow {
    /// Creates and shows the Control Panel window (`380 × 760` logical px).
    pub fn new(
        event_loop: &ActiveEventLoop,
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        lang: Lang,
    ) -> Result<Self> {
        let attrs = WindowAttributes::default()
            .with_title(tr(lang, "app_title"))
            .with_inner_size(LogicalSize::new(392.0_f64, 780.0_f64))
            .with_min_inner_size(LogicalSize::new(340.0_f64, 520.0_f64));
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
            copied_until: None,
        })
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

    /// Runs the full parity `egui` UI and renders it to the panel surface.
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
        api_url: Option<&str>,
    ) -> Result<ControlPanelOutput> {
        let mut out = ControlPanelOutput::default();
        self.window.set_title(tr(lang, "app_title"));

        let raw_input = self.egui_state.take_egui_input(&self.window);
        let copied_active = self
            .copied_until
            .is_some_and(|until| Instant::now() < until);
        let mut mark_copied = false;

        let full_output = self.egui_ctx.run_ui(raw_input, |ui| {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::central_panel(ui.style())
                        .fill(BG_PANEL)
                        .inner_margin(12.0),
                )
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 8.0);

                        // 1. Header & Character Card
                        egui::Frame::group(ui.style())
                            .fill(BG_CARD)
                            .corner_radius(10.0)
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.colored_label(ACCENT, "●");
                                    ui.strong(tr(lang, "app_title"));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format!("{fps:.0} FPS"))
                                                    .small()
                                                    .color(TEXT_MUTED),
                                            );
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                                let char_name = resolve_char_name(model, lang);
                                let char_intro = resolve_char_intro(model, lang);
                                ui.label(RichText::new(char_name).size(17.0).strong());
                                if !char_intro.is_empty() {
                                    ui.label(RichText::new(char_intro).small().color(TEXT_MUTED));
                                }
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(tr(lang, "sec_character"))
                                            .small()
                                            .color(TEXT_MUTED),
                                    );
                                    egui::ComboBox::from_id_salt("character_selector")
                                        .selected_text(char_name)
                                        .show_ui(ui, |ui| {
                                            for entry in characters {
                                                let label = character_display_name(
                                                    &entry.slug,
                                                    entry.name.as_ref(),
                                                    lang,
                                                );
                                                let selected = entry.slug == model.slug
                                                    && (entry.dir == model.dir
                                                        || std::fs::canonicalize(&entry.dir).ok()
                                                            == std::fs::canonicalize(&model.dir)
                                                                .ok());
                                                if ui.selectable_label(selected, label).clicked()
                                                    && !selected
                                                {
                                                    out.commands.push(
                                                        RigCommand::SwitchCharacter {
                                                            character: entry
                                                                .dir
                                                                .to_string_lossy()
                                                                .into_owned(),
                                                        },
                                                    );
                                                }
                                            }
                                        });
                                    if ui
                                        .button("↻")
                                        .on_hover_text(tr(lang, "refresh_characters"))
                                        .clicked()
                                    {
                                        out.refresh_characters = true;
                                    }
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    for candidate in Lang::ALL {
                                        let active = candidate == lang;
                                        if selectable_chip(ui, candidate.button_label(), active)
                                            .clicked()
                                        {
                                            out.commands.push(RigCommand::SetLanguage(
                                                candidate.code().to_owned(),
                                            ));
                                        }
                                    }
                                });
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(tr(lang, "credit"))
                                        .size(10.0)
                                        .color(Color32::from_rgb(133, 121, 143)),
                                );
                            });

                        // 2. Overlay & Window Controls
                        section_card(ui, tr(lang, "sec_overlay"), |ui| {
                            let mut transparent = win_state.transparent_overlay;
                            if ui
                                .checkbox(&mut transparent, tr(lang, "ov_transparent"))
                                .changed()
                            {
                                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                                    transparent_overlay: Some(transparent),
                                    ..Default::default()
                                }));
                            }
                            let mut click_through = win_state.click_through;
                            if ui
                                .checkbox(&mut click_through, tr(lang, "ov_click_through"))
                                .changed()
                            {
                                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                                    click_through: Some(click_through),
                                    ..Default::default()
                                }));
                            }
                            let mut always_on_top = win_state.always_on_top;
                            if ui
                                .checkbox(&mut always_on_top, tr(lang, "ov_always_on_top"))
                                .changed()
                            {
                                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                                    always_on_top: Some(always_on_top),
                                    ..Default::default()
                                }));
                            }
                            let mut global_cursor = win_state.global_cursor;
                            if ui
                                .add_enabled(
                                    !win_state.ignore_mouse_follow,
                                    egui::Checkbox::new(
                                        &mut global_cursor,
                                        tr(lang, "ov_global_cursor"),
                                    ),
                                )
                                .changed()
                            {
                                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                                    global_cursor: Some(global_cursor),
                                    ..Default::default()
                                }));
                            }
                            let mut ignore_mouse_follow = win_state.ignore_mouse_follow;
                            if ui
                                .checkbox(
                                    &mut ignore_mouse_follow,
                                    tr(lang, "ov_ignore_mouse_follow"),
                                )
                                .changed()
                            {
                                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                                    ignore_mouse_follow: Some(ignore_mouse_follow),
                                    ..Default::default()
                                }));
                            }
                            let mut ignore_keyboard = win_state.ignore_keyboard;
                            if ui
                                .checkbox(&mut ignore_keyboard, tr(lang, "ov_ignore_keyboard"))
                                .changed()
                            {
                                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                                    ignore_keyboard: Some(ignore_keyboard),
                                    ..Default::default()
                                }));
                            }
                            let mut visible = win_state.visible;
                            if ui
                                .checkbox(&mut visible, tr(lang, "ov_show_avatar"))
                                .changed()
                            {
                                out.commands.push(RigCommand::PatchWindow(WindowPatch {
                                    visible: Some(visible),
                                    ..Default::default()
                                }));
                            }

                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(tr(lang, "ov_size")).small().color(TEXT_MUTED),
                                );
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
                        });

                        // 3. Expressions Grid (8 buttons)
                        section_card(ui, tr(lang, "sec_expr"), |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for expr in ExpressionId::ALL {
                                    let active = sim.expr == expr;
                                    if selectable_chip(ui, expr_label(lang, expr), active).clicked()
                                    {
                                        out.commands.push(RigCommand::SetExpression {
                                            expr,
                                            duration_ms: None,
                                        });
                                    }
                                }
                            });
                        });

                        // 4. Motions Bar (5 buttons)
                        section_card(ui, tr(lang, "sec_motion"), |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for motion in MotionId::ALL {
                                    let active = if motion == MotionId::Talk {
                                        sim.talking
                                    } else {
                                        sim.active_motion.is_some_and(|m| m.id == motion)
                                    };
                                    if selectable_chip(ui, motion_label(lang, motion), active)
                                        .clicked()
                                    {
                                        out.commands.push(RigCommand::PlayMotion { motion });
                                    }
                                }
                            });
                        });

                        // 5. Behavior & View Toolbar
                        section_card(ui, tr(lang, "sec_behavior"), |ui| {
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
                                if selectable_chip(ui, tr(lang, "tb_blink"), sim.auto.blink)
                                    .clicked()
                                {
                                    out.commands.push(RigCommand::PatchToggles {
                                        mode: None,
                                        blink: Some(!sim.auto.blink),
                                        breath: None,
                                        physics: None,
                                        idle: None,
                                        wire: None,
                                        layers: None,
                                        bg: None,
                                        global_cursor: None,
                                    });
                                }
                                if selectable_chip(ui, tr(lang, "tb_breath"), sim.auto.breath)
                                    .clicked()
                                {
                                    out.commands.push(RigCommand::PatchToggles {
                                        mode: None,
                                        blink: None,
                                        breath: Some(!sim.auto.breath),
                                        physics: None,
                                        idle: None,
                                        wire: None,
                                        layers: None,
                                        bg: None,
                                        global_cursor: None,
                                    });
                                }
                                if selectable_chip(ui, tr(lang, "tb_physics"), sim.auto.physics)
                                    .clicked()
                                {
                                    out.commands.push(RigCommand::PatchToggles {
                                        mode: None,
                                        blink: None,
                                        breath: None,
                                        physics: Some(!sim.auto.physics),
                                        idle: None,
                                        wire: None,
                                        layers: None,
                                        bg: None,
                                        global_cursor: None,
                                    });
                                }
                                if selectable_chip(ui, tr(lang, "tb_wire"), sim.wire).clicked() {
                                    out.commands.push(RigCommand::PatchToggles {
                                        mode: None,
                                        blink: None,
                                        breath: None,
                                        physics: None,
                                        idle: None,
                                        wire: Some(!sim.wire),
                                        layers: None,
                                        bg: None,
                                        global_cursor: None,
                                    });
                                }
                                let layers_on = sim.explode_target > 0.5;
                                if selectable_chip(ui, tr(lang, "tb_layers"), layers_on).clicked() {
                                    out.commands.push(RigCommand::PatchToggles {
                                        mode: None,
                                        blink: None,
                                        breath: None,
                                        physics: None,
                                        idle: None,
                                        wire: None,
                                        layers: Some(!layers_on),
                                        bg: None,
                                        global_cursor: None,
                                    });
                                }
                                if ui.button(tr(lang, "tb_view")).clicked() {
                                    out.commands.push(RigCommand::Reset {
                                        view: true,
                                        params: false,
                                    });
                                }
                            });

                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(tr(lang, "tb_bg")).small().color(TEXT_MUTED),
                                );
                                for bg in BackgroundMode::ALL {
                                    if selectable_chip(ui, bg_label(lang, bg), sim.bg == bg)
                                        .clicked()
                                    {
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
                        });

                        // 6. Grouped Parameter Sliders (live sync + drag-to-pin + double-click unpin)
                        section_card(ui, tr(lang, "params"), |ui| {
                            ui.label(
                                RichText::new(tr(lang, "pin_hint"))
                                    .small()
                                    .color(TEXT_MUTED),
                            );

                            ui.strong(RichText::new(tr(lang, "g_angle")).small().color(ACCENT));
                            for k in [ParamKey::Ax, ParamKey::Ay, ParamKey::Az] {
                                param_slider_row(ui, sim, lang, k, &mut out.commands);
                            }

                            ui.add_space(4.0);
                            ui.strong(RichText::new(tr(lang, "g_face")).small().color(ACCENT));
                            for k in [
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
                                if k == ParamKey::MOpen && !sim.metrics.has_open {
                                    continue;
                                }
                                param_slider_row(ui, sim, lang, k, &mut out.commands);
                            }

                            ui.add_space(4.0);
                            ui.strong(RichText::new(tr(lang, "g_body")).small().color(ACCENT));
                            for k in [ParamKey::Bx, ParamKey::Bz] {
                                param_slider_row(ui, sim, lang, k, &mut out.commands);
                            }
                            for sk in [
                                SettingKey::Breath,
                                SettingKey::Physics,
                                SettingKey::Hair,
                                SettingKey::Wind,
                            ] {
                                setting_slider_row(ui, sim, lang, sk, &mut out.commands);
                            }
                        });

                        // 7. Part Layers Checklist (reverse z order)
                        section_card(ui, tr(lang, "g_parts"), |ui| {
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
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}×{}",
                                                    part.spec.crop.w.round() as i32,
                                                    part.spec.crop.h.round() as i32
                                                ))
                                                .small()
                                                .color(TEXT_MUTED),
                                            );
                                        },
                                    );
                                });
                            }
                        });

                        // 8. Reset Button + REST API Status Footer
                        ui.horizontal(|ui| {
                            if ui.button(tr(lang, "reset_all")).clicked() {
                                out.commands.push(RigCommand::Reset {
                                    view: true,
                                    params: true,
                                });
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if let Some(url) = api_url {
                                        let btn_text = if copied_active {
                                            tr(lang, "copied")
                                        } else {
                                            tr(lang, "copy_url")
                                        };
                                        if ui.button(btn_text).clicked() {
                                            out.copy_api_url = true;
                                            mark_copied = true;
                                        }
                                        ui.label(
                                            RichText::new(format!("API: {url}"))
                                                .small()
                                                .color(TEXT_MUTED),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(tr(lang, "api_disabled"))
                                                .small()
                                                .color(TEXT_MUTED),
                                        );
                                    }
                                },
                            );
                        });
                    });
                });
        });

        if mark_copied {
            self.copied_until = Some(Instant::now() + std::time::Duration::from_secs(2));
        }

        self.egui_state
            .handle_platform_output(&self.window, full_output.platform_output);

        for (id, deltas) in &full_output.textures_delta.set {
            for delta in deltas {
                self.egui_renderer.update_texture(device, queue, *id, delta);
            }
        }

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
                return Ok(out);
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(out);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                anyhow::bail!("control panel surface validation error");
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ravartar-panel-encoder"),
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
                label: Some("ravartar-panel-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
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

        for id in &full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        Ok(out)
    }
}

fn section_card(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .fill(BG_CARD)
        .corner_radius(10.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.strong(RichText::new(title).color(ACCENT));
            ui.separator();
            add_contents(ui);
        });
}

fn selectable_chip(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let btn = if active {
        egui::Button::new(
            RichText::new(label)
                .color(Color32::from_rgb(42, 13, 24))
                .strong(),
        )
        .fill(ACCENT)
        .stroke(Stroke::new(1.0, ACCENT))
    } else {
        egui::Button::new(label)
            .fill(Color32::from_rgba_premultiplied(255, 255, 255, 14))
            .stroke(Stroke::new(
                1.0,
                Color32::from_rgba_premultiplied(255, 255, 255, 24),
            ))
    };
    ui.add(btn)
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
            let text =
                RichText::new(label)
                    .small()
                    .color(if is_pinned { ACCENT } else { TEXT_MUTED });
            let lbl_resp = ui.add_sized(
                [124.0, 18.0],
                egui::Label::new(text).sense(egui::Sense::click()),
            );

            let decimals = if key == ParamKey::Az { 1 } else { 2 };
            let slider_resp = ui.add(
                egui::Slider::new(&mut val, lo..=hi)
                    .step_by(0.01)
                    .fixed_decimals(decimals),
            );
            if slider_resp.changed() {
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
                [124.0, 18.0],
                egui::Label::new(
                    RichText::new(setting_label(lang, key))
                        .small()
                        .color(TEXT_MUTED),
                )
                .sense(egui::Sense::click()),
            );
            let slider_resp = ui.add(
                egui::Slider::new(&mut val, lo..=hi)
                    .step_by(0.01)
                    .fixed_decimals(2),
            );
            if slider_resp.changed() {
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
    visuals.window_fill = BG_PANEL;
    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    ctx.set_visuals(visuals);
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
