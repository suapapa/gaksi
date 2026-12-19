use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use crossbeam_channel::{Receiver, Sender};
use ravatar_core::{
    ApiConfig, ApiContext, ApiServer, AppConfig, CharacterEntry, CharacterModel, CommandEnvelope,
    CoreError, GrpcServer, ModelSummary, RigCommand, RigSnapshot, WakeNotifier, WindowDragMode,
    WindowPatch, WindowState, apply_command, build_snapshot, default_character_search_roots,
    default_user_characters_dir, discover_characters_with_active, init_sim_from_config,
    reset_sim_for_new_model, resolve_character_dir,
};
use ravatar_rig::{MotionId, PointerInput, RigMode, RigSimulation};
use tray_icon::TrayIconEvent;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Window, WindowAttributes, WindowId};

use crate::AppEvent;
use crate::hit::{character_contains_point, overlay_cursor};
use crate::i18n::Lang;
use crate::platform;
use crate::renderer::AvatarRenderer;
use crate::tray::{RavatarTray, TrayAction};
use crate::ui::{
    ControlPanelHost, PanelFullState, PanelLiveTick, PanelTab, PanelToHost, ServerNotice,
};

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
    pub startup_server_error: Option<String>,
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
    window_dragging: bool,
    last_left_click: Option<Instant>,
    pan_anchor: Option<(f64, f64, f64, f64)>,
    last_cursor: Option<CursorIcon>,
    drag_cursor_locked: bool,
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
    grpc_addr: Option<String>,
    active_api_config: ApiConfig,
    env_token_override: bool,
    user_characters_dir: Option<PathBuf>,
    server_notice: Option<ServerNotice>,
    character_error: Option<String>,
    gpu: Option<GpuContext>,
    avatar: Option<AvatarSurface>,
    panel: Option<ControlPanelHost>,
    last_panel_tick: Instant,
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
        let sim = init_sim_from_config(&opts.model.spec, &opts.model.slug, &opts.config);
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

        let active_api_config = ApiConfig {
            enabled: opts.api_bind.is_some(),
            bind_addr: opts
                .api_bind
                .map_or_else(|| opts.config.api.bind_addr.clone(), |a| a.to_string()),
            cors_enabled: opts.api_cors,
            api_token: opts.config.api.api_token.clone(),
            grpc_enabled: opts.grpc_bind.is_some(),
            grpc_bind_addr: opts
                .grpc_bind
                .map_or_else(|| opts.config.api.grpc_bind_addr.clone(), |a| a.to_string()),
        };
        let env_token_override =
            std::env::var("RAVATAR_API_TOKEN").is_ok_and(|val| !val.is_empty());
        let user_characters_dir = default_user_characters_dir();
        let server_notice = opts.startup_server_error.clone().map(ServerNotice::Error);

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
            grpc_addr: None,
            active_api_config,
            env_token_override,
            user_characters_dir,
            server_notice,
            character_error: None,
            gpu: None,
            avatar: None,
            panel: None,
            last_panel_tick: Instant::now(),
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
            .find(|f| !f.has_srgb_suffix())
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);
        // Metal advertises PreMultiplied for transparent CAMetalLayer surfaces
        // (wgpu 31+); prefer that over PostMultiplied when both are listed.
        let alpha_mode = if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
        {
            wgpu::CompositeAlphaMode::PostMultiplied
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

        self.gpu = Some(GpuContext { device, queue });
        self.avatar = Some(AvatarSurface {
            window,
            surface,
            config: surf_cfg,
            renderer,
        });

        let mut startup_errors = Vec::new();
        if let Some(prev) = self.opts.startup_server_error.take() {
            startup_errors.push(prev);
        }

        if let Some(bind_addr) = self.opts.api_bind {
            match ApiServer::start(bind_addr, self.make_api_context()) {
                Ok(server) => {
                    let url = format!("http://{}", server.local_addr);
                    tracing::info!(%url, "REST API listening");
                    self.api_url = Some(url);
                    self.api_server = Some(server);
                }
                Err(err) => {
                    tracing::error!(error = %err, %bind_addr, "failed to start local REST API server");
                    startup_errors.push(format!("REST API ({bind_addr}): {err}"));
                }
            }
        }

        if let Some(bind_addr) = self.opts.grpc_bind {
            match GrpcServer::start(bind_addr, self.make_api_context()) {
                Ok(server) => {
                    let addr = server.local_addr.to_string();
                    tracing::info!(addr = %addr, "gRPC API listening");
                    self.grpc_addr = Some(addr);
                    self.grpc_server = Some(server);
                }
                Err(err) => {
                    tracing::error!(error = %err, %bind_addr, "failed to start local gRPC API server");
                    startup_errors.push(format!("gRPC API ({bind_addr}): {err}"));
                }
            }
        }

        if !startup_errors.is_empty() {
            self.server_notice = Some(ServerNotice::Error(startup_errors.join("\n")));
        }

        let lang = Lang::from_code(&self.language);
        let snap = build_snapshot(
            &self.opts.model.slug,
            &self.language,
            &self.sim,
            &self.win_state,
            self.fps,
        );
        let characters = self
            .characters
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        match RavatarTray::new(
            self.proxy.clone(),
            self.opts.model.tray_icon_rgba.clone(),
            &self.opts.model.slug,
            self.opts.model.spec.meta.name.clone(),
            &characters,
            self.api_url.as_deref(),
            self.grpc_addr.as_deref(),
            &snap,
            lang,
        ) {
            Ok(tray) => self.tray = Some(tray),
            Err(err) => tracing::warn!(error = %err, "failed to create system tray icon"),
        }

        if self.win_state.control_panel_open {
            self.open_control_panel(Some(PanelTab::Settings));
        }

        Ok(())
    }

    fn make_api_context(&self) -> ApiContext {
        ApiContext {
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
        }
    }

    fn build_panel_full_state(&self) -> PanelFullState {
        let snap = build_snapshot(
            &self.opts.model.slug,
            &self.language,
            &self.sim,
            &self.win_state,
            self.fps,
        );
        let characters = self
            .characters
            .read()
            .map_or_else(|_| Vec::new(), |g| g.clone());
        PanelFullState {
            model_slug: self.opts.model.slug.clone(),
            model_dir: self.opts.model.dir.clone(),
            model_meta: self.opts.model.spec.meta.clone(),
            has_open: self.sim.metrics.has_open,
            characters,
            language: self.language.clone(),
            snapshot: snap,
            blink_f: self.sim.blink_f,
            api_url: self.api_url.clone(),
            grpc_addr: self.grpc_addr.clone(),
            active_api: self.active_api_config.clone(),
            env_token_override: self.env_token_override,
            config_path: self.opts.config_path.clone(),
            user_characters_dir: self.user_characters_dir.clone(),
            version: self.opts.version.clone(),
            notice: self.server_notice.clone(),
            character_error: self.character_error.clone(),
        }
    }

    fn build_panel_live_tick(&self, snap: &RigSnapshot) -> PanelLiveTick {
        PanelLiveTick {
            fps: snap.fps,
            expr: snap.expr,
            react_expr: snap.react_expr,
            active_motion: snap.active_motion,
            talking: snap.talking,
            params: snap.params,
            blink_f: self.sim.blink_f,
            pins: snap.pins.clone(),
            settings: snap.settings,
            auto: snap.auto,
            mode: snap.mode,
            wire: snap.wire,
            layers: snap.layers,
            explode: snap.explode,
            bg: snap.bg,
            window: snap.window.clone(),
        }
    }

    fn push_panel_full_state(&self) {
        if let Some(panel) = &self.panel {
            panel.send_full_state(self.build_panel_full_state());
        }
    }

    fn close_control_panel(&mut self) {
        self.win_state.control_panel_open = false;
        if let Some(mut panel) = self.panel.take() {
            panel.shutdown();
        }
    }

    fn open_control_panel(&mut self, switch_to_tab: Option<PanelTab>) {
        if let Some(panel) = &self.panel {
            panel.focus(switch_to_tab);
            self.win_state.control_panel_open = true;
            return;
        }
        self.win_state.control_panel_open = true;
        let initial_state = self.build_panel_full_state();
        match ControlPanelHost::spawn(
            self.proxy.clone(),
            switch_to_tab.unwrap_or(PanelTab::Settings),
            initial_state,
        ) {
            Ok(panel) => {
                self.panel = Some(panel);
                self.last_panel_tick = Instant::now();
            }
            Err(err) => {
                self.win_state.control_panel_open = false;
                tracing::error!(error = %err, "failed to launch GPUI control panel subprocess");
            }
        }
    }

    fn copy_to_clipboard(&self, text: &str) {
        match arboard::Clipboard::new() {
            Ok(mut cb) => {
                if let Err(err) = cb.set_text(text.to_owned()) {
                    tracing::warn!(error = %err, "failed to copy text to clipboard");
                }
            }
            Err(err) => tracing::warn!(error = %err, "clipboard unavailable"),
        }
    }

    fn apply_api_config(&mut self, next: ApiConfig) {
        let rest_addr = if next.enabled {
            match next.bind_addr.parse::<SocketAddr>() {
                Ok(addr) => Some(addr),
                Err(err) => {
                    self.server_notice = Some(ServerNotice::Error(format!(
                        "Invalid REST bind address `{}`: {err}",
                        next.bind_addr
                    )));
                    return;
                }
            }
        } else {
            None
        };

        let grpc_addr = if next.grpc_enabled {
            match next.grpc_bind_addr.parse::<SocketAddr>() {
                Ok(addr) => Some(addr),
                Err(err) => {
                    self.server_notice = Some(ServerNotice::Error(format!(
                        "Invalid gRPC bind address `{}`: {err}",
                        next.grpc_bind_addr
                    )));
                    return;
                }
            }
        } else {
            None
        };

        if let (Some(r), Some(g)) = (rest_addr, grpc_addr)
            && r == g
            && r.port() != 0
        {
            self.server_notice = Some(ServerNotice::Error(format!(
                "REST and gRPC cannot share the same bind address `{r}`"
            )));
            return;
        }

        if let Some(server) = self.api_server.take() {
            server.shutdown();
        }
        if let Some(server) = self.grpc_server.take() {
            server.shutdown();
        }
        self.api_url = None;
        self.grpc_addr = None;

        self.opts.api_bind = rest_addr;
        self.opts.grpc_bind = grpc_addr;
        self.opts.api_cors = next.cors_enabled;
        self.opts.api_token = ApiContext::resolve_token(next.api_token.as_deref());
        self.active_api_config = next.clone();
        self.opts.config.api = next;

        let mut errors = Vec::new();
        if let Some(addr) = rest_addr {
            match ApiServer::start(addr, self.make_api_context()) {
                Ok(server) => {
                    let url = format!("http://{}", server.local_addr);
                    tracing::info!(%url, "REST API listening");
                    self.api_url = Some(url);
                    self.api_server = Some(server);
                }
                Err(err) => {
                    tracing::error!(error = %err, %addr, "failed to start local REST API server");
                    errors.push(format!("REST API ({addr}): {err}"));
                }
            }
        }

        if let Some(addr) = grpc_addr {
            match GrpcServer::start(addr, self.make_api_context()) {
                Ok(server) => {
                    let bound = server.local_addr.to_string();
                    tracing::info!(addr = %bound, "gRPC API listening");
                    self.grpc_addr = Some(bound);
                    self.grpc_server = Some(server);
                }
                Err(err) => {
                    tracing::error!(error = %err, %addr, "failed to start local gRPC API server");
                    errors.push(format!("gRPC API ({addr}): {err}"));
                }
            }
        }

        if let Some(tray) = &mut self.tray {
            tray.sync_server_status(
                self.api_url.as_deref(),
                self.grpc_addr.as_deref(),
                Lang::from_code(&self.language),
            );
        }
        self.flush_config();
        self.server_notice = Some(if errors.is_empty() {
            ServerNotice::Saved
        } else {
            ServerNotice::Error(errors.join("\n"))
        });
        self.push_panel_full_state();
    }

    fn open_user_characters_dir(&self) {
        let Some(dir) = &self.user_characters_dir else {
            return;
        };
        if let Err(err) = std::fs::create_dir_all(dir) {
            tracing::warn!(error = %err, path = %dir.display(), "failed to create user characters dir");
            return;
        }
        #[cfg(target_os = "macos")]
        if let Err(err) = std::process::Command::new("open").arg(dir).spawn() {
            tracing::warn!(error = %err, path = %dir.display(), "failed to open user characters dir");
        }
    }

    fn reveal_config_file(&self) {
        let Some(path) = &self.opts.config_path else {
            return;
        };
        #[cfg(target_os = "macos")]
        {
            if path.exists() {
                if let Err(err) = std::process::Command::new("open")
                    .arg("-R")
                    .arg(path)
                    .spawn()
                {
                    tracing::warn!(error = %err, path = %path.display(), "failed to reveal config.json");
                }
            } else if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
                if let Err(err) = std::process::Command::new("open").arg(parent).spawn() {
                    tracing::warn!(error = %err, path = %parent.display(), "failed to open config dir");
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = path;
    }

    fn refresh_characters(&mut self) {
        self.search_roots = default_character_search_roots(Some(&self.opts.model.dir));
        let list = discover_characters_with_active(&self.search_roots, Some(&self.opts.model));
        if let Ok(mut guard) = self.characters.write() {
            *guard = list.clone();
        }
        let lang = Lang::from_code(&self.language);
        if let Some(tray) = &mut self.tray {
            tray.sync_characters(&list, &self.opts.model.slug, lang);
        }
        self.push_panel_full_state();
    }

    fn switch_character(&mut self, target: &str) -> std::result::Result<(), CoreError> {
        let dir = resolve_character_dir(target, &self.search_roots)?;
        let new_model = CharacterModel::load(&dir).map_err(|err| CoreError::BadRequest {
            code: "invalid_character_package",
            message: err.to_string(),
        })?;

        self.opts
            .config
            .rig
            .capture_part_visibility(&self.sim, &self.opts.model.slug);
        let mut next_sim = reset_sim_for_new_model(&self.sim, &new_model.spec);
        self.opts
            .config
            .rig
            .apply_part_visibility(&mut next_sim, &new_model.slug);
        self.sim = next_sim;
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
        if let Some(tray) = &mut self.tray {
            tray.sync_characters(&list, &self.opts.model.slug, lang);
            tray.update_character(
                self.opts.model.tray_icon_rgba.clone(),
                &self.opts.model.slug,
                self.opts.model.spec.meta.name.clone(),
                lang,
            );
        }

        self.character_error = None;
        self.config_dirty_since = Some(Instant::now());
        self.push_panel_full_state();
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
                    self.sync_window_properties(prev_x, prev_y);
                }
                if outcome.quit {
                    self.close_control_panel();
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

    fn sync_window_properties(&mut self, prev_x: i32, prev_y: i32) {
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
        self.sync_avatar_cursor();

        if self.win_state.control_panel_open {
            self.open_control_panel(None);
        } else {
            self.close_control_panel();
        }
    }

    fn drain_external_commands(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let mut replies = Vec::new();
        let mut window_changed = false;
        let mut needs_panel_sync = false;
        let mut quit = false;
        let prev_x = self.win_state.x;
        let prev_y = self.win_state.y;

        while let Ok(env) = self.cmd_rx.try_recv() {
            let discrete = !matches!(
                &env.cmd,
                RigCommand::SetPointer(_)
                    | RigCommand::SetLiveTalk { .. }
                    | RigCommand::PatchParams { .. }
                    | RigCommand::PatchSettings { .. }
            );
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
                    if discrete || outcome.window_changed {
                        needs_panel_sync = true;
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
            self.sync_window_properties(prev_x, prev_y);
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
            self.close_control_panel();
            self.flush_config();
            event_loop.exit();
            return true;
        }
        if needs_panel_sync {
            self.push_panel_full_state();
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
        if let Some(av) = &self.avatar
            && let Ok(pos) = av.window.outer_position()
        {
            let scale = av.window.scale_factor();
            self.win_state.x = (f64::from(pos.x) / scale).round() as i32;
            self.win_state.y = (f64::from(pos.y) / scale).round() as i32;
        }
        self.win_state.zoom = self.sim.zoom;
        self.win_state.pan_x = self.sim.pan_x;
        self.win_state.pan_y = self.sim.pan_y;

        let mut updated = self.opts.config.clone();
        updated.language = self.language.clone();
        updated.window = self.win_state.to_config(self.sim.bg);
        updated
            .rig
            .capture_from_sim(&self.sim, &self.opts.model.slug);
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
                    self.sync_avatar_cursor();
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
                    self.config_dirty_since = Some(Instant::now());
                    self.lock_drag_cursor();
                    self.sync_avatar_cursor();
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
                        self.interaction.window_dragging = true;
                        self.interaction.left_press_pos = None;
                        self.begin_window_drag();
                        return;
                    }
                    self.interaction.left_drag_started = true;
                    self.interaction.pan_anchor = Some((lx, ly, self.sim.pan_x, self.sim.pan_y));
                    self.lock_drag_cursor();
                    self.sync_avatar_cursor();
                    return;
                }

                if !self.win_state.ignore_mouse_follow && !self.win_state.api_pointer_override {
                    self.sim.pointer = Some(PointerInput::Screen([lx, ly]));
                }
                self.sync_avatar_cursor();
            }
            WindowEvent::CursorLeft { .. } => {
                if self.avatar_dragging() {
                    // Window drags can emit CursorLeft while the button is still held.
                    self.sync_avatar_cursor();
                    return;
                }
                self.interaction.cursor_logical = None;
                self.interaction.left_press_pos = None;
                if !self.win_state.global_cursor && !self.win_state.api_pointer_override {
                    self.sim.pointer = None;
                }
                self.sync_avatar_cursor();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.win_state.click_through {
                    self.sync_avatar_cursor();
                    return;
                }
                match (button, state) {
                    (MouseButton::Right, ElementState::Pressed) => {
                        if let Some([lx, ly]) = self.interaction.cursor_logical {
                            self.interaction.pan_anchor =
                                Some((lx, ly, self.sim.pan_x, self.sim.pan_y));
                            self.lock_drag_cursor();
                        }
                    }
                    (MouseButton::Right, ElementState::Released) => {
                        if self.interaction.pan_anchor.take().is_some() {
                            self.config_dirty_since = Some(Instant::now());
                        }
                        self.unlock_drag_cursor();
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
                            self.interaction.window_dragging = false;
                            let _ = self.apply_and_sync(
                                event_loop,
                                RigCommand::Reset {
                                    view: true,
                                    params: false,
                                },
                            );
                            self.sync_avatar_cursor();
                            return;
                        }
                        if self.interaction.modifiers.alt_key() {
                            self.interaction.window_dragging = true;
                            self.interaction.left_drag_started = true;
                            self.begin_window_drag();
                            return;
                        }
                        self.interaction.left_press_pos = self.interaction.cursor_logical;
                        self.interaction.left_drag_started = false;
                        self.interaction.window_dragging = false;
                    }
                    (MouseButton::Left, ElementState::Released) => {
                        if !self.interaction.left_drag_started
                            && self.interaction.left_press_pos.is_some()
                        {
                            let _ = self.apply_and_sync(event_loop, RigCommand::ClickHop);
                        }
                        self.interaction.left_press_pos = None;
                        self.interaction.left_drag_started = false;
                        self.interaction.window_dragging = false;
                        if self.interaction.pan_anchor.take().is_some() {
                            self.config_dirty_since = Some(Instant::now());
                        }
                        self.unlock_drag_cursor();
                    }
                    _ => {}
                }
                self.sync_avatar_cursor();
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
                self.config_dirty_since = Some(Instant::now());
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if !self.win_state.ignore_keyboard {
                    self.handle_shortcut(event_loop, &event.logical_key);
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_avatar();
                self.sync_avatar_cursor();
            }
            _ => {}
        }
    }

    fn avatar_viewport_logical(&self) -> [f64; 2] {
        self.avatar.as_ref().map_or(
            [
                f64::from(self.win_state.width),
                f64::from(self.win_state.height),
            ],
            |av| {
                let scale = av.window.scale_factor();
                [
                    (f64::from(av.config.width) / scale).max(1.0),
                    (f64::from(av.config.height) / scale).max(1.0),
                ]
            },
        )
    }

    fn avatar_dragging(&self) -> bool {
        self.interaction.window_dragging || self.interaction.pan_anchor.is_some()
    }

    fn lock_drag_cursor(&mut self) {
        if self.win_state.click_through || self.interaction.drag_cursor_locked {
            return;
        }
        if let Some(av) = &self.avatar {
            platform::begin_drag_cursor(&av.window);
            self.interaction.drag_cursor_locked = true;
            self.interaction.last_cursor = Some(CursorIcon::Grabbing);
        }
    }

    fn unlock_drag_cursor(&mut self) {
        if !self.interaction.drag_cursor_locked {
            return;
        }
        if let Some(av) = &self.avatar {
            platform::end_drag_cursor(&av.window);
        }
        self.interaction.drag_cursor_locked = false;
        self.interaction.last_cursor = None;
    }

    fn begin_window_drag(&mut self) {
        self.lock_drag_cursor();
        self.sync_avatar_cursor();
        if let Some(av) = &self.avatar {
            let _ = av.window.drag_window();
        }
        // `drag_window` is modal on macOS and returns after mouse-up.
        self.interaction.window_dragging = false;
        self.interaction.left_drag_started = false;
        self.unlock_drag_cursor();
        self.sync_avatar_cursor();
    }

    fn sync_avatar_cursor(&mut self) {
        let dragging = self.avatar_dragging();
        if dragging && !self.win_state.click_through {
            self.lock_drag_cursor();
            if let Some(av) = &self.avatar {
                platform::keep_drag_cursor(&av.window);
            }
            self.interaction.last_cursor = Some(CursorIcon::Grabbing);
            return;
        }
        if self.interaction.drag_cursor_locked {
            self.unlock_drag_cursor();
        }
        let viewport = self.avatar_viewport_logical();
        let over_character = if self.win_state.click_through {
            false
        } else if let Some(logical) = self.interaction.cursor_logical {
            self.sim.deform_all_visible();
            character_contains_point(
                &self.sim,
                &self.opts.model.parts,
                logical,
                viewport,
                [0.0; 3],
            )
        } else {
            false
        };
        let icon = overlay_cursor(self.win_state.click_through, dragging, over_character);
        if self.interaction.last_cursor == Some(icon) {
            return;
        }
        if let Some(av) = &self.avatar {
            av.window.set_cursor(icon);
            self.interaction.last_cursor = Some(icon);
        }
    }

    fn handle_shortcut(&mut self, event_loop: &ActiveEventLoop, key: &Key) {
        let cmd_down = if cfg!(target_os = "macos") {
            self.interaction.modifiers.super_key()
        } else {
            self.interaction.modifiers.control_key()
        };
        let shift_down = self.interaction.modifiers.shift_key();
        let any_mod = self.interaction.modifiers.super_key()
            || self.interaction.modifiers.control_key()
            || self.interaction.modifiers.alt_key();
        match key {
            Key::Character(c) if cmd_down && c.as_str() == "," => {
                self.open_control_panel(None);
            }
            Key::Character(c) if cmd_down && c.as_str() == "1" => {
                self.open_control_panel(Some(PanelTab::Controls));
            }
            Key::Character(c) if cmd_down && c.as_str() == "2" => {
                self.open_control_panel(Some(PanelTab::Settings));
            }
            Key::Character(c) if cmd_down && c.eq_ignore_ascii_case("q") => {
                let _ = self.apply_and_sync(event_loop, RigCommand::Quit);
            }
            Key::Character(c) if cmd_down && shift_down && c.eq_ignore_ascii_case("t") => {
                let _ = self.apply_and_sync(
                    event_loop,
                    RigCommand::PatchWindow(WindowPatch {
                        click_through: Some(!self.win_state.click_through),
                        ..Default::default()
                    }),
                );
            }
            Key::Character(c) if !any_mod && c.eq_ignore_ascii_case("w") => {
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
            Key::Character(c) if !any_mod && c.eq_ignore_ascii_case("e") => {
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
            Key::Named(NamedKey::Space) if !any_mod => {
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
                label: Some("ravatar-avatar-encoder"),
            });
        let scale = av.window.scale_factor();
        let viewport_logical = [
            (f64::from(av.config.width) / scale).max(1.0),
            (f64::from(av.config.height) / scale).max(1.0),
        ];
        av.renderer.render_to_view(
            &gpu.queue,
            &mut encoder,
            &view,
            viewport_logical,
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
                            if self.apply_and_sync(event_loop, cmd) {
                                return;
                            }
                            self.push_panel_full_state();
                        }
                        TrayAction::OpenPanel => {
                            self.open_control_panel(None);
                        }
                    }
                    self.publish_snapshot();
                }
            }
            AppEvent::Tray(TrayIconEvent::DoubleClick { .. }) => {
                self.open_control_panel(None);
            }
            AppEvent::Tray(_) => {}
            AppEvent::PanelMessage(msg) => match msg {
                PanelToHost::Command(cmd) => {
                    let is_continuous = matches!(
                        &cmd,
                        RigCommand::PatchParams { .. } | RigCommand::PatchSettings { .. }
                    );
                    if self.apply_and_sync(event_loop, cmd) {
                        return;
                    }
                    if !is_continuous {
                        self.push_panel_full_state();
                    }
                    self.publish_snapshot();
                }
                PanelToHost::CopyText(text) => {
                    self.copy_to_clipboard(&text);
                }
                PanelToHost::RefreshCharacters => {
                    self.refresh_characters();
                }
                PanelToHost::LoadCharacterPath(target) => {
                    match self.switch_character(&target) {
                        Ok(()) => self.flush_config(),
                        Err(err) => {
                            self.character_error = Some(err.to_string());
                            self.push_panel_full_state();
                        }
                    }
                    self.publish_snapshot();
                }
                PanelToHost::ApplyApiConfig(next_api) => {
                    self.apply_api_config(next_api);
                    self.push_panel_full_state();
                }
                PanelToHost::OpenCharactersDir => {
                    self.open_user_characters_dir();
                }
                PanelToHost::RevealConfigFile => {
                    self.reveal_config_file();
                }
                PanelToHost::Closed => {
                    self.close_control_panel();
                    self.publish_snapshot();
                }
            },
            AppEvent::PanelDisconnected => {
                self.close_control_panel();
                self.publish_snapshot();
            }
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

        if let Some(panel) = &self.panel
            && now.duration_since(self.last_panel_tick) >= Duration::from_millis(33)
            && let Ok(guard) = self.snapshot.read()
        {
            panel.send_live_tick(self.build_panel_live_tick(&guard));
            self.last_panel_tick = now;
        }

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

        let pace = if self.win_state.visible {
            Duration::from_nanos(16_666_667)
        } else if self.panel.is_some() {
            Duration::from_millis(33)
        } else {
            Duration::from_millis(100)
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(now + pace));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.close_control_panel();
        self.flush_config();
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
