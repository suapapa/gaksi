use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ravatar_core::{ApiConfig, CharacterEntry, RigCommand, RigSnapshot, WindowState};
use ravatar_rig::{
    AutoFlags, BackgroundMode, ExpressionId, ModelMeta, MotionId, RigMode, RigParams, RigSettings,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

#[cfg(not(unix))]
use std::net::{TcpListener, TcpStream};

static NEXT_SOCKET_SEQ: AtomicU64 = AtomicU64::new(1);

/// Top-level tab group used by CLI/tray requests and sidebar navigation.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelTab {
    #[default]
    Controls,
    Settings,
}

impl PanelTab {
    /// Parses a tab identifier (`controls` / `settings`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "controls" => Some(Self::Controls),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }

    /// Returns the canonical lowercase string for CLI arguments.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Controls => "controls",
            Self::Settings => "settings",
        }
    }
}

/// Master-detail sidebar section in the GPUI Control & Settings window.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelSection {
    #[default]
    PoseAndMood,
    Parameters,
    Parts,
    General,
    Overlay,
    Character,
    ApiServers,
    AppInfo,
}

impl PanelSection {
    /// Default section opened when targeting a top-level [`PanelTab`].
    #[must_use]
    pub const fn default_for_tab(tab: PanelTab) -> Self {
        match tab {
            PanelTab::Controls => Self::PoseAndMood,
            PanelTab::Settings => Self::Overlay,
        }
    }

    /// Returns which top-level tab group this section belongs to.
    #[must_use]
    pub const fn group(self) -> PanelTab {
        match self {
            Self::PoseAndMood | Self::Parameters | Self::Parts => PanelTab::Controls,
            Self::General | Self::Overlay | Self::Character | Self::ApiServers | Self::AppInfo => {
                PanelTab::Settings
            }
        }
    }
}

/// Feedback banner shown in the API Servers pane after applying or failing server updates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "message", rename_all = "snake_case")]
pub enum ServerNotice {
    Saved,
    Error(String),
}

/// Complete state snapshot pushed from the main `ravatar` host to the GPUI panel subprocess.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PanelFullState {
    pub model_slug: String,
    pub model_dir: PathBuf,
    pub model_meta: ModelMeta,
    pub has_open: bool,
    pub characters: Vec<CharacterEntry>,
    pub language: String,
    pub snapshot: RigSnapshot,
    pub blink_f: f64,
    pub api_url: Option<String>,
    pub grpc_addr: Option<String>,
    pub active_api: ApiConfig,
    pub env_token_override: bool,
    pub config_path: Option<PathBuf>,
    pub user_characters_dir: Option<PathBuf>,
    pub version: String,
    pub notice: Option<ServerNotice>,
    pub character_error: Option<String>,
}

/// High-frequency (~30 Hz) live telemetry update streamed while the panel is open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PanelLiveTick {
    pub fps: f32,
    pub expr: ExpressionId,
    pub react_expr: Option<ExpressionId>,
    pub active_motion: Option<MotionId>,
    pub talking: bool,
    pub params: RigParams,
    pub blink_f: f64,
    pub pins: BTreeMap<String, f64>,
    pub settings: RigSettings,
    pub auto: AutoFlags,
    pub mode: RigMode,
    pub wire: bool,
    pub layers: bool,
    pub explode: f64,
    pub bg: BackgroundMode,
    pub window: WindowState,
}

/// Messages sent from the main `ravatar` host process to the GPUI panel child process.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum HostToPanel {
    FullState(Box<PanelFullState>),
    LiveTick(Box<PanelLiveTick>),
    Focus { tab: Option<PanelTab> },
    Shutdown,
}

/// Messages sent from the GPUI panel child process back to the main `ravatar` host process.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum PanelToHost {
    Command(RigCommand),
    CopyText(String),
    RefreshCharacters,
    LoadCharacterPath(String),
    ApplyApiConfig(ApiConfig),
    OpenCharactersDir,
    RevealConfigFile,
    Closed,
}

/// Serializes `msg` as one newline-delimited JSON frame and flushes `writer`.
pub fn write_json_line<W: Write, T: Serialize>(writer: &mut W, msg: &T) -> io::Result<()> {
    let mut bytes =
        serde_json::to_vec(msg).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    bytes.push(b'\n');
    writer.write_all(&bytes)?;
    writer.flush()
}

/// Reads one newline-delimited JSON frame from `reader`, returning `Ok(None)` on EOF.
pub fn read_json_line<R: BufRead, T: DeserializeOwned>(reader: &mut R) -> io::Result<Option<T>> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed = serde_json::from_str::<T>(trimmed)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        return Ok(Some(parsed));
    }
}

/// Bidirectional stream wrapping a local Unix domain socket (or loopback TCP on non-Unix).
pub struct IpcStream {
    #[cfg(unix)]
    inner: UnixStream,
    #[cfg(not(unix))]
    inner: TcpStream,
}

impl IpcStream {
    /// Clones the underlying OS socket handle for split reader/writer threads.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            inner: self.inner.try_clone()?,
        })
    }

    /// Configures a blocking read timeout on the underlying socket.
    pub fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        self.inner.set_read_timeout(dur)
    }

    /// Shuts down both directions of the underlying socket so blocking readers wake immediately.
    pub fn shutdown(&self) -> io::Result<()> {
        self.inner.shutdown(std::net::Shutdown::Both)
    }
}

impl Read for IpcStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Write for IpcStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Host-side local IPC listener bound to a private per-launch endpoint.
pub struct IpcListener {
    addr: String,
    #[cfg(unix)]
    listener: UnixListener,
    #[cfg(unix)]
    socket_path: Option<PathBuf>,
    #[cfg(not(unix))]
    listener: TcpListener,
}

impl IpcListener {
    /// Binds a private local IPC endpoint and returns its address string.
    pub fn bind() -> io::Result<Self> {
        #[cfg(unix)]
        {
            let seq = NEXT_SOCKET_SEQ.fetch_add(1, Ordering::Relaxed);
            let file_name = format!("ravatar-panel-{}-{seq}.sock", std::process::id());
            let mut path = std::env::temp_dir().join(&file_name);
            // macOS sun_path is limited to 104 bytes; fall back to /tmp if $TMPDIR is unusually deep.
            if path.as_os_str().len() >= 96 {
                path = PathBuf::from("/tmp").join(file_name);
            }
            let _ = std::fs::remove_file(&path);
            let listener = UnixListener::bind(&path)?;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            let addr = path.to_string_lossy().into_owned();
            Ok(Self {
                addr,
                listener,
                socket_path: Some(path),
            })
        }
        #[cfg(not(unix))]
        {
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let addr = listener.local_addr()?.to_string();
            Ok(Self { addr, listener })
        }
    }

    /// Returns the endpoint string passed to `--panel-ipc`.
    #[must_use]
    pub fn addr(&self) -> &str {
        &self.addr
    }

    /// Waits up to `timeout` for the child panel process to connect (or until `cancel` is set),
    /// then removes the socket file.
    pub fn accept_with_timeout(
        &mut self,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> io::Result<IpcStream> {
        self.listener.set_nonblocking(true)?;
        let deadline = Instant::now() + timeout;
        let stream = loop {
            if cancel.load(Ordering::Relaxed) {
                self.cleanup_socket();
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "cancelled waiting for GPUI control panel IPC connection",
                ));
            }
            match self.listener.accept() {
                Ok((stream, _)) => break stream,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        self.cleanup_socket();
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "timed out waiting for GPUI control panel IPC connection",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(err) => {
                    self.cleanup_socket();
                    return Err(err);
                }
            }
        };
        stream.set_nonblocking(false)?;
        self.cleanup_socket();
        Ok(IpcStream { inner: stream })
    }

    fn cleanup_socket(&mut self) {
        #[cfg(unix)]
        if let Some(path) = self.socket_path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Drop for IpcListener {
    fn drop(&mut self) {
        self.cleanup_socket();
    }
}

/// Connects to the host IPC endpoint identified by `addr`.
pub fn connect_ipc(addr: &str) -> io::Result<IpcStream> {
    #[cfg(unix)]
    {
        let stream = UnixStream::connect(addr)?;
        stream.set_nonblocking(false)?;
        Ok(IpcStream { inner: stream })
    }
    #[cfg(not(unix))]
    {
        let stream = TcpStream::connect(addr)?;
        stream.set_nonblocking(false)?;
        Ok(IpcStream { inner: stream })
    }
}

/// Reads the initial [`PanelFullState`] from a newly connected [`IpcStream`].
pub fn read_initial_full_state(
    reader: &mut BufReader<IpcStream>,
    timeout: Duration,
) -> io::Result<PanelFullState> {
    reader.get_ref().set_read_timeout(Some(timeout))?;
    let first = read_json_line::<_, HostToPanel>(reader)?;
    reader.get_ref().set_read_timeout(None)?;

    match first {
        Some(HostToPanel::FullState(state)) => Ok(*state),
        Some(other) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("expected initial FullState message, got {other:?}"),
        )),
        None => Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "host closed IPC before sending initial FullState",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ravatar_core::WindowPatch;
    use ravatar_rig::{ParamKey, SettingKey};

    fn sample_full_state() -> PanelFullState {
        let win = WindowState::from_config(&ravatar_core::WindowConfig::default());
        let snap = RigSnapshot {
            character: "go-gopher".to_owned(),
            language: "ko".to_owned(),
            mode: RigMode::Follow,
            expr: ExpressionId::Normal,
            react_expr: None,
            active_motion: None,
            talking: false,
            live_talk_open: 0.0,
            params: RigParams::zero(),
            pins: BTreeMap::new(),
            settings: RigSettings::default(),
            auto: AutoFlags::default(),
            wire: false,
            layers: false,
            explode: 0.0,
            bg: BackgroundMode::Transparent,
            window: win,
            pointer: None,
            parts: Vec::new(),
            fps: 60.0,
        };
        PanelFullState {
            model_slug: "go-gopher".to_owned(),
            model_dir: PathBuf::from("assets/characters/go-gopher"),
            model_meta: ModelMeta::default(),
            has_open: true,
            characters: vec![CharacterEntry {
                slug: "go-gopher".to_owned(),
                dir: PathBuf::from("assets/characters/go-gopher"),
                name: None,
                intro: None,
            }],
            language: "ko".to_owned(),
            snapshot: snap,
            blink_f: 1.0,
            api_url: Some("http://127.0.0.1:7780".to_owned()),
            grpc_addr: Some("127.0.0.1:7781".to_owned()),
            active_api: ApiConfig::default(),
            env_token_override: false,
            config_path: Some(PathBuf::from("/tmp/config.json")),
            user_characters_dir: Some(PathBuf::from("/tmp/characters")),
            version: "0.2.0".to_owned(),
            notice: Some(ServerNotice::Saved),
            character_error: None,
        }
    }

    #[test]
    fn host_and_panel_messages_roundtrip_json_lines() {
        let state = sample_full_state();
        let tick = PanelLiveTick {
            fps: 59.8,
            expr: ExpressionId::Smile,
            react_expr: Some(ExpressionId::Wink),
            active_motion: Some(MotionId::Nod),
            talking: true,
            params: RigParams::zero(),
            blink_f: 0.75,
            pins: BTreeMap::from([("ax".to_owned(), 0.5)]),
            settings: RigSettings::default(),
            auto: AutoFlags::default(),
            mode: RigMode::Follow,
            wire: true,
            layers: false,
            explode: 0.2,
            bg: BackgroundMode::Dark,
            window: state.snapshot.window.clone(),
        };

        let host_msgs = [
            HostToPanel::FullState(Box::new(state)),
            HostToPanel::LiveTick(Box::new(tick)),
            HostToPanel::Focus {
                tab: Some(PanelTab::Settings),
            },
            HostToPanel::Focus { tab: None },
            HostToPanel::Shutdown,
        ];

        let mut buf = Vec::new();
        for msg in &host_msgs {
            write_json_line(&mut buf, msg).expect("serialize host msg");
        }
        let mut reader = BufReader::new(buf.as_slice());
        for expected in &host_msgs {
            let decoded: HostToPanel = read_json_line(&mut reader)
                .expect("read host msg")
                .expect("present");
            assert_eq!(&decoded, expected);
        }
        assert!(
            read_json_line::<_, HostToPanel>(&mut reader)
                .expect("eof read")
                .is_none()
        );

        let panel_msgs = [
            PanelToHost::Command(RigCommand::SetExpression {
                expr: ExpressionId::Angry,
                duration_ms: Some(1200),
            }),
            PanelToHost::Command(RigCommand::PatchParams {
                updates: vec![(ParamKey::Ax, Some(0.25))],
                pin: Some(true),
                mode: None,
            }),
            PanelToHost::Command(RigCommand::PatchSettings {
                updates: vec![(SettingKey::Wind, 0.8)],
            }),
            PanelToHost::Command(RigCommand::PatchWindow(WindowPatch {
                click_through: Some(true),
                ..Default::default()
            })),
            PanelToHost::CopyText("http://127.0.0.1:7780".to_owned()),
            PanelToHost::RefreshCharacters,
            PanelToHost::LoadCharacterPath("go-gopher".to_owned()),
            PanelToHost::ApplyApiConfig(ApiConfig::default()),
            PanelToHost::OpenCharactersDir,
            PanelToHost::RevealConfigFile,
            PanelToHost::Closed,
        ];

        let mut pbuf = Vec::new();
        for msg in &panel_msgs {
            write_json_line(&mut pbuf, msg).expect("serialize panel msg");
        }
        let mut preader = BufReader::new(pbuf.as_slice());
        let mut decoded_count = 0usize;
        while let Some(decoded) = read_json_line::<_, PanelToHost>(&mut preader).expect("read") {
            let reencoded = serde_json::to_value(&decoded).expect("reencode");
            let orig = serde_json::to_value(&panel_msgs[decoded_count]).expect("orig");
            assert_eq!(reencoded, orig);
            decoded_count += 1;
        }
        assert_eq!(decoded_count, panel_msgs.len());
    }

    #[test]
    fn local_ipc_socket_exchanges_initial_state_and_commands() {
        let mut listener = IpcListener::bind().expect("bind local IPC");
        let addr = listener.addr().to_owned();
        let initial = sample_full_state();
        let expected_slug = initial.model_slug.clone();

        let client_handle = std::thread::spawn(move || {
            let stream = connect_ipc(&addr).expect("connect to local IPC");
            let mut writer = stream.try_clone().expect("clone client stream");
            let mut reader = BufReader::new(stream);
            let received =
                read_initial_full_state(&mut reader, Duration::from_secs(2)).expect("initial");
            assert_eq!(received.model_slug, expected_slug);

            write_json_line(&mut writer, &PanelToHost::RefreshCharacters)
                .expect("send panel command");
            write_json_line(&mut writer, &PanelToHost::Closed).expect("send closed");
        });

        let cancel = AtomicBool::new(false);
        let server_stream = listener
            .accept_with_timeout(Duration::from_secs(2), &cancel)
            .expect("accept local IPC");
        let mut server_writer = server_stream.try_clone().expect("clone server stream");
        let mut server_reader = BufReader::new(server_stream);

        write_json_line(
            &mut server_writer,
            &HostToPanel::FullState(Box::new(initial)),
        )
        .expect("send initial state");

        let first: PanelToHost = read_json_line(&mut server_reader)
            .expect("read first")
            .expect("some");
        assert!(matches!(first, PanelToHost::RefreshCharacters));
        let second: PanelToHost = read_json_line(&mut server_reader)
            .expect("read second")
            .expect("some");
        assert!(matches!(second, PanelToHost::Closed));

        client_handle.join().expect("client thread exits cleanly");
    }
}
