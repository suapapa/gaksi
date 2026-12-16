use std::pin::Pin;
use std::time::Duration;

use axum::http::StatusCode;
use ravatar_rig::{
    BackgroundMode, ExpressionId, Landmarks, LocalizedText, ModelMeta, MotionId, ParamKey,
    PartRole, Point2, Radii, Rect, RigMode, RigParams, RigSettings, SettingKey, Tuning,
};
use tokio::sync::mpsc;
use tokio_stream::Stream;
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status};

use super::proto::ravatar_server::{Ravatar, RavatarServer};
use super::proto::{
    self, AutoFlags, Character, ClearPinsRequest, ClearPinsResponse, GetModelRequest,
    GetStateRequest, HealthRequest, HealthResponse, ListCharactersRequest, ListCharactersResponse,
    Model, PatchParamsRequest, PatchParamsResponse, PatchSettingsRequest, PatchSettingsResponse,
    PatchTogglesRequest, PatchTogglesResponse, PatchWindowRequest, PlayMotionRequest,
    PlayMotionResponse, Pointer, ResetRequest, SetExpressionRequest, SetExpressionResponse,
    SetPartVisibleRequest, SetPartVisibleResponse, SetPointerRequest, SetPointerResponse, State,
    SwitchCharacterRequest, SwitchCharacterResponse, TalkFrame, TalkRequest, TalkResponse,
    WatchStateRequest, WindowState,
};
use crate::api::{ApiContext, ApiError, list_characters};
use crate::config::WindowDragMode;
use crate::model::CharacterEntry;
use crate::state::{
    ModelSummary, PointerPatch, PointerSnapshot, RigCommand, RigSnapshot, WindowPatch,
};

pub struct RavatarGrpc {
    ctx: ApiContext,
}

impl RavatarGrpc {
    pub fn new(ctx: ApiContext) -> Self {
        Self { ctx }
    }

    pub fn into_server(self) -> RavatarServer<Self> {
        RavatarServer::new(self)
    }

    fn authorize<T>(&self, request: &Request<T>) -> Result<(), Status> {
        let Some(expected) = self.ctx.auth_token.as_deref() else {
            return Ok(());
        };
        let valid = request
            .metadata()
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .and_then(|raw| raw.strip_prefix("Bearer "))
            .is_some_and(|token| token == expected);
        if valid {
            Ok(())
        } else {
            Err(status_from(ApiError::unauthorized(
                "missing or invalid bearer token",
            )))
        }
    }

    fn snapshot(&self) -> Result<RigSnapshot, Status> {
        self.ctx
            .snapshot
            .read()
            .map_err(|_| status_from(ApiError::internal("snapshot lock poisoned")))
            .map(|guard| guard.clone())
    }

    fn model_summary(&self) -> Result<ModelSummary, Status> {
        self.ctx
            .model_summary
            .read()
            .map_err(|_| status_from(ApiError::internal("model summary lock poisoned")))
            .map(|guard| guard.clone())
    }
}

fn status_from(err: ApiError) -> Status {
    let code = match err.status_code() {
        StatusCode::BAD_REQUEST => tonic::Code::InvalidArgument,
        StatusCode::UNAUTHORIZED => tonic::Code::Unauthenticated,
        StatusCode::NOT_FOUND => tonic::Code::NotFound,
        _ => tonic::Code::Internal,
    };
    let mut status = Status::new(code, format!("{}: {}", err.code(), err.message()));
    if let Ok(value) = err.code().parse() {
        status.metadata_mut().insert("x-ravatar-error-code", value);
    }
    status
}

fn check_finite(val: f64, name: &str) -> Result<f64, Status> {
    if !val.is_finite() {
        return Err(status_from(ApiError::bad_request(
            "non_finite_float",
            format!("parameter `{name}` must be a finite number"),
        )));
    }
    Ok(val)
}

fn check_range(val: f64, lo: f64, hi: f64, name: &str) -> Result<f64, Status> {
    let v = check_finite(val, name)?;
    if v < lo || v > hi {
        return Err(status_from(ApiError::bad_request(
            "out_of_range",
            format!("parameter `{name}`={v} out of valid range [{lo}, {hi}]"),
        )));
    }
    Ok(v)
}

fn rect(value: Rect) -> proto::Rect {
    proto::Rect {
        x: value.x,
        y: value.y,
        w: value.w,
        h: value.h,
    }
}

fn point(value: Point2) -> proto::Point {
    proto::Point {
        x: value.x,
        y: value.y,
    }
}

fn radii(value: Radii) -> proto::Radii {
    proto::Radii {
        rx: value.rx,
        ry: value.ry,
    }
}

fn localized(value: &LocalizedText) -> proto::LocalizedText {
    proto::LocalizedText {
        ko: value.ko.clone(),
        zh: value.zh.clone(),
        en: value.en.clone(),
        ja: value.ja.clone(),
    }
}

fn params(value: RigParams) -> proto::RigParams {
    proto::RigParams {
        ax: value.ax,
        ay: value.ay,
        az: value.az,
        bx: value.bx,
        bz: value.bz,
        eye_l: value.eye_l,
        eye_r: value.eye_r,
        ebx: value.ebx,
        eby: value.eby,
        brow_y: value.brow_y,
        brow_a: value.brow_a,
        m_open: value.m_open,
        m_form: value.m_form,
        cheek: value.cheek,
    }
}

fn settings(value: RigSettings) -> proto::RigSettings {
    proto::RigSettings {
        breath: value.breath,
        physics: value.physics,
        hair: value.hair,
        wind: value.wind,
    }
}

fn auto_flags(value: ravatar_rig::AutoFlags) -> AutoFlags {
    AutoFlags {
        blink: value.blink,
        breath: value.breath,
        idle: value.idle,
        physics: value.physics,
    }
}

fn window_state(value: &crate::state::WindowState) -> WindowState {
    WindowState {
        transparent_overlay: value.transparent_overlay,
        click_through: value.click_through,
        always_on_top: value.always_on_top,
        visible: value.visible,
        global_cursor: value.global_cursor,
        control_panel_open: value.control_panel_open,
        window_drag_mode: match value.window_drag_mode {
            WindowDragMode::Window => "window",
            WindowDragMode::Pan => "pan",
        }
        .to_owned(),
        x: value.x,
        y: value.y,
        width: value.width,
        height: value.height,
        zoom: value.zoom,
        pan_x: value.pan_x,
        pan_y: value.pan_y,
        ignore_keyboard: value.ignore_keyboard,
        ignore_mouse_follow: value.ignore_mouse_follow,
    }
}

fn pointer(value: PointerSnapshot) -> Pointer {
    match value {
        PointerSnapshot::Screen { x, y } => Pointer {
            kind: "screen".to_owned(),
            x,
            y,
            nx: 0.0,
            ny: 0.0,
        },
        PointerSnapshot::Normalized { nx, ny } => Pointer {
            kind: "normalized".to_owned(),
            x: 0.0,
            y: 0.0,
            nx,
            ny,
        },
    }
}

fn role_name(role: &PartRole) -> String {
    role.as_str().to_owned()
}

fn state_from(snapshot: &RigSnapshot) -> State {
    State {
        character: snapshot.character.clone(),
        language: snapshot.language.clone(),
        mode: snapshot.mode.as_str().to_owned(),
        expr: snapshot.expr.as_str().to_owned(),
        react_expr: snapshot.react_expr.map(|expr| expr.as_str().to_owned()),
        active_motion: snapshot
            .active_motion
            .map(|motion| motion.as_str().to_owned()),
        talking: snapshot.talking,
        live_talk_open: snapshot.live_talk_open,
        params: Some(params(snapshot.params)),
        pins: snapshot.pins.iter().map(|(k, v)| (k.clone(), *v)).collect(),
        settings: Some(settings(snapshot.settings)),
        auto: Some(auto_flags(snapshot.auto)),
        wire: snapshot.wire,
        layers: snapshot.layers,
        explode: snapshot.explode,
        bg: snapshot.bg.as_str().to_owned(),
        window: Some(window_state(&snapshot.window)),
        pointer: snapshot.pointer.map(pointer),
        parts: snapshot
            .parts
            .iter()
            .map(|part| proto::PartVisibility {
                id: part.id.clone(),
                role: role_name(&part.role),
                z: part.z,
                visible: part.visible,
                crop: Some(rect(part.crop)),
                label: part.label.as_ref().map(localized),
                optional: part.optional,
            })
            .collect(),
        fps: snapshot.fps,
    }
}

fn landmarks(value: &Landmarks) -> proto::Landmarks {
    proto::Landmarks {
        head: Some(rect(value.head)),
        head_center: Some(point(value.head_center)),
        face: Some(radii(value.face)),
        head_pivot: Some(point(value.head_pivot)),
        eye_line: value.eye_line,
        eye_l: value.eye_l.map(rect),
        eye_r: value.eye_r.map(rect),
        iris_l: value.iris_l.map(rect),
        iris_r: value.iris_r.map(rect),
        brow_l: value.brow_l.map(rect),
        brow_r: value.brow_r.map(rect),
        closed_l: value.closed_l.map(rect),
        closed_r: value.closed_r.map(rect),
        mouth: value.mouth.map(rect),
        mouth_open: value.mouth_open.map(rect),
        nose: value.nose.map(rect),
        body: value.body.map(rect),
        neck_y: value.neck_y,
        hair_top: value.hair_top,
        front_hair: value.front_hair.map(rect),
        back_hair: value.back_hair.map(rect),
    }
}

fn meta(value: &ModelMeta) -> proto::ModelMeta {
    proto::ModelMeta {
        name: value.name.as_ref().map(localized),
        intro: value.intro.as_ref().map(localized),
        generated_by: value.generated_by.clone(),
        tier: value.tier.clone(),
    }
}

fn tuning(value: Tuning) -> proto::Tuning {
    proto::Tuning {
        head_turn: value.head_turn,
        hair_swing: value.hair_swing,
        breath: value.breath,
    }
}

fn model_from(summary: &ModelSummary) -> Model {
    Model {
        schema: summary.schema.clone(),
        width: summary.width,
        height: summary.height,
        meta: Some(meta(&summary.meta)),
        landmarks: Some(landmarks(&summary.landmarks)),
        tuning: Some(tuning(summary.tuning)),
        parts: summary
            .parts
            .iter()
            .map(|part| proto::PartSummary {
                id: part.id.clone(),
                role: role_name(&part.role),
                z: part.z,
                crop: Some(rect(part.crop)),
                label: part.label.as_ref().map(localized),
                optional: part.optional,
            })
            .collect(),
    }
}

fn character_from(entry: &CharacterEntry) -> Character {
    Character {
        slug: entry.slug.clone(),
        dir: entry.dir.display().to_string(),
        name: entry.name.as_ref().map(localized),
        intro: entry.intro.as_ref().map(localized),
    }
}

async fn apply_talk(ctx: &ApiContext, req: TalkRequest) -> Result<TalkResponse, Status> {
    if req.talking.is_none() && req.open.is_none() {
        return Err(status_from(ApiError::bad_request(
            "invalid_talk_request",
            "provide either `talking` or `open`",
        )));
    }
    if req.talking.is_some() && req.open.is_some() {
        return Err(status_from(ApiError::bad_request(
            "invalid_talk_request",
            "provide either `talking` or `open`, not both",
        )));
    }

    let snap = if let Some(talking) = req.talking {
        ctx.dispatch(RigCommand::SetTalking { talking })
            .await
            .map_err(status_from)?
    } else {
        apply_live_talk(ctx, req.open.unwrap_or(0.0), req.form, req.ttl_ms).await?
    };

    Ok(TalkResponse {
        talking: snap.talking,
        live_talk_open: snap.live_talk_open,
    })
}

async fn apply_live_talk(
    ctx: &ApiContext,
    open: f64,
    form: Option<f64>,
    ttl_ms: Option<u64>,
) -> Result<RigSnapshot, Status> {
    let open = check_range(open, 0.0, 1.0, "open")?;
    let form = match form {
        Some(f) => Some(check_range(f, -1.0, 1.0, "form")?),
        None => None,
    };
    let ttl_ms = ttl_ms.unwrap_or(200);
    if ttl_ms == 0 || ttl_ms > 30_000 {
        return Err(status_from(ApiError::bad_request(
            "out_of_range",
            "ttl_ms must be between 1 and 30000",
        )));
    }
    ctx.dispatch(RigCommand::SetLiveTalk { open, form, ttl_ms })
        .await
        .map_err(status_from)
}

#[tonic::async_trait]
impl Ravatar for RavatarGrpc {
    async fn health(
        &self,
        _request: Request<HealthRequest>,
    ) -> Result<Response<HealthResponse>, Status> {
        let character = self.snapshot()?.character;
        Ok(Response::new(HealthResponse {
            status: "ok".to_owned(),
            version: self.ctx.version.clone(),
            character,
            headless: self.ctx.headless,
        }))
    }

    async fn get_state(
        &self,
        request: Request<GetStateRequest>,
    ) -> Result<Response<State>, Status> {
        self.authorize(&request)?;
        Ok(Response::new(state_from(&self.snapshot()?)))
    }

    async fn get_model(
        &self,
        request: Request<GetModelRequest>,
    ) -> Result<Response<Model>, Status> {
        self.authorize(&request)?;
        Ok(Response::new(model_from(&self.model_summary()?)))
    }

    async fn list_characters(
        &self,
        request: Request<ListCharactersRequest>,
    ) -> Result<Response<ListCharactersResponse>, Status> {
        self.authorize(&request)?;
        let (active, characters) = list_characters(&self.ctx).map_err(status_from)?;
        Ok(Response::new(ListCharactersResponse {
            active,
            characters: characters.iter().map(character_from).collect(),
        }))
    }

    async fn switch_character(
        &self,
        request: Request<SwitchCharacterRequest>,
    ) -> Result<Response<SwitchCharacterResponse>, Status> {
        self.authorize(&request)?;
        let snap = self
            .ctx
            .dispatch_with_timeout(
                RigCommand::SwitchCharacter {
                    character: request.into_inner().character,
                },
                Duration::from_secs(5),
            )
            .await
            .map_err(status_from)?;
        Ok(Response::new(SwitchCharacterResponse {
            character: snap.character,
            model: Some(model_from(&self.model_summary()?)),
        }))
    }

    async fn set_expression(
        &self,
        request: Request<SetExpressionRequest>,
    ) -> Result<Response<SetExpressionResponse>, Status> {
        self.authorize(&request)?;
        let req = request.into_inner();
        let expr = ExpressionId::parse(&req.name).ok_or_else(|| {
            status_from(ApiError::bad_request(
                "invalid_expression",
                format!("unknown expression: {}", req.name),
            ))
        })?;
        if req.duration_ms == Some(0) {
            return Err(status_from(ApiError::bad_request(
                "invalid_duration",
                "duration_ms must be > 0",
            )));
        }
        let snap = self
            .ctx
            .dispatch(RigCommand::SetExpression {
                expr,
                duration_ms: req.duration_ms,
            })
            .await
            .map_err(status_from)?;
        Ok(Response::new(SetExpressionResponse {
            expr: snap.expr.as_str().to_owned(),
            react_expr: snap.react_expr.map(|value| value.as_str().to_owned()),
        }))
    }

    async fn play_motion(
        &self,
        request: Request<PlayMotionRequest>,
    ) -> Result<Response<PlayMotionResponse>, Status> {
        self.authorize(&request)?;
        let name = request.into_inner().name;
        let motion = MotionId::parse(&name).ok_or_else(|| {
            status_from(ApiError::bad_request(
                "invalid_motion",
                format!("unknown motion: {name}"),
            ))
        })?;
        let snap = self
            .ctx
            .dispatch(RigCommand::PlayMotion { motion })
            .await
            .map_err(status_from)?;
        Ok(Response::new(PlayMotionResponse {
            motion: snap
                .active_motion
                .or(Some(motion))
                .map(|value| value.as_str().to_owned()),
            talking: snap.talking,
        }))
    }

    async fn patch_params(
        &self,
        request: Request<PatchParamsRequest>,
    ) -> Result<Response<PatchParamsResponse>, Status> {
        self.authorize(&request)?;
        let req = request.into_inner();
        let mode = match req.mode {
            Some(ref s) => Some(RigMode::parse(s).ok_or_else(|| {
                status_from(ApiError::bad_request(
                    "invalid_mode",
                    format!("unknown rig mode: {s}"),
                ))
            })?),
            None => None,
        };

        let mut updates = Vec::with_capacity(req.params.len());
        for update in req.params {
            let key = ParamKey::parse(&update.name).ok_or_else(|| {
                status_from(ApiError::bad_request(
                    "invalid_param",
                    format!("unknown parameter: {}", update.name),
                ))
            })?;
            let checked = match update.value {
                Some(v) => {
                    let (lo, hi) = key.range();
                    Some(check_range(v, lo, hi, &update.name)?)
                }
                None => None,
            };
            updates.push((key, checked));
        }

        let snap = self
            .ctx
            .dispatch(RigCommand::PatchParams {
                updates,
                pin: req.pin,
                mode,
            })
            .await
            .map_err(status_from)?;
        Ok(Response::new(PatchParamsResponse {
            params: Some(params(snap.params)),
            pins: snap.pins.into_iter().collect(),
            mode: snap.mode.as_str().to_owned(),
        }))
    }

    async fn clear_pins(
        &self,
        request: Request<ClearPinsRequest>,
    ) -> Result<Response<ClearPinsResponse>, Status> {
        self.authorize(&request)?;
        let keys = request.into_inner().keys;
        let parsed = if keys.is_empty() {
            None
        } else {
            let mut parsed = Vec::with_capacity(keys.len());
            for item in keys {
                let key = ParamKey::parse(item.trim()).ok_or_else(|| {
                    status_from(ApiError::bad_request(
                        "invalid_param",
                        format!("unknown parameter: {item}"),
                    ))
                })?;
                parsed.push(key);
            }
            Some(parsed)
        };
        let snap = self
            .ctx
            .dispatch(RigCommand::ClearPins { keys: parsed })
            .await
            .map_err(status_from)?;
        Ok(Response::new(ClearPinsResponse {
            pins: snap.pins.into_iter().collect(),
        }))
    }

    async fn patch_settings(
        &self,
        request: Request<PatchSettingsRequest>,
    ) -> Result<Response<PatchSettingsResponse>, Status> {
        self.authorize(&request)?;
        let req = request.into_inner();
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
        let snap = self
            .ctx
            .dispatch(RigCommand::PatchSettings { updates })
            .await
            .map_err(status_from)?;
        Ok(Response::new(PatchSettingsResponse {
            settings: Some(settings(snap.settings)),
        }))
    }

    async fn patch_toggles(
        &self,
        request: Request<PatchTogglesRequest>,
    ) -> Result<Response<PatchTogglesResponse>, Status> {
        self.authorize(&request)?;
        let req = request.into_inner();
        let mode = match req.mode {
            Some(ref s) => Some(RigMode::parse(s).ok_or_else(|| {
                status_from(ApiError::bad_request(
                    "invalid_mode",
                    format!("unknown rig mode: {s}"),
                ))
            })?),
            None => None,
        };
        let bg = match req.bg {
            Some(ref s) => Some(BackgroundMode::parse(s).ok_or_else(|| {
                status_from(ApiError::bad_request(
                    "invalid_bg",
                    format!("unknown background mode: {s}"),
                ))
            })?),
            None => None,
        };
        let snap = self
            .ctx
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
            .await
            .map_err(status_from)?;
        Ok(Response::new(PatchTogglesResponse {
            mode: snap.mode.as_str().to_owned(),
            auto: Some(auto_flags(snap.auto)),
            wire: snap.wire,
            layers: snap.layers,
            bg: snap.bg.as_str().to_owned(),
            global_cursor: snap.window.global_cursor,
        }))
    }

    async fn set_part_visible(
        &self,
        request: Request<SetPartVisibleRequest>,
    ) -> Result<Response<SetPartVisibleResponse>, Status> {
        self.authorize(&request)?;
        let req = request.into_inner();
        let snap = self
            .ctx
            .dispatch(RigCommand::SetPartVisible {
                part_id: req.id.clone(),
                visible: req.visible,
            })
            .await
            .map_err(status_from)?;
        let visible = snap
            .parts
            .iter()
            .find(|part| part.id == req.id)
            .map_or(req.visible, |part| part.visible);
        Ok(Response::new(SetPartVisibleResponse {
            id: req.id,
            visible,
        }))
    }

    async fn talk(&self, request: Request<TalkRequest>) -> Result<Response<TalkResponse>, Status> {
        self.authorize(&request)?;
        Ok(Response::new(
            apply_talk(&self.ctx, request.into_inner()).await?,
        ))
    }

    async fn patch_window(
        &self,
        request: Request<PatchWindowRequest>,
    ) -> Result<Response<WindowState>, Status> {
        self.authorize(&request)?;
        let req = request.into_inner();
        if let Some(w) = req.width
            && !(160..=4096).contains(&w)
        {
            return Err(status_from(ApiError::bad_request(
                "out_of_range",
                "window width must be between 160 and 4096",
            )));
        }
        if let Some(h) = req.height
            && !(160..=4096).contains(&h)
        {
            return Err(status_from(ApiError::bad_request(
                "out_of_range",
                "window height must be between 160 and 4096",
            )));
        }
        if let Some(z) = req.zoom {
            check_range(z, 0.6, 3.0, "zoom")?;
        }
        if let Some(px) = req.pan_x {
            check_finite(px, "pan_x")?;
        }
        if let Some(py) = req.pan_y {
            check_finite(py, "pan_y")?;
        }

        let patch = WindowPatch {
            transparent_overlay: req.transparent_overlay,
            click_through: req.click_through,
            always_on_top: req.always_on_top,
            visible: req.visible,
            global_cursor: req.global_cursor,
            control_panel_open: req.control_panel_open,
            x: req.x,
            y: req.y,
            width: req.width,
            height: req.height,
            zoom: req.zoom,
            pan_x: req.pan_x,
            pan_y: req.pan_y,
            ignore_keyboard: req.ignore_keyboard,
            ignore_mouse_follow: req.ignore_mouse_follow,
            ..Default::default()
        };
        let snap = self
            .ctx
            .dispatch(RigCommand::PatchWindow(patch))
            .await
            .map_err(status_from)?;
        Ok(Response::new(window_state(&snap.window)))
    }

    async fn set_pointer(
        &self,
        request: Request<SetPointerRequest>,
    ) -> Result<Response<SetPointerResponse>, Status> {
        self.authorize(&request)?;
        let req = request.into_inner();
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
            return Err(status_from(ApiError::bad_request(
                "invalid_pointer",
                "provide `clear: true`, (`nx`, `ny`), or (`x`, `y`)",
            )));
        };
        let snap = self
            .ctx
            .dispatch(RigCommand::SetPointer(patch))
            .await
            .map_err(status_from)?;
        Ok(Response::new(SetPointerResponse {
            pointer: snap.pointer.map(pointer),
        }))
    }

    async fn reset(&self, request: Request<ResetRequest>) -> Result<Response<State>, Status> {
        self.authorize(&request)?;
        let req = request.into_inner();
        let view = req.view.unwrap_or(true);
        let params_reset = req.params.unwrap_or(true);
        let snap = self
            .ctx
            .dispatch(RigCommand::Reset {
                view,
                params: params_reset,
            })
            .await
            .map_err(status_from)?;
        Ok(Response::new(state_from(&snap)))
    }

    type WatchStateStream = Pin<Box<dyn Stream<Item = Result<State, Status>> + Send>>;

    async fn watch_state(
        &self,
        request: Request<WatchStateRequest>,
    ) -> Result<Response<Self::WatchStateStream>, Status> {
        self.authorize(&request)?;
        let interval_ms = match request.into_inner().interval_ms {
            0 => 50,
            value => value.clamp(16, 1000),
        };
        let ctx = self.ctx.clone();
        let (tx, rx) = mpsc::channel(8);
        tokio::spawn(async move {
            let mut last: Option<RigSnapshot> = None;
            loop {
                let current = {
                    match ctx.snapshot.read() {
                        Ok(guard) => Ok(guard.clone()),
                        Err(_) => Err(()),
                    }
                };
                let current = match current {
                    Ok(snapshot) => snapshot,
                    Err(()) => {
                        let _ = tx
                            .send(Err(status_from(ApiError::internal(
                                "snapshot lock poisoned",
                            ))))
                            .await;
                        break;
                    }
                };
                let changed = last.as_ref() != Some(&current);
                if changed {
                    last = Some(current.clone());
                    if tx.send(Ok(state_from(&current))).await.is_err() {
                        break;
                    }
                }
                if tx.is_closed() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(u64::from(interval_ms))).await;
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn stream_talk(
        &self,
        request: Request<tonic::Streaming<TalkFrame>>,
    ) -> Result<Response<TalkResponse>, Status> {
        self.authorize(&request)?;
        let mut stream = request.into_inner();
        let mut last: Option<TalkResponse> = None;
        while let Some(frame) = stream.message().await? {
            let snap = apply_live_talk(&self.ctx, frame.open, frame.form, frame.ttl_ms).await?;
            last = Some(TalkResponse {
                talking: snap.talking,
                live_talk_open: snap.live_talk_open,
            });
        }
        last.map(Response::new).ok_or_else(|| {
            status_from(ApiError::bad_request(
                "invalid_talk_request",
                "provide at least one talk frame",
            ))
        })
    }
}
