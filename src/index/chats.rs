use crate::index::fts::{
    SearchResult, attach_message_attachments_batch, attach_message_reactions_batch,
};
use crate::index::lucene::parse_lucene_string;
use crate::index::query_dsl::CompiledQuery;
use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChatSummary {
    pub id: String,
    pub source_id: String,
    pub account_id: String,
    pub remote_id: String,
    pub name: Option<String>,
    pub is_group: bool,
    pub message_count: i64,
    pub last_message: Option<String>,
    pub last_timestamp: Option<i64>,
}

fn to_like_pattern(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.contains('*') {
        trimmed.replace('*', "%")
    } else {
        format!("%{}%", trimmed)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn list_chats(
    conn: &Connection,
    source_filter: Option<&str>,
    account_filter: Option<&str>,
    query_filter: Option<&str>,
    has_media: Option<bool>,
    media_type: Option<&str>,
    is_from_me: Option<bool>,
) -> Result<Vec<ChatSummary>> {
    list_chats_for_accounts(
        conn,
        source_filter,
        account_filter,
        None,
        query_filter,
        has_media,
        media_type,
        is_from_me,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn list_chats_for_accounts(
    conn: &Connection,
    source_filter: Option<&str>,
    account_filter: Option<&str>,
    account_ids: Option<&[String]>,
    query_filter: Option<&str>,
    has_media: Option<bool>,
    media_type: Option<&str>,
    is_from_me: Option<bool>,
) -> Result<Vec<ChatSummary>> {
    let (list, _) = list_chats_paginated(
        conn,
        source_filter,
        account_filter,
        account_ids,
        query_filter,
        has_media,
        media_type,
        is_from_me,
        None,
        None,
        true,
    )?;
    Ok(list)
}

#[allow(clippy::too_many_arguments)]
pub fn list_chats_paginated(
    conn: &Connection,
    source_filter: Option<&str>,
    account_filter: Option<&str>,
    account_ids: Option<&[String]>,
    query_filter: Option<&str>,
    has_media: Option<bool>,
    media_type: Option<&str>,
    is_from_me: Option<bool>,
    limit: Option<usize>,
    offset: Option<usize>,
    include_last_message: bool,
) -> Result<(Vec<ChatSummary>, i64)> {
    let clean_query = query_filter.unwrap_or("").trim();
    let (effective_source, effective_account, query_term) = if clean_query.is_empty() {
        (
            source_filter.map(|s| s.to_string()),
            account_filter.map(|s| s.to_string()),
            None,
        )
    } else {
        let mut compiled = CompiledQuery::default();
        parse_lucene_string(clean_query, &mut compiled);
        let src = source_filter.map(|s| s.to_string()).or(compiled.source);
        let acct = account_filter.map(|s| s.to_string()).or(compiled.account);
        let term = if !compiled.text_terms.is_empty() {
            Some(compiled.text_terms.join(" "))
        } else if let Some(sender) = compiled.sender {
            Some(sender)
        } else if clean_query.contains(':') {
            None
        } else {
            Some(clean_query.to_string())
        };
        (src, acct, term)
    };

    let limit_i64 = limit.map(|l| l.min(500) as i64).unwrap_or(-1);
    let offset_i64 = offset.unwrap_or(0) as i64;

    let last_msg_col = if include_last_message {
        "(SELECT body FROM messages WHERE conversation_id = p.id ORDER BY timestamp DESC LIMIT 1)"
    } else {
        "NULL"
    };

    let sql = format!("
        WITH ranked AS (
            SELECT
                c.id, c.source_id, c.account_id, c.remote_id, c.name, c.is_group,
                COALESCE(cs.msg_count, 0) AS msg_count,
                cs.last_ts AS last_ts
            FROM conversations c
            LEFT JOIN conversation_stats cs ON cs.conversation_id = c.id
            WHERE (?1 IS NULL OR c.source_id LIKE ?1)
              AND (?2 IS NULL OR c.account_id LIKE ?2)
              AND (?7 IS NULL OR c.account_id IN (SELECT value FROM json_each(?7)))
              AND (?3 IS NULL OR (
                  c.name LIKE ?3
                  OR c.remote_id LIKE ?3
              ))
              AND (?4 IS NULL AND ?5 IS NULL AND ?6 IS NULL OR EXISTS (
                  SELECT 1 FROM messages m3
                  WHERE m3.conversation_id = c.id
                    AND (?4 IS NULL OR m3.has_attachments = ?4)
                    AND (?5 IS NULL OR EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m3.id AND a.media_type LIKE ?5))
                    AND (?6 IS NULL OR m3.is_from_me = ?6)
              ))
        ),
        paged AS (
            SELECT id, source_id, account_id, remote_id, name, is_group, msg_count, last_ts,
                   COUNT(*) OVER() AS total_count
            FROM ranked
            ORDER BY last_ts DESC NULLS LAST
            LIMIT ?8 OFFSET ?9
        )
        SELECT
            p.id, p.source_id, p.account_id, p.remote_id, p.name, p.is_group,
            p.msg_count,
            {last_msg_col} AS last_msg,
            p.last_ts,
            p.total_count
        FROM paged p
    ");

    let src_pat = effective_source.as_deref().map(to_like_pattern);
    let acct_pat = effective_account.as_deref().map(to_like_pattern);
    let acct_ids_json = crate::index::account_groups::account_ids_json(account_ids);
    let term_pat = query_term.as_deref().map(to_like_pattern);
    let media_pat = media_type.map(to_like_pattern);

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        rusqlite::params![
            src_pat.as_deref(),
            acct_pat.as_deref(),
            term_pat.as_deref(),
            has_media,
            media_pat.as_deref(),
            is_from_me,
            acct_ids_json.as_deref(),
            limit_i64,
            offset_i64,
        ],
        |row| {
            Ok((
                ChatSummary {
                    id: row.get(0)?,
                    source_id: row.get(1)?,
                    account_id: row.get(2)?,
                    remote_id: row.get(3)?,
                    name: row.get(4)?,
                    is_group: row.get(5)?,
                    message_count: row.get(6)?,
                    last_message: row.get(7)?,
                    last_timestamp: row.get(8)?,
                },
                row.get::<_, i64>(9)?,
            ))
        },
    )?;

    let mut list = Vec::new();
    let mut total = 0i64;
    for row in rows {
        let (chat, t) = row?;
        total = t;
        list.push(chat);
    }
    Ok((list, total))
}

pub fn get_chat_messages(
    conn: &Connection,
    chat_id: &str,
    limit: usize,
    before: Option<i64>,
) -> Result<Vec<SearchResult>> {
    get_chat_messages_window(conn, chat_id, limit, before, None, None)
}

/// Fetch chat messages with optional `before`, `after`, or `around` timestamp cursors.
/// Results are always returned in descending timestamp order (`DESC`).
pub fn get_chat_messages_window(
    conn: &Connection,
    chat_id: &str,
    limit: usize,
    before: Option<i64>,
    after: Option<i64>,
    around: Option<i64>,
) -> Result<Vec<SearchResult>> {
    if let Some(ts) = around {
        let half = (limit / 2).max(1);
        let rest = limit.saturating_sub(half).max(1);
        let older = query_chat_messages_raw(
            conn,
            chat_id,
            "AND m.timestamp <= ?2 ORDER BY m.timestamp DESC LIMIT ?3",
            Some(ts),
            half,
        )?;
        let mut newer = query_chat_messages_raw(
            conn,
            chat_id,
            "AND m.timestamp > ?2 ORDER BY m.timestamp ASC LIMIT ?3",
            Some(ts),
            rest,
        )?;
        newer.reverse();
        newer.extend(older);
        return Ok(newer);
    }

    if let Some(ts) = after {
        let mut newer = query_chat_messages_raw(
            conn,
            chat_id,
            "AND m.timestamp > ?2 ORDER BY m.timestamp ASC LIMIT ?3",
            Some(ts),
            limit,
        )?;
        newer.reverse();
        return Ok(newer);
    }

    query_chat_messages_raw(
        conn,
        chat_id,
        "AND (?2 IS NULL OR m.timestamp < ?2) ORDER BY m.timestamp DESC LIMIT ?3",
        before,
        limit,
    )
}

fn query_chat_messages_raw(
    conn: &Connection,
    chat_id: &str,
    clause: &str,
    ts: Option<i64>,
    limit: usize,
) -> Result<Vec<SearchResult>> {
    let sql = format!(
        "SELECT 
            m.id, m.source_id, m.account_id, m.conversation_id, c.name, ct.display_name,
            m.timestamp, m.body, m.eml_path, m.has_attachments, m.is_from_me, m.sender_id, m.reply_to_id
        FROM messages m
        JOIN conversations c ON c.id = m.conversation_id
        JOIN contacts ct ON ct.id = m.sender_id
        WHERE m.conversation_id = ?1
          {clause}"
    );

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params![chat_id, ts, limit as i64], |row| {
        Ok(SearchResult {
            id: row.get(0)?,
            source: row.get(1)?,
            account: row.get(2)?,
            conversation_id: row.get(3)?,
            conversation_name: row.get(4)?,
            sender_name: row.get(5)?,
            sender_id: row.get(11)?,
            timestamp: row.get(6)?,
            body: row.get(7)?,
            eml_path: row.get(8)?,
            has_attachments: row.get(9)?,
            is_from_me: row.get(10)?,
            snippet: None,
            attachments: Vec::new(),
            reactions: Vec::new(),
            reply_to: row.get::<_, Option<String>>(12)?.map(|id| {
                crate::index::search_models::ReplyPreview {
                    id,
                    sender_name: None,
                    body: None,
                }
            }),
            view_once: false,
            context: None,
        })
    })?;

    let mut results = Vec::new();
    for row in rows {
        results.push(row?);
    }
    attach_message_attachments_batch(conn, &mut results)?;
    attach_message_reactions_batch(conn, &mut results)?;
    crate::index::fts::attach_reply_previews_batch(conn, &mut results)?;
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::Database;

    #[test]
    fn test_chat_messages_include_reply_preview() {
        let db = Database::in_memory().unwrap();
        db.conn()
            .execute_batch(
                "INSERT OR IGNORE INTO sources (id, name) VALUES ('wa', 'WhatsApp');
                 INSERT INTO contacts (id, source_id, account_id, remote_id, display_name) VALUES ('ct1', 'wa', 'a1', '123', 'Alice');
                 INSERT INTO conversations (id, source_id, account_id, remote_id, name, is_group) VALUES ('c1', 'wa', 'a1', '123', 'Alice', 0);
                 INSERT INTO messages (id, source_id, account_id, conversation_id, sender_id, timestamp, body, eml_path, has_attachments, is_from_me, content_hash, reply_to_id) VALUES
                   ('wa:a1:ORIG', 'wa', 'a1', 'c1', 'ct1', 100, 'pergunta original', '', 0, 0, 'h1', NULL),
                   ('wa:a1:REPLY', 'wa', 'a1', 'c1', 'ct1', 200, 'resposta', '', 0, 0, 'h2', 'ORIG');",
            )
            .unwrap();

        let msgs = get_chat_messages_window(db.conn(), "c1", 10, None, None, None).unwrap();
        let reply = msgs.iter().find(|m| m.id.ends_with("REPLY")).unwrap();
        let quoted = reply.reply_to.as_ref().expect("reply preview");
        assert_eq!(quoted.id, "ORIG");
        assert_eq!(quoted.body.as_deref(), Some("pergunta original"));
        assert_eq!(quoted.sender_name.as_deref(), Some("Alice"));
    }

    #[test]
    fn test_get_chat_messages_window_around_after_before() {
        let db = Database::in_memory().unwrap();
        db.conn()
            .execute_batch(
                "INSERT OR IGNORE INTO sources (id, name) VALUES ('wa', 'WhatsApp');
                 INSERT INTO contacts (id, source_id, account_id, remote_id, display_name) VALUES ('ct1', 'wa', 'a1', '123', 'Alice');
                 INSERT INTO conversations (id, source_id, account_id, remote_id, name, is_group) VALUES ('c1', 'wa', 'a1', '123', 'Alice', 0);
                 INSERT INTO messages (id, source_id, account_id, conversation_id, sender_id, timestamp, body, eml_path, has_attachments, is_from_me, content_hash) VALUES
                   ('m1', 'wa', 'a1', 'c1', 'ct1', 100, 'one', '1.eml', 0, 0, 'h1'),
                   ('m2', 'wa', 'a1', 'c1', 'ct1', 200, 'two', '2.eml', 0, 0, 'h2'),
                   ('m3', 'wa', 'a1', 'c1', 'ct1', 300, 'three', '3.eml', 0, 0, 'h3'),
                   ('m4', 'wa', 'a1', 'c1', 'ct1', 400, 'four', '4.eml', 0, 0, 'h4');",
            )
            .unwrap();

        let around = get_chat_messages_window(db.conn(), "c1", 4, None, None, Some(200)).unwrap();
        assert_eq!(around.len(), 4);
        assert_eq!(around[0].id, "m4");
        assert_eq!(around[3].id, "m1");

        let after = get_chat_messages_window(db.conn(), "c1", 10, None, Some(200), None).unwrap();
        assert_eq!(
            after.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            vec!["m4", "m3"]
        );

        let before = get_chat_messages_window(db.conn(), "c1", 10, Some(300), None, None).unwrap();
        assert_eq!(
            before.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            vec!["m2", "m1"]
        );
    }
}
