//! Backfill rich WhatsApp metadata (reactions, stars, edits, quotes, calls...)
//! for messages that were indexed before the optional msgstore tables were read.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::Value;

use crate::adapters::uback::db_loader::{find_latest_db, open_or_decrypt_db};
use crate::adapters::uback::msgstore::{
    MessageExtras, read_delta_context, read_message_extras, read_reaction_key_ids,
};
use crate::config::CredentialsStore;
use crate::index::Database;
use crate::index::metadata::extract_metadata;

#[derive(Debug, Default)]
pub struct BackfillStats {
    pub updated: usize,
    pub extras_read: usize,
}

/// WhatsApp msgstore directories under `backup_root` (single account or a root
/// of account folders).
fn msgstore_dirs(backup_root: &Path) -> Vec<PathBuf> {
    let direct = backup_root.join("whatsapp");
    if direct.is_dir() {
        return vec![direct];
    }
    let Ok(entries) = std::fs::read_dir(backup_root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path().join("whatsapp"))
        .filter(|p| p.is_dir())
        .collect()
}

/// Key ids of reaction add-ons across every msgstore under `backup_root`.
pub fn reaction_key_ids(
    backup_root: &Path,
    creds: &CredentialsStore,
) -> Result<std::collections::HashSet<String>> {
    let mut keys = std::collections::HashSet::new();
    for wa_dir in msgstore_dirs(backup_root) {
        let account = wa_dir
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let Some(db_file) = find_latest_db(&wa_dir.join("databases"), "msgstore")
            .or_else(|| find_latest_db(&wa_dir.join("Databases"), "msgstore"))
        else {
            continue;
        };
        let Ok(handle) = open_or_decrypt_db(&db_file, &account, creds) else {
            continue;
        };
        let conn = rusqlite::Connection::open_with_flags(
            handle.path(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        keys.extend(read_reaction_key_ids(&conn));
    }
    Ok(keys)
}

fn collect_dbs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_dbs(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("db") {
            out.push(path);
        }
    }
}

/// Full backfill restricted to messages newer than `cutoff`
/// (unix seconds, `None` = everything), used by scheduled maintenance.
pub fn backfill_windowed(
    db: &Database,
    backup_root: &Path,
    creds: &CredentialsStore,
    cutoff: Option<i64>,
    stats: &mut BackfillStats,
) -> Result<()> {
    for wa_dir in msgstore_dirs(backup_root) {
        let account = wa_dir
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let Some(db_file) = find_latest_db(&wa_dir.join("databases"), "msgstore")
            .or_else(|| find_latest_db(&wa_dir.join("Databases"), "msgstore"))
        else {
            continue;
        };
        let Ok(handle) = open_or_decrypt_db(&db_file, &account, creds) else {
            continue;
        };
        let conn = rusqlite::Connection::open_with_flags(
            handle.path(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let mut extras = read_message_extras(&conn);
        drop(conn);
        let mut delta_files: Vec<PathBuf> = Vec::new();
        collect_dbs(&wa_dir.join("deltas"), &mut delta_files);
        delta_files.sort();
        for delta in delta_files {
            extras.merge(read_delta_context(&delta).extras);
        }
        stats.extras_read += extras.message_keys().len();
        apply_extras_recent(db, &extras, cutoff, false, stats)?;
    }
    Ok(())
}

pub fn backfill(
    db: &Database,
    backup_root: &Path,
    creds: &CredentialsStore,
    dry_run: bool,
) -> Result<BackfillStats> {
    let mut stats = BackfillStats::default();
    for wa_dir in msgstore_dirs(backup_root) {
        let account = wa_dir
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let Some(db_file) = find_latest_db(&wa_dir.join("databases"), "msgstore")
            .or_else(|| find_latest_db(&wa_dir.join("Databases"), "msgstore"))
        else {
            continue;
        };
        let handle = match open_or_decrypt_db(&db_file, &account, creds) {
            Ok(h) => h,
            Err(_) => continue,
        };
        let conn = rusqlite::Connection::open_with_flags(
            handle.path(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let mut extras = read_message_extras(&conn);
        drop(conn);
        // Deltas carry the recent tables (quotes, reactions...) that a stale
        // full snapshot misses; later deltas win over the snapshot.
        let mut delta_files: Vec<PathBuf> = Vec::new();
        collect_dbs(&wa_dir.join("deltas"), &mut delta_files);
        delta_files.sort();
        for delta in delta_files {
            extras.merge(read_delta_context(&delta).extras);
        }
        stats.extras_read += extras.message_keys().len();
        apply_extras(db, &extras, dry_run, &mut stats)?;
    }
    Ok(stats)
}

/// Apply extras to messages newer than `cutoff` (unix seconds; `None` = all).
/// Used by the CLI backfill and by the self-healing UBack poller pass.
pub fn apply_extras_recent(
    db: &Database,
    extras: &MessageExtras,
    cutoff: Option<i64>,
    dry_run: bool,
    stats: &mut BackfillStats,
) -> Result<()> {
    if extras.message_keys().is_empty() {
        return Ok(());
    }
    let mut by_key: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    {
        let ids: Vec<String> = match cutoff {
            Some(cut) => {
                let mut stmt = db
                    .conn()
                    .prepare("SELECT id FROM messages WHERE timestamp >= ?1")?;
                let rows = stmt.query_map([cut], |r| r.get::<_, String>(0))?;
                rows.flatten().collect()
            }
            None => {
                let mut stmt = db.conn().prepare("SELECT id FROM messages")?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                rows.flatten().collect()
            }
        };
        for id in ids {
            if let Some((_, key)) = id.rsplit_once(':') {
                by_key.entry(key.to_string()).or_default().push(id);
            }
        }
    }
    apply_extras_for(db, extras, &by_key, dry_run, stats)
}

fn apply_extras(
    db: &Database,
    extras: &MessageExtras,
    dry_run: bool,
    stats: &mut BackfillStats,
) -> Result<()> {
    // One pass over the id column: scoped ids are `source:account:key`, so the
    // last segment maps back to the msgstore key id.
    let mut by_key: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    {
        let mut stmt = db.conn().prepare("SELECT id FROM messages")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for id in rows.flatten() {
            if let Some((_, key)) = id.rsplit_once(':') {
                by_key.entry(key.to_string()).or_default().push(id);
            }
        }
    }

    apply_extras_for(db, extras, &by_key, dry_run, stats)
}

fn apply_extras_for(
    db: &Database,
    extras: &MessageExtras,
    by_key: &std::collections::HashMap<String, Vec<String>>,
    dry_run: bool,
    stats: &mut BackfillStats,
) -> Result<()> {
    let keys = extras.message_keys();
    if dry_run {
        stats.updated += keys.iter().filter(|k| by_key.contains_key(*k)).count();
        return Ok(());
    }

    // Network shares make page spills expensive: keep the working set in the
    // page cache and commit in bounded batches so the WAL never grows huge.
    let _ = db.conn().execute_batch("PRAGMA cache_size = -262144;");
    let mut tx = db.conn().unchecked_transaction()?;
    let mut in_batch = 0usize;
    for key in keys {
        let Some(ids) = by_key.get(&key) else {
            continue;
        };
        let quoted = extras.quoted_for(&key).cloned();
        let entries = extras
            .flags_for(&key)
            .map(|flags| extract_metadata(&Value::Object(flags.clone())))
            .unwrap_or_default();
        if quoted.is_none() && entries.is_empty() {
            continue;
        }

        for id in ids {
            let mut changed = 0usize;
            if let Some(quoted) = &quoted {
                changed += tx.execute(
                    "UPDATE messages SET reply_to_id = ?2
                     WHERE id = ?1 AND (reply_to_id IS NULL OR reply_to_id = '')",
                    rusqlite::params![id, quoted],
                )?;
            }
            for (k, v) in &entries {
                changed += tx.execute(
                    "INSERT INTO message_metadata (message_id, key, value)
                     SELECT ?1, ?2, ?3
                     WHERE NOT EXISTS (
                         SELECT 1 FROM message_metadata WHERE message_id = ?1 AND key = ?2
                     )",
                    rusqlite::params![id, k, v],
                )?;
            }
            if changed > 0 {
                // The FTS `metadata_text` column is intentionally not rewritten
                // here: `meta.*` filters query `message_metadata` directly, and
                // rebuilding FTS rows for every message is far too slow on a
                // network share. Run a reindex if free-text metadata matters.
                stats.updated += 1;
                in_batch += 1;
                if in_batch >= 2000 {
                    tx.commit()?;
                    tx = db.conn().unchecked_transaction()?;
                    in_batch = 0;
                }
            }
        }
    }
    tx.commit()?;
    Ok(())
}
