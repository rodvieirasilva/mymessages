use anyhow::{Context, Result};
use rusqlite::Connection;
use crate::index::query_dsl::CompiledQuery;

pub use crate::index::search_models::{AttachmentInfo, SearchQuery, SearchResult};

pub fn search_messages(conn: &Connection, q: &SearchQuery) -> Result<Vec<SearchResult>> {
    let compiled = q.to_compiled();
    search_compiled(conn, &compiled)
}

pub fn search_compiled(conn: &Connection, q: &CompiledQuery) -> Result<Vec<SearchResult>> {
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

    let order_clause = if q.sort_asc { "ORDER BY m.timestamp ASC" } else { "ORDER BY m.timestamp DESC" };

    let mut sql = if has_text {
        "SELECT 
            m.id, m.source_id, m.account_id, m.conversation_id, c.name, ct.display_name,
            m.timestamp, m.body, m.eml_path, m.has_attachments, m.is_from_me,
            snippet(messages_fts, 3, '<b>', '</b>', '...', 15) as snippet
        FROM messages_fts f
        JOIN messages m ON m.id = f.message_id
        JOIN conversations c ON c.id = m.conversation_id
        JOIN contacts ct ON ct.id = m.sender_id".to_string()
    } else {
        "SELECT 
            m.id, m.source_id, m.account_id, m.conversation_id, c.name, ct.display_name,
            m.timestamp, m.body, m.eml_path, m.has_attachments, m.is_from_me,
            NULL as snippet
        FROM messages m
        JOIN conversations c ON c.id = m.conversation_id
        JOIN contacts ct ON ct.id = m.sender_id".to_string()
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
    if let Some(ref src) = q.source {
        let p = push_param(Box::new(src.clone()));
        if src.contains('%') || src.contains('_') {
            conditions.push(format!("m.source_id LIKE ?{}", p));
        } else {
            conditions.push(format!("m.source_id = ?{}", p));
        }
    }
    if let Some(ref chat) = q.chat_id {
        let p = push_param(Box::new(chat.clone()));
        conditions.push(format!("(m.conversation_id = ?{} OR c.remote_id = ?{})", p, p));
    }
    if let Some(has_media) = q.has_media {
        let p = push_param(Box::new(has_media));
        conditions.push(format!("m.has_attachments = ?{}", p));
    }
    if let Some(is_from_me) = q.is_from_me {
        let p = push_param(Box::new(is_from_me));
        conditions.push(format!("m.is_from_me = ?{}", p));
    }
    if let Some(ref mt) = q.media_type {
        let p = push_param(Box::new(mt.clone()));
        conditions.push(format!(
            "EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id AND a.media_type LIKE ?{})",
            p
        ));
    }
    if let Some(ref sender) = q.sender {
        let p = push_param(Box::new(format!("%{}%", sender)));
        conditions.push(format!("(ct.display_name LIKE ?{} OR ct.remote_id LIKE ?{})", p, p));
    }
    if let Some(from_ts) = q.from_timestamp {
        let p = push_param(Box::new(from_ts));
        conditions.push(format!("m.timestamp >= ?{}", p));
    }
    if let Some(to_ts) = q.to_timestamp {
        let p = push_param(Box::new(to_ts));
        conditions.push(format!("m.timestamp <= ?{}", p));
    }
    if let Some(ref acct) = q.account {
        let p = push_param(Box::new(acct.clone()));
        if acct.contains('%') || acct.contains('_') {
            conditions.push(format!("m.account_id LIKE ?{}", p));
        } else {
            conditions.push(format!("m.account_id = ?{}", p));
        }
    }
    for (k, v) in q.metadata_filters.iter().take(20) {
        let pk = push_param(Box::new(k.clone()));
        let pv = push_param(Box::new(v.clone()));
        conditions.push(format!(
            "EXISTS (SELECT 1 FROM message_metadata md WHERE md.message_id = m.id AND md.key = ?{} AND md.value = ?{})",
            pk, pv
        ));
    }

    if !conditions.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&conditions.join(" AND "));
    }

    let p_limit = push_param(Box::new(q.limit as i64));
    let p_offset = push_param(Box::new(q.offset as i64));
    sql.push_str(&format!(" {} LIMIT ?{} OFFSET ?{}", order_clause, p_limit, p_offset));

    let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|b| &**b).collect();

    let mut stmt = conn.prepare(&sql).context("Failed to prepare FTS search query")?;
    let rows = stmt.query_map(&param_refs[..], |row| {
        Ok(SearchResult {
            id: row.get(0)?,
            source: row.get(1)?,
            account: row.get(2)?,
            conversation_id: row.get(3)?,
            conversation_name: row.get(4)?,
            sender_name: row.get(5)?,
            timestamp: row.get(6)?,
            body: row.get(7)?,
            eml_path: row.get(8)?,
            has_attachments: row.get(9)?,
            is_from_me: row.get(10)?,
            snippet: row.get(11)?,
            attachments: Vec::new(),
        })
    })?;

    let mut results = Vec::new();
    for row in rows {
        let mut res = row?;
        if res.has_attachments {
            res.attachments = get_message_attachments(conn, &res.id)?;
        }
        results.push(res);
    }
    Ok(results)
}

pub fn get_message_attachments(conn: &Connection, message_id: &str) -> Result<Vec<AttachmentInfo>> {
    let mut stmt = conn.prepare(
        "SELECT id, filename, mimetype, file_size, media_type FROM attachments WHERE message_id = ?1",
    )?;
    let rows = stmt.query_map([message_id], |row| {
        Ok(AttachmentInfo {
            id: row.get(0)?,
            filename: row.get(1)?,
            mimetype: row.get(2)?,
            file_size: row.get(3)?,
            media_type: row.get(4)?,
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
