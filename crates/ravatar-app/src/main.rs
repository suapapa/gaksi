use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Parser;
use image::RgbaImage;
use ravatar_app::app::{GuiOptions, run_gui};
use ravatar_app::ui::{PanelTab, run_gpui_panel};
use ravatar_core::{
    ApiConfig, ApiContext, AppConfig, CharacterModel, HeadlessConfig,
    default_character_search_roots, default_config_path, discover_characters,
    resolve_character_dir, run_headless,
};
use ravatar_model::{LoadedAvatar, load_avatar_from_path};
use ravatar_render::{AvatarRenderer, Vrm3DRenderer};
use ravatar_rig::{BackgroundMode, ExpressionId, ParamKey, RigMode, RigSimulation};
use ravatar_vrm::{
    CameraFraming, VrmExpressionId, VrmMode, VrmParamKey, VrmSimulation, VrmVisemes,
};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "ravatar",
    version = env!("RAVATAR_GIT_VERSION"),
    about = "Live2D-style desktop avatar built from Nano Banana 3 separated layers"
)]
struct Cli {
    /// Character slug, directory containing model.yaml, or .zip character package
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

    /// Open the GPUI control panel window immediately on startup
    #[arg(long)]
    control_panel: bool,

    /// Internal subprocess mode launching the GPUI Control & Settings window
    #[arg(long, hide = true)]
    ui_panel: bool,

    /// Local IPC socket/endpoint address for the GPUI panel subprocess
    #[arg(long, hide = true, value_name = "ADDR")]
    panel_ipc: Option<String>,

    /// Initial top-level tab for the GPUI panel subprocess (`controls` or `settings`)
    #[arg(long, hide = true, value_name = "TAB")]
    panel_tab: Option<String>,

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

    /// 3D camera framing preset for --render-snapshot (face, bust, waist, full)
    #[arg(long)]
    snapshot_framing: Option<String>,

    /// 3D camera orbit yaw degrees for --render-snapshot
    #[arg(long, allow_hyphen_values = true)]
    snapshot_yaw: Option<f32>,

    /// 3D camera orbit pitch degrees for --render-snapshot
    #[arg(long, allow_hyphen_values = true)]
    snapshot_pitch: Option<f32>,

    /// 3D camera dolly scale multiplier for --render-snapshot (>1 zooms out, <1 zooms in)
    #[arg(long)]
    snapshot_dolly: Option<f32>,

    /// Optional JSON map of 3D part visibility overrides for --render-snapshot (e.g. '{"Acc_SantaHat":true}')
    #[arg(long, value_name = "JSON")]
    snapshot_parts: Option<String>,

    /// Optional 3D mouth viseme override for --render-snapshot (aa, ih, ou, ee, oh)
    #[arg(long)]
    snapshot_viseme: Option<String>,
}

fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(filter)
        .try_init();

    let cli = Cli::parse();

    if cli.ui_panel {
        let ipc_addr = cli
            .panel_ipc
            .context("--panel-ipc is required when running with --ui-panel")?;
        let initial_tab = cli
            .panel_tab
            .as_deref()
            .and_then(PanelTab::parse)
            .unwrap_or(PanelTab::Settings);
        return run_gpui_panel(ipc_addr, initial_tab);
    }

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

    if let Some(dir) = cli.character.as_ref() {
        if cli.render_snapshot.is_some()
            && (dir.is_file()
                || dir.join("model3d.yaml").is_file()
                || dir.join("model.yaml").is_file())
        {
            config.character_dir = dir.clone();
        } else {
            let target = dir.to_string_lossy();
            config.character_dir = resolve_character_dir(&target, &search_roots)
                .with_context(|| format!("resolve character `{}`", dir.display()))?;
        }
    } else {
        let configured = config.character_dir.to_string_lossy().into_owned();
        match resolve_character_dir(&configured, &search_roots) {
            Ok(resolved) => config.character_dir = resolved,
            Err(err) => {
                let discovered = discover_characters(&search_roots);
                let configured_slug =
                    ravatar_core::character_slug_from_path(Path::new(&configured));
                let fallback = configured_slug
                    .and_then(|slug| discovered.iter().find(|c| c.slug == slug))
                    .or_else(|| discovered.iter().find(|c| c.slug == "go-gopher"))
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

    if let Some(out_path) = cli.render_snapshot {
        let bg = BackgroundMode::parse(&cli.snapshot_bg)
            .with_context(|| format!("unknown snapshot background: {}", cli.snapshot_bg))?;
        let avatar = load_avatar_from_path(&config.character_dir)
            .with_context(|| format!("load character from {}", config.character_dir.display()))?;

        let rgba = match avatar {
            LoadedAvatar::Layered2D(model) => {
                let expr = ExpressionId::parse(&cli.snapshot_expr).with_context(|| {
                    format!("unknown snapshot expression: {}", cli.snapshot_expr)
                })?;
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
                AvatarRenderer::render_offscreen_parts_rgba8(
                    &model.parts,
                    &mut sim,
                    cli.snapshot_width,
                    cli.snapshot_height,
                )?
            }
            LoadedAvatar::Vrm3D(pkg) => {
                let expr = VrmExpressionId::parse(&cli.snapshot_expr).with_context(|| {
                    format!("unknown snapshot expression: {}", cli.snapshot_expr)
                })?;
                let mut sim = VrmSimulation::new(pkg.model.clone(), pkg.spec.clone());
                sim.auto.blink = false;
                sim.wire = cli.snapshot_wire;
                sim.explode_target = if cli.snapshot_layers { 1.0 } else { 0.0 };
                sim.set_expression(expr);

                if let Some(framing_raw) = cli.snapshot_framing.as_deref() {
                    let framing = CameraFraming::parse(framing_raw)
                        .with_context(|| format!("unknown snapshot framing: {framing_raw}"))?;
                    sim.set_camera_framing(framing);
                }
                if let Some(yaw) = cli.snapshot_yaw {
                    sim.camera.yaw_deg = yaw;
                }
                if let Some(pitch) = cli.snapshot_pitch {
                    sim.camera.pitch_deg = pitch.clamp(-80.0, 80.0);
                }
                if let Some(dolly) = cli.snapshot_dolly {
                    sim.camera.dolly(dolly);
                }
                if let Some(raw_parts) = cli.snapshot_parts.as_deref() {
                    let part_map: BTreeMap<String, bool> = serde_json::from_str(raw_parts)
                        .context("invalid JSON for --snapshot-parts")?;
                    for (part_id, visible) in part_map {
                        if !sim.set_part_visible(&part_id, visible) {
                            bail!("unknown 3D part `{part_id}` in --snapshot-parts");
                        }
                    }
                }
                if let Some(viseme) = cli.snapshot_viseme.as_deref() {
                    let mut v = VrmVisemes::default();
                    match viseme {
                        "aa" => v.aa = 1.0,
                        "ih" => v.ih = 1.0,
                        "ou" => v.ou = 1.0,
                        "ee" => v.ee = 1.0,
                        "oh" => v.oh = 1.0,
                        _ => bail!("unknown snapshot viseme `{viseme}` (expected aa|ih|ou|ee|oh)"),
                    }
                    sim.set_visemes(Some(v));
                }
                let settle_secs = if let Some(raw_params) = cli.snapshot_params.as_deref() {
                    let overrides = parse_snapshot_params(raw_params)?;
                    sim.auto.breath = false;
                    sim.mode = VrmMode::Manual;
                    for (key, val) in overrides {
                        if let Some(vkey) = VrmParamKey::parse(key.as_str()) {
                            sim.manual.insert(vkey, val as f32);
                            sim.params.set(vkey, val as f32);
                        }
                    }
                    0.8
                } else {
                    0.6
                };
                sim.settle(
                    settle_secs,
                    [cli.snapshot_width as f32, cli.snapshot_height as f32],
                );
                Vrm3DRenderer::render_offscreen_vrm_rgba8(
                    &pkg,
                    &sim,
                    cli.snapshot_width,
                    cli.snapshot_height,
                    bg,
                )?
            }
        };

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

    let model = CharacterModel::load(&config.character_dir)
        .with_context(|| format!("load character from {}", config.character_dir.display()))?;

    let (bind_addr, grpc_bind, startup_server_error) =
        resolve_server_addrs(&cli, &config.api, cli.headless)?;

    let auth_token = ApiContext::resolve_token(config.api.api_token.as_deref());
    let version = env!("RAVATAR_GIT_VERSION").to_owned();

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
        open_control_panel: cli.control_panel || config.window.open_control_panel_on_startup,
        startup_server_error,
        version,
    })
}

fn resolve_server_addrs(
    cli: &Cli,
    api_cfg: &ApiConfig,
    strict: bool,
) -> Result<(Option<SocketAddr>, Option<SocketAddr>, Option<String>)> {
    let mut warnings = Vec::new();

    let bind_addr = if cli.no_api || (!api_cfg.enabled && cli.api_bind.is_none()) {
        None
    } else if let Some(addr) = cli.api_bind {
        Some(addr)
    } else {
        match api_cfg.bind_addr.parse::<SocketAddr>() {
            Ok(parsed) => Some(parsed),
            Err(err) if !strict => {
                let msg = format!(
                    "invalid configured api.bind_addr `{}`: {err}",
                    api_cfg.bind_addr
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
                None
            }
            Err(err) => {
                return Err(err).with_context(|| {
                    format!("invalid configured api.bind_addr `{}`", api_cfg.bind_addr)
                });
            }
        }
    };

    let grpc_bind = if cli.no_grpc || (!api_cfg.grpc_enabled && cli.grpc_bind.is_none()) {
        None
    } else if let Some(addr) = cli.grpc_bind {
        Some(addr)
    } else if cli.no_api {
        None
    } else {
        match api_cfg.grpc_bind_addr.parse::<SocketAddr>() {
            Ok(parsed) => Some(parsed),
            Err(err) if !strict => {
                let msg = format!(
                    "invalid configured api.grpc_bind_addr `{}`: {err}",
                    api_cfg.grpc_bind_addr
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
                None
            }
            Err(err) => {
                return Err(err).with_context(|| {
                    format!(
                        "invalid configured api.grpc_bind_addr `{}`",
                        api_cfg.grpc_bind_addr
                    )
                });
            }
        }
    };

    let startup_error = (!warnings.is_empty()).then(|| warnings.join("\n"));
    Ok((bind_addr, grpc_bind, startup_error))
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

    #[test]
    fn resolve_server_addrs_handles_config_and_cli_overrides() {
        let mut api_cfg = ApiConfig {
            enabled: false,
            grpc_enabled: true,
            ..ApiConfig::default()
        };

        // Persisted REST=false + gRPC=true should keep gRPC enabled.
        let cli_default = Cli::try_parse_from(["ravatar"]).expect("parse default cli");
        let (rest, grpc, err) =
            resolve_server_addrs(&cli_default, &api_cfg, false).expect("resolve succeeds");
        assert_eq!(rest, None);
        assert_eq!(grpc, Some("127.0.0.1:7781".parse().expect("valid addr")));
        assert!(err.is_none());

        // `--no-api` without `--grpc-bind` disables both REST and gRPC.
        api_cfg.enabled = true;
        let cli_no_api = Cli::try_parse_from(["ravatar", "--no-api"]).expect("parse --no-api");
        let (rest, grpc, err) =
            resolve_server_addrs(&cli_no_api, &api_cfg, false).expect("resolve succeeds");
        assert_eq!(rest, None);
        assert_eq!(grpc, None);
        assert!(err.is_none());

        // `--no-api --grpc-bind 0.0.0.0:9999` keeps gRPC on the explicit address.
        let cli_grpc_only =
            Cli::try_parse_from(["ravatar", "--no-api", "--grpc-bind", "0.0.0.0:9999"])
                .expect("parse --no-api --grpc-bind");
        let (rest, grpc, err) =
            resolve_server_addrs(&cli_grpc_only, &api_cfg, false).expect("resolve succeeds");
        assert_eq!(rest, None);
        assert_eq!(grpc, Some("0.0.0.0:9999".parse().expect("valid addr")));
        assert!(err.is_none());

        // Invalid config address is non-fatal in GUI mode and fatal in headless mode.
        api_cfg.bind_addr = "not-an-addr".to_owned();
        let (rest, grpc, err) =
            resolve_server_addrs(&cli_default, &api_cfg, false).expect("gui mode non-fatal");
        assert_eq!(rest, None);
        assert_eq!(grpc, Some("127.0.0.1:7781".parse().expect("valid addr")));
        assert!(err.is_some());
        assert!(resolve_server_addrs(&cli_default, &api_cfg, true).is_err());
    }

    #[test]
    fn cli_parses_internal_ui_panel_flags() {
        let cli = Cli::try_parse_from([
            "ravatar",
            "--ui-panel",
            "--panel-ipc",
            "/tmp/ravatar-test.sock",
            "--panel-tab",
            "settings",
        ])
        .expect("parse hidden ui-panel flags");
        assert!(cli.ui_panel);
        assert_eq!(cli.panel_ipc.as_deref(), Some("/tmp/ravatar-test.sock"));
        assert_eq!(cli.panel_tab.as_deref(), Some("settings"));
        assert_eq!(PanelTab::parse("settings"), Some(PanelTab::Settings));
    }

    #[test]
    fn cli_parses_3d_vrm_snapshot_flags() {
        let cli = Cli::try_parse_from([
            "ravatar",
            "--character",
            "assets/characters/rs-homin-3d",
            "--render-snapshot",
            "/tmp/out.png",
            "--snapshot-framing",
            "full",
            "--snapshot-yaw",
            "-45",
            "--snapshot-pitch",
            "6",
            "--snapshot-dolly",
            "0.9",
            "--snapshot-viseme",
            "aa",
            "--snapshot-parts",
            r#"{"Acc_SantaHat":true}"#,
        ])
        .expect("parse 3d snapshot flags");
        assert_eq!(cli.snapshot_framing.as_deref(), Some("full"));
        assert_eq!(cli.snapshot_yaw, Some(-45.0));
        assert_eq!(cli.snapshot_pitch, Some(6.0));
        assert_eq!(cli.snapshot_dolly, Some(0.9));
        assert_eq!(cli.snapshot_viseme.as_deref(), Some("aa"));
        assert_eq!(
            cli.snapshot_parts.as_deref(),
            Some(r#"{"Acc_SantaHat":true}"#)
        );
    }
}
