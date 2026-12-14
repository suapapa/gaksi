use std::io::BufReader;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use crossbeam_channel::{Receiver, Sender};
use winit::event_loop::EventLoopProxy;

use crate::AppEvent;
use crate::ui::ipc::{
    HostToPanel, IpcListener, PanelFullState, PanelLiveTick, PanelTab, PanelToHost, read_json_line,
    write_json_line,
};

const IPC_ACCEPT_TIMEOUT: Duration = Duration::from_secs(10);
const SHUTDOWN_GRACE_PERIOD: Duration = Duration::from_millis(350);

/// Host-side lifecycle and IPC manager for the GPUI Control & Settings subprocess.
pub struct ControlPanelHost {
    child: Option<Child>,
    out_tx: Option<Sender<HostToPanel>>,
    cancel: Arc<AtomicBool>,
    io_thread: Option<JoinHandle<()>>,
    shutdown_sent: bool,
}

impl ControlPanelHost {
    /// Spawns the `--ui-panel` GPUI subprocess and establishes local IPC with it.
    pub fn spawn(
        proxy: EventLoopProxy<AppEvent>,
        initial_tab: PanelTab,
        initial_state: PanelFullState,
    ) -> Result<Self> {
        let mut listener = IpcListener::bind().context("bind GPUI panel IPC socket")?;
        let exe = std::env::current_exe().context("resolve current ravatar executable")?;

        let child = Command::new(exe)
            .arg("--ui-panel")
            .arg("--panel-ipc")
            .arg(listener.addr())
            .arg("--panel-tab")
            .arg(initial_tab.as_str())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .context("spawn GPUI control panel subprocess")?;

        let (out_tx, out_rx) = crossbeam_channel::unbounded::<HostToPanel>();
        let cancel = Arc::new(AtomicBool::new(false));
        let bridge_cancel = Arc::clone(&cancel);
        let io_thread = std::thread::Builder::new()
            .name("ravatar-panel-ipc".to_owned())
            .spawn(move || {
                run_host_ipc_bridge(
                    &mut listener,
                    initial_state,
                    &out_rx,
                    &proxy,
                    &bridge_cancel,
                );
            })
            .context("spawn GPUI panel IPC bridge thread")?;

        Ok(Self {
            child: Some(child),
            out_tx: Some(out_tx),
            cancel,
            io_thread: Some(io_thread),
            shutdown_sent: false,
        })
    }

    /// Sends a full state synchronization snapshot to the panel.
    pub fn send_full_state(&self, state: PanelFullState) {
        if let Some(tx) = &self.out_tx {
            let _ = tx.send(HostToPanel::FullState(Box::new(state)));
        }
    }

    /// Sends a throttled ~30 Hz live simulation tick to the panel.
    pub fn send_live_tick(&self, tick: PanelLiveTick) {
        if let Some(tx) = &self.out_tx {
            let _ = tx.send(HostToPanel::LiveTick(Box::new(tick)));
        }
    }

    /// Raises and focuses the panel window, optionally switching to `tab`.
    pub fn focus(&self, tab: Option<PanelTab>) {
        if let Some(tx) = &self.out_tx {
            let _ = tx.send(HostToPanel::Focus { tab });
        }
    }

    /// Requests graceful shutdown of the GPUI subprocess, falling back to kill after a short grace wait.
    pub fn shutdown(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if !self.shutdown_sent {
            self.shutdown_sent = true;
            if let Some(tx) = &self.out_tx {
                let _ = tx.send(HostToPanel::Shutdown);
            }
        }
        self.out_tx.take();

        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + SHUTDOWN_GRACE_PERIOD;
            let exited = loop {
                match child.try_wait() {
                    Ok(Some(_)) => break true,
                    Ok(None) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    _ => break false,
                }
            };
            if !exited {
                let _ = child.kill();
                let _ = child.wait();
            }
        }

        if let Some(handle) = self.io_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ControlPanelHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_host_ipc_bridge(
    listener: &mut IpcListener,
    initial_state: PanelFullState,
    out_rx: &Receiver<HostToPanel>,
    proxy: &EventLoopProxy<AppEvent>,
    cancel: &AtomicBool,
) {
    let stream = match listener.accept_with_timeout(IPC_ACCEPT_TIMEOUT, cancel) {
        Ok(s) => s,
        Err(err) => {
            if !cancel.load(Ordering::Relaxed) {
                tracing::error!(error = %err, "GPUI control panel failed to connect via IPC");
                let _ = proxy.send_event(AppEvent::PanelDisconnected);
            }
            return;
        }
    };

    let mut writer = match stream.try_clone() {
        Ok(w) => w,
        Err(err) => {
            tracing::error!(error = %err, "failed to clone GPUI panel IPC writer stream");
            let _ = proxy.send_event(AppEvent::PanelDisconnected);
            return;
        }
    };

    if let Err(err) = write_json_line(
        &mut writer,
        &HostToPanel::FullState(Box::new(initial_state)),
    ) {
        tracing::warn!(error = %err, "failed to send initial FullState to GPUI panel");
        let _ = proxy.send_event(AppEvent::PanelDisconnected);
        return;
    }

    let reader_proxy = proxy.clone();
    let reader_thread = std::thread::Builder::new()
        .name("ravatar-panel-ipc-rx".to_owned())
        .spawn(move || {
            let mut reader = BufReader::new(stream);
            loop {
                match read_json_line::<_, PanelToHost>(&mut reader) {
                    Ok(Some(msg)) => {
                        let closed = matches!(msg, PanelToHost::Closed);
                        let _ = reader_proxy.send_event(AppEvent::PanelMessage(msg));
                        if closed {
                            break;
                        }
                    }
                    Ok(None) => {
                        let _ = reader_proxy.send_event(AppEvent::PanelDisconnected);
                        break;
                    }
                    Err(err) => {
                        tracing::debug!(error = %err, "GPUI panel IPC read ended");
                        let _ = reader_proxy.send_event(AppEvent::PanelDisconnected);
                        break;
                    }
                }
            }
        });

    let mut batch = Vec::with_capacity(8);
    while let Ok(first) = out_rx.recv() {
        batch.clear();
        push_coalesced(&mut batch, first);
        while let Ok(next) = out_rx.try_recv() {
            push_coalesced(&mut batch, next);
        }

        let mut disconnected = false;
        for msg in batch.drain(..) {
            let is_shutdown = matches!(msg, HostToPanel::Shutdown);
            if let Err(err) = write_json_line(&mut writer, &msg) {
                tracing::debug!(error = %err, "GPUI panel IPC write ended");
                disconnected = true;
                break;
            }
            if is_shutdown {
                disconnected = true;
                break;
            }
        }
        if disconnected {
            break;
        }
    }

    let _ = writer.shutdown();
    drop(writer);
    if let Ok(handle) = reader_thread {
        let _ = handle.join();
    }
}

fn push_coalesced(batch: &mut Vec<HostToPanel>, msg: HostToPanel) {
    match msg {
        HostToPanel::LiveTick(_) | HostToPanel::FullState(_) => {
            if matches!(batch.last(), Some(HostToPanel::LiveTick(_))) {
                batch.pop();
            }
            batch.push(msg);
        }
        HostToPanel::Shutdown => {
            batch.clear();
            batch.push(HostToPanel::Shutdown);
        }
        HostToPanel::Focus { .. } => {
            batch.push(msg);
        }
    }
}
