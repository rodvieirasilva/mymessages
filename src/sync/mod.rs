//! Pull-based ingestion for the REST/MCP messaging bridges (waxum, telegram-mcp).
//!
//! Both adapters share the same shape: a small HTTP client queries the upstream
//! service for history, converts records with the webhook parser, stores media
//! on disk (zero-duplication `external_path`), and hands the result to the
//! `StoragePipeline`. Per-scope cursors live in the `sync_checkpoints` table.

pub mod telegram_mcp_api;
pub mod telegram_mcp_sync;
pub mod waxum_api;
pub mod waxum_heal;
pub mod waxum_sync;

#[cfg(test)]
pub mod test_http;

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::Connection;

use crate::api::state::AppState;
use crate::index::is_hash_indexed;
use crate::models::{CanonicalAttachment, CanonicalMessage, scoped_id};
use crate::storage::MaildirStorage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IngestStatus {
    Indexed,
    Duplicate,
}

#[derive(Debug, Clone)]
pub struct IngestReport {
    pub status: IngestStatus,
    pub message_id: String,
    pub eml_path: Option<String>,
}

/// True when a message with this canonical id already exists (any hash).
pub fn message_exists(conn: &Connection, full_message_id: &str) -> Result<bool> {
    let mut stmt = conn.prepare_cached("SELECT 1 FROM messages WHERE id = ?1")?;
    Ok(stmt.exists([full_message_id])?)
}

/// Point attachments at media already stored by an earlier capture instead of
/// writing the same bytes twice (the UBack tree is shared by every adapter).
///
/// Only attachments this adapter wrote itself (file name starts with the
/// content SHA-256 prefix, see `save_media_attachment`) or inline ones are
/// repointed; files belonging to a phone backup are never touched or deleted.
fn reuse_stored_media(conn: &Connection, msg: &mut CanonicalMessage) {
    use rusqlite::OptionalExtension;
    for att in &mut msg.attachments {
        let written_by_us = att
            .external_path
            .as_ref()
            .map(|p| {
                p.file_name()
                    .map(|n| n.to_string_lossy().starts_with(&att.sha256[..16]))
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        if !written_by_us && att.data.is_empty() {
            continue;
        }
        let stored: Option<String> = conn
            .query_row(
                "SELECT external_path FROM attachments
                 WHERE sha256 = ?1 AND external_path IS NOT NULL LIMIT 1",
                [att.sha256.as_str()],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        let Some(stored) = stored else { continue };
        if !std::path::Path::new(&stored).exists()
            || att.external_path.as_deref() == Some(std::path::Path::new(&stored))
        {
            continue;
        }
        if written_by_us && let Some(new_path) = &att.external_path {
            let _ = std::fs::remove_file(new_path);
        }
        att.external_path = Some(stored.into());
        att.data.clear();
    }
}

/// Store a message once: id-level dedup first (webhook and history overlap
/// with different attachment payloads), then the content hash. Media bytes
/// already stored by another capture are reused, not written again.
pub fn ingest_message(state: &AppState, msg: &CanonicalMessage) -> Result<IngestReport> {
    let hash = msg.compute_content_hash();
    let full_id = scoped_id(&msg.source, &msg.account, &msg.id);
    let mut msg = msg.clone();
    {
        let db = state
            .db
            .lock()
            .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
        if message_exists(db.conn(), &full_id)? || is_hash_indexed(db.conn(), &hash)? {
            return Ok(IngestReport {
                status: IngestStatus::Duplicate,
                message_id: full_id,
                eml_path: None,
            });
        }
        reuse_stored_media(db.conn(), &mut msg);
    }
    let report = state.pipeline.write_all(&msg, &hash)?;
    Ok(IngestReport {
        status: IngestStatus::Indexed,
        message_id: full_id,
        eml_path: report.eml_path,
    })
}

/// True when this exact message was already captured (cheap pre-check before
/// downloading media again for cursor-overlap reprocessing).
pub fn message_captured(state: &AppState, msg: &CanonicalMessage) -> bool {
    let full_id = scoped_id(&msg.source, &msg.account, &msg.id);
    state
        .db
        .lock()
        .ok()
        .and_then(|db| message_exists(db.conn(), &full_id).ok())
        .unwrap_or(false)
}

/// Remember LID -> phone so future messages resolve without manual config.
pub fn remember_lid(conn: &Connection, lid: &str, phone: &str, source: &str) -> Result<()> {
    let phone = crate::models::canonical_phone(phone).unwrap_or_else(|| phone.to_string());
    conn.execute(
        "INSERT INTO lid_map (lid, phone, source, updated_at)
         VALUES (?1, ?2, ?3, CURRENT_TIMESTAMP)
         ON CONFLICT(lid) DO UPDATE SET
           phone = excluded.phone, source = excluded.source, updated_at = CURRENT_TIMESTAMP",
        [lid, &phone, source],
    )?;
    Ok(())
}

pub fn lookup_lid(conn: &Connection, lid: &str) -> Option<String> {
    conn.query_row("SELECT phone FROM lid_map WHERE lid = ?1", [lid], |r| {
        r.get(0)
    })
    .ok()
}

pub fn get_checkpoint(conn: &Connection, adapter: &str, scope: &str) -> Result<Option<String>> {
    let mut stmt = conn
        .prepare_cached("SELECT cursor FROM sync_checkpoints WHERE adapter = ?1 AND scope = ?2")?;
    let mut rows = stmt.query([adapter, scope])?;
    match rows.next()? {
        Some(row) => Ok(Some(row.get(0)?)),
        None => Ok(None),
    }
}

pub fn set_checkpoint(conn: &Connection, adapter: &str, scope: &str, cursor: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO sync_checkpoints (adapter, scope, cursor, updated_at)
         VALUES (?1, ?2, ?3, CURRENT_TIMESTAMP)
         ON CONFLICT(adapter, scope) DO UPDATE SET cursor = excluded.cursor, updated_at = CURRENT_TIMESTAMP",
        [adapter, scope, cursor],
    )?;
    Ok(())
}

fn extension_for(filename: Option<&str>, mimetype: &str) -> String {
    if let Some(name) = filename
        && let Some(ext) = Path::new(name).extension().and_then(|e| e.to_str())
        && !ext.is_empty()
    {
        return ext.to_ascii_lowercase();
    }
    let sub = mimetype.split('/').nth(1).unwrap_or("bin");
    sub.split([';', '+'])
        .next()
        .unwrap_or("bin")
        .trim()
        .to_ascii_lowercase()
}

/// Where downloaded media belongs: the account's UBack tree.
pub struct MediaLocation<'a> {
    /// Account root, e.g. `D:/phone-backup/phone_a`.
    pub account_root: &'a Path,
    /// Data source (`whatsapp`, `telegram`, ...).
    pub source: &'a str,
    pub is_from_me: bool,
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

fn media_kind_dir(media_type: &crate::models::MediaType) -> &'static str {
    use crate::models::MediaType;
    match media_type {
        MediaType::Image | MediaType::Sticker => "images",
        MediaType::Audio => "audios",
        MediaType::Video => "videos",
        MediaType::Document | MediaType::Other => "documents",
    }
}

/// Persist downloaded bytes inside the UBack phone tree and return an
/// attachment pointing at the file (zero duplication: `data` is dropped after
/// the SHA-256 is computed).
///
/// Layout follows UBack so one file serves every adapter:
/// - WhatsApp: `<account_root>/whatsapp/{received,sent}/{images,audios,videos,documents}/YYYY/MM/`
/// - Telegram: `<account_root>/telegram/{images,audios,videos,documents}/YYYY/MM/`
pub fn save_media_attachment(
    loc: &MediaLocation<'_>,
    message_id: &str,
    idx: usize,
    filename: Option<String>,
    mimetype: &str,
    bytes: Vec<u8>,
) -> Result<CanonicalAttachment> {
    use chrono::Datelike;
    let mut att = CanonicalAttachment::new(filename.clone(), mimetype.to_string(), bytes);
    if att.data.is_empty() {
        return Ok(att);
    }
    let mut dir = loc
        .account_root
        .join(MaildirStorage::sanitize_name(loc.source));
    if loc.source == "whatsapp" {
        dir = dir.join(if loc.is_from_me { "sent" } else { "received" });
    }
    let dir = dir
        .join(media_kind_dir(&att.media_type))
        .join(format!("{:04}", loc.timestamp.year()))
        .join(format!("{:02}", loc.timestamp.month()));
    let fname = format!(
        "{}_{}_{}.{}",
        att.sha256.chars().take(16).collect::<String>(),
        MaildirStorage::sanitize_name(message_id),
        idx,
        extension_for(filename.as_deref(), mimetype)
    );
    fs::create_dir_all(&dir).with_context(|| format!("Failed to create media dir {:?}", dir))?;
    let path = dir.join(fname);
    fs::write(&path, &att.data)
        .with_context(|| format!("Failed to write media file {:?}", path))?;
    att.external_path = Some(path);
    att.data = Vec::new();
    Ok(att)
}

/// Default media directory for an adapter when none is configured.
pub fn default_media_dir(state: &AppState, adapter: &str) -> PathBuf {
    state.data_dir.join("media").join(adapter)
}

pub fn days_cutoff(days: u64) -> Option<chrono::DateTime<chrono::Utc>> {
    if days == 0 {
        return None;
    }
    let secs = chrono::Utc::now().timestamp() - (days as i64) * 86_400;
    chrono::DateTime::from_timestamp(secs, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_checkpoint_roundtrip_and_media_save() {
        let dir = std::env::temp_dir().join(format!("mymessages_sync_unit_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db = crate::index::Database::open(dir.join("db.sqlite3")).unwrap();

        assert_eq!(get_checkpoint(db.conn(), "waxum", "bob").unwrap(), None);
        set_checkpoint(db.conn(), "waxum", "bob", "42").unwrap();
        set_checkpoint(db.conn(), "waxum", "bob", "43").unwrap();
        assert_eq!(
            get_checkpoint(db.conn(), "waxum", "bob")
                .unwrap()
                .as_deref(),
            Some("43")
        );

        let att = save_media_attachment(
            &MediaLocation {
                account_root: &dir.join("media"),
                source: "telegram",
                is_from_me: false,
                timestamp: chrono::DateTime::from_timestamp(1_797_000_000, 0).unwrap(),
            },
            "77",
            0,
            Some("photo.jpg".into()),
            "image/jpeg",
            b"jpeg-bytes".to_vec(),
        )
        .unwrap();
        let path = att.external_path.unwrap();
        assert!(path.exists());
        assert!(path.to_string_lossy().contains("telegram"));
        assert!(path.to_string_lossy().contains("images"));
        assert_eq!(fs::read(&path).unwrap(), b"jpeg-bytes");
        assert!(att.data.is_empty());
        assert_eq!(att.file_size, 10);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_media_reuse_across_messages() {
        let dir =
            std::env::temp_dir().join(format!("mymessages_sync_reuse_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db = crate::index::Database::open(dir.join("db.sqlite3")).unwrap();
        let mut cfg = crate::config::AppConfig::default();
        cfg.storages = vec![
            crate::config::StorageEntry::new_maildir("maildir", dir.join("mail")),
            crate::config::StorageEntry::new_sqlite("sqlite", dir.join("db.sqlite3")),
        ];
        let state = AppState::new(db, dir.clone(), cfg);

        let media_dir = dir.join("media");
        let loc = MediaLocation {
            account_root: &media_dir,
            source: "whatsapp",
            is_from_me: false,
            timestamp: chrono::DateTime::from_timestamp(1_797_000_000, 0).unwrap(),
        };
        let att =
            save_media_attachment(&loc, "msg_a", 0, None, "image/jpeg", b"same-bytes".to_vec())
                .unwrap();
        let first_path = att.external_path.clone().unwrap();

        let make = |id: &str, att: crate::models::CanonicalAttachment| CanonicalMessage {
            id: id.into(),
            source: "whatsapp".into(),
            account: "acct".into(),
            conversation_id: "chat@1".into(),
            conversation_name: None,
            is_group: false,
            sender: crate::models::CanonicalParticipant {
                id: "u1".into(),
                name: None,
                phone_number: None,
            },
            recipients: vec![],
            timestamp: chrono::DateTime::from_timestamp(1_797_000_000, 0).unwrap(),
            body: Some("media".into()),
            attachments: vec![att],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };

        let first = ingest_message(&state, &make("msg_a", att)).unwrap();
        assert_eq!(first.status, IngestStatus::Indexed);

        // A second capture of the same bytes (different message id) reuses the stored file.
        let att2 =
            save_media_attachment(&loc, "msg_b", 0, None, "image/jpeg", b"same-bytes".to_vec())
                .unwrap();
        let second = ingest_message(&state, &make("msg_b", att2)).unwrap();
        assert_eq!(second.status, IngestStatus::Indexed);

        let db = crate::index::Database::open(dir.join("db.sqlite3")).unwrap();
        let paths: Vec<String> = db
            .conn()
            .prepare("SELECT external_path FROM attachments WHERE external_path IS NOT NULL")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(paths.len(), 2);
        assert_eq!(
            paths[0], paths[1],
            "both messages point at the same stored file"
        );
        assert_eq!(paths[0], first_path.to_string_lossy());

        let _ = fs::remove_dir_all(&dir);
    }
}
