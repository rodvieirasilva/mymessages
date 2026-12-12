use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

use super::protocol::{McpCallToolResult, McpTool};
use crate::api::chat_info::query_chat_info;
use crate::index::{
    Database, account_ids_json, build_account_tree, get_vault_stats_for_accounts,
    resolve_account_scope,
};

pub fn get_extra_tools() -> Vec<McpTool> {
    vec![
        McpTool {
            name: "get_account_tree".into(),
            description: "Retrieve the hierarchical tree of account groups and leaf accounts with rolled-up counts.".into(),
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        McpTool {
            name: "get_chat_info".into(),
            description: "Retrieve detailed properties, participant breakdown, media counts, and activity statistics for one or multiple conversations.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "chat_id": { "type": "string", "description": "Single conversation unique ID" },
                    "chat_ids": { "type": "array", "items": { "type": "string" }, "description": "Batch list of conversation IDs to fetch in one call" }
                }
            }),
        },
        McpTool {
            name: "list_people".into(),
            description: "List contacts/people ranked by message volume or name with optional account/group, source, query, and pagination filters.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "account": { "type": "string", "description": "Optional account or group ID filter" },
                    "source": { "type": "string", "description": "Optional source ID filter" },
                    "query": { "type": "string", "description": "Optional display name or remote ID search" },
                    "sort": { "type": "string", "description": "'messages' (default) or 'name'" },
                    "limit": { "type": "integer", "description": "Page size (default 50, max 200)" },
                    "offset": { "type": "integer", "description": "Pagination offset (default 0)" }
                }
            }),
        },
        McpTool {
            name: "get_person_profile".into(),
            description: "Retrieve one or multiple people's profiles, activity summaries, and optionally their top conversations.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "person_id": { "type": "string", "description": "Single contact unique ID" },
                    "person_ids": { "type": "array", "items": { "type": "string" }, "description": "Batch list of contact IDs to fetch in one call" },
                    "account": { "type": "string", "description": "Optional account or group ID filter" },
                    "source": { "type": "string", "description": "Optional source ID filter" },
                    "include_chats": { "type": "boolean", "description": "Include top chats for each person (default true)" }
                }
            }),
        },
        McpTool {
            name: "get_vault_stats".into(),
            description: "Retrieve aggregate vault statistics (messages, chats, contacts, attachments, sources) optionally scoped to an account or group.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "account": { "type": "string", "description": "Optional account or group ID filter" }
                }
            }),
        },
    ]
}

pub fn execute_extra_tool(db: &Database, name: &str, args: &Value) -> McpCallToolResult {
    let conn = db.conn();
    match name {
        "get_account_tree" => match build_account_tree(conn, &BTreeMap::new(), &[]) {
            Ok(tree) => McpCallToolResult::text(format!(
                "Retrieved {} root account nodes:\n{}",
                tree.len(),
                serde_json::to_string_pretty(&tree).unwrap_or_default()
            )),
            Err(e) => McpCallToolResult::error(format!("Failed to build account tree: {}", e)),
        },
        "get_chat_info" => {
            if let Some(arr) = args.get("chat_ids").and_then(|v| v.as_array()) {
                let ids: Vec<&str> = arr.iter().filter_map(|v| v.as_str()).take(50).collect();
                let mut infos = Vec::with_capacity(ids.len());
                for cid in ids {
                    if let Ok(info) = query_chat_info(conn, &BTreeMap::new(), cid) {
                        infos.push(info);
                    }
                }
                return McpCallToolResult::text(
                    serde_json::to_string_pretty(&infos).unwrap_or_default(),
                );
            }
            let Some(chat_id) = args.get("chat_id").and_then(|v| v.as_str()) else {
                return McpCallToolResult::error("Missing required parameter: chat_id or chat_ids");
            };
            match query_chat_info(conn, &BTreeMap::new(), chat_id) {
                Ok(info) => {
                    McpCallToolResult::text(serde_json::to_string_pretty(&info).unwrap_or_default())
                }
                Err((_, msg)) => McpCallToolResult::error(msg),
            }
        }
        "list_people" => exec_list_people(conn, args),
        "get_person_profile" => exec_person_profile(conn, args),
        "get_vault_stats" => {
            let account = args.get("account").and_then(|v| v.as_str());
            let scope = resolve_account_scope(conn, &[], account).unwrap_or(None);
            match get_vault_stats_for_accounts(conn, Path::new(""), scope.as_deref()) {
                Ok(stats) => McpCallToolResult::text(
                    serde_json::to_string_pretty(&stats).unwrap_or_default(),
                ),
                Err(e) => McpCallToolResult::error(format!("Failed to get vault stats: {}", e)),
            }
        }
        _ => McpCallToolResult::error(format!("Unknown tool: {}", name)),
    }
}

fn exec_list_people(conn: &rusqlite::Connection, args: &Value) -> McpCallToolResult {
    let account = args.get("account").and_then(|v| v.as_str());
    let source = args.get("source").and_then(|v| v.as_str());
    let query = args
        .get("query")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty());
    let sort = args
        .get("sort")
        .and_then(|v| v.as_str())
        .unwrap_or("messages");
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(50)
        .min(200) as i64;
    let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as i64;
    let scope = resolve_account_scope(conn, &[], account).unwrap_or(None);
    let acct_json = account_ids_json(scope.as_deref());
    let like_pat = query.map(|s| format!("%{}%", s.trim()));
    let order_by = if sort == "name" {
        "LOWER(COALESCE(NULLIF(ct.display_name, ''), ct.remote_id)) ASC, total_messages DESC"
    } else {
        "total_messages DESC, ct.id ASC"
    };
    let sql = format!(
        "SELECT ct.id, ct.display_name, ct.remote_id, COUNT(m.id) as total_messages,
                COUNT(DISTINCT m.conversation_id) as chat_count, COUNT(*) OVER() as total_count
         FROM contacts ct JOIN messages m ON m.sender_id = ct.id
         WHERE (?1 IS NULL OR m.account_id IN (SELECT value FROM json_each(?1)))
           AND (?2 IS NULL OR m.source_id = ?2)
           AND (?3 IS NULL OR ct.display_name LIKE ?3 OR ct.remote_id LIKE ?3)
         GROUP BY ct.id ORDER BY {order_by} LIMIT ?4 OFFSET ?5"
    );
    let mut stmt = match conn.prepare(&sql) {
        Ok(s) => s,
        Err(e) => return McpCallToolResult::error(format!("DB query error: {}", e)),
    };
    let mut total: i64 = 0;
    let people: Vec<Value> = stmt
        .query_map(
            rusqlite::params![acct_json.as_deref(), source, like_pat, limit, offset],
            |r| {
                total = r.get(5)?;
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "display_name": r.get::<_, Option<String>>(1)?,
                    "remote_id": r.get::<_, String>(2)?,
                    "total_messages": r.get::<_, i64>(3)?,
                    "chat_count": r.get::<_, i64>(4)?,
                }))
            },
        )
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    McpCallToolResult::text(format!(
        "Retrieved {} people (total: {}):\n{}",
        people.len(),
        total,
        serde_json::to_string_pretty(&people).unwrap_or_default()
    ))
}

fn fetch_single_person_profile(
    conn: &rusqlite::Connection,
    person_id: &str,
    acct_json: Option<&str>,
    source: Option<&str>,
    include_chats: bool,
) -> Option<Value> {
    let mut profile = conn
        .query_row(
            "SELECT ct.id, ct.display_name, ct.remote_id, COUNT(m.id),
                    COUNT(DISTINCT m.conversation_id), MIN(m.timestamp), MAX(m.timestamp)
             FROM contacts ct LEFT JOIN messages m ON m.sender_id = ct.id
               AND (?2 IS NULL OR m.account_id IN (SELECT value FROM json_each(?2)))
               AND (?3 IS NULL OR m.source_id = ?3)
             WHERE ct.id = ?1 GROUP BY ct.id",
            rusqlite::params![person_id, acct_json, source],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "display_name": r.get::<_, Option<String>>(1)?,
                    "remote_id": r.get::<_, String>(2)?,
                    "total_messages": r.get::<_, i64>(3)?,
                    "chat_count": r.get::<_, i64>(4)?,
                    "first_seen": r.get::<_, Option<i64>>(5)?,
                    "last_seen": r.get::<_, Option<i64>>(6)?,
                }))
            },
        )
        .ok()?;
    if include_chats {
        let chats: Vec<Value> = conn
            .prepare(
                "SELECT c.id, c.name, c.source_id, COUNT(m.id) as cnt, MAX(m.timestamp)
                 FROM messages m JOIN conversations c ON c.id = m.conversation_id
                 WHERE m.sender_id = ?1
                   AND (?2 IS NULL OR m.account_id IN (SELECT value FROM json_each(?2)))
                   AND (?3 IS NULL OR m.source_id = ?3)
                 GROUP BY c.id ORDER BY cnt DESC LIMIT 20",
            )
            .and_then(|mut s| {
                let rows = s.query_map(rusqlite::params![person_id, acct_json, source], |r| {
                    Ok(json!({
                        "chat_id": r.get::<_, String>(0)?,
                        "chat_name": r.get::<_, Option<String>>(1)?,
                        "source": r.get::<_, String>(2)?,
                        "message_count": r.get::<_, i64>(3)?,
                        "last_message_at": r.get::<_, Option<i64>>(4)?,
                    }))
                })?;
                Ok(rows.flatten().collect())
            })
            .unwrap_or_default();
        profile["chats"] = json!(chats);
    }
    Some(profile)
}

fn exec_person_profile(conn: &rusqlite::Connection, args: &Value) -> McpCallToolResult {
    let account = args.get("account").and_then(|v| v.as_str());
    let source = args.get("source").and_then(|v| v.as_str());
    let include_chats = args
        .get("include_chats")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let scope = resolve_account_scope(conn, &[], account).unwrap_or(None);
    let acct_json = account_ids_json(scope.as_deref());

    if let Some(arr) = args.get("person_ids").and_then(|v| v.as_array()) {
        let ids: Vec<&str> = arr.iter().filter_map(|v| v.as_str()).take(50).collect();
        let profiles: Vec<Value> = ids
            .into_iter()
            .filter_map(|pid| {
                fetch_single_person_profile(conn, pid, acct_json.as_deref(), source, include_chats)
            })
            .collect();
        return McpCallToolResult::text(
            serde_json::to_string_pretty(&profiles).unwrap_or_default(),
        );
    }
    let Some(person_id) = args.get("person_id").and_then(|v| v.as_str()) else {
        return McpCallToolResult::error("Missing required parameter: person_id or person_ids");
    };
    match fetch_single_person_profile(conn, person_id, acct_json.as_deref(), source, include_chats)
    {
        Some(profile) => {
            McpCallToolResult::text(serde_json::to_string_pretty(&profile).unwrap_or_default())
        }
        None => McpCallToolResult::error(format!("Person '{}' not found", person_id)),
    }
}
