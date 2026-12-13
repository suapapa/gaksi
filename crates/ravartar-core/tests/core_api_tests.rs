use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use ravartar_core::headless::spawn_headless_worker;
use ravartar_core::{
    ApiContext, AppConfig, CharacterModel, CoreError, NoopNotifier, build_router,
    discover_characters, resolve_character_dir,
};
use serde_json::{Value, json};
use tower::ServiceExt;

fn bob_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/characters/rs-homin-bob")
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

#[test]
fn load_bob_premultiplies_alpha_and_discovers_character() {
    let model = CharacterModel::load(bob_dir()).expect("load rs-homin-bob");
    assert_eq!(model.slug, "rs-homin-bob");
    assert_eq!(model.parts.len(), 13);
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
    assert!(discovered.iter().any(|c| c.slug == "rs-homin-bob"));

    let resolved = resolve_character_dir("rs-homin-bob", &roots).expect("resolve by slug");
    assert!(resolved.ends_with("rs-homin-bob"));
    let err = resolve_character_dir("definitely-missing-char", &roots).expect_err("must fail");
    assert!(matches!(err, CoreError::NotFound { .. }));
}

#[test]
fn rejects_unsafe_relative_part_paths() {
    let tmp = std::env::temp_dir().join(format!("ravartar_unsafe_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("create temp dir");

    let mut raw_model: Value = serde_json::from_str(
        &std::fs::read_to_string(bob_dir().join("model.json")).expect("read model.json"),
    )
    .expect("parse model.json");
    raw_model["parts"][0]["src"] = json!("../../etc/passwd");
    std::fs::write(tmp.join("model.json"), raw_model.to_string()).expect("write temp model");

    let err = CharacterModel::load(&tmp).expect_err("must reject traversal path");
    assert!(matches!(err, CoreError::UnsafePartPath { .. }));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn atomic_config_roundtrip() {
    let tmp = std::env::temp_dir().join(format!("ravartar_cfg_test_{}.json", std::process::id()));
    let _ = std::fs::remove_file(&tmp);

    let missing = AppConfig::load_from(&tmp).expect("missing returns default");
    assert_eq!(missing.language, "ko");

    let mut cfg = missing;
    cfg.language = "en".to_owned();
    cfg.window.click_through = true;
    cfg.window.x = Some(123);
    cfg.save_atomic(&tmp).expect("atomic save");

    let loaded = AppConfig::load_from(&tmp).expect("reload config");
    assert_eq!(loaded, cfg);
    let _ = std::fs::remove_file(&tmp);
}

#[tokio::test]
async fn rest_api_covers_all_14_endpoints_and_talk_decay() {
    let model = CharacterModel::load(bob_dir()).expect("load rs-homin-bob");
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
        auth_token: None,
        cors_enabled: false,
    };
    let router = build_router(ctx);

    let (st, health) = send_req(&router, Method::GET, "/api/v1/health", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(health["status"], "ok");

    let (st, model_json) = send_req(&router, Method::GET, "/api/v1/model", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(model_json["parts"].as_array().map(Vec::len), Some(13));

    let (st, chars_json) = send_req(&router, Method::GET, "/api/v1/characters", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(chars_json["active"], "rs-homin-bob");
    assert!(
        chars_json["characters"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|c| c["slug"] == "rs-homin-bob"))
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

    let (st, switched) = send_req(
        &router,
        Method::POST,
        "/api/v1/character",
        Some(json!({ "character": "go-gopher" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(switched["character"], "go-gopher");
    // 8 base parts + santa_hat (accessory_head) + scarf (accessory_body)
    assert_eq!(
        switched["model"]["parts"].as_array().map(Vec::len),
        Some(10)
    );

    let (st, switched_back) = send_req(
        &router,
        Method::POST,
        "/api/v1/character",
        Some(json!({ "character": "rs-homin-bob" })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(switched_back["character"], "rs-homin-bob");
    assert_eq!(
        switched_back["model"]["parts"].as_array().map(Vec::len),
        Some(13)
    );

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
        "/api/v1/parts/front_hair",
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
        Some(json!({ "click_through": true, "x": 1200, "zoom": 1.25 })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(win_resp["click_through"], true);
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
    let model = CharacterModel::load(bob_dir()).expect("load rs-homin-bob");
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
    assert_eq!(state["character"], "rs-homin-bob");

    worker.stop_flag.store(true, Ordering::SeqCst);
    let _ = worker.handle.join();
}
