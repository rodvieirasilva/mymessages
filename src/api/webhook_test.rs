use super::*;
use crate::config::{AppConfig, StorageEntry};
use crate::index::Database;
use serde_json::json;
use std::fs;

#[tokio::test]
async fn test_webhook_handlers_and_disabled() {
    let temp_dir = std::env::temp_dir().join(format!("webhook_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();

    let db = Database::open(temp_dir.join("test.sqlite3")).unwrap();
    let mut cfg = AppConfig::default();
    cfg.adapters.evolution.enabled = false;
    cfg.adapters.waha.enabled = false;
    cfg.storages = vec![
        StorageEntry::new_maildir("maildir", temp_dir.join("mail")),
        StorageEntry::new_sqlite("sqlite", temp_dir.join("test.sqlite3")),
    ];

    let state = AppState::new(db, temp_dir.clone(), cfg);

    // Test evolution disabled
    let err_evo = evolution_webhook_handler(State(state.clone()), Json(json!({}))).await;
    assert_eq!(err_evo.err().unwrap().0, StatusCode::FORBIDDEN);

    // Test waha disabled
    let err_waha = waha_webhook_handler(State(state.clone()), Json(json!({}))).await;
    assert_eq!(err_waha.err().unwrap().0, StatusCode::FORBIDDEN);

    // Enable WAHA and test ingestion
    let mut enabled_cfg = AppConfig::default();
    enabled_cfg.adapters.waha.enabled = true;
    enabled_cfg.storages = vec![
        StorageEntry::new_maildir("maildir", temp_dir.join("mail2")),
        StorageEntry::new_sqlite("sqlite", temp_dir.join("test2.sqlite3")),
    ];
    let fresh_db = Database::open(temp_dir.join("test2.sqlite3")).unwrap();
    let enabled_state = AppState::new(fresh_db, temp_dir.clone(), enabled_cfg);

    let waha_payload = json!({
        "event": "message",
        "session": "default",
        "payload": {
            "id": "waha_test_msg_01",
            "timestamp": 1700000000,
            "from": "5511999998888@c.us",
            "to": "5511988887777@c.us",
            "fromMe": false,
            "body": "Test message from WAHA webhook",
            "hasMedia": false
        }
    });

    let resp = waha_webhook_handler(State(enabled_state.clone()), Json(waha_payload.clone()))
        .await
        .unwrap();
    let body = resp.into_response();
    assert_eq!(body.status(), StatusCode::OK);

    // Second time should be duplicate_skipped
    let dup_resp = waha_webhook_handler(State(enabled_state), Json(waha_payload))
        .await
        .unwrap();
    assert_eq!(dup_resp.into_response().status(), StatusCode::OK);

    let _ = fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_waxum_and_telegram_webhook_handlers() {
    let temp_dir = std::env::temp_dir().join(format!("webhook_test_wx_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();
    let db_path = temp_dir.join("test.sqlite3");
    let db = Database::open(&db_path).unwrap();
    let mut cfg = AppConfig::default();
    cfg.adapters.waxum = Some(crate::config::WaxumAdapterConfig {
        enabled: true,
        ..Default::default()
    });
    cfg.adapters.telegram = Some(crate::config::TelegramAdapterConfig {
        enabled: true,
        ..Default::default()
    });
    cfg.storages = vec![
        StorageEntry::new_maildir("maildir", temp_dir.join("mail")),
        StorageEntry::new_sqlite("sqlite", &db_path),
    ];
    let state = AppState::new(db, temp_dir.clone(), cfg);

    let waxum_payload = json!({
        "session_id": "bob",
        "event": "message",
        "data": {
            "message_id": "WAX_E2E_1",
            "chat": "5511999999999@s.whatsapp.net",
            "sender_jid": "5511999999999@s.whatsapp.net",
            "push_name": "Alice",
            "is_from_me": false,
            "text": "hello from waxum webhook",
            "timestamp": 1710000100
        }
    });
    let body = axum::body::Bytes::from(serde_json::to_vec(&waxum_payload).unwrap());
    let resp = waxum_webhook_handler(State(state.clone()), axum::http::HeaderMap::new(), body)
        .await
        .unwrap();
    assert_eq!(resp.into_response().status(), StatusCode::OK);

    // Telegram id-only push is ignored (history pull fetches the content).
    let stub = json!({"name": "message", "data": {"chat_id": "42", "message_id": "7"}});
    let body = axum::body::Bytes::from(serde_json::to_vec(&stub).unwrap());
    let resp = telegram_webhook_handler(State(state.clone()), axum::http::HeaderMap::new(), body)
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(resp.into_response().into_body(), 4096)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["status"],
        "ignored"
    );

    // A richer telegram payload is ingested.
    let rich = json!({
        "name": "message",
        "data": {
            "chat_id": "42",
            "message_id": "8",
            "timestamp": "2026-12-11T20:45:12Z",
            "sender_id": "42",
            "sender_name": "Bob",
            "text": "telegram push with content"
        }
    });
    let body = axum::body::Bytes::from(serde_json::to_vec(&rich).unwrap());
    let resp = telegram_webhook_handler(State(state.clone()), axum::http::HeaderMap::new(), body)
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(resp.into_response().into_body(), 4096)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["status"],
        "indexed"
    );

    // Malformed JSON body -> 400.
    let bad = axum::body::Bytes::from_static(b"{not json");
    let (code, _) = waxum_webhook_handler(State(state.clone()), axum::http::HeaderMap::new(), bad)
        .await
        .err()
        .unwrap();
    assert_eq!(code, StatusCode::BAD_REQUEST);

    // A configured secret that is missing from the environment fails closed (401).
    let mut secret_cfg = AppConfig::default();
    secret_cfg.adapters.waxum = Some(crate::config::WaxumAdapterConfig {
        enabled: true,
        webhook_secret_env: Some("MYMESSAGES_TEST_MISSING_WEBHOOK_SECRET".into()),
        ..Default::default()
    });
    let secret_db = Database::open(temp_dir.join("secret.sqlite3")).unwrap();
    let secret_state = AppState::new(secret_db, temp_dir.clone(), secret_cfg);
    let signed_body = axum::body::Bytes::from(serde_json::to_vec(&waxum_payload).unwrap());
    let (code, _) = waxum_webhook_handler(
        State(secret_state),
        axum::http::HeaderMap::new(),
        signed_body,
    )
    .await
    .err()
    .unwrap();
    assert_eq!(code, StatusCode::UNAUTHORIZED);

    // Disabled Telegram adapter -> 403.
    let mut tg_off = AppConfig::default();
    tg_off.adapters.telegram = Some(crate::config::TelegramAdapterConfig {
        enabled: false,
        ..Default::default()
    });
    let off_db = Database::open(temp_dir.join("tg_off.sqlite3")).unwrap();
    let off_state = AppState::new(off_db, temp_dir.clone(), tg_off);
    let (code, _) = telegram_webhook_handler(
        State(off_state),
        axum::http::HeaderMap::new(),
        axum::body::Bytes::from_static(b"{}"),
    )
    .await
    .err()
    .unwrap();
    assert_eq!(code, StatusCode::FORBIDDEN);

    // Search finds both sources.
    let db = Database::open(&db_path).unwrap();
    let rows: Vec<String> = db
        .conn()
        .prepare("SELECT message_id FROM messages_fts WHERE messages_fts MATCH 'hello OR telegram'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(rows.len(), 2, "{rows:?}");

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_hmac_signature_helpers() {
    // RFC 4231 test case 2
    let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
    assert_eq!(
        hex::encode(mac),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    assert!(hmac_hex_matches(
        "Jefe",
        b"what do ya want for nothing?",
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    ));
    assert!(!hmac_hex_matches(
        "Jefe",
        b"tampered",
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    ));
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(mac);
    assert!(hmac_b64_matches(
        "Jefe",
        b"what do ya want for nothing?",
        &b64
    ));
    assert!(!hmac_b64_matches("Jefe", b"tampered", &b64));
}
