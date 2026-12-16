use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, Path, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use crossbeam_channel::Sender;
use ravatar_rig::{BackgroundMode, ExpressionId, MotionId, ParamKey, RigMode, SettingKey};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use tower_http::cors::CorsLayer;

use crate::error::CoreError;
use crate::model::{CharacterEntry, compare_character_entries, discover_characters};
use crate::state::{
    CommandEnvelope, ModelSummary, PointerPatch, RigCommand, RigSnapshot, WakeNotifier, WindowPatch,
};

/// Shared dependencies injected into the `axum` REST router.
#[derive(Clone)]
pub struct ApiContext {
    pub version: String,
    pub headless: bool,
    pub model_summary: Arc<RwLock<ModelSummary>>,
    pub characters: Arc<RwLock<Vec<CharacterEntry>>>,
    pub search_roots: Vec<PathBuf>,
    pub snapshot: Arc<RwLock<RigSnapshot>>,
    pub cmd_tx: Sender<CommandEnvelope>,
    pub notifier: Arc<dyn WakeNotifier>,
    pub auth_token: Option<String>,
    pub cors_enabled: bool,
}

impl ApiContext {
    /// Resolves the effective bearer token from `RAVATAR_API_TOKEN` or config.
    #[must_use]
    pub fn resolve_token(config_token: Option<&str>) -> Option<String> {
        std::env::var("RAVATAR_API_TOKEN")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| config_token.filter(|s| !s.is_empty()).map(str::to_owned))
    }

    pub(crate) async fn dispatch(&self, cmd: RigCommand) -> Result<RigSnapshot, ApiError> {
        self.dispatch_with_timeout(cmd, Duration::from_millis(750))
            .await
    }

    pub(crate) async fn dispatch_with_timeout(
        &self,
        cmd: RigCommand,
        timeout: Duration,
    ) -> Result<RigSnapshot, ApiError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(CommandEnvelope {
                cmd,
                reply: Some(reply_tx),
            })
            .map_err(|_| ApiError::internal("simulation loop is unavailable"))?;
        self.notifier.wake();

        match tokio::time::timeout(timeout, reply_rx).await {
            Ok(Ok(Ok(snap))) => Ok(snap),
            Ok(Ok(Err(core_err))) => Err(ApiError::from(core_err)),
            Ok(Err(_)) => Err(ApiError::internal("simulation dropped reply channel")),
            Err(_) => {
                // Fallback to current snapshot if frame pacing is momentarily busy.
                let snap = self
                    .snapshot
                    .read()
                    .map_err(|_| ApiError::internal("snapshot lock poisoned"))?
                    .clone();
                Ok(snap)
            }
        }
    }
}

/// Running `axum` HTTP server hosted on a dedicated 2-worker Tokio runtime.
pub struct ApiServer {
    pub local_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    runtime: Option<tokio::runtime::Runtime>,
}

impl ApiServer {
    /// Starts the localhost REST API server on `bind_addr`.
    pub fn start(bind_addr: SocketAddr, ctx: ApiContext) -> Result<Self, CoreError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("ravatar-api")
            .enable_all()
            .build()
            .map_err(CoreError::RuntimeInit)?;

        let listener = runtime
            .block_on(tokio::net::TcpListener::bind(bind_addr))
            .map_err(|source| CoreError::ApiBind {
                addr: bind_addr,
                source,
            })?;
        let local_addr = listener.local_addr().map_err(|source| CoreError::ApiBind {
            addr: bind_addr,
            source,
        })?;

        let router = build_router(ctx);
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

        runtime.spawn(async move {
            let server = axum::serve(listener, router).with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            });
            if let Err(err) = server.await {
                tracing::error!(error = %err, "axum REST server exited with error");
            }
        });

        Ok(Self {
            local_addr,
            shutdown_tx: Some(shutdown_tx),
            runtime: Some(runtime),
        })
    }

    /// Gracefully stops the server and joins its runtime.
    pub fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_timeout(Duration::from_secs(2));
        }
    }
}

impl Drop for ApiServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_timeout(Duration::from_secs(1));
        }
    }
}

/// Builds the full `axum::Router` for all `/api/v1/*` endpoints.
pub fn build_router(ctx: ApiContext) -> Router {
    let cors = ctx.cors_enabled;
    let protected = Router::new()
        .route("/api/v1/state", get(get_state))
        .route("/api/v1/model", get(get_model))
        .route("/api/v1/characters", get(get_characters))
        .route("/api/v1/character", post(post_character))
        .route("/api/v1/expression", post(post_expression))
        .route("/api/v1/motion", post(post_motion))
        .route("/api/v1/params", patch(patch_params))
        .route("/api/v1/params/pins", delete(delete_pins))
        .route("/api/v1/settings", patch(patch_settings))
        .route("/api/v1/toggles", patch(patch_toggles))
        .route("/api/v1/parts/{id}", patch(patch_part))
        .route("/api/v1/talk", post(post_talk))
        .route("/api/v1/window", patch(patch_window))
        .route("/api/v1/pointer", post(post_pointer))
        .route("/api/v1/reset", post(post_reset))
        .layer(middleware::from_fn_with_state(ctx.clone(), bearer_auth));

    let app = Router::new()
        .route("/api/v1/health", get(get_health))
        .merge(protected)
        .with_state(ctx);

    if cors {
        app.layer(CorsLayer::permissive())
    } else {
        app
    }
}

#[derive(Debug, Serialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    code: &'static str,
    message: String,
}

#[derive(Debug)]
pub(crate) struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    pub(crate) fn status_code(&self) -> StatusCode {
        self.status
    }

    pub(crate) fn code(&self) -> &'static str {
        self.code
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    pub(crate) fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code,
            message: message.into(),
        }
    }

    pub(crate) fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code,
            message: message.into(),
        }
    }

    pub(crate) fn unauthorized(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: "unauthorized",
            message: message.into(),
        }
    }

    pub(crate) fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "internal_error",
            message: message.into(),
        }
    }
}

impl From<CoreError> for ApiError {
    fn from(err: CoreError) -> Self {
        match err {
            CoreError::BadRequest { code, message } => Self::bad_request(code, message),
            CoreError::NotFound { code, message } => Self::not_found(code, message),
            other => Self::internal(other.to_string()),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorEnvelope {
            error: ErrorBody {
                code: self.code,
                message: self.message,
            },
        };
        (self.status, Json(body)).into_response()
    }
}

struct ApiJson<T>(T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    Json<T>: FromRequest<S, Rejection = JsonRejection>,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(val)) => Ok(Self(val)),
            Err(rej) => Err(ApiError::bad_request("invalid_json", rej.body_text())),
        }
    }
}

async fn bearer_auth(
    State(ctx): State<ApiContext>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if let Some(expected) = ctx.auth_token.as_deref() {
        let auth_header = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok());
        let valid = auth_header
            .and_then(|raw| raw.strip_prefix("Bearer "))
            .is_some_and(|token| token == expected);
        if !valid {
            return Err(ApiError::unauthorized("missing or invalid bearer token"));
        }
    }
    Ok(next.run(req).await)
}

fn check_finite(val: f64, name: &str) -> Result<f64, ApiError> {
    if !val.is_finite() {
        return Err(ApiError::bad_request(
            "non_finite_float",
            format!("parameter `{name}` must be a finite number"),
        ));
    }
    Ok(val)
}

fn check_range(val: f64, lo: f64, hi: f64, name: &str) -> Result<f64, ApiError> {
    let v = check_finite(val, name)?;
    if v < lo || v > hi {
        return Err(ApiError::bad_request(
            "out_of_range",
            format!("parameter `{name}`={v} out of valid range [{lo}, {hi}]"),
        ));
    }
    Ok(v)
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    version: String,
    character: String,
    headless: bool,
}

async fn get_health(State(ctx): State<ApiContext>) -> Result<Json<HealthResponse>, ApiError> {
    let character = ctx
        .snapshot
        .read()
        .map_err(|_| ApiError::internal("snapshot lock poisoned"))?
        .character
        .clone();
    Ok(Json(HealthResponse {
        status: "ok",
        version: ctx.version,
        character,
        headless: ctx.headless,
    }))
}

async fn get_state(State(ctx): State<ApiContext>) -> Result<Json<RigSnapshot>, ApiError> {
    let snap = ctx
        .snapshot
        .read()
        .map_err(|_| ApiError::internal("snapshot lock poisoned"))?
        .clone();
    Ok(Json(snap))
}

async fn get_model(State(ctx): State<ApiContext>) -> Result<Json<ModelSummary>, ApiError> {
    let summary = ctx
        .model_summary
        .read()
        .map_err(|_| ApiError::internal("model summary lock poisoned"))?
        .clone();
    Ok(Json(summary))
}

#[derive(Serialize)]
struct CharactersResponse {
    active: String,
    characters: Vec<CharacterEntry>,
}

pub(crate) fn list_characters(ctx: &ApiContext) -> Result<(String, Vec<CharacterEntry>), ApiError> {
    let active = ctx
        .snapshot
        .read()
        .map_err(|_| ApiError::internal("snapshot lock poisoned"))?
        .character
        .clone();

    let mut discovered = discover_characters(&ctx.search_roots);
    {
        let existing = ctx
            .characters
            .read()
            .map_err(|_| ApiError::internal("characters lock poisoned"))?;
        if let Some(active_entry) = existing.iter().find(|c| c.slug == active) {
            let active_canon = std::fs::canonicalize(&active_entry.dir)
                .unwrap_or_else(|_| active_entry.dir.clone());
            let already = discovered.iter().any(|c| {
                std::fs::canonicalize(&c.dir).unwrap_or_else(|_| c.dir.clone()) == active_canon
            });
            if !already {
                discovered.push(active_entry.clone());
                discovered.sort_by(compare_character_entries);
            }
        }
    }
    if let Ok(mut guard) = ctx.characters.write() {
        *guard = discovered.clone();
    }

    Ok((active, discovered))
}

async fn get_characters(
    State(ctx): State<ApiContext>,
) -> Result<Json<CharactersResponse>, ApiError> {
    let (active, characters) = list_characters(&ctx)?;
    Ok(Json(CharactersResponse { active, characters }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SwitchCharacterRequest {
    character: String,
}

#[derive(Serialize)]
struct SwitchCharacterResponse {
    character: String,
    model: ModelSummary,
}

async fn post_character(
    State(ctx): State<ApiContext>,
    ApiJson(req): ApiJson<SwitchCharacterRequest>,
) -> Result<Json<SwitchCharacterResponse>, ApiError> {
    let snap = ctx
        .dispatch_with_timeout(
            RigCommand::SwitchCharacter {
                character: req.character,
            },
            Duration::from_secs(5),
        )
        .await?;
    let model = ctx
        .model_summary
        .read()
        .map_err(|_| ApiError::internal("model summary lock poisoned"))?
        .clone();
    Ok(Json(SwitchCharacterResponse {
        character: snap.character,
        model,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpressionRequest {
    name: String,
    #[serde(default)]
    duration_ms: Option<u64>,
}

#[derive(Serialize)]
struct ExpressionResponse {
    expr: ExpressionId,
    react_expr: Option<ExpressionId>,
}

async fn post_expression(
    State(ctx): State<ApiContext>,
    ApiJson(req): ApiJson<ExpressionRequest>,
) -> Result<Json<ExpressionResponse>, ApiError> {
    let expr = ExpressionId::parse(&req.name).ok_or_else(|| {
        ApiError::bad_request(
            "invalid_expression",
            format!("unknown expression: {}", req.name),
        )
    })?;
    if req.duration_ms == Some(0) {
        return Err(ApiError::bad_request(
            "invalid_duration",
            "duration_ms must be > 0",
        ));
    }
    let snap = ctx
        .dispatch(RigCommand::SetExpression {
            expr,
            duration_ms: req.duration_ms,
        })
        .await?;
    Ok(Json(ExpressionResponse {
        expr: snap.expr,
        react_expr: snap.react_expr,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MotionRequest {
    name: String,
}

#[derive(Serialize)]
struct MotionResponse {
    motion: Option<MotionId>,
    talking: bool,
}

async fn post_motion(
    State(ctx): State<ApiContext>,
    ApiJson(req): ApiJson<MotionRequest>,
) -> Result<Json<MotionResponse>, ApiError> {
    let motion = MotionId::parse(&req.name).ok_or_else(|| {
        ApiError::bad_request("invalid_motion", format!("unknown motion: {}", req.name))
    })?;
    let snap = ctx.dispatch(RigCommand::PlayMotion { motion }).await?;
    Ok(Json(MotionResponse {
        motion: snap.active_motion.or(Some(motion)),
        talking: snap.talking,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParamsPatchRequest {
    #[serde(default)]
    params: BTreeMap<String, Option<f64>>,
    #[serde(default)]
    pin: Option<bool>,
    #[serde(default)]
    mode: Option<String>,
}

#[derive(Serialize)]
struct ParamsPatchResponse {
    params: ravatar_rig::RigParams,
    pins: BTreeMap<String, f64>,
    mode: RigMode,
}

async fn patch_params(
    State(ctx): State<ApiContext>,
    ApiJson(req): ApiJson<ParamsPatchRequest>,
) -> Result<Json<ParamsPatchResponse>, ApiError> {
    let mode = match req.mode {
        Some(ref s) => Some(RigMode::parse(s).ok_or_else(|| {
            ApiError::bad_request("invalid_mode", format!("unknown rig mode: {s}"))
        })?),
        None => None,
    };

    let mut updates = Vec::with_capacity(req.params.len());
    for (name, maybe_val) in req.params {
        let key = ParamKey::parse(&name).ok_or_else(|| {
            ApiError::bad_request("invalid_param", format!("unknown parameter: {name}"))
        })?;
        let checked = match maybe_val {
            Some(v) => {
                let (lo, hi) = key.range();
                Some(check_range(v, lo, hi, &name)?)
            }
            None => None,
        };
        updates.push((key, checked));
    }

    let snap = ctx
        .dispatch(RigCommand::PatchParams {
            updates,
            pin: req.pin,
            mode,
        })
        .await?;
    Ok(Json(ParamsPatchResponse {
        params: snap.params,
        pins: snap.pins,
        mode: snap.mode,
    }))
}

#[derive(Deserialize)]
struct PinsQuery {
    keys: Option<String>,
}

#[derive(Serialize)]
struct PinsResponse {
    pins: BTreeMap<String, f64>,
}

async fn delete_pins(
    State(ctx): State<ApiContext>,
    Query(query): Query<PinsQuery>,
) -> Result<Json<PinsResponse>, ApiError> {
    let keys = match query.keys {
        Some(raw) => {
            let mut parsed = Vec::new();
            for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let key = ParamKey::parse(item).ok_or_else(|| {
                    ApiError::bad_request("invalid_param", format!("unknown parameter: {item}"))
                })?;
                parsed.push(key);
            }
            Some(parsed)
        }
        None => None,
    };

    let snap = ctx.dispatch(RigCommand::ClearPins { keys }).await?;
    Ok(Json(PinsResponse { pins: snap.pins }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsPatchRequest {
    breath: Option<f64>,
    physics: Option<f64>,
    hair: Option<f64>,
    wind: Option<f64>,
}

#[derive(Serialize)]
struct SettingsResponse {
    settings: ravatar_rig::RigSettings,
}

async fn patch_settings(
    State(ctx): State<ApiContext>,
    ApiJson(req): ApiJson<SettingsPatchRequest>,
) -> Result<Json<SettingsResponse>, ApiError> {
    let mut updates = Vec::new();
    for (key, val) in [
        (SettingKey::Breath, req.breath),
        (SettingKey::Physics, req.physics),
        (SettingKey::Hair, req.hair),
        (SettingKey::Wind, req.wind),
    ] {
        if let Some(v) = val {
            let (lo, hi) = key.api_range();
            updates.push((key, check_range(v, lo, hi, key.as_str())?));
        }
    }
    let snap = ctx.dispatch(RigCommand::PatchSettings { updates }).await?;
    Ok(Json(SettingsResponse {
        settings: snap.settings,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TogglesPatchRequest {
    mode: Option<String>,
    blink: Option<bool>,
    breath: Option<bool>,
    physics: Option<bool>,
    idle: Option<bool>,
    wire: Option<bool>,
    layers: Option<bool>,
    bg: Option<String>,
    global_cursor: Option<bool>,
}

#[derive(Serialize)]
struct TogglesResponse {
    mode: RigMode,
    auto: ravatar_rig::AutoFlags,
    wire: bool,
    layers: bool,
    bg: BackgroundMode,
    global_cursor: bool,
}

async fn patch_toggles(
    State(ctx): State<ApiContext>,
    ApiJson(req): ApiJson<TogglesPatchRequest>,
) -> Result<Json<TogglesResponse>, ApiError> {
    let mode = match req.mode {
        Some(ref s) => Some(RigMode::parse(s).ok_or_else(|| {
            ApiError::bad_request("invalid_mode", format!("unknown rig mode: {s}"))
        })?),
        None => None,
    };
    let bg = match req.bg {
        Some(ref s) => Some(BackgroundMode::parse(s).ok_or_else(|| {
            ApiError::bad_request("invalid_bg", format!("unknown background mode: {s}"))
        })?),
        None => None,
    };

    let snap = ctx
        .dispatch(RigCommand::PatchToggles {
            mode,
            blink: req.blink,
            breath: req.breath,
            physics: req.physics,
            idle: req.idle,
            wire: req.wire,
            layers: req.layers,
            bg,
            global_cursor: req.global_cursor,
        })
        .await?;

    Ok(Json(TogglesResponse {
        mode: snap.mode,
        auto: snap.auto,
        wire: snap.wire,
        layers: snap.layers,
        bg: snap.bg,
        global_cursor: snap.window.global_cursor,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartPatchRequest {
    visible: bool,
}

#[derive(Serialize)]
struct PartPatchResponse {
    id: String,
    visible: bool,
}

async fn patch_part(
    State(ctx): State<ApiContext>,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<PartPatchRequest>,
) -> Result<Json<PartPatchResponse>, ApiError> {
    let snap = ctx
        .dispatch(RigCommand::SetPartVisible {
            part_id: id.clone(),
            visible: req.visible,
        })
        .await?;
    let visible = snap
        .parts
        .iter()
        .find(|p| p.id == id)
        .map_or(req.visible, |p| p.visible);
    Ok(Json(PartPatchResponse { id, visible }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TalkRequest {
    talking: Option<bool>,
    open: Option<f64>,
    form: Option<f64>,
    ttl_ms: Option<u64>,
}

#[derive(Serialize)]
struct TalkResponse {
    talking: bool,
    live_talk_open: f64,
}

async fn post_talk(
    State(ctx): State<ApiContext>,
    ApiJson(req): ApiJson<TalkRequest>,
) -> Result<Json<TalkResponse>, ApiError> {
    if req.talking.is_none() && req.open.is_none() {
        return Err(ApiError::bad_request(
            "invalid_talk_request",
            "provide either `talking` or `open`",
        ));
    }
    if req.talking.is_some() && req.open.is_some() {
        return Err(ApiError::bad_request(
            "invalid_talk_request",
            "provide either `talking` or `open`, not both",
        ));
    }

    let snap = if let Some(talking) = req.talking {
        ctx.dispatch(RigCommand::SetTalking { talking }).await?
    } else {
        let open = check_range(req.open.unwrap_or(0.0), 0.0, 1.0, "open")?;
        let form = match req.form {
            Some(f) => Some(check_range(f, -1.0, 1.0, "form")?),
            None => None,
        };
        let ttl_ms = req.ttl_ms.unwrap_or(200);
        if ttl_ms == 0 || ttl_ms > 30_000 {
            return Err(ApiError::bad_request(
                "out_of_range",
                "ttl_ms must be between 1 and 30000",
            ));
        }
        ctx.dispatch(RigCommand::SetLiveTalk { open, form, ttl_ms })
            .await?
    };

    Ok(Json(TalkResponse {
        talking: snap.talking,
        live_talk_open: snap.live_talk_open,
    }))
}

async fn patch_window(
    State(ctx): State<ApiContext>,
    ApiJson(patch): ApiJson<WindowPatch>,
) -> Result<Json<crate::state::WindowState>, ApiError> {
    if let Some(w) = patch.width
        && !(160..=4096).contains(&w)
    {
        return Err(ApiError::bad_request(
            "out_of_range",
            "window width must be between 160 and 4096",
        ));
    }
    if let Some(h) = patch.height
        && !(160..=4096).contains(&h)
    {
        return Err(ApiError::bad_request(
            "out_of_range",
            "window height must be between 160 and 4096",
        ));
    }
    if let Some(z) = patch.zoom {
        check_range(z, 0.6, 3.0, "zoom")?;
    }
    if let Some(px) = patch.pan_x {
        check_finite(px, "pan_x")?;
    }
    if let Some(py) = patch.pan_y {
        check_finite(py, "pan_y")?;
    }

    let snap = ctx.dispatch(RigCommand::PatchWindow(patch)).await?;
    Ok(Json(snap.window))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PointerRequest {
    nx: Option<f64>,
    ny: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    #[serde(default)]
    clear: bool,
}

#[derive(Serialize)]
struct PointerResponse {
    pointer: Option<crate::state::PointerSnapshot>,
}

async fn post_pointer(
    State(ctx): State<ApiContext>,
    ApiJson(req): ApiJson<PointerRequest>,
) -> Result<Json<PointerResponse>, ApiError> {
    let patch = if req.clear {
        PointerPatch::Clear
    } else if let (Some(nx), Some(ny)) = (req.nx, req.ny) {
        PointerPatch::Normalized([
            check_range(nx, -1.0, 1.0, "nx")?,
            check_range(ny, -1.0, 1.0, "ny")?,
        ])
    } else if let (Some(x), Some(y)) = (req.x, req.y) {
        PointerPatch::Screen([check_finite(x, "x")?, check_finite(y, "y")?])
    } else {
        return Err(ApiError::bad_request(
            "invalid_pointer",
            "provide `clear: true`, (`nx`, `ny`), or (`x`, `y`)",
        ));
    };

    let snap = ctx.dispatch(RigCommand::SetPointer(patch)).await?;
    Ok(Json(PointerResponse {
        pointer: snap.pointer,
    }))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ResetRequest {
    view: Option<bool>,
    params: Option<bool>,
}

async fn post_reset(
    State(ctx): State<ApiContext>,
    ApiJson(req): ApiJson<ResetRequest>,
) -> Result<Json<RigSnapshot>, ApiError> {
    let view = req.view.unwrap_or(true);
    let params = req.params.unwrap_or(true);
    let snap = ctx.dispatch(RigCommand::Reset { view, params }).await?;
    Ok(Json(snap))
}
