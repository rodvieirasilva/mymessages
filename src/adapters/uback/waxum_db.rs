//! Read message history from UBack backups of the waxum gateway database
//! (`<account>/services/waxum/<timestamp>/waxum.db`).
//!
//! Waxum keeps its own chat store, so this recovers messages the vault missed
//! while it was down. Everything is deduplicated downstream by the canonical
//! message id (`source:account:message_id`), so a message captured live by the
//! waxum adapter and later seen here is stored once.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{Connection, OpenFlags};

use crate::config::AccountsConfig;
use crate::models::{CanonicalMessage, CanonicalParticipant};

#[derive(Debug, Default)]
pub struct WaxumDbScan {
    pub messages: Vec<CanonicalMessage>,
    /// LID -> phone pairs from waxum's contacts table.
    pub lid_pairs: HashMap<String, String>,
    pub warnings: Vec<String>,
}

/// Newest `waxum.db` under a UBack services/waxum folder.
pub fn find_latest_waxum_db(waxum_root: &Path) -> Option<PathBuf> {
    let direct = waxum_root.join("waxum.db");
    if direct.is_file() {
        return Some(direct);
    }
    let mut candidates: Vec<PathBuf> = fs::read_dir(waxum_root)
        .ok()?
        .flatten()
        .map(|e| e.path().join("waxum.db"))
        .filter(|p| p.is_file())
        .collect();
    candidates.sort();
    candidates.pop()
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT count(*) > 0 FROM sqlite_master WHERE type='table' AND name=?1",
        [name],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> bool {
    let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info({})", table)) else {
        return false;
    };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(1)) else {
        return false;
    };
    rows.flatten().any(|c| c.eq_ignore_ascii_case(column))
}

/// Read one waxum database: messages plus the LID map from contacts.
pub fn read_waxum_db(db_path: &Path, accounts: &AccountsConfig) -> Result<WaxumDbScan> {
    let mut scan = WaxumDbScan::default();
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Failed to open waxum db at {:?}", db_path))?;

    // session id -> phone, to resolve the vault account through [accounts.identities]
    let mut session_phones: HashMap<String, String> = HashMap::new();
    if table_exists(&conn, "sessions") {
        let mut stmt = conn.prepare("SELECT id, phone_number FROM sessions")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?;
        for (id, phone) in rows.flatten() {
            if let Some(phone) = phone.filter(|p| !p.is_empty()) {
                session_phones.insert(id, phone);
            }
        }
    }

    let mut contact_names: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    if table_exists(&conn, "contacts") {
        let lid_col = column_exists(&conn, "contacts", "lid_jid");
        let sql = if lid_col {
            "SELECT jid, full_name, push_name, phone, lid_jid FROM contacts"
        } else {
            "SELECT jid, full_name, push_name, phone, NULL FROM contacts"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })?;
        for (jid, full, push, phone, lid) in rows.flatten() {
            let name = full.or(push);
            if let Some(lid) = lid.filter(|l| !l.is_empty() && l != &jid)
                && let Some(phone) = phone.as_deref().and_then(crate::models::canonical_phone)
            {
                scan.lid_pairs.insert(lid, phone);
            }
            contact_names.insert(jid, (name, phone));
        }
    }

    if !table_exists(&conn, "messages") {
        return Ok(scan);
    }
    let has = |c: &str| column_exists(&conn, "messages", c);
    let media_cols = if has("direct_path") {
        "direct_path, media_key, file_sha256, file_enc_sha256"
    } else {
        "NULL, NULL, NULL, NULL"
    };
    let sql = format!(
        "SELECT message_id, session_id, chat_jid, sender_jid, direction, msg_type, body,
                msg_timestamp, {media_cols}
         FROM messages"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
        ))
    })?;

    for row in rows.flatten() {
        let (message_id, session_id, chat_jid, sender_jid, direction, msg_type, body, ts, _media) =
            row;
        let (Some(message_id), Some(chat_jid)) = (message_id, chat_jid) else {
            continue;
        };
        if msg_type.as_deref() == Some("reaction") {
            continue;
        }
        let session_id = session_id.unwrap_or_else(|| "default".into());
        let phone = session_phones.get(&session_id).map(String::as_str);
        let account = accounts.resolve_account(&session_id, phone);
        let timestamp = ts
            .as_deref()
            .and_then(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok())
            .map(|n| n.and_utc())
            .unwrap_or_else(Utc::now);
        let sender_jid = sender_jid.unwrap_or_else(|| chat_jid.clone());
        let (name, phone) = contact_names
            .get(&sender_jid)
            .cloned()
            .unwrap_or((None, None));
        let is_group = chat_jid.ends_with("@g.us");
        let mut msg = CanonicalMessage {
            id: message_id,
            source: "whatsapp".into(),
            account,
            conversation_id: chat_jid.clone(),
            conversation_name: if is_group { None } else { name.clone() },
            is_group,
            sender: CanonicalParticipant {
                id: sender_jid,
                name,
                phone_number: phone.as_deref().and_then(crate::models::canonical_phone),
            },
            recipients: Vec::new(),
            timestamp,
            body,
            attachments: Vec::new(),
            reply_to_id: None,
            is_from_me: direction.as_deref() == Some("out"),
            raw_payload: serde_json::json!({
                "adapter": "uback_waxum",
                "waxum_db": db_path.display().to_string(),
                "session_id": session_id,
            }),
        }
        .tag_adapter("uback_waxum");
        msg.set_capture("backup");
        scan.messages.push(msg);
    }
    Ok(scan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_waxum_db(path: &Path) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, phone_number TEXT);
             CREATE TABLE contacts (jid TEXT, phone TEXT, lid_jid TEXT, full_name TEXT, push_name TEXT);
             CREATE TABLE messages (id INTEGER PRIMARY KEY, message_id TEXT, session_id TEXT,
                chat_jid TEXT, sender_jid TEXT, direction TEXT, msg_type TEXT, body TEXT, msg_timestamp TEXT,
                direct_path TEXT, media_key TEXT, file_sha256 TEXT, file_enc_sha256 TEXT);
             INSERT INTO sessions VALUES ('bob', '5511999990000');
             INSERT INTO contacts VALUES ('5511888880000@s.whatsapp.net', '5511888880000', '999@lid', 'Alice', NULL);
             INSERT INTO messages (message_id, session_id, chat_jid, sender_jid, direction, msg_type, body, msg_timestamp)
               VALUES ('M1', 'bob', '5511888880000@s.whatsapp.net', '5511888880000@s.whatsapp.net', 'in', 'text', 'oi', '2026-12-13 10:00:00'),
                      ('R1', 'bob', '5511888880000@s.whatsapp.net', '5511888880000@s.whatsapp.net', 'in', 'reaction', 'thumbs', '2026-12-13 10:00:05');",
        )
        .unwrap();
    }

    #[test]
    fn test_read_waxum_db_messages_and_lid_pairs() {
        let dir =
            std::env::temp_dir().join(format!("mymessages_uback_waxum_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("20261214_000234")).unwrap();
        build_waxum_db(&dir.join("20261214_000234/waxum.db"));

        let latest = find_latest_waxum_db(&dir).expect("db found");
        assert!(latest.ends_with("waxum.db"));

        let mut accounts = AccountsConfig::default();
        accounts.identities.insert(
            "bob".into(),
            crate::config::IdentityMapping {
                account: Some("phone_a".into()),
                phone: Some("5511999990000".into()),
            },
        );
        let scan = read_waxum_db(&latest, &accounts).unwrap();
        // The reaction copy is not a message.
        assert_eq!(scan.messages.len(), 1);
        assert_eq!(scan.messages[0].id, "M1");
        assert_eq!(scan.messages[0].account, "phone_a");
        assert_eq!(scan.messages[0].body.as_deref(), Some("oi"));
        assert_eq!(scan.messages[0].sender.name.as_deref(), Some("Alice"));
        assert_eq!(scan.messages[0].raw_payload["adapter"], "uback_waxum");
        assert_eq!(
            scan.lid_pairs.get("999@lid").map(String::as_str),
            Some("5511888880000")
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
