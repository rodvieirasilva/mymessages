use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use mymessages::api::{AppState, create_router};
use mymessages::config::{AppConfig, IdentityMapping, StorageEntry};
use mymessages::index::Database;
use serde_json::{Value, json};
use std::fs;
use tower::ServiceExt;

async fn post_json(router: &axum::Router, uri: &str, payload: &Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("Content-Type", "application/json")
        .body(Body::from(serde_json::to_vec(payload).unwrap()))
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn get_json(router: &axum::Router, uri: &str) -> Value {
    let resp = router
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "GET {}", uri);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn test_e2e_waxum_and_telegram_webhooks_identity_and_search() {
    let temp_dir = std::env::temp_dir().join(format!("mymessages_e2e_wxtg_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();
    let db_path = temp_dir.join("messages.sqlite3");
    let mail_dir = temp_dir.join("mail");
    let media_dir = temp_dir.join("media");
    let db = Database::open(&db_path).unwrap();

    let mut cfg = AppConfig::default();
    cfg.storages = vec![
        StorageEntry::new_maildir("maildir", &mail_dir),
        StorageEntry::new_sqlite("sqlite", &db_path),
    ];
    cfg.adapters.waxum = Some(mymessages::config::WaxumAdapterConfig {
        enabled: true,
        download_media: false,
        ignored_chats: vec!["status@broadcast".into()],
        ..Default::default()
    });
    if let Some(waxum) = cfg.adapters.waxum.as_mut() {
        waxum.sessions.insert(
            "bob".into(),
            mymessages::config::WaxumSessionConfig {
                account: None,
                media_dir: Some(media_dir.clone()),
                enabled: None,
            },
        );
    }
    cfg.adapters.telegram = Some(mymessages::config::TelegramAdapterConfig {
        enabled: true,
        download_media: false,
        ..Default::default()
    });
    // session/phone equivalence: waxum's "bob" session is the same person as the
    // UBack "phone_a" device account.
    cfg.accounts.identities.insert(
        "bob".into(),
        IdentityMapping {
            account: Some("phone_a".into()),
            phone: Some("5511999990000".into()),
        },
    );
    cfg.accounts.identities.insert(
        "sfvs".into(),
        IdentityMapping {
            account: Some("phone_a".into()),
            phone: Some("5511999990000".into()),
        },
    );

    let state = AppState::new(db, temp_dir.clone(), cfg);
    let router = create_router(state, None);

    // 1. Waxum webhook: text message, mapped to the canonical account.
    let waxum = json!({
        "session_id": "bob",
        "event": "message",
        "data": {
            "message_id": "WAX_E2E_001",
            "chat": "5511888887777@s.whatsapp.net",
            "sender_jid": "5511888887777@s.whatsapp.net",
            "push_name": "Diana",
            "is_from_me": false,
            "text": "waxum gateway hello",
            "timestamp": 1710000200
        }
    });
    let (status, body) = post_json(&router, "/v1/webhook/waxum", &waxum).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "indexed");

    // Duplicate delivery is skipped.
    let (_, dup) = post_json(&router, "/v1/webhook/waxum", &waxum).await;
    assert_eq!(dup["status"], "duplicate_skipped");

    // Status broadcasts are ignored.
    let status_msg = json!({
        "session_id": "bob",
        "event": "message",
        "data": { "message_id": "WAX_STATUS_1", "chat": "status@broadcast", "text": "story" }
    });
    let (_, ignored) = post_json(&router, "/v1/webhook/waxum", &status_msg).await;
    assert_eq!(ignored["status"], "ignored");

    // 2. Telegram webhook: id-only push ignored, content-bearing push indexed.
    let stub = json!({"name": "message", "data": {"chat_id": "8612105618", "message_id": "42"}});
    let (_, stub_res) = post_json(&router, "/v1/webhook/telegram", &stub).await;
    assert_eq!(stub_res["status"], "ignored");

    let telegram = json!({
        "name": "message",
        "data": {
            "account": "sfvs",
            "chat_id": "8612105618",
            "message_id": "43",
            "timestamp": "2026-12-11T20:45:12Z",
            "sender_id": "8612105618",
            "sender_name": "sfvs",
            "text": "telegram mcp hello"
        }
    });
    let (status, body) = post_json(&router, "/v1/webhook/telegram", &telegram).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "indexed");

    // Adapter provenance is indexed as metadata.
    let by_adapter = get_json(&router, "/v1/search?query=meta.adapter:waxum").await;
    assert_eq!(by_adapter.as_array().unwrap().len(), 1);
    assert_eq!(by_adapter[0]["source"], "whatsapp");
    let by_adapter_tg = get_json(&router, "/v1/search?query=meta.adapter:telegram_mcp").await;
    assert_eq!(by_adapter_tg.as_array().unwrap().len(), 1);
    // Capture method (webhook vs polling) is metadata too.
    let by_capture = get_json(&router, "/v1/search?query=meta.capture:webhook").await;
    assert_eq!(by_capture.as_array().unwrap().len(), 2);

    // 3. Both sources are searchable and grouped under the same canonical account.
    assert_eq!(
        get_json(&router, "/v1/search?query=waxum")
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let tg = get_json(&router, "/v1/search?query=telegram").await;
    assert_eq!(tg.as_array().unwrap().len(), 1);
    assert_eq!(tg[0]["source"], "telegram");
    assert_eq!(tg[0]["account"], "phone_a");

    let accounts = get_json(&router, "/v1/accounts").await;
    let names: Vec<&str> = accounts
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["id"].as_str())
        .collect();
    assert!(names.contains(&"phone_a"), "{names:?}");

    // 4. Chats from both sources exist, and the Telegram chat is a DM.
    let chats = get_json(&router, "/v1/chats").await;
    assert_eq!(chats.as_array().unwrap().len(), 2);

    // 5. Disabled adapters reject the webhook (fresh config).
    let mut off_cfg = AppConfig::default();
    off_cfg.adapters.waxum = Some(mymessages::config::WaxumAdapterConfig {
        enabled: false,
        ..Default::default()
    });
    let off_db = Database::open(temp_dir.join("off.sqlite3")).unwrap();
    let off_state = AppState::new(off_db, temp_dir.clone(), off_cfg);
    let off_router = create_router(off_state, None);
    let (status, _) = post_json(&off_router, "/v1/webhook/waxum", &waxum).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let _ = fs::remove_dir_all(&temp_dir);
}
