use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::Parser;
use image::RgbaImage;
use ravartar_app::app::{GuiOptions, run_gui};
use ravartar_app::renderer::AvatarRenderer;
use ravartar_core::{
    ApiContext, AppConfig, CharacterModel, HeadlessConfig, default_config_path, run_headless,
};
use ravartar_rig::{BackgroundMode, ExpressionId, RigSimulation};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "ravartar",
    version,
    about = "Live2D-style desktop avatar built from Nano Banana 3 separated layers"
)]
struct Cli {
    /// Character directory containing model.json
    #[arg(long)]
    character: Option<PathBuf>,

    /// REST API bind address
    #[arg(long)]
    api_bind: Option<SocketAddr>,

    /// Disable the local REST API server
    #[arg(long)]
    no_api: bool,

    /// Enable permissive CORS headers on the REST API
    #[arg(long)]
    api_cors: bool,

    /// Run rig simulation + REST API without opening GUI or system tray
    #[arg(long)]
    headless: bool,

    /// Open the native egui control panel window immediately on startup
    #[arg(long)]
    control_panel: bool,

    /// Start in transparent character-only overlay mode
    #[arg(long, conflicts_with = "opaque")]
    transparent: bool,

    /// Start with opaque window and dark background
    #[arg(long, conflicts_with = "transparent")]
    opaque: bool,

    /// Render a single offscreen PNG snapshot to PATH and exit
    #[arg(long, value_name = "PATH")]
    render_snapshot: Option<PathBuf>,

    /// Expression preset for --render-snapshot (default: normal)
    #[arg(long, default_value = "normal")]
    snapshot_expr: String,

    /// Background mode for --render-snapshot (transparent, dark, studio, green)
    #[arg(long, default_value = "transparent")]
    snapshot_bg: String,

    /// Enable wireframe overlay in --render-snapshot
    #[arg(long)]
    snapshot_wire: bool,

    /// Enable exploded layer breakdown in --render-snapshot
    #[arg(long)]
    snapshot_layers: bool,

    /// Output PNG width for --render-snapshot
    #[arg(long, default_value_t = 520)]
    snapshot_width: u32,

    /// Output PNG height for --render-snapshot
    #[arg(long, default_value_t = 680)]
    snapshot_height: u32,
}

fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();

    let cli = Cli::parse();

    let config_path = default_config_path();
    let mut config = match &config_path {
        Some(path) => AppConfig::load_from(path).unwrap_or_else(|err| {
            tracing::warn!(error = %err, path = %path.display(), "using default config");
            AppConfig::default()
        }),
        None => AppConfig::default(),
    };

    if let Some(dir) = cli.character {
        config.character_dir = dir;
    }
    if cli.transparent {
        config.window.transparent_overlay = true;
        config.window.bg = BackgroundMode::Transparent;
    } else if cli.opaque {
        config.window.transparent_overlay = false;
        config.window.bg = BackgroundMode::Dark;
    }
    if cli.api_cors {
        config.api.cors_enabled = true;
    }

    let model = CharacterModel::load(&config.character_dir)
        .with_context(|| format!("load character from {}", config.character_dir.display()))?;

    if let Some(out_path) = cli.render_snapshot {
        let expr = ExpressionId::parse(&cli.snapshot_expr)
            .with_context(|| format!("unknown snapshot expression: {}", cli.snapshot_expr))?;
        let bg = BackgroundMode::parse(&cli.snapshot_bg)
            .with_context(|| format!("unknown snapshot background: {}", cli.snapshot_bg))?;

        let mut sim = RigSimulation::from_model(&model.spec);
        sim.auto.blink = false;
        sim.bg = bg;
        sim.wire = cli.snapshot_wire;
        sim.explode_target = if cli.snapshot_layers { 1.0 } else { 0.0 };
        sim.set_expression(expr);
        sim.settle(
            1.0,
            [
                f64::from(cli.snapshot_width),
                f64::from(cli.snapshot_height),
            ],
            [0.0; 3],
        );

        let rgba = AvatarRenderer::render_offscreen_rgba8(
            &model,
            &mut sim,
            cli.snapshot_width,
            cli.snapshot_height,
        )?;
        let img = RgbaImage::from_raw(cli.snapshot_width, cli.snapshot_height, rgba)
            .context("invalid snapshot RGBA dimensions")?;
        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        img.save(&out_path)
            .with_context(|| format!("save snapshot PNG to {}", out_path.display()))?;
        return Ok(());
    }

    let bind_addr = if cli.no_api || (!config.api.enabled && cli.api_bind.is_none()) {
        None
    } else if let Some(addr) = cli.api_bind {
        Some(addr)
    } else {
        let parsed: SocketAddr = config.api.bind_addr.parse().with_context(|| {
            format!(
                "invalid configured api.bind_addr `{}`",
                config.api.bind_addr
            )
        })?;
        Some(parsed)
    };

    let auth_token = ApiContext::resolve_token(config.api.api_token.as_deref());
    let version = env!("CARGO_PKG_VERSION").to_owned();

    if cli.headless {
        if bind_addr.is_none() {
            bail!("--headless requires the REST API to be enabled (omit --no-api)");
        }
        let headless_opts = HeadlessConfig {
            bind_addr,
            cors_enabled: config.api.cors_enabled,
            auth_token,
            version,
        };
        run_headless(&model, &config, &headless_opts).context("headless simulation failed")?;
        return Ok(());
    }

    run_gui(GuiOptions {
        model,
        config: config.clone(),
        config_path,
        api_bind: bind_addr,
        api_cors: config.api.cors_enabled,
        api_token: auth_token,
        open_control_panel: cli.control_panel,
        version,
    })
}
