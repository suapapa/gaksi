pub mod actions;
pub mod components;
pub mod controls;
pub mod header;
pub mod root;
pub mod settings;
pub mod store;

use std::io::BufReader;
use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::{ActivationPolicy, AppContext as _, QuitMode, WindowBounds, WindowOptions, px};

use crate::ui::gpui_panel::root::RavatarPanelRoot;
use crate::ui::gpui_panel::store::PanelStore;
use crate::ui::ipc::{
    HostToPanel, PanelTab, PanelToHost, connect_ipc, read_initial_full_state, read_json_line,
    write_json_line,
};

const INITIAL_IPC_TIMEOUT: Duration = Duration::from_secs(5);

/// Entrypoint for the `--ui-panel` GPUI subprocess managing Ravatar's Control & Settings window.
pub fn run_gpui_panel(ipc_addr: String, initial_tab: PanelTab) -> Result<()> {
    let stream = connect_ipc(&ipc_addr).context("connect GPUI panel to host IPC")?;
    let mut writer_stream = stream.try_clone().context("clone GPUI panel IPC writer")?;
    let mut reader = BufReader::new(stream);
    let initial_state = read_initial_full_state(&mut reader, INITIAL_IPC_TIMEOUT)
        .context("read initial panel state over IPC")?;

    let (out_tx, out_rx) = crossbeam_channel::unbounded::<PanelToHost>();
    let writer_shutdown = writer_stream
        .try_clone()
        .context("clone IPC shutdown handle")?;
    let writer_thread = std::thread::Builder::new()
        .name("gpui-panel-ipc-tx".to_owned())
        .spawn(move || {
            while let Ok(msg) = out_rx.recv() {
                let is_closed = matches!(msg, PanelToHost::Closed);
                if write_json_line(&mut writer_stream, &msg).is_err() || is_closed {
                    break;
                }
            }
            let _ = writer_shutdown.shutdown();
        })
        .context("spawn GPUI panel IPC writer thread")?;

    let (in_tx, mut in_rx) = tokio::sync::mpsc::unbounded_channel::<HostToPanel>();
    std::thread::Builder::new()
        .name("gpui-panel-ipc-rx".to_owned())
        .spawn(move || {
            while let Ok(Some(msg)) = read_json_line::<_, HostToPanel>(&mut reader) {
                let is_shutdown = matches!(msg, HostToPanel::Shutdown);
                if in_tx.send(msg).is_err() || is_shutdown {
                    break;
                }
            }
        })
        .context("spawn GPUI panel IPC reader thread")?;

    gpui_kit::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            // Match macOS native dark aesthetics before opening the window.
            Theme::change(ThemeMode::Dark, None, cx);
            cx.set_activation_policy(ActivationPolicy::Accessory);
            actions::register_keybindings(cx);

            let store = cx.new(|_| PanelStore::new(initial_state, out_tx));
            let store_for_close = store.clone();
            let store_for_root = store.clone();

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(
                    None,
                    gpui_kit::size(px(760.), px(640.)),
                    cx,
                )),
                window_min_size: Some(gpui_kit::size(px(640.), px(480.))),
                focus: true,
                show: true,
                ..TitleBar::window_options()
            };

            let open_task = gpui_kit::open_window(options, cx, move |window, cx| {
                let close_store = store_for_close.clone();
                window.on_window_should_close(cx, move |_, cx| {
                    close_store.read(cx).notify_closed();
                    true
                });
                cx.new(|cx| RavatarPanelRoot::new(store_for_root, initial_tab, window, cx))
            });

            cx.set_activation_policy(ActivationPolicy::Accessory);
            cx.activate(true);

            let ipc_store = store;
            cx.spawn(async move |cx| {
                let window_handle = match open_task.await {
                    Ok((handle, _view)) => handle,
                    Err(err) => {
                        tracing::error!(error = %err, "failed to open GPUI control panel window");
                        cx.update(|cx| cx.quit());
                        return;
                    }
                };

                while let Some(msg) = in_rx.recv().await {
                    match msg {
                        HostToPanel::FullState(state) => {
                            ipc_store.update(cx, |s, cx| s.apply_full_state(*state, cx));
                        }
                        HostToPanel::LiveTick(tick) => {
                            ipc_store.update(cx, |s, cx| s.apply_live_tick(*tick, cx));
                        }
                        HostToPanel::Focus { tab } => {
                            cx.update(|cx| {
                                cx.set_activation_policy(ActivationPolicy::Accessory);
                                cx.activate(true);
                            });
                            ipc_store.update(cx, |s, cx| s.request_focus(tab, cx));
                            let _ = window_handle.update(cx, |_, window, _| {
                                window.activate_window();
                            });
                        }
                        HostToPanel::Shutdown => break,
                    }
                }

                let _ = window_handle.update(cx, |_, window, _| {
                    window.remove_window();
                });
                cx.update(|cx| cx.quit());
            })
            .detach();
        });

    let _ = writer_thread.join();
    Ok(())
}
