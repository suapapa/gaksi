use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Parser;
use image::RgbaImage;
use ravartar_app::app::{GuiOptions, run_gui};
use ravartar_app::renderer::AvatarRenderer;
use ravartar_core::{
    ApiContext, AppConfig, CharacterModel, HeadlessConfig, default_character_search_roots,
    default_config_path, discover_characters, resolve_character_dir, run_headless,
};
use ravartar_rig::{BackgroundMode, ExpressionId, ParamKey, RigMode, RigSimulation};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "ravartar",
    version,
    about = "Live2D-style desktop avatar built from Nano Banana 3 separated layers"
)]
struct Cli {
    /// Character slug or directory containing model.json
    #[arg(long)]
    character: Option<PathBuf>,

    /// List discovered character slugs and paths and exit
    #[arg(long)]
    list_characters: bool,

    /// REST API bind address
    #[arg(long)]
    api_bind: Option<SocketAddr>,

    /// Disable the local REST API server
    #[arg(long)]
    no_api: bool,

    /// gRPC API bind address
    #[arg(long)]
    grpc_bind: Option<SocketAddr>,

    /// Disable the local gRPC API server
    #[arg(long)]
    no_grpc: bool,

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

    /// Optional JSON object of manual rig parameter overrides for --render-snapshot (e.g. '{"ax":1,"ay":0}')
    #[arg(long, value_name = "JSON")]
    snapshot_params: Option<String>,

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

    let search_roots = default_character_search_roots(None);
    if cli.list_characters {
        for entry in discover_characters(&search_roots) {
            println!("{}\t{}", entry.slug, entry.dir.display());
        }
        return Ok(());
    }

    let config_path = default_config_path();
    let mut config = match &config_path {
        Some(path) => AppConfig::load_from(path).unwrap_or_else(|err| {
            tracing::warn!(error = %err, path = %path.display(), "using default config");
            AppConfig::default()
        }),
        None => AppConfig::default(),
    };

    if let Some(dir) = cli.character {
        let target = dir.to_string_lossy();
        config.character_dir = resolve_character_dir(&target, &search_roots)
            .with_context(|| format!("resolve character `{}`", dir.display()))?;
    } else {
        let configured = config.character_dir.to_string_lossy().into_owned();
        match resolve_character_dir(&configured, &search_roots) {
            Ok(resolved) => config.character_dir = resolved,
            Err(err) => {
                let discovered = discover_characters(&search_roots);
                let configured_slug = Path::new(&configured).file_name().and_then(|s| s.to_str());
                let fallback = configured_slug
                    .and_then(|slug| discovered.iter().find(|c| c.slug == slug))
                    .or_else(|| discovered.iter().find(|c| c.slug == "rs-homin-bob"))
                    .or_else(|| discovered.first());
                if let Some(entry) = fallback {
                    if configured_slug != Some(entry.slug.as_str()) {
                        tracing::warn!(
                            error = %err,
                            configured = %configured,
                            fallback = %entry.dir.display(),
                            "configured character not found; falling back to discovered character"
                        );
                    }
                    config.character_dir = entry.dir.clone();
                }
            }
        }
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
        let settle_secs = if let Some(raw_params) = cli.snapshot_params.as_deref() {
            let overrides = parse_snapshot_params(raw_params)?;
            sim.auto.breath = false;
            sim.mode = RigMode::Manual;
            expr.apply_to(&mut sim.params);
            for (key, val) in overrides {
                sim.manual.insert(key, val);
                sim.params.set(key, val);
            }
            1.2
        } else {
            1.0
        };
        sim.settle(
            settle_secs,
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

    let api_disabled = cli.no_api || (!config.api.enabled && cli.api_bind.is_none());
    let grpc_bind = if cli.no_grpc || (!config.api.grpc_enabled && cli.grpc_bind.is_none()) {
        None
    } else if let Some(addr) = cli.grpc_bind {
        Some(addr)
    } else if api_disabled {
        None
    } else {
        let parsed: SocketAddr = config.api.grpc_bind_addr.parse().with_context(|| {
            format!(
                "invalid configured api.grpc_bind_addr `{}`",
                config.api.grpc_bind_addr
            )
        })?;
        Some(parsed)
    };

    let auth_token = ApiContext::resolve_token(config.api.api_token.as_deref());
    let version = env!("CARGO_PKG_VERSION").to_owned();

    if cli.headless {
        if bind_addr.is_none() && grpc_bind.is_none() {
            bail!("--headless requires the REST API or gRPC API to be enabled");
        }
        let headless_opts = HeadlessConfig {
            bind_addr,
            grpc_bind_addr: grpc_bind,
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
        grpc_bind,
        api_cors: config.api.cors_enabled,
        api_token: auth_token,
        open_control_panel: cli.control_panel,
        version,
    })
}

fn parse_snapshot_params(raw: &str) -> Result<Vec<(ParamKey, f64)>> {
    let map: BTreeMap<String, f64> =
        serde_json::from_str(raw).context("invalid JSON for --snapshot-params")?;
    let mut parsed = Vec::with_capacity(map.len());
    for (name, value) in map {
        let Some(key) = ParamKey::parse(&name) else {
            bail!("unknown snapshot parameter `{name}`");
        };
        if !value.is_finite() {
            bail!("non-finite snapshot parameter `{name}`");
        }
        let (lo, hi) = key.range();
        if !(lo..=hi).contains(&value) {
            bail!("snapshot parameter `{name}` value {value} out of range [{lo}, {hi}]");
        }
        parsed.push((key, value));
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_snapshot_params_accepts_empty_and_valid_values() {
        let empty = parse_snapshot_params("{}").expect("empty object parses");
        assert!(empty.is_empty());

        let valid = parse_snapshot_params(r#"{"ax": 0.5, "az": -12, "eyeL": 0.0, "mOpen": 0.8}"#)
            .expect("valid params parse");
        assert_eq!(
            valid,
            vec![
                (ParamKey::Ax, 0.5),
                (ParamKey::Az, -12.0),
                (ParamKey::EyeL, 0.0),
                (ParamKey::MOpen, 0.8),
            ]
        );
    }

    #[test]
    fn parse_snapshot_params_rejects_unknown_out_of_range_and_invalid_json() {
        assert!(parse_snapshot_params(r#"{"bogus": 0.5}"#).is_err());
        assert!(parse_snapshot_params(r#"{"ax": 1.5}"#).is_err());
        assert!(parse_snapshot_params(r#"{"eyeL": 1.3}"#).is_err());
        assert!(parse_snapshot_params(r#"{"az": -20.0}"#).is_err());
        assert!(parse_snapshot_params("not json").is_err());
    }
}
