//! Self-healing of waxum messages: quoted replies and reactions that the
//! webhook/history payload omits are recovered from waxum's chat store
//! (raw proto + `/messages/{id}/reactions`) for a bounded recent window.

use std::collections::HashMap;

use serde_json::Value;
use tracing::{info, warn};

use crate::api::state::AppState;
use crate::sync::waxum_api::WaxumApi;

/// Read a protobuf varint.
fn read_varint(data: &[u8]) -> Option<(u64, usize)> {
    let mut value: u64 = 0;
    for (i, byte) in data.iter().enumerate().take(10) {
        value |= u64::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Some((value, i + 1));
        }
    }
    None
}

/// First length-delimited field `want` inside a protobuf message.
fn find_len_field(data: &[u8], want: u64) -> Option<&[u8]> {
    let mut i = 0;
    while i < data.len() {
        let (tag, n) = read_varint(&data[i..])?;
        i += n;
        let field = tag >> 3;
        match tag & 7 {
            0 => {
                let (_, n) = read_varint(&data[i..])?;
                i += n;
            }
            1 => i += 8,
            2 => {
                let (len, n) = read_varint(&data[i..])?;
                i += n;
                let end = i.checked_add(len as usize)?;
                if end > data.len() {
                    return None;
                }
                if field == want {
                    return Some(&data[i..end]);
                }
                i = end;
            }
            5 => i += 4,
            _ => return None,
        }
    }
    None
}

/// `Message.contextInfo.stanzaId` (field 17 -> field 1) from a raw proto.
pub fn extract_stanza_id(proto: &[u8]) -> Option<String> {
    let context = find_len_field(proto, 17)?;
    let stanza = find_len_field(context, 1)?;
    std::str::from_utf8(stanza).ok().map(str::to_string)
}

/// Heal one message: attach the quoted reply (from the store proto) and
/// reactions (from waxum's reactions endpoint). Returns true when something changed.
fn heal_one(
    state: &AppState,
    api: &WaxumApi,
    session_id: &str,
    chat_jid: &str,
    message_id: &str,
    proto: Option<&str>,
) -> bool {
    let full_id: Option<String> = state.db.lock().ok().and_then(|db| {
        db.conn()
            .query_row(
                "SELECT id FROM messages WHERE id LIKE '%:' || ?1 LIMIT 1",
                [message_id],
                |r| r.get(0),
            )
            .ok()
    });
    let Some(full_id) = full_id else { return false };
    let mut changed = false;

    if let Some(proto) = proto
        && let Ok(bytes) = base64_decode(proto)
        && let Some(stanza) = extract_stanza_id(&bytes)
        && let Ok(db) = state.db.lock()
    {
        let n = db
            .conn()
            .execute(
                "UPDATE messages SET reply_to_id = ?2
                 WHERE id = ?1 AND (reply_to_id IS NULL OR reply_to_id = '')",
                rusqlite::params![full_id, stanza],
            )
            .unwrap_or(0);
        changed |= n > 0;
    }

    if let Ok(reactions) = api.get_store_reactions(session_id, chat_jid, message_id)
        && !reactions.is_empty()
        && let Ok(db) = state.db.lock()
    {
        for (idx, r) in reactions.iter().enumerate() {
            let emoji = r.get("emoji").and_then(|e| e.as_str()).unwrap_or("");
            if emoji.is_empty() {
                continue;
            }
            for (field, value) in [
                ("reaction", Value::String(emoji.to_string())),
                (
                    "sender",
                    r.get("sender_jid").cloned().unwrap_or(Value::Null),
                ),
                (
                    "timestamp",
                    r.get("timestamp_ms").cloned().unwrap_or(Value::Null),
                ),
            ] {
                if value.is_null() {
                    continue;
                }
                let key = format!("reactions[{}].{}", idx, field);
                let val = value
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| value.to_string());
                let n = db
                    .conn()
                    .execute(
                        "INSERT INTO message_metadata (message_id, key, value)
                         SELECT ?1, ?2, ?3 WHERE NOT EXISTS (
                             SELECT 1 FROM message_metadata WHERE message_id = ?1 AND key = ?2
                         )",
                        rusqlite::params![full_id, key, val],
                    )
                    .unwrap_or(0);
                changed |= n > 0;
            }
        }
    }
    changed
}

fn base64_decode(input: &str) -> Result<Vec<u8>, base64::DecodeError> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(input)
}

/// Chats with messages in the last `days` days (webhook or history), so the
/// heal covers conversations that never appear in a history pull.
pub fn recent_whatsapp_chats(
    state: &AppState,
    days: u64,
    max_chats: usize,
) -> std::collections::HashSet<String> {
    let cutoff = crate::sync::days_cutoff(days)
        .map(|c| c.timestamp())
        .unwrap_or(0);
    let Ok(db) = state.db.lock() else {
        return Default::default();
    };
    let Ok(mut stmt) = db.conn().prepare(
        "SELECT DISTINCT c.remote_id FROM messages m
         JOIN conversations c ON c.id = m.conversation_id
         WHERE m.timestamp >= ?1 AND c.source_id = 'whatsapp'
           AND (c.remote_id LIKE '%@g.us' OR c.remote_id LIKE '%@s.whatsapp.net' OR c.remote_id LIKE '%@bot')
         LIMIT ?2",
    ) else {
        return Default::default();
    };
    let rows = stmt.query_map(rusqlite::params![cutoff, max_chats as i64], |r| {
        r.get::<_, String>(0)
    });
    rows.map(|r| r.flatten().collect()).unwrap_or_default()
}

/// Heal recent messages of the given chats (bounded to `max_messages` per chat).
pub fn heal_recent_chats(
    state: &AppState,
    api: &WaxumApi,
    session_id: &str,
    chats: &std::collections::HashSet<String>,
    max_messages: usize,
) {
    heal_recent_chats_filtered(state, api, session_id, chats, max_messages, None)
}

/// Same as [`heal_recent_chats`], optionally restricted to one message id
/// (which can then be healed even when it is outside the store page window).
pub fn heal_recent_chats_filtered(
    state: &AppState,
    api: &WaxumApi,
    session_id: &str,
    chats: &std::collections::HashSet<String>,
    max_messages: usize,
    only_message: Option<&str>,
) {
    let cutoff = crate::sync::days_cutoff(crate::config::UBACK_HEAL_DAYS)
        .map(|c| c.timestamp())
        .unwrap_or(0);
    for chat in chats
        .iter()
        .filter(|c| c.ends_with("@s.whatsapp.net") || c.ends_with("@g.us") || c.ends_with("@bot"))
    {
        let page = match api.list_store_messages(session_id, chat, max_messages.min(500)) {
            Ok(page) => page,
            Err(_) => continue,
        };
        let protos: HashMap<String, String> = page
            .iter()
            .filter_map(|m| {
                Some((
                    m.get("id")?.as_str()?.to_string(),
                    m.get("proto")?.as_str()?.to_string(),
                ))
            })
            .collect();
        let mut healed = 0usize;
        if let Some(target) = only_message
            && !page
                .iter()
                .any(|m| m.get("id").and_then(|i| i.as_str()) == Some(target))
            && heal_one(state, api, session_id, chat, target, None)
        {
            healed += 1;
        }
        for m in &page {
            if let Some(target) = only_message
                && m.get("id").and_then(|i| i.as_str()) != Some(target)
            {
                continue;
            }
            let Some(id) = m.get("id").and_then(|i| i.as_str()) else {
                continue;
            };
            // Only heal rows inside the recent window.
            if let Some(ms) = m.get("timestamp_ms").and_then(|v| v.as_i64())
                && ms / 1000 < cutoff
            {
                continue;
            }
            if heal_one(
                state,
                api,
                session_id,
                chat,
                id,
                protos.get(id).map(String::as_str),
            ) {
                healed += 1;
            }
        }
        if healed > 0 {
            info!(
                "Self-healing waxum: repaired {} message(s) in {}",
                healed, chat
            );
            state.invalidate_cache();
        }
    }
}

/// Warn-only wrapper used by the pollers.
pub fn heal_recent_chats_logged(
    state: &AppState,
    api: &WaxumApi,
    session_id: &str,
    chats: &std::collections::HashSet<String>,
    max_messages: usize,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        heal_recent_chats(state, api, session_id, chats, max_messages)
    }))
    .map_err(|_| warn!("waxum self-healing panicked"));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real shape of `Message.contextInfo.stanzaId`:
    /// field 17 (contextInfo, len-delimited) -> field 1 (stanzaId).
    fn proto_with_stanza(stanza: &str) -> Vec<u8> {
        let mut context = vec![0x0a, stanza.len() as u8];
        context.extend_from_slice(stanza.as_bytes());
        context.extend_from_slice(&[0x12, 0x03, b'a', b'b', b'c']);
        let mut out = vec![0x32, 0x02, b'h', b'i']; // field 6, some text
        out.extend_from_slice(&[0x8a, 0x01, context.len() as u8]);
        out.extend_from_slice(&context);
        out
    }

    #[test]
    fn test_extract_stanza_id() {
        assert_eq!(
            extract_stanza_id(&proto_with_stanza("3EB0EA49FFE639AD36D3D5")).as_deref(),
            Some("3EB0EA49FFE639AD36D3D5")
        );
        // No contextInfo -> None, and truncated data never panics.
        assert_eq!(extract_stanza_id(b"hello"), None);
        let full = proto_with_stanza("123");
        assert_eq!(extract_stanza_id(&full[..full.len() - 2]), None);
        assert_eq!(extract_stanza_id(&[]), None);
    }

    #[test]
    fn test_read_varint_and_field_walk() {
        assert_eq!(read_varint(&[0x96, 0x01]), Some((150, 2)));
        assert_eq!(read_varint(&[0x80]), None);
    }

    #[test]
    fn test_heal_recent_chats_sets_reply_and_reactions() {
        use crate::config::AppConfig;
        use crate::index::Database;
        use crate::sync::test_http::TestHttpServer;
        use base64::Engine;
        use serde_json::json;

        let proto =
            base64::engine::general_purpose::STANDARD.encode(proto_with_stanza("PARENT_KEY"));
        let server = TestHttpServer::spawn(move |method, path, _body| {
            if method != "GET" {
                return (404, "{}".to_string());
            }
            if path.contains("/messages/") && path.ends_with("/reactions") {
                (200, json!([{"sender_jid":"5511999990000@s.whatsapp.net","emoji":"❤️","timestamp_ms":1797168128000i64}]).to_string())
            } else if path.contains("/store/chats/") {
                (
                    200,
                    json!([{"id":"REPLY_KEY","proto":proto,"kind":"text"}]).to_string(),
                )
            } else {
                (404, "{}".to_string())
            }
        });

        let dir =
            std::env::temp_dir().join(format!("mymessages_waxum_heal_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let state = AppState::new(db, dir.clone(), AppConfig::default());
        {
            let guard = state.db.lock().unwrap();
            guard.conn().execute_batch(
                "INSERT INTO sources (id, name) VALUES ('whatsapp', 'WhatsApp');
                 INSERT INTO conversations (id, source_id, remote_id) VALUES ('c1', 'whatsapp', '5511988880000@s.whatsapp.net');
                 INSERT INTO contacts (id, source_id, remote_id) VALUES ('s1', 'whatsapp', 's1');
                 INSERT INTO messages (id, source_id, account_id, conversation_id, sender_id, timestamp, body, eml_path, content_hash)
                   VALUES ('whatsapp:a:REPLY_KEY', 'whatsapp', 'a', 'c1', 's1', 1797168128, 'test', '', 'h1');",
            ).unwrap();
        }

        let api = WaxumApi::new(&server.base_url, Some("t"));
        let chats: std::collections::HashSet<String> =
            ["5511988880000@s.whatsapp.net".to_string()].into();
        heal_recent_chats(&state, &api, "bob", &chats, 50);

        let guard = state.db.lock().unwrap();
        let reply: Option<String> = guard
            .conn()
            .query_row(
                "SELECT reply_to_id FROM messages WHERE id='whatsapp:a:REPLY_KEY'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(reply.as_deref(), Some("PARENT_KEY"));
        let reaction: Option<String> = guard
            .conn()
            .query_row("SELECT value FROM message_metadata WHERE message_id='whatsapp:a:REPLY_KEY' AND key='reactions[0].reaction'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(reaction.as_deref(), Some("❤️"));
        drop(guard);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_recent_whatsapp_chats_window() {
        use crate::config::AppConfig;
        use crate::index::Database;

        let dir =
            std::env::temp_dir().join(format!("mymessages_waxum_recent_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let state = AppState::new(db, dir.clone(), AppConfig::default());
        let now = chrono::Utc::now().timestamp();
        {
            let guard = state.db.lock().unwrap();
            guard.conn().execute_batch(&format!(
                "INSERT INTO sources (id, name) VALUES ('whatsapp', 'WhatsApp');
                 INSERT INTO conversations (id, source_id, remote_id) VALUES
                   ('c1', 'whatsapp', '5511988880000@s.whatsapp.net'),
                   ('c2', 'whatsapp', '123@g.us'),
                   ('c3', 'whatsapp', 'old@s.whatsapp.net');
                 INSERT INTO contacts (id, source_id, remote_id) VALUES ('s', 'whatsapp', 's');
                 INSERT INTO messages (id, source_id, account_id, conversation_id, sender_id, timestamp, eml_path, content_hash) VALUES
                   ('whatsapp:a:m1', 'whatsapp', 'a', 'c1', 's', {now}, '', 'h1'),
                   ('whatsapp:a:m2', 'whatsapp', 'a', 'c2', 's', {now}, '', 'h2'),
                   ('whatsapp:a:m3', 'whatsapp', 'a', 'c3', 's', {}, '', 'h3');",
                now - 90 * 86_400
            )).unwrap();
        }
        let chats = recent_whatsapp_chats(&state, 30, 10);
        assert!(chats.contains("5511988880000@s.whatsapp.net"));
        assert!(chats.contains("123@g.us"));
        assert!(!chats.contains("old@s.whatsapp.net"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
