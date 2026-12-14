use crate::index::query_dsl::CompiledQuery;
use anyhow::{Context, Result};
use rusqlite::Connection;

pub use crate::index::search_models::{AttachmentInfo, SearchQuery, SearchResult};

pub fn search_messages(conn: &Connection, q: &SearchQuery) -> Result<Vec<SearchResult>> {
    let compiled = q.to_compiled();
    search_compiled(conn, &compiled)
}

/// Build shared `(from_joins, where_sql, params, has_text)` for search and facet queries.
pub fn build_search_from_and_where(
    q: &CompiledQuery,
) -> (String, String, Vec<Box<dyn rusqlite::ToSql>>, bool) {
    let match_expr = if q.text_terms.is_empty() {
        String::new()
    } else {
        q.text_terms
            .iter()
            .map(|t| {
                let clean = t.replace('"', "\"\"");
                if clean.starts_with('"') && clean.ends_with('"') {
                    clean
                } else {
                    format!("\"{}\"*", clean)
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let has_text = !match_expr.is_empty();

    let mut from_joins = if has_text {
        "FROM messages_fts f
        JOIN messages m ON m.id = f.message_id
        JOIN conversations c ON c.id = m.conversation_id
        JOIN contacts ct ON ct.id = m.sender_id"
            .to_string()
    } else {
        "FROM messages m
        JOIN conversations c ON c.id = m.conversation_id
        JOIN contacts ct ON ct.id = m.sender_id"
            .to_string()
    };

    let mut conditions: Vec<String> = Vec::new();
    let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    let mut push_param = |val: Box<dyn rusqlite::ToSql>| -> usize {
        params.push(val);
        params.len()
    };

    if has_text {
        let p = push_param(Box::new(match_expr));
        conditions.push(format!("messages_fts MATCH ?{}", p));
    }
    if let Some(ref srcs) = q.sources {
        let json = serde_json::to_string(srcs).unwrap_or_else(|_| "[]".into());
        let p = push_param(Box::new(json));
        conditions.push(format!(
            "m.source_id IN (SELECT value FROM json_each(?{}))",
            p
        ));
    } else if let Some(ref src) = q.source {
        let p = push_param(Box::new(src.clone()));
        if src.contains('%') || src.contains('_') {
            conditions.push(format!("m.source_id LIKE ?{}", p));
        } else {
            conditions.push(format!("m.source_id = ?{}", p));
        }
    }
    if let Some(ref chats) = q.chat_ids {
        let json = serde_json::to_string(chats).unwrap_or_else(|_| "[]".into());
        let p = push_param(Box::new(json));
        conditions.push(format!(
            "(m.conversation_id IN (SELECT value FROM json_each(?{})) OR c.remote_id IN (SELECT value FROM json_each(?{})))",
            p, p
        ));
    } else if let Some(ref chat) = q.chat_id {
        let p = push_param(Box::new(chat.clone()));
        conditions.push(format!(
            "(m.conversation_id = ?{} OR c.remote_id = ?{})",
            p, p
        ));
    }
    if let Some(ref sids) = q.sender_ids {
        let json = serde_json::to_string(sids).unwrap_or_else(|_| "[]".into());
        let p = push_param(Box::new(json));
        conditions.push(format!(
            "m.sender_id IN (SELECT value FROM json_each(?{}))",
            p
        ));
    } else if let Some(ref sid) = q.sender_id {
        let p = push_param(Box::new(sid.clone()));
        conditions.push(format!("m.sender_id = ?{}", p));
    }
    if let Some(has_media) = q.has_media {
        let p = push_param(Box::new(has_media));
        conditions.push(format!("m.has_attachments = ?{}", p));
    }
    if let Some(is_from_me) = q.is_from_me {
        let p = push_param(Box::new(is_from_me));
        conditions.push(format!("m.is_from_me = ?{}", p));
    }
    if let Some(ref mts) = q.media_types {
        let json = serde_json::to_string(mts).unwrap_or_else(|_| "[]".into());
        let p = push_param(Box::new(json));
        conditions.push(format!(
            "EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id AND a.media_type IN (SELECT value FROM json_each(?{})))",
            p
        ));
    } else if let Some(ref mt) = q.media_type {
        let p = push_param(Box::new(mt.clone()));
        conditions.push(format!(
            "EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id AND a.media_type LIKE ?{})",
            p
        ));
    }
    if let Some(ref sender) = q.sender {
        let p = push_param(Box::new(format!("%{}%", sender)));
        conditions.push(format!(
            "(ct.display_name LIKE ?{} OR ct.remote_id LIKE ?{})",
            p, p
        ));
    }
    if let Some(from_ts) = q.from_timestamp {
        let p = push_param(Box::new(from_ts));
        conditions.push(format!("m.timestamp >= ?{}", p));
    }
    if let Some(to_ts) = q.to_timestamp {
        let p = push_param(Box::new(to_ts));
        conditions.push(format!("m.timestamp <= ?{}", p));
    }
    if let Some(ref acct_ids) = q.account_ids {
        let json = serde_json::to_string(acct_ids).unwrap_or_else(|_| "[]".into());
        let p = push_param(Box::new(json));
        conditions.push(format!(
            "m.account_id IN (SELECT value FROM json_each(?{}))",
            p
        ));
    } else if let Some(ref acct) = q.account {
        let p = push_param(Box::new(acct.clone()));
        if acct.contains('%') || acct.contains('_') {
            conditions.push(format!("m.account_id LIKE ?{}", p));
        } else {
            conditions.push(format!("m.account_id = ?{}", p));
        }
    }
    for (i, (k, v)) in q.metadata_filters.iter().take(20).enumerate() {
        let pk = push_param(Box::new(k.clone()));
        let pv = push_param(Box::new(v.clone()));
        // A join (not IN) lets SQLite stream from the (key, value) index and
        // probe messages by primary key - measured ~8x faster on a 1.2M vault.
        from_joins.push_str(&format!(
            " JOIN message_metadata md{i} ON md{i}.message_id = m.id AND md{i}.key = ?{pk} AND md{i}.value = ?{pv}"
        ));
    }

    let where_sql = if conditions.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conditions.join(" AND "))
    };
    (from_joins, where_sql, params, has_text)
}

pub fn search_compiled(conn: &Connection, q: &CompiledQuery) -> Result<Vec<SearchResult>> {
    search_compiled_with_limit(conn, q, 500)
}

pub fn search_compiled_with_limit(
    conn: &Connection,
    q: &CompiledQuery,
    fts_candidate_limit: usize,
) -> Result<Vec<SearchResult>> {
    let (from_joins, where_sql, mut params, has_text) = build_search_from_and_where(q);
    let order_clause = if q.sort_asc {
        "ORDER BY m.timestamp ASC"
    } else {
        "ORDER BY m.timestamp DESC"
    };
    let snippet_col = if has_text {
        "snippet(messages_fts, 3, '<b>', '</b>', '...', 15) as snippet"
    } else {
        "NULL as snippet"
    };

    let p_limit = params.len() + 1;
    params.push(Box::new(q.limit as i64));
    let p_offset = params.len() + 1;
    params.push(Box::new(q.offset as i64));

    let sql = if has_text && fts_candidate_limit > 0 {
        let cap = fts_candidate_limit.max(q.limit + q.offset);
        let non_fts_where = where_sql
            .replace(" WHERE messages_fts MATCH ?1 AND ", " WHERE ")
            .replace(" WHERE messages_fts MATCH ?1", "");
        format!(
            "WITH fts_hits AS (
                SELECT message_id, snippet(messages_fts, 3, '<b>', '</b>', '...', 15) as snippet
                FROM messages_fts
                WHERE messages_fts MATCH ?1
                LIMIT {cap}
            )
            SELECT
                m.id, m.source_id, m.account_id, m.conversation_id, c.name, ct.display_name,
                m.timestamp, m.body, m.eml_path, m.has_attachments, m.is_from_me,
                f.snippet, m.sender_id, m.reply_to_id
            FROM fts_hits f
            JOIN messages m ON m.id = f.message_id
            JOIN conversations c ON c.id = m.conversation_id
            JOIN contacts ct ON ct.id = m.sender_id
            {non_fts_where} {order_clause} LIMIT ?{p_limit} OFFSET ?{p_offset}"
        )
    } else {
        format!(
            "SELECT
                m.id, m.source_id, m.account_id, m.conversation_id, c.name, ct.display_name,
                m.timestamp, m.body, m.eml_path, m.has_attachments, m.is_from_me,
                {snippet_col}, m.sender_id, m.reply_to_id
            {from_joins}{where_sql} {order_clause} LIMIT ?{p_limit} OFFSET ?{p_offset}"
        )
    };

    let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|b| &**b).collect();

    let mut stmt = conn
        .prepare(&sql)
        .context("Failed to prepare FTS search query")?;
    let rows = stmt.query_map(&param_refs[..], |row| {
        Ok(SearchResult {
            id: row.get(0)?,
            source: row.get(1)?,
            account: row.get(2)?,
            conversation_id: row.get(3)?,
            conversation_name: row.get(4)?,
            sender_id: row.get(12)?,
            sender_name: row.get(5)?,
            timestamp: row.get(6)?,
            body: row.get(7)?,
            eml_path: row.get(8)?,
            has_attachments: row.get(9)?,
            is_from_me: row.get(10)?,
            snippet: row.get(11)?,
            attachments: Vec::new(),
            reactions: Vec::new(),
            reply_to: row.get::<_, Option<String>>(13)?.map(|id| {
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
    attach_reply_previews_batch(conn, &mut results)?;
    attach_view_once_batch(conn, &mut results)?;
    Ok(results)
}

/// Batch-hydrate `attachments` for all `SearchResult`s that have `has_attachments = true`
/// in a single SQLite query (eliminates N+1 attachment queries per page).
pub fn attach_message_attachments_batch(
    conn: &Connection,
    results: &mut [SearchResult],
) -> Result<()> {
    let ids: Vec<&str> = results
        .iter()
        .filter(|r| r.has_attachments)
        .map(|r| r.id.as_str())
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let ids_json = serde_json::to_string(&ids)?;
    let mut stmt = conn.prepare(
        "SELECT message_id, id, filename, mimetype, file_size, media_type, duration_seconds
         FROM attachments
         WHERE message_id IN (SELECT value FROM json_each(?1))",
    )?;
    let mut by_msg: std::collections::HashMap<String, Vec<AttachmentInfo>> =
        std::collections::HashMap::with_capacity(ids.len());
    let rows = stmt.query_map([&ids_json], |row| {
        Ok((
            row.get::<_, String>(0)?,
            AttachmentInfo {
                id: row.get(1)?,
                filename: row.get(2)?,
                mimetype: row.get(3)?,
                file_size: row.get(4)?,
                media_type: row.get(5)?,
                duration_seconds: row.get(6)?,
            },
        ))
    })?;
    for item in rows {
        let (msg_id, att) = item?;
        by_msg.entry(msg_id).or_default().push(att);
    }
    for res in results.iter_mut() {
        if let Some(atts) = by_msg.remove(&res.id) {
            res.attachments = atts;
        }
    }
    Ok(())
}

/// Mark results whose metadata says the media was view-once (and is gone).
pub fn attach_view_once_batch(conn: &Connection, results: &mut [SearchResult]) -> Result<()> {
    if results.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = results.iter().map(|r| r.id.as_str()).collect();
    let ids_json = serde_json::to_string(&ids)?;
    let mut stmt = conn.prepare(
        "SELECT message_id FROM message_metadata
         WHERE key = 'view_once' AND value = 'true'
           AND message_id IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = stmt.query_map([&ids_json], |r| r.get::<_, String>(0))?;
    let marked: std::collections::HashSet<String> = rows.flatten().collect();
    for res in results.iter_mut() {
        res.view_once = marked.contains(&res.id);
    }
    Ok(())
}

/// Batch-hydrate quoted-message previews for replies.
pub fn attach_reply_previews_batch(conn: &Connection, results: &mut [SearchResult]) -> Result<()> {
    let ids: Vec<String> = results
        .iter()
        .filter_map(|r| r.reply_to.as_ref().map(|q| q.id.clone()))
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let ids_json = serde_json::to_string(&ids)?;
    let mut stmt = conn.prepare(
        "SELECT m.id, ct.display_name, m.body
         FROM messages m
         LEFT JOIN contacts ct ON ct.id = m.sender_id
         JOIN json_each(?1) j ON m.id = j.value OR m.id LIKE '%:' || j.value",
    )?;
    let rows = stmt.query_map([&ids_json], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
        ))
    })?;
    let mut by_id: std::collections::HashMap<String, (Option<String>, Option<String>)> =
        std::collections::HashMap::new();
    for row in rows.flatten() {
        // Key by the short id too: stored reply ids may be raw WhatsApp keys
        // while the parent message id is scoped (`source:account:key`).
        let short = row.0.rsplit(':').next().unwrap_or(&row.0).to_string();
        by_id.insert(short, (row.1, row.2));
    }
    for res in results.iter_mut() {
        if let Some(reply) = res.reply_to.as_mut() {
            let short = reply.id.rsplit(':').next().unwrap_or(&reply.id).to_string();
            if let Some((name, body)) = by_id.get(&short) {
                reply.sender_name = name.clone();
                reply.body = body.clone();
            }
        }
    }
    Ok(())
}

/// Batch-hydrate `reactions` for every result from `reactions[N].<field>`
/// metadata rows, resolving reactor display names from the contacts table.
pub fn attach_message_reactions_batch(
    conn: &Connection,
    results: &mut [SearchResult],
) -> Result<()> {
    use crate::index::search_models::ReactionInfo;
    if results.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = results.iter().map(|r| r.id.as_str()).collect();
    let ids_json = serde_json::to_string(&ids)?;

    let mut stmt = conn.prepare(
        "SELECT message_id, key, value FROM message_metadata
         WHERE key LIKE 'reactions[%'
           AND message_id IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = stmt.query_map([&ids_json], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;

    let mut partial: std::collections::HashMap<
        String,
        std::collections::BTreeMap<usize, ReactionInfo>,
    > = std::collections::HashMap::new();
    for row in rows {
        let (msg_id, key, value) = row?;
        let Some((idx, field)) = parse_reaction_key(&key) else {
            continue;
        };
        let entry = partial.entry(msg_id).or_default().entry(idx).or_default();
        match field {
            "reaction" => entry.reaction = value,
            "sender" => entry.sender = Some(value),
            "timestamp" => entry.timestamp = value.parse().ok(),
            _ => {}
        }
    }

    // Resolve reactor display names in one query.
    let mut senders: Vec<String> = partial
        .values()
        .flat_map(|m| m.values().filter_map(|r| r.sender.clone()))
        .collect();
    senders.sort();
    senders.dedup();
    let mut names: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    if !senders.is_empty() {
        let senders_json = serde_json::to_string(&senders)?;
        let mut stmt = conn.prepare(
            "SELECT remote_id, display_name FROM contacts
             WHERE remote_id IN (SELECT value FROM json_each(?1))
               AND display_name IS NOT NULL",
        )?;
        let rows = stmt.query_map([&senders_json], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in rows.flatten() {
            names.insert(row.0, row.1);
        }
    }

    let by_msg: std::collections::HashMap<String, Vec<ReactionInfo>> = partial
        .into_iter()
        .map(|(msg_id, groups)| {
            let list = groups
                .into_values()
                .filter(|r| !r.reaction.is_empty())
                .map(|mut r| {
                    r.sender_name = r.sender.as_ref().and_then(|s| names.get(s).cloned());
                    r
                })
                .collect();
            (msg_id, list)
        })
        .collect();
    for res in results.iter_mut() {
        if let Some(reactions) = by_msg.get(&res.id) {
            res.reactions = reactions.clone();
        }
    }
    Ok(())
}

/// `reactions[3].sender` -> `(3, "sender")`.
fn parse_reaction_key(key: &str) -> Option<(usize, &str)> {
    let rest = key.strip_prefix("reactions[")?;
    let (idx, field) = rest.split_once("].")?;
    Some((idx.parse().ok()?, field))
}

/// Optionally attach ±`window` surrounding messages from the same conversation to each result
/// so callers/agents avoid N+1 `get_chat_history` follow-up requests.
pub fn attach_context_windows(
    conn: &Connection,
    results: &mut [SearchResult],
    window: usize,
) -> Result<()> {
    let w = window.min(10);
    if w == 0 || results.is_empty() {
        return Ok(());
    }
    let limit = (w * 2 + 1).max(3);
    for res in results.iter_mut() {
        let msgs = crate::index::chats::get_chat_messages_window(
            conn,
            &res.conversation_id,
            limit,
            None,
            None,
            Some(res.timestamp),
        )?;
        res.context = Some(msgs);
    }
    Ok(())
}

pub fn get_message_attachments(conn: &Connection, message_id: &str) -> Result<Vec<AttachmentInfo>> {
    let mut stmt = conn.prepare(
        "SELECT id, filename, mimetype, file_size, media_type, duration_seconds FROM attachments WHERE message_id = ?1",
    )?;
    let rows = stmt.query_map([message_id], |row| {
        Ok(AttachmentInfo {
            id: row.get(0)?,
            filename: row.get(1)?,
            mimetype: row.get(2)?,
            file_size: row.get(3)?,
            media_type: row.get(4)?,
            duration_seconds: row.get(5)?,
        })
    })?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r?);
    }
    Ok(list)
}

#[path = "fts_test.rs"]
#[cfg(test)]
mod tests;
