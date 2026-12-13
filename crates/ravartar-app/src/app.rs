use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use crossbeam_channel::{Receiver, Sender};
use ravartar_core::{
    ApiContext, ApiServer, AppConfig, CharacterEntry, CharacterModel, CommandEnvelope, CoreError,
    GrpcServer, ModelSummary, RigCommand, RigSnapshot, WakeNotifier, WindowDragMode, WindowPatch,
    WindowState, apply_command, build_snapshot, default_character_search_roots,
    discover_characters_with_active, reset_sim_for_new_model, resolve_character_dir,
};
use ravartar_rig::{MotionId, PointerInput, RigMode, RigSimulation};
use tray_icon::TrayIconEvent;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::AppEvent;
use crate::i18n::{Lang, character_display_name};
use crate::platform;
use crate::renderer::AvatarRenderer;
use crate::tray::{RavatarTray, TrayAction};
use crate::ui::ControlPanelWindow;

/// GUI launch options resolved from `config.json` and CLI flags.
pub struct GuiOptions {
    pub model: CharacterModel,
    pub config: AppConfig,
    pub config_path: Option<PathBuf>,
    pub api_bind: Option<SocketAddr>,
    pub grpc_bind: Option<SocketAddr>,
    pub api_cors: bool,
    pub api_token: Option<String>,
    pub open_control_panel: bool,
    pub version: String,
}

struct EventLoopWakeNotifier {
    proxy: EventLoopProxy<AppEvent>,
}

impl WakeNotifier for EventLoopWakeNotifier {
    fn wake(&self) {
        let _ = self.proxy.send_event(AppEvent::Wake);
    }
}

struct GpuContext {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

struct AvatarSurface {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: AvatarRenderer,
}

#[derive(Default)]
struct InteractionState {
    modifiers: ModifiersState,
    cursor_logical: Option<[f64; 2]>,
    left_press_pos: Option<[f64; 2]>,
    left_drag_started: bool,
    last_left_click: Option<Instant>,
    pan_anchor: Option<(f64, f64, f64, f64)>,
}

struct RavatarApp {
    opts: GuiOptions,
    proxy: EventLoopProxy<AppEvent>,
    sim: RigSimulation,
    win_state: WindowState,
    language: String,
    search_roots: Vec<PathBuf>,
    characters: Arc<RwLock<Vec<CharacterEntry>>>,
    snapshot: Arc<RwLock<RigSnapshot>>,
    model_summary: Arc<RwLock<ModelSummary>>,
    cmd_tx: Sender<CommandEnvelope>,
    cmd_rx: Receiver<CommandEnvelope>,
    api_server: Option<ApiServer>,
    grpc_server: Option<GrpcServer>,
    api_url: Option<String>,
    gpu: Option<GpuContext>,
    avatar: Option<AvatarSurface>,
    panel: Option<ControlPanelWindow>,
    tray: Option<RavatarTray>,
    interaction: InteractionState,
    last_tick: Instant,
    fps_frames: u32,
    fps_elapsed: f64,
    fps: f32,
    config_dirty_since: Option<Instant>,
    init_error: Option<anyhow::Error>,
    last_applied_transparent: bool,
    last_applied_click_through: bool,
    last_applied_always_on_top: bool,
    last_applied_visible: bool,
    last_applied_size: (u32, u32),
}

impl RavatarApp {
    fn new(opts: GuiOptions, proxy: EventLoopProxy<AppEvent>) -> Self {
        let mut sim = RigSimulation::from_model(&opts.model.spec);
        sim.bg = opts.config.window.bg;
        let mut win_state = WindowState::from_config(&opts.config.window);
        if opts.open_control_panel {
            win_state.control_panel_open = true;
        }
        let language = opts.config.language.clone();
        let search_roots = default_character_search_roots(Some(&opts.model.dir));
        let characters = Arc::new(RwLock::new(discover_characters_with_active(
            &search_roots,
            Some(&opts.model),
        )));
        let initial_snap = build_snapshot(&opts.model.slug, &language, &sim, &win_state, 60.0);
        let snapshot = Arc::new(RwLock::new(initial_snap));
        let model_summary = Arc::new(RwLock::new(ModelSummary::from_model(&opts.model)));
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded();

        let last_applied_transparent = win_state.transparent_overlay;
        let last_applied_click_through = win_state.click_through;
        let last_applied_always_on_top = win_state.always_on_top;
        let last_applied_visible = win_state.visible;
        let last_applied_size = (win_state.width, win_state.height);

        Self {
            opts,
            proxy,
            sim,
            win_state,
            language,
            search_roots,
            characters,
            snapshot,
            model_summary,
            cmd_tx,
            cmd_rx,
            api_server: None,
            grpc_server: None,
            api_url: None,
            gpu: None,
            avatar: None,
            panel: None,
            tray: None,
            interaction: InteractionState::default(),
            last_tick: Instant::now(),
            fps_frames: 0,
            fps_elapsed: 0.0,
            fps: 60.0,
            config_dirty_since: None,
            init_error: None,
            last_applied_transparent,
            last_applied_click_through,
            last_applied_always_on_top,
            last_applied_visible,
            last_applied_size,
        }
    }

    fn init_runtime(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let mut attrs = WindowAttributes::default()
            .with_title("Ravatar")
            .with_transparent(true)
            .with_decorations(!self.win_state.transparent_overlay)
            .with_visible(self.win_state.visible)
            .with_inner_size(LogicalSize::new(
                f64::from(self.win_state.width),
                f64::from(self.win_state.height),
            ))
            .with_min_inner_size(LogicalSize::new(160.0, 160.0));

        let pos = if self.opts.config.window.x.is_some() && self.opts.config.window.y.is_some() {
            Some((self.win_state.x, self.win_state.y))
        } else {
            let default_pos = platform::default_bottom_right_position(
                self.win_state.width,
                self.win_state.height,
            );
            if let Some((x, y)) = default_pos {
                self.win_state.x = x;
                self.win_state.y = y;
            }
            default_pos
        };
        if let Some((x, y)) = pos {
            attrs = attrs.with_position(LogicalPosition::new(f64::from(x), f64::from(y)));
        }

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .context("create avatar overlay window")?,
        );
        platform::apply_overlay_style(
            &window,
            self.win_state.transparent_overlay,
            self.win_state.click_through,
            self.win_state.always_on_top,
        );

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(event_loop.owned_display_handle()),
        ));
        let surface = instance
            .create_surface(Arc::clone(&window))
            .context("create avatar wgpu surface")?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .context("acquire wgpu adapter for avatar surface")?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .context("acquire wgpu device")?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);
        let alpha_mode = if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
        {
            wgpu::CompositeAlphaMode::PostMultiplied
        } else if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            caps.alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto)
        };

        let phys = window.inner_size();
        let surf_cfg = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: phys.width.max(1),
            height: phys.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &surf_cfg);

        let renderer = AvatarRenderer::new(&device, &queue, &self.opts.model, &self.sim, format);

        self.gpu = Some(GpuContext {
            instance,
            adapter,
            device,
            queue,
        });
        self.avatar = Some(AvatarSurface {
            window,
            surface,
            config: surf_cfg,
            renderer,
        });

        let make_ctx = || ApiContext {
            version: self.opts.version.clone(),
            headless: false,
            model_summary: Arc::clone(&self.model_summary),
            characters: Arc::clone(&self.characters),
            search_roots: self.search_roots.clone(),
            snapshot: Arc::clone(&self.snapshot),
            cmd_tx: self.cmd_tx.clone(),
            notifier: Arc::new(EventLoopWakeNotifier {
                proxy: self.proxy.clone(),
            }),
            auth_token: self.opts.api_token.clone(),
            cors_enabled: self.opts.api_cors,
        };

        if let Some(bind_addr) = self.opts.api_bind {
            let server =
                ApiServer::start(bind_addr, make_ctx()).context("start local REST API server")?;
            let url = format!("http://{}", server.local_addr);
            tracing::info!(%url, "REST API listening");
            self.api_url = Some(url);
            self.api_server = Some(server);
        }

        if let Some(bind_addr) = self.opts.grpc_bind {
            let server =
                GrpcServer::start(bind_addr, make_ctx()).context("start local gRPC API server")?;
            tracing::info!(addr = %server.local_addr, "gRPC API listening");
            self.grpc_server = Some(server);
        }

        let lang = Lang::from_code(&self.language);
        let char_name = character_display_name(
            &self.opts.model.slug,
            self.opts.model.spec.meta.name.as_ref(),
            lang,
        )
        .to_owned();
        let characters_list = self
            .characters
            .read()
            .map_or_else(|_| Vec::new(), |g| g.clone());
        let snap = build_snapshot(
            &self.opts.model.slug,
            &self.language,
            &self.sim,
            &self.win_state,
            self.fps,
        );
        match RavatarTray::new(
            self.proxy.clone(),
            self.opts.model.tray_icon_rgba.clone(),
            &char_name,
            &characters_list,
            &self.opts.model.slug,
            self.api_url.as_deref(),
            &snap,
            lang,
        ) {
            Ok(tray) => self.tray = Some(tray),
            Err(err) => tracing::warn!(error = %err, "failed to create system tray icon"),
        }

        if self.win_state.control_panel_open {
            self.ensure_control_panel(event_loop);
        }

        Ok(())
    }

    fn ensure_control_panel(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(panel) = &self.panel {
            panel.window().focus_window();
            self.win_state.control_panel_open = true;
            return;
        }
        let Some(gpu) = &self.gpu else {
            return;
        };
        let lang = Lang::from_code(&self.language);
        match ControlPanelWindow::new(event_loop, &gpu.instance, &gpu.adapter, &gpu.device, lang) {
            Ok(panel) => {
                self.win_state.control_panel_open = true;
                self.panel = Some(panel);
            }
            Err(err) => {
                tracing::error!(error = %err, "failed to open control panel window");
            }
        }
    }

    fn copy_api_url_to_clipboard(&self) {
        let Some(url) = &self.api_url else {
            return;
        };
        match arboard::Clipboard::new() {
            Ok(mut cb) => {
                if let Err(err) = cb.set_text(url.clone()) {
                    tracing::warn!(error = %err, "failed to copy API URL");
                }
            }
            Err(err) => tracing::warn!(error = %err, "clipboard unavailable"),
        }
    }

    fn refresh_characters(&mut self) {
        self.search_roots = default_character_search_roots(Some(&self.opts.model.dir));
        let list = discover_characters_with_active(&self.search_roots, Some(&self.opts.model));
        if let Ok(mut guard) = self.characters.write() {
            *guard = list.clone();
        }
        if let Some(tray) = &mut self.tray {
            tray.sync_characters(
                &list,
                &self.opts.model.slug,
                Lang::from_code(&self.language),
            );
        }
    }

    fn switch_character(&mut self, target: &str) -> std::result::Result<(), CoreError> {
        let dir = resolve_character_dir(target, &self.search_roots)?;
        let new_model = CharacterModel::load(&dir).map_err(|err| CoreError::BadRequest {
            code: "invalid_character_package",
            message: err.to_string(),
        })?;

        self.sim = reset_sim_for_new_model(&self.sim, &new_model.spec);
        self.win_state.zoom = 1.0;
        self.win_state.pan_x = 0.0;
        self.win_state.pan_y = 0.0;

        if let (Some(gpu), Some(av)) = (&self.gpu, &mut self.avatar) {
            av.renderer
                .load_model(&gpu.device, &gpu.queue, &new_model, &self.sim);
        }

        self.opts.config.character_dir = new_model.dir.clone();
        self.opts.model = new_model;
        self.search_roots = default_character_search_roots(Some(&self.opts.model.dir));

        let summary = ModelSummary::from_model(&self.opts.model);
        if let Ok(mut guard) = self.model_summary.write() {
            *guard = summary;
        }

        let list = discover_characters_with_active(&self.search_roots, Some(&self.opts.model));
        if let Ok(mut guard) = self.characters.write() {
            *guard = list.clone();
        }

        let lang = Lang::from_code(&self.language);
        let char_name = character_display_name(
            &self.opts.model.slug,
            self.opts.model.spec.meta.name.as_ref(),
            lang,
        )
        .to_owned();
        if let Some(tray) = &mut self.tray {
            tray.sync_characters(&list, &self.opts.model.slug, lang);
            tray.update_character(
                self.opts.model.tray_icon_rgba.clone(),
                &char_name,
                &self.opts.model.slug,
            );
        }

        self.config_dirty_since = Some(Instant::now());
        Ok(())
    }

    fn apply_and_sync(&mut self, event_loop: &ActiveEventLoop, cmd: RigCommand) -> bool {
        let prev_x = self.win_state.x;
        let prev_y = self.win_state.y;
        match apply_command(&mut self.sim, &mut self.win_state, &mut self.language, cmd) {
            Ok(outcome) => {
                if let Some(target) = outcome.switch_character
                    && let Err(err) = self.switch_character(&target)
                {
                    tracing::warn!(error = %err, "ignored invalid character switch");
                }
                if outcome.config_dirty {
                    self.config_dirty_since = Some(Instant::now());
                }
                if outcome.window_changed {
                    self.sync_window_properties(event_loop, prev_x, prev_y);
                }
                if outcome.quit {
                    self.flush_config();
                    event_loop.exit();
                    return true;
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "ignored invalid rig command");
            }
        }
        false
    }

    fn sync_window_properties(&mut self, event_loop: &ActiveEventLoop, prev_x: i32, prev_y: i32) {
        if let Some(av) = &self.avatar {
            let transparent_changed =
                self.win_state.transparent_overlay != self.last_applied_transparent;
            let click_through_changed =
                self.win_state.click_through != self.last_applied_click_through;
            let always_on_top_changed =
                self.win_state.always_on_top != self.last_applied_always_on_top;

            if transparent_changed {
                av.window
                    .set_decorations(!self.win_state.transparent_overlay);
                self.last_applied_transparent = self.win_state.transparent_overlay;
            }
            if self.win_state.visible != self.last_applied_visible {
                av.window.set_visible(self.win_state.visible);
                self.last_applied_visible = self.win_state.visible;
            }
            if transparent_changed || click_through_changed || always_on_top_changed {
                platform::apply_overlay_style(
                    &av.window,
                    self.win_state.transparent_overlay,
                    self.win_state.click_through,
                    self.win_state.always_on_top,
                );
                self.last_applied_click_through = self.win_state.click_through;
                self.last_applied_always_on_top = self.win_state.always_on_top;
            }
            if (self.win_state.width, self.win_state.height) != self.last_applied_size {
                let _ = av.window.request_inner_size(LogicalSize::new(
                    f64::from(self.win_state.width),
                    f64::from(self.win_state.height),
                ));
                self.last_applied_size = (self.win_state.width, self.win_state.height);
            }
            if self.win_state.x != prev_x || self.win_state.y != prev_y {
                av.window.set_outer_position(LogicalPosition::new(
                    f64::from(self.win_state.x),
                    f64::from(self.win_state.y),
                ));
            }
        }

        if self.win_state.control_panel_open {
            self.ensure_control_panel(event_loop);
        } else {
            self.panel = None;
        }
    }

    fn drain_external_commands(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let mut replies = Vec::new();
        let mut window_changed = false;
        let mut quit = false;
        let prev_x = self.win_state.x;
        let prev_y = self.win_state.y;

        while let Ok(env) = self.cmd_rx.try_recv() {
            match apply_command(
                &mut self.sim,
                &mut self.win_state,
                &mut self.language,
                env.cmd,
            ) {
                Ok(outcome) => {
                    if let Some(target) = outcome.switch_character
                        && let Err(err) = self.switch_character(&target)
                    {
                        if let Some(reply) = env.reply {
                            let _ = reply.send(Err(err));
                        }
                        continue;
                    }
                    if outcome.config_dirty {
                        self.config_dirty_since = Some(Instant::now());
                    }
                    if outcome.window_changed {
                        window_changed = true;
                    }
                    if outcome.quit {
                        quit = true;
                    }
                    if let Some(reply) = env.reply {
                        replies.push(reply);
                    }
                }
                Err(err) => {
                    if let Some(reply) = env.reply {
                        let _ = reply.send(Err(err));
                    }
                }
            }
        }

        if window_changed {
            self.sync_window_properties(event_loop, prev_x, prev_y);
        }

        let snap = build_snapshot(
            &self.opts.model.slug,
            &self.language,
            &self.sim,
            &self.win_state,
            self.fps,
        );
        if let Ok(mut guard) = self.snapshot.write() {
            *guard = snap.clone();
        }
        for reply in replies {
            let _ = reply.send(Ok(snap.clone()));
        }

        if quit {
            self.flush_config();
            event_loop.exit();
            return true;
        }
        false
    }

    fn publish_snapshot(&mut self) {
        let snap = build_snapshot(
            &self.opts.model.slug,
            &self.language,
            &self.sim,
            &self.win_state,
            self.fps,
        );
        if let Ok(mut guard) = self.snapshot.write() {
            *guard = snap.clone();
        }
        if let Some(tray) = &mut self.tray {
            tray.sync_state(&snap, Lang::from_code(&self.language));
        }
    }

    fn flush_config(&mut self) {
        let Some(path) = &self.opts.config_path else {
            return;
        };
        let mut updated = self.opts.config.clone();
        updated.language = self.language.clone();
        updated.window = self.win_state.to_config(self.sim.bg);
        if let Err(err) = updated.save_atomic(path) {
            tracing::warn!(error = %err, path = %path.display(), "failed to save config.json");
        } else {
            self.opts.config = updated;
            self.config_dirty_since = None;
        }
    }

    fn handle_avatar_window_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.flush_config();
                event_loop.exit();
            }
            WindowEvent::Moved(pos) => {
                if let Some(av) = &self.avatar {
                    let scale = av.window.scale_factor();
                    let lx = (f64::from(pos.x) / scale).round() as i32;
                    let ly = (f64::from(pos.y) / scale).round() as i32;
                    self.win_state.x = lx;
                    self.win_state.y = ly;
                    self.config_dirty_since = Some(Instant::now());
                }
            }
            WindowEvent::Resized(phys) => {
                if phys.width > 0
                    && phys.height > 0
                    && let (Some(gpu), Some(av)) = (&self.gpu, &mut self.avatar)
                {
                    av.config.width = phys.width;
                    av.config.height = phys.height;
                    av.surface.configure(&gpu.device, &av.config);
                    let scale = av.window.scale_factor();
                    self.win_state.width =
                        (f64::from(phys.width) / scale).round().max(160.0) as u32;
                    self.win_state.height =
                        (f64::from(phys.height) / scale).round().max(160.0) as u32;
                    self.last_applied_size = (self.win_state.width, self.win_state.height);
                    self.config_dirty_since = Some(Instant::now());
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.interaction.modifiers = mods.state();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.win_state.click_through {
                    return;
                }
                let scale = self
                    .avatar
                    .as_ref()
                    .map_or(1.0, |av| av.window.scale_factor());
                let lx = position.x / scale;
                let ly = position.y / scale;
                self.interaction.cursor_logical = Some([lx, ly]);

                if let Some((ax, ay, px0, py0)) = self.interaction.pan_anchor {
                    self.sim.pan_x = px0 + (lx - ax);
                    self.sim.pan_y = py0 + (ly - ay);
                    self.win_state.pan_x = self.sim.pan_x;
                    self.win_state.pan_y = self.sim.pan_y;
                    return;
                }

                if let Some([sx, sy]) = self.interaction.left_press_pos
                    && !self.interaction.left_drag_started
                    && (lx - sx).hypot(ly - sy) >= 5.0
                {
                    if self.win_state.window_drag_mode == WindowDragMode::Window
                        || self.interaction.modifiers.alt_key()
                    {
                        self.interaction.left_drag_started = true;
                        self.interaction.left_press_pos = None;
                        if let Some(av) = &self.avatar {
                            let _ = av.window.drag_window();
                        }
                        return;
                    }
                    self.interaction.left_drag_started = true;
                    self.interaction.pan_anchor = Some((lx, ly, self.sim.pan_x, self.sim.pan_y));
                    return;
                }

                if !self.win_state.ignore_mouse_follow && !self.win_state.api_pointer_override {
                    self.sim.pointer = Some(PointerInput::Screen([lx, ly]));
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.interaction.cursor_logical = None;
                self.interaction.left_press_pos = None;
                if !self.win_state.global_cursor && !self.win_state.api_pointer_override {
                    self.sim.pointer = None;
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.win_state.click_through {
                    return;
                }
                match (button, state) {
                    (MouseButton::Right, ElementState::Pressed) => {
                        if let Some([lx, ly]) = self.interaction.cursor_logical {
                            self.interaction.pan_anchor =
                                Some((lx, ly, self.sim.pan_x, self.sim.pan_y));
                        }
                    }
                    (MouseButton::Right, ElementState::Released) => {
                        self.interaction.pan_anchor = None;
                    }
                    (MouseButton::Left, ElementState::Pressed) => {
                        let now = Instant::now();
                        let is_double = self.interaction.last_left_click.is_some_and(|prev| {
                            now.duration_since(prev) < Duration::from_millis(340)
                        });
                        self.interaction.last_left_click = Some(now);
                        if is_double {
                            self.interaction.left_press_pos = None;
                            self.interaction.left_drag_started = true;
                            let _ = self.apply_and_sync(
                                event_loop,
                                RigCommand::Reset {
                                    view: true,
                                    params: false,
                                },
                            );
                            return;
                        }
                        if self.interaction.modifiers.alt_key() {
                            if let Some(av) = &self.avatar {
                                let _ = av.window.drag_window();
                            }
                            self.interaction.left_drag_started = true;
                            return;
                        }
                        self.interaction.left_press_pos = self.interaction.cursor_logical;
                        self.interaction.left_drag_started = false;
                    }
                    (MouseButton::Left, ElementState::Released) => {
                        if !self.interaction.left_drag_started
                            && self.interaction.left_press_pos.is_some()
                        {
                            let _ = self.apply_and_sync(event_loop, RigCommand::ClickHop);
                        }
                        self.interaction.left_press_pos = None;
                        self.interaction.left_drag_started = false;
                        self.interaction.pan_anchor = None;
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.win_state.click_through {
                    return;
                }
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y) * 40.0,
                    MouseScrollDelta::PixelDelta(pos) => pos.y,
                };
                self.sim.zoom = (self.sim.zoom * (dy * 0.0012).exp()).clamp(0.6, 3.0);
                self.win_state.zoom = self.sim.zoom;
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if !self.win_state.ignore_keyboard {
                    self.handle_shortcut(event_loop, &event.logical_key);
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_avatar();
            }
            _ => {}
        }
    }

    fn handle_shortcut(&mut self, event_loop: &ActiveEventLoop, key: &Key) {
        let super_down = self.interaction.modifiers.super_key();
        let shift_down = self.interaction.modifiers.shift_key();
        match key {
            Key::Character(c) if super_down && c.as_str() == "," => {
                self.ensure_control_panel(event_loop);
            }
            Key::Character(c) if super_down && shift_down && c.eq_ignore_ascii_case("t") => {
                let _ = self.apply_and_sync(
                    event_loop,
                    RigCommand::PatchWindow(WindowPatch {
                        click_through: Some(!self.win_state.click_through),
                        ..Default::default()
                    }),
                );
            }
            Key::Character(c) if c.eq_ignore_ascii_case("w") => {
                let _ = self.apply_and_sync(
                    event_loop,
                    RigCommand::PatchToggles {
                        mode: None,
                        blink: None,
                        breath: None,
                        physics: None,
                        idle: None,
                        wire: Some(!self.sim.wire),
                        layers: None,
                        bg: None,
                        global_cursor: None,
                    },
                );
            }
            Key::Character(c) if c.eq_ignore_ascii_case("e") => {
                let next_layers = self.sim.explode_target <= 0.5;
                let _ = self.apply_and_sync(
                    event_loop,
                    RigCommand::PatchToggles {
                        mode: None,
                        blink: None,
                        breath: None,
                        physics: None,
                        idle: None,
                        wire: None,
                        layers: Some(next_layers),
                        bg: None,
                        global_cursor: None,
                    },
                );
            }
            Key::Named(NamedKey::Space) => {
                let _ = self.apply_and_sync(
                    event_loop,
                    RigCommand::PlayMotion {
                        motion: MotionId::Hop,
                    },
                );
            }
            _ => {}
        }
    }

    fn render_avatar(&mut self) {
        let (Some(gpu), Some(av)) = (&self.gpu, &mut self.avatar) else {
            return;
        };
        if !self.win_state.visible {
            return;
        }
        let frame = match av.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                av.surface.configure(&gpu.device, &av.config);
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return,
            wgpu::CurrentSurfaceTexture::Validation => {
                tracing::warn!("avatar surface validation error");
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ravartar-avatar-encoder"),
            });
        av.renderer.render_to_view(
            &gpu.queue,
            &mut encoder,
            &view,
            [av.config.width, av.config.height],
            &mut self.sim,
            [0.0; 3],
        );
        gpu.queue.submit(std::iter::once(encoder.finish()));
        gpu.queue.present(frame);
    }
}

impl ApplicationHandler<AppEvent> for RavatarApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.avatar.is_none()
            && let Err(err) = self.init_runtime(event_loop)
        {
            self.init_error = Some(err);
            event_loop.exit();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::Wake => {
                let _ = self.drain_external_commands(event_loop);
            }
            AppEvent::Menu(menu_ev) => {
                let snap = build_snapshot(
                    &self.opts.model.slug,
                    &self.language,
                    &self.sim,
                    &self.win_state,
                    self.fps,
                );
                let action = self
                    .tray
                    .as_ref()
                    .and_then(|tray| tray.handle_menu_event(&menu_ev, &snap));
                if let Some(act) = action {
                    match act {
                        TrayAction::Command(cmd) => {
                            let _ = self.apply_and_sync(event_loop, cmd);
                        }
                        TrayAction::OpenControlPanel => {
                            self.ensure_control_panel(event_loop);
                        }
                        TrayAction::CopyApiUrl => {
                            self.copy_api_url_to_clipboard();
                        }
                    }
                    self.publish_snapshot();
                }
            }
            AppEvent::Tray(TrayIconEvent::DoubleClick { .. }) => {
                self.ensure_control_panel(event_loop);
            }
            AppEvent::Tray(_) => {}
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let is_avatar = self
            .avatar
            .as_ref()
            .is_some_and(|av| av.window.id() == window_id);
        if is_avatar {
            self.handle_avatar_window_event(event_loop, event);
            return;
        }

        let is_panel = self
            .panel
            .as_ref()
            .is_some_and(|p| p.window().id() == window_id);
        if !is_panel {
            return;
        }

        match event {
            WindowEvent::CloseRequested => {
                self.panel = None;
                self.win_state.control_panel_open = false;
                self.publish_snapshot();
            }
            WindowEvent::Resized(phys) => {
                if let (Some(gpu), Some(panel)) = (&self.gpu, &mut self.panel) {
                    panel.resize(&gpu.device, phys.width, phys.height);
                    panel.on_window_event(&event);
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.interaction.modifiers = mods.state();
                if let Some(panel) = &mut self.panel {
                    panel.on_window_event(&event);
                }
            }
            WindowEvent::KeyboardInput {
                event: ref key_ev, ..
            } if key_ev.state == ElementState::Pressed => {
                let consumed = self
                    .panel
                    .as_mut()
                    .is_some_and(|p| p.on_window_event(&event));
                if !consumed && !self.win_state.ignore_keyboard {
                    self.handle_shortcut(event_loop, &key_ev.logical_key);
                }
            }
            WindowEvent::RedrawRequested => {
                let mut ui_output = None;
                let chars_snapshot = self
                    .characters
                    .read()
                    .map_or_else(|_| Vec::new(), |g| g.clone());
                if let (Some(gpu), Some(panel)) = (&self.gpu, &mut self.panel) {
                    match panel.render(
                        &gpu.device,
                        &gpu.queue,
                        &self.opts.model,
                        &chars_snapshot,
                        &self.sim,
                        &self.win_state,
                        Lang::from_code(&self.language),
                        self.fps,
                        self.api_url.as_deref(),
                    ) {
                        Ok(out) => ui_output = Some(out),
                        Err(err) => tracing::warn!(error = %err, "control panel render error"),
                    }
                }
                if let Some(out) = ui_output {
                    if out.copy_api_url {
                        self.copy_api_url_to_clipboard();
                    }
                    if out.refresh_characters {
                        self.refresh_characters();
                    }
                    for cmd in out.commands {
                        if self.apply_and_sync(event_loop, cmd) {
                            return;
                        }
                    }
                    self.publish_snapshot();
                }
            }
            other => {
                if let Some(panel) = &mut self.panel {
                    panel.on_window_event(&other);
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.drain_external_commands(event_loop) {
            return;
        }

        if !self.win_state.ignore_mouse_follow
            && self.win_state.global_cursor
            && self.sim.mode == RigMode::Follow
            && !self.win_state.api_pointer_override
            && let Some(av) = &self.avatar
            && let Some(cursor) = platform::global_cursor_in_window(&av.window)
        {
            self.sim.pointer = Some(PointerInput::Screen(cursor));
        }

        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f64();
        self.last_tick = now;

        let viewport = self.avatar.as_ref().map_or(
            [
                f64::from(self.win_state.width),
                f64::from(self.win_state.height),
            ],
            |av| {
                let scale = av.window.scale_factor();
                let phys = av.window.inner_size();
                [
                    (f64::from(phys.width) / scale).max(1.0),
                    (f64::from(phys.height) / scale).max(1.0),
                ]
            },
        );
        self.sim.update(dt, viewport, [0.0; 3]);

        self.fps_frames += 1;
        self.fps_elapsed += dt;
        if self.fps_elapsed >= 0.5 {
            self.fps = (f64::from(self.fps_frames) / self.fps_elapsed) as f32;
            self.fps_frames = 0;
            self.fps_elapsed = 0.0;
        }

        self.publish_snapshot();

        if let Some(dirty_at) = self.config_dirty_since
            && now.duration_since(dirty_at) >= Duration::from_millis(400)
        {
            self.flush_config();
        }

        if let Some(av) = &self.avatar
            && self.win_state.visible
        {
            av.window.request_redraw();
        }
        if let Some(panel) = &self.panel {
            panel.window().request_redraw();
        }

        let pace = if self.win_state.visible || self.panel.is_some() {
            Duration::from_nanos(16_666_667)
        } else {
            Duration::from_millis(100)
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(now + pace));
    }
}

/// Runs the desktop transparent overlay, system tray, and optional Control Panel & REST API.
pub fn run_gui(opts: GuiOptions) -> Result<()> {
    let event_loop = EventLoop::<AppEvent>::with_user_event()
        .build()
        .context("create winit event loop")?;
    let proxy = event_loop.create_proxy();
    let mut app = RavatarApp::new(opts, proxy);
    event_loop
        .run_app(&mut app)
        .context("run winit event loop")?;
    if let Some(err) = app.init_error {
        return Err(err);
    }
    Ok(())
}
