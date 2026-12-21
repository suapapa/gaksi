use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use gaksi_core::headless::spawn_headless_worker;
use gaksi_core::{
    ApiContext, AppConfig, CharacterModel, CoreError, NoopNotifier, RigCommand, RigConfig,
    WindowDragMode, WindowPatch, WindowState, apply_command, build_router,
    character_search_roots_for_exe, character_slug_from_path, discover_characters,
    init_sim_from_config, is_character_archive_path, resolve_character_dir,
};
use gaksi_rig::{ExpressionId, MotionId, ParamKey, RigMode, SettingKey};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

fn gopher_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/characters/go-gopher")
}

fn copy_dir_all(src: &PathBuf, dst: &PathBuf) {
    std::fs::create_dir_all(dst).expect("create temp character dir");
    for entry in std::fs::read_dir(src).expect("read source character dir") {
        let entry = entry.expect("dir entry");
        let ty = entry.file_type().expect("file type");
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).expect("copy file");
        }
    }
}

async fn send_req(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(tok) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
    }
    let req = match body {
        Some(val) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(val.to_string()))
            .expect("valid request"),
        None => builder.body(Body::empty()).expect("valid request"),
    };
    let resp = router.clone().oneshot(req).await.expect("oneshot response");
    let status = resp.status();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes();
    let json_val: Value = serde_json::from_slice(&bytes).expect("valid json response");
    (status, json_val)
}

/// POSTs `/api/v1/character` and retries until the reply reflects `expected_slug`.
///
/// The switch itself runs on the headless worker thread (model decode plus a
/// character scan). On a saturated CI runner the worker can miss the 5-second
/// window of `dispatch_with_timeout`, which then answers with the *pre-switch*
/// snapshot instead of an error. Switching is idempotent, so keep asking until
/// the reply catches up instead of assuming the first reply is fresh.
async fn post_character_expecting(router: &Router, target: &str, expected_slug: &str) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let (st, switched) = send_req(
            router,
            Method::POST,
            "/api/v1/character",
            Some(json!({ "character": target })),
            None,
        )
        .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "switching to character `{expected_slug}` must be accepted"
        );
        if switched["character"] == expected_slug {
            return switched;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "character `{expected_slug}` never showed up in the switch reply (still `{}`)",
            switched["character"]
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

#[test]
fn load_gopher_premultiplies_alpha_and_discovers_character() {
    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    assert_eq!(model.slug, "go-gopher");
    assert_eq!(model.parts.len(), 10);
    assert_eq!(model.tray_icon_rgba.0, 44);
    assert_eq!(model.tray_icon_rgba.1, 44);
    assert_eq!(model.tray_icon_rgba.2.len(), 44 * 44 * 4);

    for part in &model.parts {
        assert!(!part.texture.premul_rgba8.is_empty());
        for px in part.texture.premul_rgba8.as_chunks::<4>().0 {
            let a = px[3];
            assert!(px[0] <= a && px[1] <= a && px[2] <= a);
        }
    }

    let roots = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/characters")];
    let discovered = discover_characters(&roots);
    assert!(discovered.iter().any(|c| c.slug == "go-gopher"));

    let resolved = resolve_character_dir("go-gopher", &roots).expect("resolve by slug");
    assert!(resolved.ends_with("go-gopher"));
    let err = resolve_character_dir("definitely-missing-char", &roots).expect_err("must fail");
    assert!(matches!(err, CoreError::NotFound { .. }));
}

#[test]
fn rejects_unsafe_relative_part_paths() {
    let tmp = std::env::temp_dir().join(format!("gaksi_unsafe_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("create temp dir");

    let mut raw_model: serde_yaml_ng::Value = serde_yaml_ng::from_str(
        &std::fs::read_to_string(gopher_dir().join("model.yaml")).expect("read model.yaml"),
    )
    .expect("parse model.yaml");
    raw_model["parts"][0]["src"] = serde_yaml_ng::Value::String("../../etc/passwd".into());
    std::fs::write(
        tmp.join("model.yaml"),
        serde_yaml_ng::to_string(&raw_model).expect("serialize model.yaml"),
    )
    .expect("write temp model");

    let err = CharacterModel::load(&tmp).expect_err("must reject traversal path");
    assert!(matches!(err, CoreError::UnsafePartPath { .. }));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn atomic_config_roundtrip() {
    let tmp = std::env::temp_dir().join(format!("gaksi_cfg_test_{}.json", std::process::id()));
    let _ = std::fs::remove_file(&tmp);

    let missing = AppConfig::load_from(&tmp).expect("missing returns default");
    assert_eq!(missing.language, "ko");

    let mut cfg = missing;
    cfg.language = "en".to_owned();
    cfg.window.click_through = true;
    cfg.window.ignore_keyboard = true;
    cfg.window.ignore_mouse_follow = true;
    cfg.window.open_control_panel_on_startup = true;
    cfg.window.window_drag_mode = WindowDragMode::Pan;
    cfg.window.x = Some(123);
    cfg.window.zoom = 1.35;
    cfg.window.pan_x = -42.5;
    cfg.window.pan_y = 18.25;
    cfg.rig.mode = RigMode::Idle;
    cfg.rig.expr = ExpressionId::Smile;
    cfg.rig.auto.blink = false;
    cfg.rig.settings.wind = 1.25;
    cfg.rig.wire = true;
    cfg.rig.layers = true;
    cfg.rig.pins.insert(ParamKey::Ax, 0.5);
    cfg.rig.manual.insert(ParamKey::Ay, -0.3);
    cfg.rig
        .hidden_parts
        .insert("go-gopher".to_owned(), vec!["santa_hat".to_owned()]);
    cfg.rig
        .shown_parts
        .insert("opt-gopher".to_owned(), vec!["glasses".to_owned()]);
    cfg.api.enabled = false;
    cfg.api.bind_addr = "127.0.0.1:7880".to_owned();
    cfg.api.cors_enabled = true;
    cfg.api.api_token = Some("roundtrip-token".to_owned());
    cfg.api.grpc_enabled = false;
    cfg.api.grpc_bind_addr = "127.0.0.1:7881".to_owned();
    cfg.save_atomic(&tmp).expect("atomic save");

    let loaded = AppConfig::load_from(&tmp).expect("reload config");
    assert_eq!(loaded, cfg);
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn legacy_config_without_rig_or_pan_zoom_uses_defaults() {
    let raw = r#"{"language":"en","window":{"x":100,"y":200}}"#;
    let cfg: AppConfig = serde_json::from_str(raw).expect("parse legacy config");
    assert_eq!(cfg.language, "en");
    assert_eq!(cfg.window.x, Some(100));
    assert_eq!(cfg.window.y, Some(200));
    assert_eq!(cfg.window.zoom, 1.0);
    assert_eq!(cfg.window.pan_x, 0.0);
    assert_eq!(cfg.window.pan_y, 0.0);
    assert_eq!(cfg.rig, RigConfig::default());
}

#[test]
fn init_sim_from_config_restores_and_sanitizes_state() {
    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    let mut cfg = AppConfig::default();
    cfg.window.zoom = 1.4;
    cfg.window.pan_x = 30.0;
    cfg.window.pan_y = -15.0;
    cfg.rig.mode = RigMode::Idle;
    cfg.rig.expr = ExpressionId::Smile;
    cfg.rig.auto.blink = false;
    cfg.rig.settings.wind = 1.25;
    cfg.rig.wire = true;
    cfg.rig.layers = true;
    cfg.rig.pins.insert(ParamKey::Ax, 0.45);
    cfg.rig
        .hidden_parts
        .insert("go-gopher".to_owned(), vec!["santa_hat".to_owned()]);
    cfg.rig
        .shown_parts
        .insert("opt-gopher".to_owned(), vec!["glasses".to_owned()]);

    let sim = init_sim_from_config(&model.spec, &model.slug, &cfg);
    assert_eq!(sim.zoom, 1.4);
    assert_eq!(sim.pan_x, 30.0);
    assert_eq!(sim.pan_y, -15.0);
    assert_eq!(sim.mode, RigMode::Idle);
    assert_eq!(sim.expr, ExpressionId::Smile);
    assert!(!sim.auto.blink);
    assert_eq!(sim.settings.wind, 1.25);
    assert!(sim.wire);
    assert_eq!(sim.explode_target, 1.0);
    assert_eq!(sim.explode, 1.0);
    assert_eq!(sim.pins.get(&ParamKey::Ax).copied(), Some(0.45));
    let hat = sim
        .parts
        .iter()
        .find(|p| p.spec.id == "santa_hat")
        .expect("santa_hat part");
    assert!(!hat.visible);

    // Non-finite and out-of-range fields fall back / clamp safely.
    cfg.window.zoom = f64::NAN;
    cfg.window.pan_x = f64::INFINITY;
    cfg.rig.settings.wind = 9.0;
    cfg.rig.settings.hair = f64::INFINITY;
    let sanitized = init_sim_from_config(&model.spec, &model.slug, &cfg);
    assert_eq!(sanitized.zoom, 1.0);
    assert_eq!(sanitized.pan_x, 0.0);
    assert_eq!(sanitized.settings.wind, 2.0);
    assert_eq!(sanitized.settings.hair, 1.0);
}

#[test]
fn enabling_follow_mode_clears_ignore_mouse_follow() {
    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    let cfg = AppConfig::default();
    let mut sim = init_sim_from_config(&model.spec, &model.slug, &cfg);
    let mut win = WindowState::from_config(&cfg.window);
    let mut lang = cfg.language.clone();

    win.ignore_mouse_follow = true;
    sim.set_mode(RigMode::Idle);

    let outcome = apply_command(
        &mut sim,
        &mut win,
        &mut lang,
        RigCommand::PatchToggles {
            mode: Some(RigMode::Follow),
            blink: None,
            breath: None,
            physics: None,
            idle: None,
            wire: None,
            layers: None,
            bg: None,
            global_cursor: None,
        },
    )
    .expect("enable follow");

    assert_eq!(sim.mode, RigMode::Follow);
    assert!(!win.ignore_mouse_follow);
    assert!(outcome.window_changed);
    assert!(outcome.config_dirty);
}

#[test]
fn apply_command_marks_config_dirty_for_persistent_rig_controls() {
    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    let cfg = AppConfig::default();
    let mut sim = init_sim_from_config(&model.spec, &model.slug, &cfg);
    let mut win = WindowState::from_config(&cfg.window);
    let mut lang = cfg.language.clone();

    let permanent_cmds = vec![
        RigCommand::SetExpression {
            expr: ExpressionId::Smile,
            duration_ms: None,
        },
        RigCommand::PatchSettings {
            updates: vec![(SettingKey::Wind, 0.9)],
        },
        RigCommand::PatchToggles {
            mode: Some(RigMode::Idle),
            blink: None,
            breath: None,
            physics: None,
            idle: None,
            wire: None,
            layers: None,
            bg: None,
            global_cursor: None,
        },
        RigCommand::PatchParams {
            updates: vec![(ParamKey::Ax, Some(0.3))],
            pin: Some(true),
            mode: None,
        },
        RigCommand::ClearPins { keys: None },
        RigCommand::SetPartVisible {
            part_id: "santa_hat".to_owned(),
            visible: false,
        },
        RigCommand::PatchWindow(WindowPatch {
            pan_x: Some(25.0),
            ..Default::default()
        }),
        RigCommand::Reset {
            view: true,
            params: false,
        },
        RigCommand::Reset {
            view: false,
            params: true,
        },
    ];
    for cmd in permanent_cmds {
        let outcome = apply_command(&mut sim, &mut win, &mut lang, cmd).expect("apply cmd");
        assert!(outcome.config_dirty, "expected config_dirty=true");
    }

    let transient_cmds = vec![
        RigCommand::SetExpression {
            expr: ExpressionId::Wink,
            duration_ms: Some(500),
        },
        RigCommand::PlayMotion {
            motion: MotionId::Nod,
        },
        RigCommand::ClickHop,
    ];
    for cmd in transient_cmds {
        let outcome = apply_command(&mut sim, &mut win, &mut lang, cmd).expect("apply cmd");
        assert!(!outcome.config_dirty, "expected config_dirty=false");
    }
}

#[test]
fn discovers_characters_inside_macos_app_bundle_resources() {
    let tmp = std::env::temp_dir().join(format!("gaksi_bundle_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);

    let exe_dir = tmp.join("Gaksi.app/Contents/MacOS");
    let exe_path = exe_dir.join("gaksi");
    let bundled_gopher = tmp.join("Gaksi.app/Contents/Resources/assets/characters/go-gopher");
    std::fs::create_dir_all(&exe_dir).expect("create MacOS dir");
    std::fs::write(&exe_path, b"").expect("write dummy exe");
    copy_dir_all(&gopher_dir(), &bundled_gopher);

    let roots = character_search_roots_for_exe(Some(&exe_path), None);
    let discovered = discover_characters(&roots);
    assert!(
        discovered
            .iter()
            .any(|c| c.slug == "go-gopher"
                && c.dir.ends_with("Resources/assets/characters/go-gopher")),
        "expected go-gopher inside Contents/Resources/assets/characters, got {discovered:?}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn rest_api_covers_all_14_endpoints_and_talk_decay() {
    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    let cfg = AppConfig::default();
    let worker = spawn_headless_worker(model, cfg);

    let alt_slug = format!("gaksi-alt-char-{}", std::process::id());
    let alt_dir = std::env::temp_dir().join(&alt_slug);
    let _ = std::fs::remove_dir_all(&alt_dir);
    copy_dir_all(&gopher_dir(), &alt_dir);

    let ctx = ApiContext {
        version: "0.1.0".to_owned(),
        headless: true,
        model_summary: worker.model_summary,
        characters: worker.characters,
        search_roots: worker.search_roots,
        snapshot: worker.snapshot,
        cmd_tx: worker.cmd_tx,
        notifier: Arc::new(NoopNotifier),
        auth_token: None,
        cors_enabled: false,
    };
    let router = build_router(ctx);

    let (st, health) = send_req(&router, Method::GET, "/api/v1/health", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(health["status"], "ok");

    let (st, model_json) = send_req(&router, Method::GET, "/api/v1/model", None, None).await;
    assert_eq!(st, StatusCode::OK);
    // 8 base parts + santa_hat (accessory_head) + scarf (accessory_body)
    assert_eq!(model_json["parts"].as_array().map(Vec::len), Some(10));

    let (st, chars_json) = send_req(&router, Method::GET, "/api/v1/characters", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(chars_json["active"], "go-gopher");
    assert!(
        chars_json["characters"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|c| c["slug"] == "go-gopher"))
    );

    let (st, missing_char) = send_req(
        &router,
        Method::POST,
        "/api/v1/character",
        Some(json!({ "character": "nonexistent-character" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(missing_char["error"]["code"], "unknown_character");

    let switched = post_character_expecting(&router, &alt_dir.to_string_lossy(), &alt_slug).await;
    assert_eq!(
        switched["model"]["parts"].as_array().map(Vec::len),
        Some(10)
    );

    let switched_back = post_character_expecting(&router, "go-gopher", "go-gopher").await;
    assert_eq!(
        switched_back["model"]["parts"].as_array().map(Vec::len),
        Some(10)
    );
    let _ = std::fs::remove_dir_all(&alt_dir);

    let (st, state_json) = send_req(&router, Method::GET, "/api/v1/state", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(state_json["expr"], "normal");

    let (st, expr_resp) = send_req(
        &router,
        Method::POST,
        "/api/v1/expression",
        Some(json!({ "name": "smile", "duration_ms": 500 })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(expr_resp["react_expr"], "smile");

    let (st, motion_resp) = send_req(
        &router,
        Method::POST,
        "/api/v1/motion",
        Some(json!({ "name": "nod" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(motion_resp["motion"], "nod");

    let (st, params_resp) = send_req(
        &router,
        Method::PATCH,
        "/api/v1/params",
        Some(json!({ "params": { "ax": 0.4, "mOpen": 0.7 }, "pin": true, "mode": "manual" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(params_resp["mode"], "manual");
    assert_eq!(params_resp["pins"]["ax"], 0.4);

    let (st, pins_resp) = send_req(
        &router,
        Method::DELETE,
        "/api/v1/params/pins?keys=ax",
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(pins_resp["pins"].get("ax").is_none());
    assert_eq!(pins_resp["pins"]["mOpen"], 0.7);

    let (st, pins_all) = send_req(&router, Method::DELETE, "/api/v1/params/pins", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        pins_all["pins"]
            .as_object()
            .is_some_and(serde_json::Map::is_empty)
    );

    let (st, settings_resp) = send_req(
        &router,
        Method::PATCH,
        "/api/v1/settings",
        Some(json!({ "wind": 1.1, "hair": 1.5 })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(settings_resp["settings"]["wind"], 1.1);

    let (st, toggles_resp) = send_req(
        &router,
        Method::PATCH,
        "/api/v1/toggles",
        Some(json!({ "mode": "follow", "blink": false, "wire": true, "bg": "transparent" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(toggles_resp["wire"], true);
    assert_eq!(toggles_resp["auto"]["blink"], false);

    let (st, part_resp) = send_req(
        &router,
        Method::PATCH,
        "/api/v1/parts/santa_hat",
        Some(json!({ "visible": false })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(part_resp["visible"], false);

    let (st, missing_part) = send_req(
        &router,
        Method::PATCH,
        "/api/v1/parts/does_not_exist",
        Some(json!({ "visible": false })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(missing_part["error"]["code"], "unknown_part");

    let (st, talk_resp) = send_req(
        &router,
        Method::POST,
        "/api/v1/talk",
        Some(json!({ "open": 0.75, "form": 0.25, "ttl_ms": 60 })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(talk_resp["live_talk_open"], 0.75);

    tokio::time::sleep(Duration::from_millis(120)).await;
    let (st, after_talk) = send_req(&router, Method::GET, "/api/v1/state", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(after_talk["live_talk_open"], 0.0);

    let (st, win_resp) = send_req(
        &router,
        Method::PATCH,
        "/api/v1/window",
        Some(json!({
            "click_through": true,
            "ignore_keyboard": true,
            "ignore_mouse_follow": true,
            "x": 1200,
            "zoom": 1.25
        })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(win_resp["click_through"], true);
    assert_eq!(win_resp["ignore_keyboard"], true);
    assert_eq!(win_resp["ignore_mouse_follow"], true);
    assert_eq!(win_resp["x"], 1200);

    let (st, ptr_resp) = send_req(
        &router,
        Method::POST,
        "/api/v1/pointer",
        Some(json!({ "nx": 0.4, "ny": -0.2 })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ptr_resp["pointer"]["kind"], "normalized");

    let (st, reset_resp) = send_req(
        &router,
        Method::POST,
        "/api/v1/reset",
        Some(json!({ "view": true, "params": true })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(reset_resp["window"]["zoom"], 1.0);

    let (st, bad_expr) = send_req(
        &router,
        Method::POST,
        "/api/v1/expression",
        Some(json!({ "name": "nonexistent" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(bad_expr["error"]["code"], "invalid_expression");

    worker.stop_flag.store(true, Ordering::SeqCst);
    let _ = worker.handle.join();
}

#[tokio::test]
async fn bearer_auth_enforced_except_health() {
    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    let cfg = AppConfig::default();
    let worker = spawn_headless_worker(model, cfg);

    let ctx = ApiContext {
        version: "0.1.0".to_owned(),
        headless: true,
        model_summary: worker.model_summary,
        characters: worker.characters,
        search_roots: worker.search_roots,
        snapshot: worker.snapshot,
        cmd_tx: worker.cmd_tx,
        notifier: Arc::new(NoopNotifier),
        auth_token: Some("secret-token-123".to_owned()),
        cors_enabled: false,
    };
    let router = build_router(ctx);

    let (st, _) = send_req(&router, Method::GET, "/api/v1/health", None, None).await;
    assert_eq!(st, StatusCode::OK);

    let (st, err) = send_req(&router, Method::GET, "/api/v1/state", None, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(err["error"]["code"], "unauthorized");

    let (st, _) = send_req(&router, Method::GET, "/api/v1/state", None, Some("wrong")).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let (st, state) = send_req(
        &router,
        Method::GET,
        "/api/v1/state",
        None,
        Some("secret-token-123"),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(state["character"], "go-gopher");

    worker.stop_flag.store(true, Ordering::SeqCst);
    let _ = worker.handle.join();
}

struct TestTempDir(PathBuf);

impl TestTempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("gaksi_{label}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn collect_character_archive_entries(
    src_dir: &Path,
    prefix: &str,
    sep: char,
) -> Vec<(String, Vec<u8>)> {
    fn walk(base: &Path, cur: &Path, prefix: &str, sep: char, out: &mut Vec<(String, Vec<u8>)>) {
        let mut entries: Vec<_> = std::fs::read_dir(cur)
            .expect("read character dir")
            .map(|r| r.expect("dir entry"))
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            if entry.file_type().expect("file type").is_dir() {
                walk(base, &path, prefix, sep, out);
            } else {
                let rel = path.strip_prefix(base).expect("relative path");
                let mut joined = String::from(prefix);
                for (ix, comp) in rel.components().enumerate() {
                    if !joined.is_empty() && (ix > 0 || !joined.ends_with(sep)) {
                        joined.push(sep);
                    }
                    joined.push_str(&comp.as_os_str().to_string_lossy());
                }
                let bytes = std::fs::read(&path).expect("read asset bytes");
                out.push((joined, bytes));
            }
        }
    }
    let mut out = Vec::new();
    walk(src_dir, src_dir, prefix, sep, &mut out);
    out
}

fn write_zip_entries(dst: &Path, entries: &[(&str, &[u8])]) {
    let file = std::fs::File::create(dst).expect("create zip file");
    let mut writer = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in entries {
        writer.start_file(*name, opts).expect("start zip entry");
        writer.write_all(bytes).expect("write zip entry");
    }
    writer.finish().expect("finish zip archive");
}

fn write_owned_zip_entries(dst: &Path, entries: &[(String, Vec<u8>)]) {
    let refs: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    write_zip_entries(dst, &refs);
}

#[test]
fn zip_wrapped_and_macos_junk_discovers_resolves_and_loads_with_parity() {
    let tmp = TestTempDir::new("zip_wrapped");
    let zip_path = tmp.path().join("wrapped-gopher.gaksi");

    let mut entries = collect_character_archive_entries(&gopher_dir(), "go-gopher", '/');
    entries.push((
        "__MACOSX/go-gopher/._model.yaml".to_owned(),
        b"appledouble".to_vec(),
    ));
    entries.push(("go-gopher/._parts".to_owned(), b"appledouble".to_vec()));
    entries.push(("go-gopher/.DS_Store".to_owned(), b"dsstore".to_vec()));
    entries.push(("go-gopher/parts/.DS_Store".to_owned(), b"dsstore".to_vec()));
    entries.push(("go-gopher/Thumbs.db".to_owned(), b"thumbs".to_vec()));
    // AppleDouble sidecar at root directory must also be ignored by discovery.
    std::fs::write(tmp.path().join("._wrapped-gopher.gaksi"), b"junk").expect("write appledouble");
    write_owned_zip_entries(&zip_path, &entries);

    assert!(is_character_archive_path(&zip_path));
    assert_eq!(character_slug_from_path(&zip_path), Some("wrapped-gopher"));

    let roots = vec![tmp.path().to_path_buf()];
    let discovered = discover_characters(&roots);
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].slug, "wrapped-gopher");
    assert_eq!(discovered[0].dir, zip_path);
    assert!(discovered[0].name.is_some());

    assert_eq!(
        resolve_character_dir("wrapped-gopher", &roots).expect("resolve by slug"),
        zip_path
    );
    assert_eq!(
        resolve_character_dir("wrapped-gopher.gaksi", &roots).expect("resolve by filename"),
        zip_path
    );
    assert_eq!(
        resolve_character_dir(&zip_path.to_string_lossy(), &roots).expect("resolve by path"),
        zip_path
    );

    let dir_model = CharacterModel::load(gopher_dir()).expect("load directory go-gopher");
    let zip_model = CharacterModel::load(&zip_path).expect("load wrapped zip");
    assert_eq!(zip_model.slug, "wrapped-gopher");
    assert_eq!(zip_model.dir, zip_path);
    assert_eq!(zip_model.parts.len(), dir_model.parts.len());
    for (zp, dp) in zip_model.parts.iter().zip(&dir_model.parts) {
        assert_eq!(zp.spec.id, dp.spec.id);
        assert_eq!(zp.texture.width, dp.texture.width);
        assert_eq!(zp.texture.height, dp.texture.height);
        assert_eq!(zp.texture.premul_rgba8, dp.texture.premul_rgba8);
    }
    assert_eq!(zip_model.tray_icon_rgba, dir_model.tray_icon_rgba);
}

#[test]
fn legacy_zip_character_archive_still_loads() {
    let tmp = TestTempDir::new("legacy_zip");
    let zip_path = tmp.path().join("legacy-gopher.zip");
    let entries = collect_character_archive_entries(&gopher_dir(), "go-gopher", '/');
    write_owned_zip_entries(&zip_path, &entries);

    assert!(is_character_archive_path(&zip_path));
    assert_eq!(character_slug_from_path(&zip_path), Some("legacy-gopher"));

    let roots = vec![tmp.path().to_path_buf()];
    assert_eq!(
        resolve_character_dir("legacy-gopher", &roots).expect("resolve legacy zip by slug"),
        zip_path
    );
    let model = CharacterModel::load(&zip_path).expect("load legacy zip");
    assert_eq!(model.slug, "legacy-gopher");
    assert!(!model.parts.is_empty());
}

#[test]
fn zip_flat_dot_prefix_and_windows_backslashes_load_cleanly() {
    let tmp = TestTempDir::new("zip_layouts");
    let flat_zip = tmp.path().join("flat-gopher.gaksi");
    let dot_zip = tmp.path().join("dot-gopher.gaksi");
    let win_zip = tmp.path().join("win-gopher.gaksi");

    let flat_entries = collect_character_archive_entries(&gopher_dir(), "", '/');
    write_owned_zip_entries(&flat_zip, &flat_entries);

    let dot_entries: Vec<(String, Vec<u8>)> = flat_entries
        .iter()
        .map(|(name, bytes)| (format!("./{name}"), bytes.clone()))
        .collect();
    write_owned_zip_entries(&dot_zip, &dot_entries);

    let win_entries = collect_character_archive_entries(&gopher_dir(), "win-char", '\\');
    write_owned_zip_entries(&win_zip, &win_entries);

    let roots = vec![tmp.path().to_path_buf()];
    let discovered = discover_characters(&roots);
    let slugs: Vec<&str> = discovered.iter().map(|e| e.slug.as_str()).collect();
    assert_eq!(slugs, vec!["dot-gopher", "flat-gopher", "win-gopher"]);

    for (slug, path) in [
        ("flat-gopher", &flat_zip),
        ("dot-gopher", &dot_zip),
        ("win-gopher", &win_zip),
    ] {
        let model = CharacterModel::load(path).expect("load zip layout");
        assert_eq!(model.slug, slug);
        assert_eq!(model.parts.len(), 10);
    }
}

#[test]
fn invalid_and_unsafe_zips_are_skipped_or_rejected() {
    let tmp = TestTempDir::new("zip_invalid");
    let model_yaml = std::fs::read(gopher_dir().join("model.yaml")).expect("read model.yaml");
    let body_webp = std::fs::read(gopher_dir().join("parts/body.webp")).expect("read body.webp");

    // 1. Missing model.yaml
    let missing_yaml = tmp.path().join("missing-yaml.gaksi");
    write_zip_entries(&missing_yaml, &[("parts/body.webp", &body_webp)]);
    assert!(matches!(
        CharacterModel::load(&missing_yaml),
        Err(CoreError::Zip { .. })
    ));

    // 2. Multiple model.yaml files
    let multi_yaml = tmp.path().join("multi-yaml.gaksi");
    write_zip_entries(
        &multi_yaml,
        &[("a/model.yaml", &model_yaml), ("b/model.yaml", &model_yaml)],
    );
    assert!(matches!(
        CharacterModel::load(&multi_yaml),
        Err(CoreError::Zip { .. })
    ));

    // 3. Deeply nested model.yaml (depth > 2)
    let deep_yaml = tmp.path().join("deep-yaml.gaksi");
    write_zip_entries(&deep_yaml, &[("a/b/model.yaml", &model_yaml)]);
    assert!(matches!(
        CharacterModel::load(&deep_yaml),
        Err(CoreError::Zip { .. })
    ));

    // 4. Corrupt non-zip bytes
    let corrupt = tmp.path().join("corrupt.gaksi");
    std::fs::write(&corrupt, b"not a zip archive").expect("write corrupt zip");
    assert!(matches!(
        CharacterModel::load(&corrupt),
        Err(CoreError::Zip { .. })
    ));

    // All invalid archives are silently skipped by discover_characters.
    let roots = vec![tmp.path().to_path_buf()];
    assert!(discover_characters(&roots).is_empty());

    // 5. Unsafe traversal part.src inside model.yaml
    let mut raw_model: serde_yaml_ng::Value =
        serde_yaml_ng::from_slice(&model_yaml).expect("parse model.yaml");
    raw_model["parts"][0]["src"] = serde_yaml_ng::Value::String("../../etc/passwd".into());
    let unsafe_yaml = serde_yaml_ng::to_string(&raw_model)
        .expect("serialize unsafe model")
        .into_bytes();
    let unsafe_zip = tmp.path().join("unsafe-part.gaksi");
    write_zip_entries(
        &unsafe_zip,
        &[
            ("unsafe-part/model.yaml", &unsafe_yaml),
            ("unsafe-part/parts/body.webp", &body_webp),
        ],
    );
    assert!(matches!(
        CharacterModel::load(&unsafe_zip),
        Err(CoreError::UnsafePartPath { .. })
    ));

    // 6. Missing part image referenced by model.yaml
    let missing_part = tmp.path().join("missing-part.gaksi");
    write_zip_entries(
        &missing_part,
        &[
            ("missing-part/model.yaml", &model_yaml),
            ("missing-part/parts/body.webp", &body_webp),
        ],
    );
    assert!(matches!(
        CharacterModel::load(&missing_part),
        Err(CoreError::Zip { .. })
    ));
}

#[test]
fn same_slug_directory_and_zip_coexist_with_deterministic_order() {
    let tmp = TestTempDir::new("zip_coexist");
    let dir_char = tmp.path().join("same-slug");
    let zip_char = tmp.path().join("same-slug.gaksi");
    copy_dir_all(&gopher_dir(), &dir_char);
    let entries = collect_character_archive_entries(&gopher_dir(), "same-slug", '/');
    write_owned_zip_entries(&zip_char, &entries);

    let roots = vec![tmp.path().to_path_buf()];
    let discovered = discover_characters(&roots);
    assert_eq!(discovered.len(), 2);
    assert_eq!(discovered[0].slug, "same-slug");
    assert_eq!(discovered[0].dir, dir_char);
    assert_eq!(discovered[1].slug, "same-slug");
    assert_eq!(discovered[1].dir, zip_char);

    assert_eq!(
        resolve_character_dir("same-slug", &roots).expect("slug prefers dir"),
        dir_char
    );
    assert_eq!(
        resolve_character_dir("same-slug.gaksi", &roots).expect("filename resolves zip"),
        zip_char
    );
    assert_eq!(
        resolve_character_dir(&zip_char.to_string_lossy(), &roots).expect("path resolves zip"),
        zip_char
    );
}

#[tokio::test]
async fn rest_api_lists_switches_to_and_validates_zip_characters() {
    let tmp = TestTempDir::new("zip_rest_api");
    let zip_char = tmp.path().join("zip-gopher.gaksi");
    let entries = collect_character_archive_entries(&gopher_dir(), "zip-gopher", '/');
    write_owned_zip_entries(&zip_char, &entries);

    let corrupt_zip = tmp.path().join("corrupt-api.gaksi");
    std::fs::write(&corrupt_zip, b"corrupt").expect("write corrupt zip");

    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    let cfg = AppConfig::default();
    let worker = spawn_headless_worker(model, cfg);

    let mut search_roots = worker.search_roots.clone();
    search_roots.push(tmp.path().to_path_buf());

    let ctx = ApiContext {
        version: "0.1.0".to_owned(),
        headless: true,
        model_summary: worker.model_summary,
        characters: worker.characters,
        search_roots,
        snapshot: worker.snapshot,
        cmd_tx: worker.cmd_tx,
        notifier: Arc::new(NoopNotifier),
        auth_token: None,
        cors_enabled: false,
    };
    let router = build_router(ctx);

    let (st, chars_json) = send_req(&router, Method::GET, "/api/v1/characters", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        chars_json["characters"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|c| c["slug"] == "zip-gopher"))
    );

    let switched =
        post_character_expecting(&router, &zip_char.to_string_lossy(), "zip-gopher").await;
    assert_eq!(
        switched["model"]["parts"].as_array().map(Vec::len),
        Some(10)
    );

    let (st, after_list) = send_req(&router, Method::GET, "/api/v1/characters", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(after_list["active"], "zip-gopher");

    let (st, bad_zip) = send_req(
        &router,
        Method::POST,
        "/api/v1/character",
        Some(json!({ "character": corrupt_zip.to_string_lossy() })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(bad_zip["error"]["code"], "invalid_character_package");

    worker.stop_flag.store(true, Ordering::SeqCst);
    let _ = worker.handle.join();
}

#[tokio::test]
async fn optional_parts_default_unequipped_persist_and_toggle_via_rest() {
    let tmp = TestTempDir::new("optional_parts");
    let char_dir = tmp.path().join("opt-gopher");
    copy_dir_all(&gopher_dir(), &char_dir);

    let model_path = char_dir.join("model.yaml");
    let raw = std::fs::read_to_string(&model_path).expect("read model.yaml");
    let mut doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(&raw).expect("parse model.yaml");
    let parts_seq = doc["parts"].as_sequence_mut().expect("parts sequence");
    for item in parts_seq {
        if item["id"].as_str() == Some("santa_hat") {
            item["optional"] = serde_yaml_ng::Value::Bool(true);
        }
    }
    let updated_yaml = serde_yaml_ng::to_string(&doc).expect("serialize model.yaml");
    std::fs::write(&model_path, updated_yaml).expect("write updated model.yaml");

    let model = CharacterModel::load(&char_dir).expect("load optional character");
    let mut cfg = AppConfig::default();
    let mut sim = init_sim_from_config(&model.spec, &model.slug, &cfg);
    assert!(
        !sim.parts
            .iter()
            .find(|p| p.spec.id == "santa_hat")
            .expect("santa_hat")
            .visible
    );
    assert!(
        sim.parts
            .iter()
            .find(|p| p.spec.id == "body")
            .expect("body")
            .visible
    );

    // Equip optional part and hide a base part, then verify config round-trip.
    assert!(sim.set_part_visible("santa_hat", true));
    assert!(sim.set_part_visible("body", false));
    cfg.rig.capture_from_sim(&sim, &model.slug);
    assert_eq!(
        cfg.rig.shown_parts.get(&model.slug),
        Some(&vec!["santa_hat".to_owned()])
    );
    assert_eq!(
        cfg.rig.hidden_parts.get(&model.slug),
        Some(&vec!["body".to_owned()])
    );

    let restored = init_sim_from_config(&model.spec, &model.slug, &cfg);
    assert!(
        restored
            .parts
            .iter()
            .find(|p| p.spec.id == "santa_hat")
            .expect("santa_hat")
            .visible
    );
    assert!(
        !restored
            .parts
            .iter()
            .find(|p| p.spec.id == "body")
            .expect("body")
            .visible
    );

    // Resetting returns parts to their model.yaml defaults and clears persisted overrides.
    sim.reset_params();
    cfg.rig.capture_from_sim(&sim, &model.slug);
    assert!(!cfg.rig.shown_parts.contains_key(&model.slug));
    assert!(!cfg.rig.hidden_parts.contains_key(&model.slug));

    // Verify REST API exposes optional=true and defaults visible=false until selected.
    let worker = spawn_headless_worker(model, AppConfig::default());
    let ctx = ApiContext {
        version: "0.1.0".to_owned(),
        headless: true,
        model_summary: worker.model_summary,
        characters: worker.characters,
        search_roots: worker.search_roots,
        snapshot: worker.snapshot,
        cmd_tx: worker.cmd_tx,
        notifier: Arc::new(NoopNotifier),
        auth_token: None,
        cors_enabled: false,
    };
    let router = build_router(ctx);

    let (st, model_json) = send_req(&router, Method::GET, "/api/v1/model", None, None).await;
    assert_eq!(st, StatusCode::OK);
    let model_hat = model_json["parts"]
        .as_array()
        .and_then(|arr| arr.iter().find(|p| p["id"] == "santa_hat"))
        .expect("santa_hat in model");
    assert_eq!(model_hat["optional"], true);

    let (st, state_json) = send_req(&router, Method::GET, "/api/v1/state", None, None).await;
    assert_eq!(st, StatusCode::OK);
    let state_hat = state_json["parts"]
        .as_array()
        .and_then(|arr| arr.iter().find(|p| p["id"] == "santa_hat"))
        .expect("santa_hat in state");
    assert_eq!(state_hat["optional"], true);
    assert_eq!(state_hat["visible"], false);

    let (st, patch_resp) = send_req(
        &router,
        Method::PATCH,
        "/api/v1/parts/santa_hat",
        Some(json!({ "visible": true })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(patch_resp["visible"], true);

    let (st, after_state) = send_req(&router, Method::GET, "/api/v1/state", None, None).await;
    assert_eq!(st, StatusCode::OK);
    let after_hat = after_state["parts"]
        .as_array()
        .and_then(|arr| arr.iter().find(|p| p["id"] == "santa_hat"))
        .expect("santa_hat after equip");
    assert_eq!(after_hat["visible"], true);

    worker.stop_flag.store(true, Ordering::SeqCst);
    let _ = worker.handle.join();
}
