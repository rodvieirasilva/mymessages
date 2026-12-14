use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::adapters::uback::media_index::{UbackMediaIndex, guess_mimetype};
use crate::adapters::uback::wa_contacts::{WaContact, lookup_contact};
use crate::models::{CanonicalAttachment, CanonicalMessage, CanonicalParticipant};

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT count(*) > 0 FROM sqlite_master WHERE type='table' AND name=?1",
        [name],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> bool {
    let sql = format!("PRAGMA table_info({})", table);
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return false;
    };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(1)) else {
        return false;
    };
    rows.flatten().any(|c| c.eq_ignore_ascii_case(column))
}

/// Extract `@lid` -> phone JID mappings (`jid_map` + `jid`) from a full WhatsApp `msgstore.db`
/// so delta DBs (which omit `jid_map`) can still resolve LID senders to real phone numbers / VCF contacts.
pub fn read_lid_map(msgstore_path: &Path) -> HashMap<String, String> {
    match Connection::open_with_flags(msgstore_path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Ok(conn) => read_lid_map_from(&conn),
        Err(_) => HashMap::new(),
    }
}

fn read_lid_map_from(conn: &Connection) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if !table_exists(conn, "jid")
        || !table_exists(conn, "jid_map")
        || !column_exists(conn, "jid_map", "lid_row_id")
        || !column_exists(conn, "jid_map", "jid_row_id")
    {
        return map;
    }
    let Ok(mut stmt) = conn.prepare(
        "SELECT l.raw_string, p.raw_string
         FROM jid_map m
         JOIN jid l ON l._id = m.lid_row_id
         JOIN jid p ON p._id = m.jid_row_id
         WHERE l.raw_string IS NOT NULL AND p.raw_string IS NOT NULL",
    ) else {
        return map;
    };
    let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    else {
        return map;
    };
    for (lid, phone_jid) in rows.flatten() {
        if !lid.is_empty() && !phone_jid.is_empty() {
            map.insert(lid, phone_jid);
        }
    }
    map
}

/// Read `chat.subject` keyed by remote JID so pollers can refresh friendly
/// conversation names without re-indexing messages.
pub fn read_chat_subjects(msgstore_path: &Path) -> HashMap<String, String> {
    match Connection::open_with_flags(msgstore_path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Ok(conn) => read_chat_subjects_from(&conn),
        Err(_) => HashMap::new(),
    }
}

fn read_chat_subjects_from(conn: &Connection) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if !table_exists(conn, "chat") {
        return map;
    }
    let join = if column_exists(conn, "chat", "jid_row_id") && table_exists(conn, "jid") {
        "LEFT JOIN jid j ON j._id = c.jid_row_id"
    } else if column_exists(conn, "chat", "key_remote_jid") {
        ""
    } else {
        return map;
    };
    let select_jid = if join.is_empty() {
        "c.key_remote_jid"
    } else {
        "j.raw_string"
    };
    let sql = format!(
        "SELECT {select_jid}, c.subject FROM chat c {join}
         WHERE c.subject IS NOT NULL AND c.subject != ''"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return map;
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))
    }) else {
        return map;
    };
    for (jid, subject) in rows.flatten() {
        if let Some(jid) = jid.filter(|j| !j.is_empty()) {
            map.insert(jid, subject);
        }
    }
    map
}

pub fn read_msgstore(
    msgstore_path: &Path,
    account: &str,
    source: &str,
    contacts: &HashMap<String, WaContact>,
    media_index: &UbackMediaIndex,
) -> Result<Vec<CanonicalMessage>> {
    read_msgstore_with_lids(
        msgstore_path,
        account,
        source,
        contacts,
        media_index,
        &HashMap::new(),
    )
}

pub fn read_msgstore_with_lids(
    msgstore_path: &Path,
    account: &str,
    source: &str,
    contacts: &HashMap<String, WaContact>,
    media_index: &UbackMediaIndex,
    lid_map: &HashMap<String, String>,
) -> Result<Vec<CanonicalMessage>> {
    let conn = Connection::open_with_flags(msgstore_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Failed to open msgstore.db at {:?}", msgstore_path))?;

    let sql = if table_exists(&conn, "message") {
        let has_chat = table_exists(&conn, "chat");
        let has_jid = table_exists(&conn, "jid");
        let has_jid_map = has_jid
            && table_exists(&conn, "jid_map")
            && column_exists(&conn, "jid_map", "lid_row_id")
            && column_exists(&conn, "jid_map", "jid_row_id");
        let has_media = table_exists(&conn, "message_media");
        let chat_jid_expr = if has_chat && has_jid_map {
            "COALESCE(cjp.raw_string, cj.raw_string, 'unknown@s.whatsapp.net')"
        } else if has_chat && has_jid {
            "COALESCE(cj.raw_string, 'unknown@s.whatsapp.net')"
        } else {
            "'unknown@s.whatsapp.net'"
        };
        let subject_expr = if has_chat { "c.subject" } else { "NULL" };
        let sender_expr = if has_jid_map {
            "COALESCE(sjp.raw_string, sj.raw_string, '')"
        } else if has_jid {
            "COALESCE(sj.raw_string, '')"
        } else {
            "''"
        };
        let media_cols = if has_media {
            "mm.file_path, mm.mime_type, mm.media_name, mm.media_caption, mm.file_size, mm.media_duration, mm.file_hash"
        } else {
            "NULL, NULL, NULL, NULL, NULL, NULL, NULL"
        };
        // View-once messages have no text or media left, but we still keep them
        // so the UI can say the media is no longer available.
        let view_once_col = if table_exists(&conn, "message_view_once_media") {
            "EXISTS(SELECT 1 FROM message_view_once_media v WHERE v.message_row_id = m._id)"
        } else {
            "0"
        };
        let mut joins = String::new();
        if has_chat {
            joins.push_str(" LEFT JOIN chat c ON c._id = m.chat_row_id");
        }
        if has_chat && has_jid {
            joins.push_str(" LEFT JOIN jid cj ON cj._id = c.jid_row_id");
        }
        if has_chat && has_jid_map {
            joins.push_str(" LEFT JOIN jid_map cjm ON cjm.lid_row_id = c.jid_row_id");
            joins.push_str(" LEFT JOIN jid cjp ON cjp._id = cjm.jid_row_id");
        }
        if has_jid {
            joins.push_str(" LEFT JOIN jid sj ON sj._id = m.sender_jid_row_id");
        }
        if has_jid_map {
            joins.push_str(" LEFT JOIN jid_map sjm ON sjm.lid_row_id = m.sender_jid_row_id");
            joins.push_str(" LEFT JOIN jid sjp ON sjp._id = sjm.jid_row_id");
        }
        if has_media {
            joins.push_str(" LEFT JOIN message_media mm ON mm.message_row_id = m._id");
        }
        format!(
            "SELECT COALESCE(m.key_id, CAST(m._id AS TEXT)), {chat_jid_expr}, {subject_expr},
                    COALESCE(m.from_me, 0), {sender_expr}, m.timestamp, m.text_data, {media_cols}, {view_once_col}
             FROM message m{joins}
             WHERE m.timestamp IS NOT NULL AND m.timestamp > 0
             ORDER BY m.timestamp ASC"
        )
    } else if table_exists(&conn, "messages") {
        let has_chat_list = table_exists(&conn, "chat_list");
        let subject_expr = if has_chat_list { "cl.subject" } else { "NULL" };
        let join = if has_chat_list {
            " LEFT JOIN chat_list cl ON cl.key_remote_jid = m.key_remote_jid"
        } else {
            ""
        };
        format!(
            "SELECT COALESCE(m.key_id, CAST(m._id AS TEXT)), COALESCE(m.key_remote_jid, 'unknown@s.whatsapp.net'),
                    {subject_expr}, COALESCE(m.key_from_me, 0), COALESCE(m.remote_resource, ''),
                    m.timestamp, m.data, m.media_name, m.media_mime_type, m.media_name,
                    m.media_caption, m.media_size, m.media_duration, m.media_hash, 0
             FROM messages m{join}
             WHERE m.timestamp IS NOT NULL AND m.timestamp > 0
             ORDER BY m.timestamp ASC"
        )
    } else {
        return Ok(Vec::new());
    };

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| {
        Ok(RawWaRow {
            msg_id: row.get(0)?,
            chat_jid: row.get(1)?,
            chat_subject: row.get(2)?,
            is_from_me: row.get::<_, i64>(3)? != 0,
            sender_jid: row.get(4)?,
            timestamp_ms: row.get(5)?,
            text_data: row.get(6)?,
            file_path: row.get(7)?,
            mime_type: row.get(8)?,
            media_name: row.get(9)?,
            media_caption: row.get(10)?,
            file_size: row.get(11)?,
            media_duration: row.get(12)?,
            file_hash: row.get(13)?,
            view_once: row.get::<_, i64>(14).unwrap_or(0) != 0,
        })
    })?;

    Ok(rows
        .flatten()
        .filter_map(|r| r.into_canonical(account, source, contacts, media_index, lid_map))
        .collect())
}

struct RawWaRow {
    msg_id: String,
    chat_jid: String,
    chat_subject: Option<String>,
    is_from_me: bool,
    sender_jid: String,
    timestamp_ms: i64,
    text_data: Option<String>,
    file_path: Option<String>,
    mime_type: Option<String>,
    media_name: Option<String>,
    media_caption: Option<String>,
    file_size: Option<i64>,
    media_duration: Option<i64>,
    file_hash: Option<String>,
    view_once: bool,
}

impl RawWaRow {
    fn into_canonical(
        self,
        account: &str,
        source: &str,
        contacts: &HashMap<String, WaContact>,
        media_index: &UbackMediaIndex,
        lid_map: &HashMap<String, String>,
    ) -> Option<CanonicalMessage> {
        let body = self
            .text_data
            .filter(|s| !s.is_empty())
            .or_else(|| self.media_caption.filter(|s| !s.is_empty()));
        let mut attachments = Vec::new();
        if let Some(entry) = media_index.resolve(
            self.file_path.as_deref(),
            self.media_name.as_deref(),
            self.is_from_me,
        ) {
            let mime = self
                .mime_type
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| guess_mimetype(&entry.filename).to_string());
            let sha = self
                .file_hash
                .filter(|h| !h.is_empty())
                .unwrap_or_else(|| path_fallback_hash(&entry.path, entry.file_size));
            let size = if entry.file_size > 0 {
                entry.file_size
            } else {
                self.file_size.unwrap_or(0).max(0) as u64
            };
            let mut att = CanonicalAttachment::from_external(
                Some(entry.filename.clone()),
                mime,
                entry.path.clone(),
                size,
                sha,
            );
            if let Some(dur) = self.media_duration.filter(|d| *d > 0) {
                att = att.with_duration(dur as u32);
            }
            attachments.push(att);
        }
        if body.is_none() && attachments.is_empty() && !self.view_once {
            return None;
        }

        let chat_jid = lid_map
            .get(&self.chat_jid)
            .cloned()
            .unwrap_or(self.chat_jid);
        let is_group = chat_jid.ends_with("@g.us");
        let ts_secs = if self.timestamp_ms > 10_000_000_000 {
            self.timestamp_ms / 1000
        } else {
            self.timestamp_ms
        };
        let timestamp = DateTime::from_timestamp(ts_secs, 0).unwrap_or_else(Utc::now);
        let raw_sender = if self.is_from_me {
            "me".to_string()
        } else if !self.sender_jid.is_empty() {
            self.sender_jid
        } else {
            chat_jid.clone()
        };
        let sender_jid = lid_map.get(&raw_sender).cloned().unwrap_or(raw_sender);
        let sender_contact = lookup_contact(contacts, &sender_jid);
        let chat_contact = lookup_contact(contacts, &chat_jid);

        let sender_name = if self.is_from_me {
            Some(account.to_string())
        } else {
            sender_contact
                .and_then(|c| c.display_name.clone())
                .or_else(|| Some(jid_short(&sender_jid)))
        };
        let sender_phone = sender_contact
            .and_then(|c| c.phone_number.clone())
            .or_else(|| jid_phone(&sender_jid));
        let conversation_name = if is_group {
            self.chat_subject
                .filter(|s| !s.is_empty())
                .or_else(|| chat_contact.and_then(|c| c.display_name.clone()))
                .or_else(|| Some(jid_short(&chat_jid)))
        } else {
            chat_contact
                .and_then(|c| c.display_name.clone())
                .or_else(|| self.chat_subject.filter(|s| !s.is_empty()))
                .or_else(|| Some(jid_short(&chat_jid)))
        };

        Some(CanonicalMessage {
            id: self.msg_id,
            source: source.to_string(),
            account: account.to_string(),
            conversation_id: chat_jid,
            conversation_name,
            is_group,
            sender: CanonicalParticipant {
                id: sender_jid,
                name: sender_name,
                phone_number: sender_phone,
            },
            recipients: Vec::new(),
            timestamp,
            body,
            attachments,
            reply_to_id: None,
            is_from_me: self.is_from_me,
            raw_payload: if self.view_once {
                serde_json::json!({ "adapter": "uback", "account": account, "source": source, "view_once": true })
            } else {
                serde_json::json!({ "adapter": "uback", "account": account, "source": source })
            },
        })
    }
}

fn jid_short(jid: &str) -> String {
    jid.split('@').next().unwrap_or(jid).to_string()
}

/// Per-message extras that only exist in a full WhatsApp msgstore (deltas omit
/// them): quoted links, starred/edited/revoked flags, reactions, polls, calls
/// and system events. Keyed by the WhatsApp message key id and merged into the
/// canonical message's raw payload, so they land in `message_metadata` and FTS.
#[derive(Default, Clone)]
pub struct MessageExtras {
    quoted: HashMap<String, String>,
    flags: HashMap<String, serde_json::Map<String, serde_json::Value>>,
    view_once: HashSet<String>,
}

impl MessageExtras {
    pub fn is_empty(&self) -> bool {
        self.quoted.is_empty() && self.flags.is_empty() && self.view_once.is_empty()
    }

    /// Message keys whose media was a view-once message (no longer available).
    pub fn view_once_keys(&self) -> &HashSet<String> {
        &self.view_once
    }

    pub fn apply(&self, msg: &mut CanonicalMessage) {
        if let Some(quoted) = self.quoted.get(&msg.id) {
            msg.reply_to_id = Some(quoted.clone());
        }
        if let Some(extra) = self.flags.get(&msg.id)
            && let Some(obj) = msg.raw_payload.as_object_mut()
        {
            for (k, v) in extra {
                obj.insert(k.clone(), v.clone());
            }
        }
        if self.view_once.contains(&msg.id)
            && let Some(obj) = msg.raw_payload.as_object_mut()
        {
            obj.insert("view_once".into(), serde_json::json!(true));
        }
    }

    fn flag(&mut self, key: &str) -> &mut serde_json::Map<String, serde_json::Value> {
        self.flags.entry(key.to_string()).or_default()
    }

    /// Message keys that have any extra data.
    pub fn message_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.quoted.keys().cloned().collect();
        for key in self.flags.keys().chain(self.view_once.iter()) {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        keys.sort();
        keys
    }

    /// Raw flag object for one message key (flattened by the metadata extractor).
    pub fn flags_for(&self, key: &str) -> Option<&serde_json::Map<String, serde_json::Value>> {
        self.flags.get(key)
    }

    /// Quoted message key id for one message key.
    pub fn quoted_for(&self, key: &str) -> Option<&String> {
        self.quoted.get(key)
    }

    /// Merge extras read from another database (later sources win).
    pub fn merge(&mut self, other: MessageExtras) {
        self.quoted.extend(other.quoted);
        self.view_once.extend(other.view_once);
        for (key, values) in other.flags {
            let entry = self.flags.entry(key).or_default();
            for (k, v) in values {
                entry.insert(k, v);
            }
        }
    }
}

/// Key ids of *reaction copies*: message rows that WhatsApp stores for a
/// reaction add-on. A message that merely received a reaction is the add-on's
/// parent, so it is never included; a key is only a copy when the message row
/// is a different row than the add-on's parent.
pub fn read_reaction_key_ids(conn: &Connection) -> HashSet<String> {
    let mut set = HashSet::new();
    if !table_exists(conn, "message_add_on")
        || !table_exists(conn, "message_add_on_reaction")
        || !column_exists(conn, "message", "key_id")
    {
        return set;
    }
    let mut parents: HashMap<String, i64> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT a.key_id, a.parent_message_row_id FROM message_add_on a
         JOIN message_add_on_reaction r ON r.message_add_on_row_id = a._id
         WHERE a.key_id IS NOT NULL AND a.parent_message_row_id IS NOT NULL",
    ) && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
    {
        for (key, parent) in rows.flatten() {
            parents.insert(key, parent);
        }
    }
    if parents.is_empty() {
        return set;
    }
    if let Ok(mut stmt) = conn.prepare("SELECT _id, key_id FROM message WHERE key_id IS NOT NULL")
        && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
    {
        for (row_id, key) in rows.flatten() {
            if parents.get(&key).is_some_and(|parent| *parent != row_id) {
                set.insert(key);
            }
        }
    }
    set
}

/// Everything a delta DB can contribute beyond its message rows, read with a
/// single connection open (deltas now carry every table).
#[derive(Default)]
pub struct DeltaContext {
    pub chat_names: HashMap<String, String>,
    pub lid_map: HashMap<String, String>,
    pub extras: MessageExtras,
}

pub fn read_delta_context(path: &Path) -> DeltaContext {
    let Ok(conn) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return DeltaContext::default();
    };
    DeltaContext {
        chat_names: read_chat_subjects_from(&conn),
        lid_map: read_lid_map_from(&conn),
        extras: read_message_extras_impl(&conn, false),
    }
}

fn jid_of(conn: &Connection, row_id: Option<i64>) -> Option<String> {
    let id = row_id?;
    conn.query_row("SELECT raw_string FROM jid WHERE _id = ?1", [id], |r| {
        r.get(0)
    })
    .ok()
}

/// Read the extras above from an open msgstore connection (missing optional
/// tables are simply skipped).
pub fn read_message_extras(conn: &Connection) -> MessageExtras {
    read_message_extras_impl(conn, true)
}

/// Extras without the expensive receipt aggregation (used by the every-30-min
/// poller scan; receipts are re-aggregated by the daily backfill).
pub fn read_message_extras_light(conn: &Connection) -> MessageExtras {
    read_message_extras_impl(conn, false)
}

/// `include_receipts`: the receipt aggregation reads the whole `receipt_user`
/// table, so it runs for the full msgstore only - deltas are read on every
/// poll and their receipts are partial anyway.
fn read_message_extras_impl(conn: &Connection, include_receipts: bool) -> MessageExtras {
    let mut ex = MessageExtras::default();
    if !table_exists(conn, "message") {
        return ex;
    }

    if table_exists(conn, "message_quoted")
        && let Ok(mut stmt) = conn.prepare(
            "SELECT m.key_id, q.key_id FROM message_quoted q
             JOIN message m ON m._id = q.message_row_id
             WHERE q.key_id IS NOT NULL AND m.key_id IS NOT NULL",
        )
        && let Ok(rows) =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    {
        for (msg, quoted) in rows.flatten() {
            ex.quoted.insert(msg, quoted);
        }
    }

    if column_exists(conn, "message", "starred")
        && let Ok(mut stmt) =
            conn.prepare("SELECT key_id FROM message WHERE starred = 1 AND key_id IS NOT NULL")
        && let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0))
    {
        for key in rows.flatten() {
            ex.flag(&key)
                .insert("starred".into(), serde_json::json!(true));
        }
    }

    if table_exists(conn, "message_edit_info")
        && let Ok(mut stmt) = conn.prepare(
            "SELECT m.key_id, e.edited_timestamp FROM message_edit_info e
             JOIN message m ON m._id = e.message_row_id WHERE m.key_id IS NOT NULL",
        )
        && let Ok(rows) = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
        })
    {
        for (key, at) in rows.flatten() {
            let flag = ex.flag(&key);
            flag.insert("edited".into(), serde_json::json!(true));
            if let Some(at) = at {
                flag.insert("edited_at".into(), serde_json::json!(at));
            }
        }
    }

    if table_exists(conn, "message_revoked")
        && let Ok(mut stmt) = conn.prepare(
            "SELECT m.key_id FROM message_revoked r
             JOIN message m ON m._id = r.message_row_id WHERE m.key_id IS NOT NULL",
        )
        && let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0))
    {
        for key in rows.flatten() {
            ex.flag(&key)
                .insert("revoked".into(), serde_json::json!(true));
        }
    }

    if table_exists(conn, "message_add_on_reaction")
        && table_exists(conn, "message_add_on")
        && let Ok(mut stmt) = conn.prepare(
            "SELECT m.key_id, a.sender_jid_row_id, r.reaction, a.timestamp
             FROM message_add_on_reaction r
             JOIN message_add_on a ON a._id = r.message_add_on_row_id
             JOIN message m ON m._id = a.parent_message_row_id
             WHERE m.key_id IS NOT NULL AND r.reaction IS NOT NULL AND r.reaction != ''",
        )
        && let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })
    {
        for (key, sender_row, reaction, ts) in rows.flatten() {
            let sender = jid_of(conn, sender_row).unwrap_or_default();
            let entry =
                serde_json::json!({"sender": sender, "reaction": reaction, "timestamp": ts});
            let flag = ex.flag(&key);
            flag.entry("reactions")
                .or_insert_with(|| serde_json::json!([]));
            if let Some(list) = flag.get_mut("reactions").and_then(|v| v.as_array_mut()) {
                list.push(entry);
            }
        }
    }

    if table_exists(conn, "message_poll_option")
        && let Ok(mut stmt) = conn.prepare(
            "SELECT m.key_id, o.option_name, o.vote_total FROM message_poll_option o
             JOIN message m ON m._id = o.message_row_id WHERE m.key_id IS NOT NULL",
        )
        && let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<i64>>(2)?,
            ))
        })
    {
        for (key, option, votes) in rows.flatten() {
            let entry = serde_json::json!({"option": option.unwrap_or_default(), "votes": votes.unwrap_or(0)});
            let flag = ex.flag(&key);
            flag.entry("poll_options")
                .or_insert_with(|| serde_json::json!([]));
            if let Some(list) = flag.get_mut("poll_options").and_then(|v| v.as_array_mut()) {
                list.push(entry);
            }
        }
    }

    if table_exists(conn, "message_call_log")
        && table_exists(conn, "call_log")
        && let Ok(mut stmt) = conn.prepare(
            "SELECT m.key_id, cl.call_result, cl.duration, cl.video_call
             FROM message_call_log mc
             JOIN message m ON m._id = mc.message_row_id
             JOIN call_log cl ON cl._id = mc.call_log_row_id
             WHERE m.key_id IS NOT NULL",
        )
        && let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })
    {
        for (key, result, duration, video) in rows.flatten() {
            ex.flag(&key).insert(
                "call".into(),
                serde_json::json!({
                    "result": result,
                    "duration": duration,
                    "video": video.map(|v| v != 0).unwrap_or(false),
                }),
            );
        }
    }

    if table_exists(conn, "message_view_once_media")
        && let Ok(mut stmt) = conn.prepare(
            "SELECT m.key_id FROM message_view_once_media v
             JOIN message m ON m._id = v.message_row_id WHERE m.key_id IS NOT NULL",
        )
        && let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0))
    {
        for key in rows.flatten() {
            ex.view_once.insert(key);
        }
    }

    // Delivery / read / played receipts, aggregated per message (the per-device
    // rows change constantly; the latest timestamps and reader count are what
    // matters and they are re-read on every full pass).
    if include_receipts
        && table_exists(conn, "receipt_user")
        && let Ok(mut stmt) = conn.prepare(
            "SELECT m.key_id,
                    MAX(ru.receipt_timestamp),
                    MAX(ru.read_timestamp),
                    MAX(ru.played_timestamp),
                    COUNT(DISTINCT CASE WHEN ru.read_timestamp > 0 THEN ru.receipt_user_jid_row_id END)
             FROM message m JOIN receipt_user ru ON ru.message_row_id = m._id
             WHERE m.key_id IS NOT NULL
             GROUP BY m.key_id",
        )
        && let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })
    {
        for (key, delivered, read, played, read_by) in rows.flatten() {
            let entries = [
                ("delivered_at", delivered),
                ("read_at", read.filter(|v| *v > 0)),
                ("played_at", played.filter(|v| *v > 0)),
            ];
            for (field, value) in entries {
                if let Some(v) = value {
                    ex.flag(&key).insert(
                        format!("receipts.{}", field),
                        serde_json::json!(v),
                    );
                }
            }
            if read_by > 0 {
                ex.flag(&key)
                    .insert("receipts.read_by".into(), serde_json::json!(read_by));
            }
        }
    }

    // Delivery status of each message (0 sent, ... 13 read - WhatsApp's enum).
    if column_exists(conn, "message", "status")
        && let Ok(mut stmt) = conn.prepare(
            "SELECT key_id, status FROM message WHERE key_id IS NOT NULL AND status IS NOT NULL",
        )
        && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
    {
        for (key, status) in rows.flatten() {
            ex.flag(&key)
                .insert("status".into(), serde_json::json!(status));
        }
    }

    if table_exists(conn, "message_system")
        && let Ok(mut stmt) = conn.prepare(
            "SELECT m.key_id, s.action_type FROM message_system s
             JOIN message m ON m._id = s.message_row_id WHERE m.key_id IS NOT NULL",
        )
        && let Ok(rows) = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
        })
    {
        for (key, action) in rows.flatten() {
            if let Some(action) = action {
                ex.flag(&key)
                    .insert("system_action".into(), serde_json::json!(action));
            }
        }
    }

    ex
}
fn jid_phone(jid: &str) -> Option<String> {
    if jid.ends_with("@s.whatsapp.net") || jid.ends_with("@c.us") {
        Some(jid_short(jid))
    } else {
        None
    }
}
fn path_fallback_hash(path: &Path, size: u64) -> String {
    let mut h = Sha256::new();
    h.update(path.to_string_lossy().as_bytes());
    h.update(size.to_le_bytes());
    hex::encode(h.finalize())
}
