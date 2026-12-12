use super::protocol::{McpCallToolResult, McpTool};
use super::tools_extra::{execute_extra_tool, get_extra_tools};
use crate::index::{
    Database, SearchRequest, apply_account_scope_to_query, get_chat_messages_window, list_accounts,
    list_chats_paginated, resolve_account_scope,
};
use serde_json::{Value, json};

pub fn get_available_tools() -> Vec<McpTool> {
    let mut tools = vec![
        McpTool {
            name: "search_messages".into(),
            description: "Search messages across accounts in the vault using SQLite FTS5, Lucene query syntax, or Elasticsearch JSON Query DSL.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search keyword or Lucene query (e.g. 'contract from:Alice account:phone_a after:2024-01-01')" },
                    "query_dsl": { "type": "object", "description": "Optional Elasticsearch-style JSON Query DSL object" },
                    "from_date": { "type": "string", "description": "Filter on or after this date (ISO-8601 or YYYY-MM-DD)" },
                    "to_date": { "type": "string", "description": "Filter on or before this date (ISO-8601 or YYYY-MM-DD)" },
                    "sender": { "type": "string", "description": "Filter by sender name or ID" },
                    "sender_id": { "type": "string", "description": "Filter by exact sender contact ID" },
                    "sender_ids": { "type": "array", "items": { "type": "string" }, "description": "Filter by multiple sender contact IDs in one call" },
                    "chat_id": { "type": "string", "description": "Optional conversation ID or remote JID" },
                    "chat_ids": { "type": "array", "items": { "type": "string" }, "description": "Filter by multiple conversation IDs or remote JIDs in one call" },
                    "source": { "type": "string", "description": "Source filter: 'whatsapp', 'whatsapp_business', 'folder', etc." },
                    "sources": { "type": "array", "items": { "type": "string" }, "description": "Filter by multiple sources in one call" },
                    "account": { "type": "string", "description": "Optional account or group ID filter" },
                    "accounts": { "type": "array", "items": { "type": "string" }, "description": "Filter by multiple account or group IDs in one call" },
                    "has_media": { "type": "boolean", "description": "Filter messages with attachments" },
                    "media_type": { "type": "string", "description": "Filter by media type: 'image', 'audio', 'document', 'video'" },
                    "media_types": { "type": "array", "items": { "type": "string" }, "description": "Filter by multiple media types in one call" },
                    "is_from_me": { "type": "boolean", "description": "true for outgoing, false for incoming" },
                    "metadata": { "type": "object", "description": "Key-value map of arbitrary metadata filters" },
                    "mode": { "type": "string", "enum": ["keyword", "hybrid", "semantic"], "description": "Search mode: keyword (default FTS5), hybrid (FTS5 + vector RRF), or semantic (pure vector)" },
                    "fts_candidate_limit": { "type": "integer", "description": "Per-request RAG override for max FTS5 candidates (default 500)" },
                    "vector_top_k": { "type": "integer", "description": "Per-request RAG override for top-K vector results (default 50)" },
                    "vector_scan_limit": { "type": "integer", "description": "Per-request RAG override for Pass 1 embedding scan cap (default 5000; 0 = unlimited)" },
                    "hybrid_weight": { "type": "number", "description": "Per-request RAG override for RRF vector weight (0.0-1.0, default 0.5)" },
                    "context_messages": { "type": "integer", "description": "Include +/-N surrounding messages from the same chat inline (max 10) to avoid N+1 get_chat_history calls" },
                    "limit": { "type": "integer", "description": "Max results to return (default 20, max 100)" },
                    "offset": { "type": "integer", "description": "Pagination offset (default 0)" }
                }
            }),
        },
        McpTool {
            name: "list_accounts".into(),
            description: "List all indexed messaging accounts in the vault with message and conversation counts.".into(),
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        McpTool {
            name: "list_chats".into(),
            description: "List conversations and group chats in the vault with metadata including account, participant names, message counts, and last activity.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "source": { "type": "string", "description": "Optional source filter (e.g. 'whatsapp')" },
                    "account": { "type": "string", "description": "Optional account or group filter" },
                    "query": { "type": "string", "description": "Optional query filter matching contact name, ID, or message text" },
                    "limit": { "type": "integer", "description": "Optional max conversations to return (max 500)" },
                    "offset": { "type": "integer", "description": "Optional pagination offset" },
                    "include_last_message": { "type": "boolean", "description": "Include last message body preview (default: true; set false for faster index-only listing)" }
                }
            }),
        },
        McpTool {
            name: "get_chat_history".into(),
            description: "Retrieve chronological message history for a specific conversation ID.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "chat_id": { "type": "string", "description": "Conversation unique ID" },
                    "limit": { "type": "integer", "description": "Max messages to retrieve (default 30)" },
                    "before": { "type": "integer", "description": "Timestamp cursor to paginate backwards" },
                    "after": { "type": "integer", "description": "Timestamp cursor to paginate forwards" },
                    "around": { "type": "integer", "description": "Timestamp cursor to fetch context centered around" }
                },
                "required": ["chat_id"]
            }),
        },
        McpTool {
            name: "get_attachment_info".into(),
            description: "Retrieve metadata, MIME type, SHA-256 hash, and storage path for one or multiple attachments in a single call.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "attachment_id": { "type": "string", "description": "Single attachment unique ID" },
                    "attachment_ids": { "type": "array", "items": { "type": "string" }, "description": "Batch list of attachment IDs to fetch in one SQL query" }
                }
            }),
        },
    ];
    tools.extend(get_extra_tools());
    tools
}

fn parse_string_list(val: Option<&Value>) -> Option<Vec<String>> {
    match val? {
        Value::Array(arr) => {
            let v: Vec<String> = arr
                .iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect();
            if v.is_empty() { None } else { Some(v) }
        }
        Value::String(s) => crate::index::query_dsl::parse_csv_list(Some(s.as_str())),
        _ => None,
    }
}

pub fn execute_tool(db: &Database, name: &str, args: &Value) -> McpCallToolResult {
    match name {
        "search_messages" => {
            let limit = args
                .get("limit")
                .and_then(|l| l.as_u64())
                .map(|u| u as usize)
                .unwrap_or(20);
            let offset = args
                .get("offset")
                .and_then(|l| l.as_u64())
                .map(|u| u as usize);
            let mut req = if let Some(dsl) = args.get("query_dsl") {
                SearchRequest {
                    query: Some(dsl.clone()),
                    ..Default::default()
                }
            } else {
                let query_str = args
                    .get("query")
                    .and_then(|q| q.as_str())
                    .map(|s| s.to_string());
                SearchRequest {
                    query_string: query_str,
                    ..Default::default()
                }
            };

            req.from_date = args
                .get("from_date")
                .and_then(|d| d.as_str())
                .map(|s| s.to_string());
            req.to_date = args
                .get("to_date")
                .and_then(|d| d.as_str())
                .map(|s| s.to_string());
            req.sender = args
                .get("sender")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string());
            req.sender_id = args
                .get("sender_id")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string());
            req.sender_ids = parse_string_list(args.get("sender_ids"));
            req.chat_id = args
                .get("chat_id")
                .and_then(|c| c.as_str())
                .map(|s| s.to_string());
            req.chat_ids = parse_string_list(args.get("chat_ids"));
            req.source = args
                .get("source")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string());
            req.sources = parse_string_list(args.get("sources"));
            req.account = args
                .get("account")
                .and_then(|a| a.as_str())
                .map(|s| s.to_string());
            req.accounts = parse_string_list(args.get("accounts"));
            req.has_media = args.get("has_media").and_then(|h| h.as_bool());
            req.media_type = args
                .get("media_type")
                .and_then(|m| m.as_str())
                .map(|s| s.to_string());
            req.media_types = parse_string_list(args.get("media_types"));
            req.is_from_me = args.get("is_from_me").and_then(|f| f.as_bool());
            req.limit = Some(limit);
            req.offset = offset;

            if let Some(meta_obj) = args.get("metadata").and_then(|m| m.as_object()) {
                let mut map = std::collections::HashMap::new();
                for (k, v) in meta_obj {
                    let val_str = v
                        .as_str()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| v.to_string());
                    map.insert(k.clone(), val_str);
                }
                req.metadata = Some(map);
            }

            let mode = args.get("mode").and_then(|v| v.as_str());
            let (use_fts5, use_vector) = crate::index::vector::resolve_search_mode(
                mode,
                args.get("use_fts5").and_then(|v| v.as_bool()),
                args.get("use_vector").and_then(|v| v.as_bool()),
            );
            let merge_results = args.get("merge_results").and_then(|v| v.as_bool());
            let raw_q = args.get("query").and_then(|q| q.as_str()).unwrap_or("");
            let mut compiled = req.compile();
            if let Err(e) = apply_account_scope_to_query(db.conn(), &[], &mut compiled) {
                return McpCallToolResult::error(format!("Account scope error: {}", e));
            }
            let cfg = crate::index::search_models::effective_search_config(
                &crate::config::SearchConfig::default(),
                args.get("fts_candidate_limit")
                    .and_then(|v| v.as_u64())
                    .map(|u| u as usize),
                args.get("vector_top_k")
                    .and_then(|v| v.as_u64())
                    .map(|u| u as usize),
                args.get("vector_scan_limit")
                    .and_then(|v| v.as_u64())
                    .map(|u| u as usize),
                args.get("hybrid_weight")
                    .and_then(|v| v.as_f64())
                    .map(|f| f as f32),
            );
            let ctx_win = args
                .get("context_messages")
                .and_then(|v| v.as_u64())
                .map(|u| u as usize)
                .unwrap_or(0);
            match crate::index::vector::execute_hybrid_search(
                db.conn(),
                &cfg,
                &compiled,
                raw_q,
                use_fts5,
                use_vector,
                merge_results,
            ) {
                Ok(mut results) => {
                    if ctx_win > 0 {
                        let _ = crate::index::fts::attach_context_windows(
                            db.conn(),
                            &mut results,
                            ctx_win,
                        );
                    }
                    let json_text = serde_json::to_string_pretty(&results).unwrap_or_default();
                    McpCallToolResult::text(format!(
                        "Found {} messages:\n{}",
                        results.len(),
                        json_text
                    ))
                }
                Err(crate::index::vector::SearchExecError::InvalidRequest(msg)) => {
                    McpCallToolResult::error(format!("Invalid request: {}", msg))
                }
                Err(crate::index::vector::SearchExecError::Internal(e)) => {
                    McpCallToolResult::error(format!("Search failed: {}", e))
                }
            }
        }

        "list_accounts" => match list_accounts(db.conn()) {
            Ok(accounts) => {
                let json_text = serde_json::to_string_pretty(&accounts).unwrap_or_default();
                McpCallToolResult::text(format!(
                    "Retrieved {} accounts:\n{}",
                    accounts.len(),
                    json_text
                ))
            }
            Err(e) => McpCallToolResult::error(format!("Failed to list accounts: {}", e)),
        },
        "get_embeddings_projection" => {
            let source = args.get("source").and_then(|s| s.as_str());
            let account = args.get("account").and_then(|a| a.as_str());
            let limit = args
                .get("limit")
                .and_then(|l| l.as_u64())
                .map(|u| u as usize)
                .unwrap_or(200);
            let model = args
                .get("model")
                .and_then(|m| m.as_str())
                .unwrap_or("local-minilm-384");
            let scope = resolve_account_scope(db.conn(), &[], account).unwrap_or(None);
            match crate::index::pca::project_embeddings_pca_for_accounts(
                db.conn(),
                model,
                source,
                scope.as_deref(),
                limit,
            ) {
                Ok(points) => {
                    let json_text = serde_json::to_string_pretty(&points).unwrap_or_default();
                    McpCallToolResult::text(format!(
                        "Projected {} embedding points:\n{}",
                        points.len(),
                        json_text
                    ))
                }
                Err(e) => McpCallToolResult::error(format!("Failed to project embeddings: {}", e)),
            }
        }

        "list_chats" => {
            let source = args.get("source").and_then(|s| s.as_str());
            let account = args.get("account").and_then(|a| a.as_str());
            let query = args.get("query").and_then(|q| q.as_str());
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let offset = args
                .get("offset")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let include_last = args
                .get("include_last_message")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let scope = match resolve_account_scope(db.conn(), &[], account) {
                Ok(s) => s,
                Err(e) => return McpCallToolResult::error(format!("Account scope error: {}", e)),
            };
            match list_chats_paginated(
                db.conn(),
                source,
                None,
                scope.as_deref(),
                query,
                None,
                None,
                None,
                limit,
                offset,
                include_last,
            ) {
                Ok((chats, total)) => {
                    let json_text = serde_json::to_string_pretty(&chats).unwrap_or_default();
                    McpCallToolResult::text(format!(
                        "Retrieved {} conversations (total: {}):\n{}",
                        chats.len(),
                        total,
                        json_text
                    ))
                }
                Err(e) => McpCallToolResult::error(format!("Failed to list chats: {}", e)),
            }
        }

        "get_chat_history" => {
            let chat_id = match args.get("chat_id").and_then(|c| c.as_str()) {
                Some(id) => id,
                None => return McpCallToolResult::error("Missing required parameter: chat_id"),
            };
            let limit = args
                .get("limit")
                .and_then(|l| l.as_u64())
                .map(|u| u as usize)
                .unwrap_or(30);
            let before = args.get("before").and_then(|b| b.as_i64());
            let after = args.get("after").and_then(|b| b.as_i64());
            let around = args.get("around").and_then(|b| b.as_i64());

            match get_chat_messages_window(db.conn(), chat_id, limit, before, after, around) {
                Ok(messages) => {
                    let json_text = serde_json::to_string_pretty(&messages).unwrap_or_default();
                    McpCallToolResult::text(format!(
                        "Retrieved {} messages for chat '{}':\n{}",
                        messages.len(),
                        chat_id,
                        json_text
                    ))
                }
                Err(e) => {
                    McpCallToolResult::error(format!("Failed to retrieve chat messages: {}", e))
                }
            }
        }

        "get_attachment_info" => {
            if let Some(ids) = parse_string_list(args.get("attachment_ids")) {
                let ids_json = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into());
                let sql = "
                    SELECT a.id, a.message_id, a.mimetype, a.filename, a.file_size, a.sha256, a.media_type, m.eml_path, a.external_path
                    FROM attachments a
                    JOIN messages m ON m.id = a.message_id
                    WHERE a.id IN (SELECT value FROM json_each(?1))
                ";
                let items: Vec<Value> = db
                    .conn()
                    .prepare(sql)
                    .and_then(|mut s| {
                        let rows = s.query_map([&ids_json], |row| {
                            Ok(json!({
                                "id": row.get::<_, String>(0)?,
                                "message_id": row.get::<_, String>(1)?,
                                "mimetype": row.get::<_, String>(2)?,
                                "filename": row.get::<_, Option<String>>(3)?,
                                "file_size": row.get::<_, i64>(4)?,
                                "sha256": row.get::<_, String>(5)?,
                                "media_type": row.get::<_, String>(6)?,
                                "eml_path": row.get::<_, String>(7)?,
                                "external_path": row.get::<_, Option<String>>(8)?,
                            }))
                        })?;
                        Ok(rows.flatten().collect())
                    })
                    .unwrap_or_default();
                return McpCallToolResult::text(
                    serde_json::to_string_pretty(&items).unwrap_or_default(),
                );
            }
            let att_id = match args.get("attachment_id").and_then(|a| a.as_str()) {
                Some(id) => id,
                None => {
                    return McpCallToolResult::error(
                        "Missing required parameter: attachment_id or attachment_ids",
                    );
                }
            };

            let sql = "
                SELECT a.id, a.message_id, a.mimetype, a.filename, a.file_size, a.sha256, a.media_type, m.eml_path, a.external_path
                FROM attachments a
                JOIN messages m ON m.id = a.message_id
                WHERE a.id = ?1
            ";
            let mut stmt = match db.conn().prepare(sql) {
                Ok(s) => s,
                Err(e) => return McpCallToolResult::error(format!("DB query error: {}", e)),
            };

            let res = stmt.query_row([att_id], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "message_id": row.get::<_, String>(1)?,
                    "mimetype": row.get::<_, String>(2)?,
                    "filename": row.get::<_, Option<String>>(3)?,
                    "file_size": row.get::<_, i64>(4)?,
                    "sha256": row.get::<_, String>(5)?,
                    "media_type": row.get::<_, String>(6)?,
                    "eml_path": row.get::<_, String>(7)?,
                    "external_path": row.get::<_, Option<String>>(8)?,
                }))
            });

            match res {
                Ok(info) => {
                    McpCallToolResult::text(serde_json::to_string_pretty(&info).unwrap_or_default())
                }
                Err(_) => McpCallToolResult::error(format!("Attachment '{}' not found", att_id)),
            }
        }

        _ => execute_extra_tool(db, name, args),
    }
}

#[cfg(test)]
#[path = "tools_test.rs"]
mod tests;
