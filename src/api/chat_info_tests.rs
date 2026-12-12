use super::*;
use crate::config::AppConfig;
use crate::index::{Database, index_message};
use crate::models::{CanonicalMessage, CanonicalParticipant};
use axum::body::to_bytes;
use chrono::{TimeZone, Utc};

#[tokio::test]
async fn test_get_chat_info_handler_stats_and_404() {
    let mut db = Database::in_memory().unwrap();
    let msgs = [
        ("m1", "alice", "Alice", true, 1700000000),
        ("m2", "alice", "Alice", true, 1700003600),
        ("m3", "carolina", "Carolina", false, 1700090000),
    ];
    for (id, sid, sname, from_me, ts) in msgs {
        let msg = CanonicalMessage {
            id: id.into(),
            source: "whatsapp".into(),
            account: "alex_phone".into(),
            conversation_id: "chat_group_1".into(),
            conversation_name: Some("Project Team".into()),
            is_group: true,
            sender: CanonicalParticipant {
                id: sid.into(),
                name: Some(sname.into()),
                phone_number: None,
            },
            recipients: vec![],
            timestamp: Utc.timestamp_opt(ts, 0).unwrap(),
            body: Some("hello".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: from_me,
            raw_payload: serde_json::json!({}),
        };
        index_message(db.conn_mut(), &msg, &format!("hash_{id}"), "mail/1.eml").unwrap();
    }

    let mut cfg = AppConfig::default();
    cfg.accounts
        .aliases
        .insert("alex_phone".into(), "Alex Phone".into());
    let state = AppState::new(db, std::env::temp_dir(), cfg);

    let resp = get_chat_info_handler(
        State(state.clone()),
        Path("whatsapp:alex_phone:chat_group_1".into()),
    )
    .await
    .unwrap()
    .into_response();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(body["total_messages"], 3);
    assert_eq!(body["sent_messages"], 2);
    assert_eq!(body["received_messages"], 1);
    assert_eq!(body["account_alias"], "Alex Phone");
    assert_eq!(body["participants"].as_array().unwrap().len(), 2);
    assert_eq!(body["by_hour"].as_array().unwrap().len(), 24);
    assert_eq!(body["by_weekday"].as_array().unwrap().len(), 7);
    assert!(body["busiest_day"]["count"].as_i64().unwrap() >= 1);

    let missing = get_chat_info_handler(State(state), Path("nonexistent_chat".into())).await;
    assert!(matches!(missing, Err((StatusCode::NOT_FOUND, _))));
}
