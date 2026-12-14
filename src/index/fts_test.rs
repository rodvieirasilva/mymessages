use super::*;
use crate::index::{Database, index_message};
use crate::models::{CanonicalAttachment, CanonicalMessage, CanonicalParticipant};
use chrono::Utc;

#[test]
fn test_search_and_metadata_filter() {
    let mut db = Database::in_memory().unwrap();

    let msg = CanonicalMessage {
        id: "msg_fts_1".into(),
        source: "whatsapp".into(),
        account: "default".into(),
        conversation_id: "conv_fts".into(),
        conversation_name: Some("Test Group".into()),
        is_group: true,
        sender: CanonicalParticipant {
            id: "user_fts".into(),
            name: Some("Alice".into()),
            phone_number: Some("+123456789".into()),
        },
        recipients: Vec::new(),
        timestamp: Utc::now(),
        body: Some("Contract proposal for the new messaging vault".into()),
        attachments: vec![CanonicalAttachment::new(
            Some("contract.pdf".into()),
            "application/pdf".into(),
            b"pdf-content".to_vec(),
        )],
        reply_to_id: None,
        is_from_me: false,
        raw_payload: serde_json::json!({
            "order": {
                "id": "ORD-12345",
                "customer": "ACME Corp"
            }
        }),
    };

    index_message(db.conn_mut(), &msg, "hash_fts_1", "mail/wh/cur/1.eml").unwrap();

    // 1. Text search
    let q = SearchQuery {
        query: "Contract proposal".into(),
        ..Default::default()
    };
    let results = search_messages(db.conn(), &q).unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id, "whatsapp:msg_fts_1");
    assert!(results[0].snippet.is_some());
    assert_eq!(results[0].attachments.len(), 1);

    // 2. Metadata search
    let q_meta = SearchQuery {
        query: "meta.order.id:ORD-12345".into(),
        ..Default::default()
    };
    let res_meta = search_messages(db.conn(), &q_meta).unwrap();
    assert_eq!(res_meta.len(), 1);
    assert_eq!(res_meta[0].id, "whatsapp:msg_fts_1");

    // 3. Multi-word unquoted search
    let q_multi = SearchQuery {
        query: "proposal vault".into(),
        ..Default::default()
    };
    let res_multi = search_messages(db.conn(), &q_multi).unwrap();
    assert_eq!(res_multi.len(), 1);
}

#[test]
fn test_search_query_date_params_compile() {
    use crate::index::lucene::parse_flexible_date;

    let start = parse_flexible_date("2026-01-01").unwrap();
    let q = SearchQuery {
        from_date: Some("2026-01-01".into()),
        to_date: Some("2026-01-02".into()),
        ..Default::default()
    };
    let compiled = q.to_compiled();
    assert_eq!(compiled.from_timestamp, Some(start));
    // A plain date upper bound covers the whole day.
    assert_eq!(compiled.to_timestamp, Some(start + 86_400 + 86_399));

    let lucene = SearchQuery {
        query: "after:2026-01-01 before:2026-01-02".into(),
        ..Default::default()
    };
    let compiled2 = lucene.to_compiled();
    assert_eq!(compiled2.from_timestamp, Some(start));
    assert_eq!(compiled2.to_timestamp, Some(start + 86_400));
}

#[test]
fn test_search_hydrates_reactions_metadata() {
    let mut db = Database::in_memory().unwrap();
    let msg = CanonicalMessage {
        id: "msg_r1".into(),
        source: "whatsapp".into(),
        account: "default".into(),
        conversation_id: "conv_r".into(),
        conversation_name: Some("Grupo".into()),
        is_group: true,
        sender: CanonicalParticipant {
            id: "u1".into(),
            name: Some("Alice".into()),
            phone_number: None,
        },
        recipients: Vec::new(),
        timestamp: Utc::now(),
        body: Some("reaction target".into()),
        attachments: vec![],
        reply_to_id: None,
        is_from_me: false,
        raw_payload: serde_json::json!({
            "adapter": "uback",
            "reactions": [
                {"sender": "5511999990000@s.whatsapp.net", "reaction": "👍", "timestamp": 1700000000},
                {"sender": "5511888880000@s.whatsapp.net", "reaction": "👍", "timestamp": 1700000001}
            ]
        }),
    };
    index_message(db.conn_mut(), &msg, "hash_r1", "").unwrap();
    // A known reactor display name is joined when hydrating.
    db.conn()
        .execute_batch(
            "INSERT OR IGNORE INTO sources (id, name) VALUES ('whatsapp', 'WhatsApp');
             INSERT INTO contacts (id, source_id, account_id, remote_id, display_name)
               VALUES ('whatsapp:default:5511999990000@s.whatsapp.net', 'whatsapp', 'default', '5511999990000@s.whatsapp.net', 'Alice');",
        )
        .unwrap();

    let q = SearchQuery {
        query: "reaction".into(),
        ..Default::default()
    };
    let results = search_messages(db.conn(), &q).unwrap();
    assert_eq!(results.len(), 1);
    let reactions = &results[0].reactions;
    assert_eq!(reactions.len(), 2);
    assert_eq!(reactions[0].reaction, "👍");
    assert_eq!(reactions[0].sender_name.as_deref(), Some("Alice"));
    assert_eq!(reactions[1].sender_name, None);
}

#[test]
fn test_search_hydrates_reply_preview() {
    let mut db = Database::in_memory().unwrap();
    let base = |id: &str, body: &str, reply: Option<&str>| CanonicalMessage {
        id: id.into(),
        source: "whatsapp".into(),
        account: "default".into(),
        conversation_id: "conv_q".into(),
        conversation_name: Some("Grupo".into()),
        is_group: true,
        sender: CanonicalParticipant {
            id: "u1".into(),
            name: Some("Alice".into()),
            phone_number: None,
        },
        recipients: vec![],
        timestamp: Utc::now(),
        body: Some(body.into()),
        attachments: vec![],
        reply_to_id: reply.map(str::to_string),
        is_from_me: false,
        raw_payload: serde_json::json!({}),
    };
    index_message(
        db.conn_mut(),
        &base("ORIGINAL", "pergunta original", None),
        "h1",
        "",
    )
    .unwrap();
    index_message(
        db.conn_mut(),
        &base("ANSWER", "resposta com citacao", Some("ORIGINAL")),
        "h2",
        "",
    )
    .unwrap();

    let q = SearchQuery {
        query: "citacao".into(),
        ..Default::default()
    };
    let results = search_messages(db.conn(), &q).unwrap();
    assert_eq!(results.len(), 1);
    let reply = results[0]
        .reply_to
        .as_ref()
        .expect("reply preview hydrated");
    assert_eq!(reply.id, "ORIGINAL");
    assert_eq!(reply.sender_name.as_deref(), Some("Alice"));
    assert_eq!(reply.body.as_deref(), Some("pergunta original"));
}

#[test]
fn test_chat_listing_and_reaction_filter_use_indexes() {
    let db = Database::in_memory().unwrap();
    db.conn()
        .execute_batch(
            "INSERT OR IGNORE INTO sources (id, name) VALUES ('wa', 'WhatsApp');
             INSERT INTO contacts (id, source_id, account_id, remote_id, display_name) VALUES ('ct1', 'wa', 'a1', '123', 'Alice');
             INSERT INTO conversations (id, source_id, account_id, remote_id, name, is_group) VALUES ('c1', 'wa', 'a1', '123', 'Alice', 0);
             INSERT INTO messages (id, source_id, account_id, conversation_id, sender_id, timestamp, body, eml_path, has_attachments, is_from_me, content_hash)
               VALUES ('wa:a1:m1', 'wa', 'a1', 'c1', 'ct1', 100, 'oi', '', 0, 0, 'h1');
             INSERT INTO message_metadata (message_id, key, value) VALUES ('wa:a1:m1', 'reactions[0].reaction', 'thumbs');",
        )
        .unwrap();

    let plan = |sql: &str| -> String {
        let mut stmt = db
            .conn()
            .prepare(&format!("EXPLAIN QUERY PLAN {}", sql))
            .unwrap();
        let rows: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(3))
            .unwrap()
            .flatten()
            .collect();
        rows.join(" | ")
    };

    let chat_plan = plan(
        "SELECT m.id FROM messages m JOIN conversations c ON c.id = m.conversation_id JOIN contacts ct ON ct.id = m.sender_id WHERE m.conversation_id = 'c1' ORDER BY m.timestamp DESC LIMIT 50",
    );
    assert!(
        chat_plan.contains("idx_messages_conversation_ts")
            || chat_plan.contains("idx_messages_conv_ts"),
        "{chat_plan}"
    );

    let reaction_plan = plan(
        "SELECT m.id FROM messages m WHERE m.id IN (SELECT md.message_id FROM message_metadata md WHERE md.key = 'reactions[0].reaction' AND md.value = 'thumbs')",
    );
    assert!(reaction_plan.contains("idx_meta_key"), "{reaction_plan}");
}
