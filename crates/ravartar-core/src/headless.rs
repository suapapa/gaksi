use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use ravartar_rig::RigSimulation;

use crate::api::{ApiContext, ApiServer};
use crate::config::AppConfig;
use crate::error::CoreError;
use crate::model::CharacterModel;
use crate::state::{
    CommandEnvelope, ModelSummary, NoopNotifier, RigSnapshot, WindowState, apply_command,
    build_snapshot,
};

/// Startup parameters for running Ravatar in `--headless` simulation + REST API mode.
#[derive(Clone, Debug)]
pub struct HeadlessConfig {
    pub bind_addr: Option<SocketAddr>,
    pub cors_enabled: bool,
    pub auth_token: Option<String>,
    pub version: String,
}

/// Runs a fixed 60Hz simulation loop with optional localhost `axum` REST API until `Quit` or `Ctrl-C`.
pub fn run_headless(
    model: &CharacterModel,
    config: &AppConfig,
    opts: &HeadlessConfig,
) -> Result<(), CoreError> {
    let mut sim = RigSimulation::from_model(&model.spec);
    sim.bg = config.window.bg;
    let mut window = WindowState::from_config(&config.window);
    let mut language = config.language.clone();

    let initial_snap = build_snapshot(&model.slug, &language, &sim, &window, 60.0);
    let snapshot = Arc::new(RwLock::new(initial_snap));
    let model_summary = Arc::new(ModelSummary::from_model(model));
    let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<CommandEnvelope>();

    let _api_server = if let Some(bind_addr) = opts.bind_addr {
        let ctx = ApiContext {
            character: model.slug.clone(),
            version: opts.version.clone(),
            headless: true,
            model_summary,
            snapshot: Arc::clone(&snapshot),
            cmd_tx: cmd_tx.clone(),
            notifier: Arc::new(NoopNotifier),
            auth_token: opts.auth_token.clone(),
            cors_enabled: opts.cors_enabled,
        };
        let server = ApiServer::start(bind_addr, ctx)?;
        tracing::info!(addr = %server.local_addr, "headless REST API listening");
        Some(server)
    } else {
        None
    };

    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_signal = Arc::clone(&stop_flag);
    let _signal_guard = install_ctrlc_watcher(stop_signal);

    run_headless_loop(
        &model.slug,
        &mut language,
        &mut sim,
        &mut window,
        &snapshot,
        &cmd_rx,
        &stop_flag,
        Duration::from_secs_f64(1.0 / 60.0),
    );

    let _ = cmd_tx;
    Ok(())
}

fn install_ctrlc_watcher(stop: Arc<AtomicBool>) -> Option<std::thread::JoinHandle<()>> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    Some(std::thread::spawn(move || {
        let _ = rt.block_on(tokio::signal::ctrl_c());
        stop.store(true, Ordering::SeqCst);
    }))
}

#[expect(
    clippy::too_many_arguments,
    reason = "explicit state dependencies for deterministic headless stepping"
)]
fn run_headless_loop(
    character: &str,
    language: &mut String,
    sim: &mut RigSimulation,
    window: &mut WindowState,
    snapshot: &Arc<RwLock<RigSnapshot>>,
    cmd_rx: &Receiver<CommandEnvelope>,
    stop_flag: &AtomicBool,
    tick: Duration,
) {
    let mut last = Instant::now();
    let mut fps_frames = 0u32;
    let mut fps_elapsed = 0.0f64;
    let mut fps = 60.0f32;

    while !stop_flag.load(Ordering::SeqCst) {
        let loop_start = Instant::now();
        let dt = last.elapsed().as_secs_f64();
        last = loop_start;

        let mut pending_replies: Vec<tokio::sync::oneshot::Sender<Result<RigSnapshot, CoreError>>> =
            Vec::new();
        let mut quit = false;

        while let Ok(env) = cmd_rx.try_recv() {
            match apply_command(sim, window, language, env.cmd) {
                Ok(outcome) => {
                    if outcome.quit {
                        quit = true;
                    }
                    if let Some(reply) = env.reply {
                        pending_replies.push(reply);
                    }
                }
                Err(err) => {
                    if let Some(reply) = env.reply {
                        let _ = reply.send(Err(err));
                    }
                }
            }
        }

        let viewport = [f64::from(window.width), f64::from(window.height)];
        sim.update(dt, viewport, [0.0, 0.0, 0.0]);

        fps_frames += 1;
        fps_elapsed += dt;
        if fps_elapsed >= 0.5 {
            fps = (f64::from(fps_frames) / fps_elapsed) as f32;
            fps_frames = 0;
            fps_elapsed = 0.0;
        }

        let snap = build_snapshot(character, language, sim, window, fps);
        if let Ok(mut guard) = snapshot.write() {
            *guard = snap.clone();
        }
        for reply in pending_replies {
            let _ = reply.send(Ok(snap.clone()));
        }

        if quit {
            break;
        }

        let spent = loop_start.elapsed();
        if let Some(rem) = tick.checked_sub(spent) {
            std::thread::sleep(rem);
        }
    }
}

/// Handle returned by [`spawn_headless_worker`] for background simulation tests.
pub struct HeadlessWorker {
    pub cmd_tx: Sender<CommandEnvelope>,
    pub snapshot: Arc<RwLock<RigSnapshot>>,
    pub model_summary: Arc<ModelSummary>,
    pub stop_flag: Arc<AtomicBool>,
    pub handle: std::thread::JoinHandle<()>,
}

/// Helper for tests that drive the headless command loop on a background thread.
#[must_use]
pub fn spawn_headless_worker(model: CharacterModel, config: AppConfig) -> HeadlessWorker {
    let mut sim = RigSimulation::from_model(&model.spec);
    sim.bg = config.window.bg;
    let mut window = WindowState::from_config(&config.window);
    let mut language = config.language;
    let initial_snap = build_snapshot(&model.slug, &language, &sim, &window, 60.0);
    let snapshot = Arc::new(RwLock::new(initial_snap));
    let model_summary = Arc::new(ModelSummary::from_model(&model));
    let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded();
    let stop_flag = Arc::new(AtomicBool::new(false));

    let snap_clone = Arc::clone(&snapshot);
    let stop_clone = Arc::clone(&stop_flag);
    let handle = std::thread::spawn(move || {
        run_headless_loop(
            &model.slug,
            &mut language,
            &mut sim,
            &mut window,
            &snap_clone,
            &cmd_rx,
            &stop_clone,
            Duration::from_millis(8),
        );
    });

    HeadlessWorker {
        cmd_tx,
        snapshot,
        model_summary,
        stop_flag,
        handle,
    }
}
