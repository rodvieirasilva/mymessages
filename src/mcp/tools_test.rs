use super::*;
use crate::index::writer::index_message;
use crate::models::{CanonicalAttachment, CanonicalMessage, CanonicalParticipant};
use chrono::Utc;

fn setup_test_db() -> Database {
    let mut db = Database::in_memory().unwrap();
    let att = CanonicalAttachment::new(
        Some("doc.pdf".into()),
        "application/pdf".into(),
        b"pdfdata".to_vec(),
    );
    let msg = CanonicalMessage {
        id: "msg_mcp_1".into(),
        source: "whatsapp".into(),
        account: "default".into(),
        conversation_id: "chat_mcp_1".into(),
        conversation_name: Some("Project MCP".into()),
        is_group: false,
        sender: CanonicalParticipant {
            id: "sender_1".into(),
            name: Some("Dave".into()),
            phone_number: Some("+12345".into()),
        },
        recipients: vec![],
        timestamp: Utc::now(),
        body: Some("Here is the contract document for our project".into()),
        attachments: vec![att],
        reply_to_id: None,
        is_from_me: false,
        raw_payload: json!({ "session": "work_vault" }),
    };
    index_message(db.conn_mut(), &msg, "hash_mcp_1", "mail/wh/cur/1.eml").unwrap();
    db
}

#[test]
fn test_execute_mcp_tools() {
    let db = setup_test_db();

    // 1. Basic search_messages
    let res = execute_tool(&db, "search_messages", &json!({ "query": "contract" }));
    assert!(!res.is_error);
    assert!(res.content[0].text.contains("Found 1 messages"));

    // 2. Lucene query syntax via query string in MCP
    let res_lucene = execute_tool(
        &db,
        "search_messages",
        &json!({ "query": "contract from:Dave type:document" }),
    );
    assert!(!res_lucene.is_error);
    assert!(res_lucene.content[0].text.contains("Found 1 messages"));

    // 3. Elasticsearch-style JSON Query DSL in MCP
    let res_dsl = execute_tool(
        &db,
        "search_messages",
        &json!({
            "query_dsl": {
                "bool": {
                    "must": [{ "match": { "body": "contract" } }],
                    "filter": [{ "term": { "media_type": "document" } }]
                }
            }
        }),
    );
    assert!(!res_dsl.is_error);
    assert!(res_dsl.content[0].text.contains("Found 1 messages"));

    // 4. list_accounts & list_chats
    let res_accts = execute_tool(&db, "list_accounts", &json!({}));
    assert!(!res_accts.is_error);
    assert!(res_accts.content[0].text.contains("Retrieved 1 accounts"));

    let res_chats = execute_tool(&db, "list_chats", &json!({}));
    assert!(!res_chats.is_error);
    assert!(
        res_chats.content[0]
            .text
            .contains("Retrieved 1 conversations")
    );

    let res_chats_filter = execute_tool(&db, "list_chats", &json!({ "query": "Project" }));
    assert!(!res_chats_filter.is_error);
    assert!(
        res_chats_filter.content[0]
            .text
            .contains("Retrieved 1 conversations")
    );

    let res_chats_none = execute_tool(&db, "list_chats", &json!({ "query": "Nonexistent" }));
    assert!(!res_chats_none.is_error);
    assert!(
        res_chats_none.content[0]
            .text
            .contains("Retrieved 0 conversations")
    );

    // 5. get_chat_history
    let res_hist = execute_tool(
        &db,
        "get_chat_history",
        &json!({ "chat_id": "whatsapp:chat_mcp_1" }),
    );
    assert!(!res_hist.is_error);
    assert!(res_hist.content[0].text.contains("Retrieved 1 messages"));

    // 6. get_attachment_info
    let att_id: String = db
        .conn()
        .query_row("SELECT id FROM attachments LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let res_att = execute_tool(
        &db,
        "get_attachment_info",
        &json!({ "attachment_id": att_id }),
    );
    assert!(!res_att.is_error);
    assert!(res_att.content[0].text.contains("doc.pdf"));

    // Error handling
    assert!(execute_tool(&db, "get_chat_history", &json!({})).is_error);
    assert!(execute_tool(&db, "get_attachment_info", &json!({})).is_error);
    assert!(
        execute_tool(
            &db,
            "get_attachment_info",
            &json!({ "attachment_id": "none" })
        )
        .is_error
    );
    assert!(execute_tool(&db, "random_tool", &json!({})).is_error);
}

#[test]
fn test_mcp_vector_projection_and_validation() {
    let mut db = Database::in_memory().unwrap();
    let msg = CanonicalMessage {
        id: "mcp_vec_1".into(),
        source: "whatsapp".into(),
        account: "acct".into(),
        conversation_id: "c1".into(),
        conversation_name: Some("MCP Chat".into()),
        is_group: false,
        sender: CanonicalParticipant {
            id: "u1".into(),
            name: Some("Alice".into()),
            phone_number: None,
        },
        recipients: vec![],
        timestamp: Utc::now(),
        body: Some("MCP vector test message".into()),
        attachments: vec![],
        reply_to_id: None,
        is_from_me: false,
        raw_payload: serde_json::json!({}),
    };
    let h = msg.compute_content_hash();
    crate::index::index_message(db.conn_mut(), &msg, &h, "").unwrap();
    let prov = crate::index::embeddings::LocalRustEmbeddingProvider::new("local-minilm-384", 64);
    crate::index::vector::backfill_embeddings_batch(db.conn_mut(), &prov, 10).unwrap();

    // 1. get_embeddings_projection
    let res_proj = execute_tool(
        &db,
        "get_embeddings_projection",
        &serde_json::json!({ "source": "whatsapp", "limit": 10 }),
    );
    assert!(!res_proj.is_error);

    // 2. search_messages with use_vector=true when disabled -> error
    let res_err = execute_tool(
        &db,
        "search_messages",
        &serde_json::json!({ "query": "test", "use_vector": true }),
    );
    assert!(res_err.is_error);
}

#[test]
fn test_mcp_extra_tools_and_parity() {
    let db = setup_test_db();
    let tools = get_available_tools();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    for expected in [
        "get_account_tree",
        "get_chat_info",
        "list_people",
        "get_person_profile",
        "get_vault_stats",
    ] {
        assert!(names.contains(&expected), "missing MCP tool {}", expected);
    }

    let tree = execute_tool(&db, "get_account_tree", &json!({}));
    assert!(!tree.is_error);
    assert!(tree.content[0].text.contains("default"));

    let info = execute_tool(
        &db,
        "get_chat_info",
        &json!({ "chat_id": "whatsapp:chat_mcp_1" }),
    );
    assert!(!info.is_error);
    assert!(info.content[0].text.contains("Project MCP"));
    assert!(execute_tool(&db, "get_chat_info", &json!({})).is_error);
    assert!(execute_tool(&db, "get_chat_info", &json!({ "chat_id": "missing" })).is_error);

    let people = execute_tool(&db, "list_people", &json!({ "sort": "name", "limit": 10 }));
    assert!(!people.is_error);
    assert!(people.content[0].text.contains("Dave"));

    let person_id: String = db
        .conn()
        .query_row("SELECT id FROM contacts LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let prof = execute_tool(
        &db,
        "get_person_profile",
        &json!({ "person_id": person_id, "include_chats": true }),
    );
    assert!(!prof.is_error);
    assert!(prof.content[0].text.contains("Project MCP"));
    assert!(execute_tool(&db, "get_person_profile", &json!({})).is_error);
    assert!(
        execute_tool(
            &db,
            "get_person_profile",
            &json!({ "person_id": "missing" })
        )
        .is_error
    );

    let stats = execute_tool(&db, "get_vault_stats", &json!({ "account": "default" }));
    assert!(!stats.is_error);
    assert!(stats.content[0].text.contains("total_messages"));

    let chats_fast = execute_tool(
        &db,
        "list_chats",
        &json!({ "limit": 10, "offset": 0, "include_last_message": false }),
    );
    assert!(!chats_fast.is_error);
    assert!(
        chats_fast.content[0]
            .text
            .contains("Retrieved 1 conversations")
    );
}

#[test]
fn test_mcp_batch_lists_rag_overrides_and_context() {
    let db = setup_test_db();

    // Multi-filter lists + RAG overrides + inline context_messages
    let res = execute_tool(
        &db,
        "search_messages",
        &json!({
            "query": "MCP",
            "sources": ["whatsapp", "folder"],
            "accounts": ["default"],
            "chat_ids": ["whatsapp:chat_mcp_1"],
            "media_types": ["document", "image"],
            "mode": "keyword",
            "fts_candidate_limit": 200,
            "vector_top_k": 15,
            "vector_scan_limit": 1000,
            "hybrid_weight": 0.65,
            "context_messages": 2,
            "limit": 10,
            "offset": 0
        }),
    );
    assert!(
        !res.is_error,
        "search_messages error: {}",
        res.content[0].text
    );
    assert!(res.content[0].text.contains("Found 1 messages"));
    assert!(res.content[0].text.contains("\"context\""));

    // Batch attachment_ids lookup
    let att_id: String = db
        .conn()
        .query_row("SELECT id FROM attachments LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let att_batch = execute_tool(
        &db,
        "get_attachment_info",
        &json!({ "attachment_ids": [att_id, "missing_att"] }),
    );
    assert!(!att_batch.is_error);
    assert!(att_batch.content[0].text.contains(&att_id));

    // Batch chat_ids lookup
    let chat_batch = execute_tool(
        &db,
        "get_chat_info",
        &json!({ "chat_ids": ["whatsapp:chat_mcp_1", "missing_chat"] }),
    );
    assert!(!chat_batch.is_error);
    assert!(chat_batch.content[0].text.contains("Project MCP"));

    // Batch person_ids lookup
    let person_id: String = db
        .conn()
        .query_row("SELECT id FROM contacts LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let person_batch = execute_tool(
        &db,
        "get_person_profile",
        &json!({ "person_ids": [person_id, "missing_person"], "include_chats": true }),
    );
    assert!(!person_batch.is_error);
    assert!(person_batch.content[0].text.contains("Project MCP"));
}
