use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use ravartar_core::grpc::proto::ravatar_client::RavatarClient;
use ravartar_core::grpc::proto::{
    ClearPinsRequest, GetModelRequest, GetStateRequest, HealthRequest, ListCharactersRequest,
    ParamUpdate, PatchParamsRequest, PatchSettingsRequest, PatchTogglesRequest, PatchWindowRequest,
    PlayMotionRequest, ResetRequest, SetExpressionRequest, SetPartVisibleRequest,
    SetPointerRequest, SwitchCharacterRequest, TalkFrame, TalkRequest, WatchStateRequest,
};
use ravartar_core::headless::spawn_headless_worker;
use ravartar_core::{ApiContext, AppConfig, CharacterModel, GrpcServer, NoopNotifier};
use tonic::metadata::MetadataValue;
use tonic::transport::Channel;
use tonic::{Code, Request};

fn gopher_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/characters/go-gopher")
}

fn context(worker: &ravartar_core::headless::HeadlessWorker, token: Option<String>) -> ApiContext {
    ApiContext {
        version: "0.1.0".to_owned(),
        headless: true,
        model_summary: Arc::clone(&worker.model_summary),
        characters: Arc::clone(&worker.characters),
        search_roots: worker.search_roots.clone(),
        snapshot: Arc::clone(&worker.snapshot),
        cmd_tx: worker.cmd_tx.clone(),
        notifier: Arc::new(NoopNotifier),
        auth_token: token,
        cors_enabled: false,
    }
}

async fn connect(addr: SocketAddr) -> RavatarClient<Channel> {
    let endpoint = format!("http://{addr}");
    RavatarClient::connect(endpoint)
        .await
        .expect("connect gRPC client")
}

fn with_token<T>(mut request: Request<T>, token: &str) -> Request<T> {
    let value: MetadataValue<_> = format!("Bearer {token}").parse().expect("metadata");
    request.metadata_mut().insert("authorization", value);
    request
}

#[tokio::test]
async fn grpc_covers_rest_surface_and_streams() {
    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    let worker = spawn_headless_worker(model, AppConfig::default());
    let ctx = context(&worker, None);
    let server = tokio::task::spawn_blocking(move || {
        GrpcServer::start("127.0.0.1:0".parse().expect("ephemeral addr"), ctx)
    })
    .await
    .expect("join gRPC start")
    .expect("start gRPC server");
    let mut client = connect(server.local_addr).await;

    let health = client
        .health(HealthRequest {})
        .await
        .expect("health")
        .into_inner();
    assert_eq!(health.status, "ok");
    assert_eq!(health.character, "go-gopher");
    assert!(health.headless);

    let model = client
        .get_model(GetModelRequest {})
        .await
        .expect("model")
        .into_inner();
    assert_eq!(model.parts.len(), 10);
    assert!(model.landmarks.is_some());

    let characters = client
        .list_characters(ListCharactersRequest {})
        .await
        .expect("characters")
        .into_inner();
    assert_eq!(characters.active, "go-gopher");
    assert!(
        characters
            .characters
            .iter()
            .any(|entry| entry.slug == "go-gopher")
    );

    let switched = client
        .switch_character(SwitchCharacterRequest {
            character: "go-gopher".to_owned(),
        })
        .await
        .expect("switch character")
        .into_inner();
    assert_eq!(switched.character, "go-gopher");

    let missing = client
        .switch_character(SwitchCharacterRequest {
            character: "definitely-missing-char".to_owned(),
        })
        .await
        .expect_err("unknown character");
    assert_eq!(missing.code(), Code::NotFound);

    let state = client
        .get_state(GetStateRequest {})
        .await
        .expect("state")
        .into_inner();
    assert_eq!(state.character, "go-gopher");
    assert!(state.params.is_some());

    let expr = client
        .set_expression(SetExpressionRequest {
            name: "smile".to_owned(),
            duration_ms: None,
        })
        .await
        .expect("expression")
        .into_inner();
    assert_eq!(expr.expr, "smile");

    let bad_expr = client
        .set_expression(SetExpressionRequest {
            name: "nonexistent".to_owned(),
            duration_ms: None,
        })
        .await
        .expect_err("invalid expression");
    assert_eq!(bad_expr.code(), Code::InvalidArgument);
    assert_eq!(
        bad_expr
            .metadata()
            .get("x-ravartar-error-code")
            .and_then(|value| value.to_str().ok()),
        Some("invalid_expression")
    );

    let motion = client
        .play_motion(PlayMotionRequest {
            name: "nod".to_owned(),
        })
        .await
        .expect("motion")
        .into_inner();
    assert_eq!(motion.motion.as_deref(), Some("nod"));

    let params = client
        .patch_params(PatchParamsRequest {
            params: vec![ParamUpdate {
                name: "ax".to_owned(),
                value: Some(0.4),
            }],
            pin: Some(true),
            mode: Some("manual".to_owned()),
        })
        .await
        .expect("params")
        .into_inner();
    assert_eq!(params.mode, "manual");
    assert_eq!(params.pins.get("ax").copied(), Some(0.4));

    let cleared = client
        .clear_pins(ClearPinsRequest {
            keys: vec!["ax".to_owned()],
        })
        .await
        .expect("clear pins")
        .into_inner();
    assert!(!cleared.pins.contains_key("ax"));

    let settings = client
        .patch_settings(PatchSettingsRequest {
            breath: None,
            physics: None,
            hair: None,
            wind: Some(1.1),
        })
        .await
        .expect("settings")
        .into_inner();
    assert_eq!(settings.settings.expect("settings").wind, 1.1);

    let toggles = client
        .patch_toggles(PatchTogglesRequest {
            mode: None,
            blink: Some(false),
            breath: None,
            physics: None,
            idle: None,
            wire: Some(true),
            layers: None,
            bg: Some("dark".to_owned()),
            global_cursor: None,
        })
        .await
        .expect("toggles")
        .into_inner();
    assert!(toggles.wire);
    assert_eq!(toggles.bg, "dark");
    assert!(!toggles.auto.expect("auto").blink);

    let part = client
        .set_part_visible(SetPartVisibleRequest {
            id: "santa_hat".to_owned(),
            visible: false,
        })
        .await
        .expect("part visibility")
        .into_inner();
    assert_eq!(part.id, "santa_hat");
    assert!(!part.visible);

    let unknown_part = client
        .set_part_visible(SetPartVisibleRequest {
            id: "does_not_exist".to_owned(),
            visible: false,
        })
        .await
        .expect_err("unknown part");
    assert_eq!(unknown_part.code(), Code::NotFound);

    let talk = client
        .talk(TalkRequest {
            talking: None,
            open: Some(0.65),
            form: Some(0.2),
            ttl_ms: Some(180),
        })
        .await
        .expect("talk")
        .into_inner();
    assert!((talk.live_talk_open - 0.65).abs() < 1e-6);

    let streamed = client
        .stream_talk(tokio_stream::iter([
            TalkFrame {
                open: 0.2,
                form: Some(0.1),
                ttl_ms: Some(400),
            },
            TalkFrame {
                open: 0.8,
                form: None,
                ttl_ms: Some(400),
            },
        ]))
        .await
        .expect("stream talk")
        .into_inner();
    assert!((streamed.live_talk_open - 0.8).abs() < 1e-6);

    let window = client
        .patch_window(PatchWindowRequest {
            transparent_overlay: Some(true),
            click_through: Some(true),
            always_on_top: Some(true),
            visible: None,
            global_cursor: None,
            control_panel_open: None,
            x: None,
            y: None,
            width: None,
            height: None,
            zoom: Some(1.1),
            pan_x: None,
            pan_y: None,
            ignore_keyboard: Some(true),
            ignore_mouse_follow: Some(true),
        })
        .await
        .expect("window")
        .into_inner();
    assert!(window.click_through);
    assert!(window.ignore_keyboard);
    assert!(window.ignore_mouse_follow);
    assert!((window.zoom - 1.1).abs() < 1e-6);

    let pointer = client
        .set_pointer(SetPointerRequest {
            nx: Some(0.4),
            ny: Some(-0.2),
            x: None,
            y: None,
            clear: false,
        })
        .await
        .expect("pointer")
        .into_inner();
    assert_eq!(pointer.pointer.expect("pointer").kind, "normalized");

    let mut watch = client
        .watch_state(WatchStateRequest { interval_ms: 20 })
        .await
        .expect("watch state")
        .into_inner();
    let watched = tokio::time::timeout(Duration::from_secs(2), watch.message())
        .await
        .expect("watch timeout")
        .expect("watch message")
        .expect("watch state payload");
    assert_eq!(watched.character, "go-gopher");
    drop(watch);

    let reset = client
        .reset(ResetRequest {
            view: Some(true),
            params: Some(true),
        })
        .await
        .expect("reset")
        .into_inner();
    assert_eq!(reset.window.expect("window").zoom, 1.0);

    tokio::task::spawn_blocking(move || server.shutdown())
        .await
        .expect("join gRPC shutdown");
    worker.stop_flag.store(true, Ordering::SeqCst);
    let _ = worker.handle.join();
}

#[tokio::test]
async fn grpc_bearer_auth_enforced_except_health() {
    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    let worker = spawn_headless_worker(model, AppConfig::default());
    let ctx = context(&worker, Some("secret-token-123".to_owned()));
    let server = tokio::task::spawn_blocking(move || {
        GrpcServer::start("127.0.0.1:0".parse().expect("ephemeral addr"), ctx)
    })
    .await
    .expect("join gRPC start")
    .expect("start gRPC server");
    let mut client = connect(server.local_addr).await;

    client.health(HealthRequest {}).await.expect("health");

    let missing = client
        .get_state(GetStateRequest {})
        .await
        .expect_err("missing token");
    assert_eq!(missing.code(), Code::Unauthenticated);

    let wrong = client
        .get_state(with_token(Request::new(GetStateRequest {}), "wrong"))
        .await
        .expect_err("wrong token");
    assert_eq!(wrong.code(), Code::Unauthenticated);

    let state = client
        .get_state(with_token(
            Request::new(GetStateRequest {}),
            "secret-token-123",
        ))
        .await
        .expect("authorized state")
        .into_inner();
    assert_eq!(state.character, "go-gopher");

    tokio::task::spawn_blocking(move || server.shutdown())
        .await
        .expect("join gRPC shutdown");
    worker.stop_flag.store(true, Ordering::SeqCst);
    let _ = worker.handle.join();
}
