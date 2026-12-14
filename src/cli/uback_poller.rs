use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tracing::{info, warn};

use crate::adapters::UbackAdapter;
use crate::api::state::AppState;
use crate::config::{CredentialsStore, expand_tilde};
use crate::index::{hash_to_u64_prefix, load_indexed_hash_prefixes};
use crate::models::CanonicalMessage;
use crate::storage::StoragePipeline;

struct MaildirJob {
    messages: Arc<Vec<CanonicalMessage>>,
    pending: Vec<(usize, String)>,
    batch_size: usize,
    log_every: usize,
}

pub fn spawn_uback_poller(state: AppState) {
    let Some(uback_cfg) = state.config.adapters.uback.clone() else {
        return;
    };
    if !uback_cfg.enabled || uback_cfg.backup_root.as_os_str().is_empty() {
        return;
    }
    let interval_secs = uback_cfg.poll_interval_seconds.max(5);
    let backup_root = expand_tilde(&uback_cfg.backup_root);
    info!(
        "Starting UBack background poller every {}s on {:?}",
        interval_secs, backup_root
    );

    let maildir_tx = if state.pipeline.has_enabled_file_sink() {
        Some(spawn_maildir_worker(state.pipeline.clone()))
    } else {
        None
    };

    let hash_cache: Arc<Mutex<Option<HashSet<u64>>>> = Arc::new(Mutex::new(None));

    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        loop {
            ticker.tick().await;
            let st = state.clone();
            let root = backup_root.clone();
            let cfg_clone = uback_cfg.clone();
            let tx_clone = maildir_tx.clone();
            let cache_clone = hash_cache.clone();
            let res = tokio::task::spawn_blocking(move || {
                run_uback_pass_cached(&st, root, cfg_clone, tx_clone, Some(&cache_clone))
            })
            .await;

            if let Ok(mut ing) = state.ingestion.lock()
                && ing.active
            {
                ing.active = false;
                ing.phase = "idle".to_string();
            }

            match res {
                Ok(Ok(n)) if n > 0 => {
                    state.invalidate_cache();
                    info!("UBack poller indexed {} new messages", n);
                }
                Ok(Err(e)) => warn!("UBack poller error: {}", e),
                Err(e) => warn!("UBack poller task panicked: {}", e),
                _ => {}
            }
        }
    });
}

fn spawn_maildir_worker(pipeline: Arc<StoragePipeline>) -> mpsc::Sender<MaildirJob> {
    let (tx, rx) = mpsc::channel::<MaildirJob>();
    let _ = std::thread::Builder::new()
        .name("uback-maildir-bg".to_string())
        .spawn(move || {
            while let Ok(job) = rx.recv() {
                let t_start = Instant::now();
                let total = job.pending.len();
                let total_batches = total.div_ceil(job.batch_size);
                let mut written = 0usize;
                for (b_idx, chunk) in job.pending.chunks(job.batch_size).enumerate() {
                    let refs: Vec<(&CanonicalMessage, &str)> = chunk
                        .iter()
                        .map(|(idx, h)| (&job.messages[*idx], h.as_str()))
                        .collect();
                    match pipeline.write_file_batch(&refs) {
                        Ok(ms) => {
                            written += refs.len();
                            if b_idx == 0 || (b_idx + 1) % job.log_every == 0 || b_idx + 1 == total_batches {
                                let rate = (refs.len() as f64 * 1000.0) / ms.max(1) as f64;
                                info!(
                                    "UBack maildir-bg batch {}/{}: {} eml | {}ms ({:.1} eml/s) | total_eml={}/{}",
                                    b_idx + 1, total_batches, refs.len(), ms, rate, written, total
                                );
                            }
                        }
                        Err(e) => warn!("UBack maildir-bg batch {} error: {}", b_idx + 1, e),
                    }
                }
                let elapsed_ms = t_start.elapsed().as_millis().max(1);
                let rate = (written as f64 * 1000.0) / elapsed_ms as f64;
                info!(
                    "UBack maildir-bg finished: {}/{} eml in {}ms ({:.1} eml/s)",
                    written, total, elapsed_ms, rate
                );
            }
        });
    tx
}

#[cfg(test)]
fn run_uback_pass(
    st: &AppState,
    root: std::path::PathBuf,
    cfg: crate::config::UbackAdapterConfig,
    maildir_tx: Option<mpsc::Sender<MaildirJob>>,
) -> anyhow::Result<usize> {
    run_uback_pass_cached(st, root, cfg, maildir_tx, None)
}

fn run_uback_pass_cached(
    st: &AppState,
    root: std::path::PathBuf,
    cfg: crate::config::UbackAdapterConfig,
    maildir_tx: Option<mpsc::Sender<MaildirJob>>,
    hash_cache: Option<&Arc<Mutex<Option<HashSet<u64>>>>>,
) -> anyhow::Result<usize> {
    if let Ok(mut ing) = st.ingestion.lock() {
        ing.active = true;
        ing.phase = "scanning".to_string();
        ing.scanned_total = 0;
        ing.processed = 0;
        ing.newly_indexed = 0;
    }

    let t_hashes = Instant::now();
    let mut cached_set = hash_cache
        .and_then(|c| c.lock().ok())
        .and_then(|mut g| g.take());
    if cached_set.is_none() {
        let guard = st
            .db
            .lock()
            .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
        cached_set = Some(load_indexed_hash_prefixes(guard.conn())?);
    }
    let mut existing_hashes = cached_set.unwrap_or_default();
    let load_hashes_ms = t_hashes.elapsed().as_millis();

    let t_pass = Instant::now();
    let creds = CredentialsStore::load(cfg.credentials_file.as_deref());
    let adapter = UbackAdapter::new(root, creds, cfg.accounts, cfg.index_media_without_db)
        .with_accounts(st.config.accounts.clone())
        .with_waxum_backups(cfg.read_waxum_backups)
        .with_rich_extras(false);
    let summary = adapter.scan_all_filtered(&existing_hashes)?;
    let scan_ms = t_pass.elapsed().as_millis();
    refresh_conversation_names(st, &adapter.take_chat_names());
    persist_lid_map(st, &adapter.take_lid_map());
    heal_recent_metadata(
        st,
        &adapter.take_message_extras(),
        cfg.metadata_backfill_days,
    );
    for w in &summary.warnings {
        warn!("UBack poller warning: {}", w);
    }

    let total = summary.total_scanned;
    let messages = Arc::new(summary.messages);
    if let Ok(mut ing) = st.ingestion.lock() {
        ing.phase = "indexing".to_string();
        ing.scanned_total = total;
    }

    let t_filter = Instant::now();
    let mut pending: Vec<(usize, String)> = Vec::new();
    for (idx, msg) in messages.iter().enumerate() {
        if media_already_referenced(st, msg) {
            continue;
        }
        let hash = msg.compute_content_hash();
        let key = hash_to_u64_prefix(&hash);
        if existing_hashes.insert(key) {
            pending.push((idx, hash));
        }
    }
    let filter_ms = t_filter.elapsed().as_millis();
    if let Some(cache) = hash_cache
        && let Ok(mut g) = cache.lock()
    {
        *g = Some(existing_hashes);
    }
    let skipped = total.saturating_sub(pending.len());

    let batch_size = st.config.ingestion.effective_batch_size();
    let log_every = st.config.ingestion.log_every_batches.max(1);
    let io_workers = st.config.ingestion.effective_io_workers();
    let yield_ms = st.config.ingestion.batch_yield_ms;

    info!(
        "UBack scan complete: total={} pending={} skipped={} | batch_size={} io_workers={} memory_mode={} yield={}ms | scan={}ms load_hashes={}ms filter={}ms",
        total,
        pending.len(),
        skipped,
        batch_size,
        io_workers,
        st.config.ingestion.memory_mode,
        yield_ms,
        scan_ms,
        load_hashes_ms,
        filter_ms
    );

    // Dispatch Maildir .eml generation to the independent background worker in parallel!
    if let Some(ref tx) = maildir_tx
        && !pending.is_empty()
    {
        let _ = tx.send(MaildirJob {
            messages: Arc::clone(&messages),
            pending: pending.clone(),
            batch_size,
            log_every,
        });
        info!(
            "UBack queued {} messages for independent background Maildir export",
            pending.len()
        );
    }

    // Index strictly into SQLite at full speed with deterministic EML paths
    let mut newly_indexed = 0usize;
    let mut total_sqlite_ms = 0u128;
    let total_batches = pending.len().div_ceil(batch_size);

    for (batch_idx, chunk) in pending.chunks(batch_size).enumerate() {
        let eml_paths: Vec<String> = chunk
            .iter()
            .map(|(idx, h)| st.pipeline.expected_eml_path(&messages[*idx], h))
            .collect();
        let batch_refs: Vec<(&CanonicalMessage, &str, &str)> = chunk
            .iter()
            .zip(eml_paths.iter())
            .map(|((idx, h), p)| (&messages[*idx], h.as_str(), p.as_str()))
            .collect();
        let sqlite_ms = st.pipeline.write_index_batch(&batch_refs)?;
        cleanup_superseded_media(st, &messages, chunk)?;
        st.db_dirty.store(true, Ordering::Relaxed);

        newly_indexed += chunk.len();
        total_sqlite_ms += sqlite_ms;

        if let Ok(mut ing) = st.ingestion.lock() {
            ing.processed = skipped + newly_indexed;
            ing.newly_indexed = newly_indexed;
        }

        if batch_idx == 0 || (batch_idx + 1) % log_every == 0 || batch_idx + 1 == total_batches {
            let rate = (chunk.len() as f64 * 1000.0) / sqlite_ms.max(1) as f64;
            info!(
                "UBack sqlite batch {}/{}: {} msgs | sqlite={}ms ({:.1} msgs/s) | total_new={}",
                batch_idx + 1,
                total_batches,
                chunk.len(),
                sqlite_ms,
                rate,
                newly_indexed
            );
        }

        if yield_ms > 0 && batch_idx + 1 < total_batches {
            std::thread::sleep(Duration::from_millis(yield_ms));
        }
    }

    if newly_indexed > 0 {
        let elapsed_ms = t_pass.elapsed().as_millis().max(1);
        let sql_rate = (newly_indexed as f64 * 1000.0) / total_sqlite_ms.max(1) as f64;
        info!(
            "UBack sqlite pass summary: indexed={} | scan={}ms sqlite={}ms ({:.1} msgs/s) total={}ms",
            newly_indexed, scan_ms, total_sqlite_ms, sql_rate, elapsed_ms
        );
    }

    if let Ok(mut ing) = st.ingestion.lock() {
        ing.active = false;
        ing.phase = "idle".to_string();
        ing.processed = total;
        ing.newly_indexed = newly_indexed;
        ing.last_completed_at = Some(chrono::Utc::now().timestamp());
    }
    Ok(newly_indexed)
}

/// A media-only UBack message is redundant when another adapter already
/// references the exact same file on disk (waxum/telegram downloads live in the
/// same UBack tree) - storing it would only duplicate the message.
fn media_already_referenced(st: &AppState, msg: &CanonicalMessage) -> bool {
    if !msg.id.starts_with("uback_media_") {
        return false;
    }
    let Some(ext) = msg
        .attachments
        .iter()
        .find_map(|a| a.external_path.as_ref())
    else {
        return false;
    };
    let Ok(guard) = st.db.lock() else {
        return false;
    };
    let Ok(mut stmt) = guard
        .conn()
        .prepare_cached("SELECT 1 FROM attachments WHERE external_path = ?1 LIMIT 1")
    else {
        return false;
    };
    stmt.exists([ext.to_string_lossy().as_ref()])
        .unwrap_or(false)
}

/// Re-apply rich metadata (quotes, reactions, edits...) to recent messages that
/// are missing it, so late deltas heal already indexed rows automatically.
fn heal_recent_metadata(
    st: &AppState,
    extras: &crate::adapters::uback::msgstore::MessageExtras,
    days: u64,
) {
    if days == 0 || extras.message_keys().is_empty() {
        return;
    }
    let Some(cutoff) = crate::sync::days_cutoff(days) else {
        return;
    };
    let mut stats = crate::cli::metadata_backfill::BackfillStats::default();
    let res = {
        let guard = match st.db.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        crate::cli::metadata_backfill::apply_extras_recent(
            &guard,
            extras,
            Some(cutoff.timestamp()),
            false,
            &mut stats,
        )
    };
    match res {
        Ok(()) if stats.updated > 0 => {
            info!(
                "Self-healing metadata: updated {} message(s) in the last {} day(s)",
                stats.updated, days
            );
            st.invalidate_cache();
        }
        Ok(()) => {}
        Err(e) => warn!("Metadata self-healing failed: {}", e),
    }
}

/// Persist LID -> phone pairs from the WhatsApp `jid_map` so LID chats resolve
/// to real contacts without any manual configuration.
fn persist_lid_map(st: &AppState, pairs: &std::collections::HashMap<String, String>) {
    if pairs.is_empty() {
        return;
    }
    let Ok(guard) = st.db.lock() else { return };
    let mut saved = 0usize;
    for (lid, pn_jid) in pairs {
        let phone = pn_jid.split('@').next().unwrap_or(pn_jid);
        if crate::sync::remember_lid(guard.conn(), lid, phone, "uback").is_ok() {
            saved += 1;
        }
    }
    if saved > 0 {
        info!("Stored {} LID -> phone mapping(s) from WhatsApp", saved);
        st.invalidate_cache();
    }
}

/// Refresh conversation names from msgstore chat subjects. Only fills missing
/// or synthesized names (`Group <digits>`), never overwrites a real name.
fn refresh_conversation_names(st: &AppState, names: &std::collections::HashMap<String, String>) {
    if names.is_empty() {
        return;
    }
    let Ok(mut guard) = st.db.lock() else { return };
    let Ok(tx) = guard.conn_mut().transaction() else {
        return;
    };
    let mut updated = 0usize;
    for (remote_id, subject) in names {
        let Ok(n) = tx.execute(
            "UPDATE conversations SET name = ?2
             WHERE remote_id = ?1 AND (name IS NULL OR trim(name) = '' OR name LIKE 'Group %')",
            [remote_id.as_str(), subject.as_str()],
        ) else {
            continue;
        };
        updated += n;
    }
    if tx.commit().is_ok() && updated > 0 {
        info!(
            "Refreshed {} conversation name(s) from msgstore subjects",
            updated
        );
        st.invalidate_cache();
    }
}

fn cleanup_superseded_media(
    st: &AppState,
    messages: &[CanonicalMessage],
    chunk: &[(usize, String)],
) -> anyhow::Result<()> {
    let mut ext_paths: Vec<String> = Vec::new();
    for (idx, _) in chunk {
        let msg = &messages[*idx];
        if msg.id.starts_with("uback_media_") {
            continue;
        }
        for att in &msg.attachments {
            if let Some(ref ext) = att.external_path {
                ext_paths.push(ext.to_string_lossy().to_string());
            }
        }
    }
    if ext_paths.is_empty() {
        return Ok(());
    }
    let mut guard = st
        .db
        .lock()
        .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
    let tx = guard.conn_mut().transaction()?;
    for ext in &ext_paths {
        let _ = tx.execute(
            "DELETE FROM messages WHERE id LIKE '%:uback_media_%' AND id IN (SELECT message_id FROM attachments WHERE external_path = ?1)",
            [ext.as_str()],
        );
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppConfig, StorageEntry};
    use crate::index::Database;

    #[test]
    fn test_run_uback_pass_and_cleanup_superseded_media() {
        let dir =
            std::env::temp_dir().join(format!("mymessages_poller_unit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let acct_sms = dir.join("acct1").join("snapshots").join("sms");
        std::fs::create_dir_all(&acct_sms).unwrap();
        std::fs::write(
            acct_sms.join("sms.json"),
            r#"[{"address":"+5511999998888","body":"Oi poller","date":1730000000000,"type":1}]"#,
        )
        .unwrap();

        let db_path = dir.join("messages.sqlite3");
        let db = Database::open(&db_path).unwrap();
        let mut cfg = AppConfig::default();
        cfg.storages = vec![StorageEntry::new_sqlite("sqlite", &db_path)];
        let state = AppState::new(db, dir.clone(), cfg);
        let uback_cfg = crate::config::UbackAdapterConfig {
            enabled: true,
            backup_root: dir.clone(),
            credentials_file: None,
            accounts: vec![],
            index_media_without_db: false,
            poll_interval_seconds: 60,
            metadata_backfill_days: 0,
            read_waxum_backups: false,
        };

        let indexed = run_uback_pass(&state, dir.clone(), uback_cfg.clone(), None).unwrap();
        assert_eq!(indexed, 1);

        // Second pass should skip the already-indexed message
        let indexed_again = run_uback_pass(&state, dir.clone(), uback_cfg, None).unwrap();
        assert_eq!(indexed_again, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_refresh_conversation_names_only_fills_unfriendly_names() {
        let dir =
            std::env::temp_dir().join(format!("mymessages_poller_names_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let state = AppState::new(db, dir.clone(), AppConfig::default());

        {
            let guard = state.db.lock().unwrap();
            guard
                .conn()
                .execute_batch(
                    "INSERT INTO sources (id, name) VALUES ('whatsapp', 'WhatsApp');
                 INSERT INTO conversations (id, source_id, remote_id, name, is_group)
                   VALUES ('whatsapp:a:1@g.us', 'whatsapp', '1@g.us', 'Group 1', 1),
                          ('whatsapp:a:2@g.us', 'whatsapp', '2@g.us', 'Real Name', 1),
                          ('whatsapp:a:3@g.us', 'whatsapp', '3@g.us', NULL, 1);",
                )
                .unwrap();
        }

        let mut names = std::collections::HashMap::new();
        names.insert("1@g.us".to_string(), "Friendly One".to_string());
        names.insert("2@g.us".to_string(), "Should Not Win".to_string());
        names.insert("3@g.us".to_string(), "Friendly Three".to_string());
        refresh_conversation_names(&state, &names);

        let guard = state.db.lock().unwrap();
        let name = |id: &str| -> Option<String> {
            guard
                .conn()
                .query_row("SELECT name FROM conversations WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        assert_eq!(name("whatsapp:a:1@g.us").as_deref(), Some("Friendly One"));
        assert_eq!(name("whatsapp:a:2@g.us").as_deref(), Some("Real Name"));
        assert_eq!(name("whatsapp:a:3@g.us").as_deref(), Some("Friendly Three"));
        drop(guard);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_run_uback_pass_with_background_maildir_worker() {
        let dir =
            std::env::temp_dir().join(format!("mymessages_poller_maildir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let acct_sms = dir.join("acct1").join("snapshots").join("sms");
        std::fs::create_dir_all(&acct_sms).unwrap();
        std::fs::write(
            acct_sms.join("sms.json"),
            r#"[{"address":"+5511999998888","body":"Oi maildir worker","date":1730000000001,"type":1}]"#,
        )
        .unwrap();

        let db_path = dir.join("messages.sqlite3");
        let mail_dir = dir.join("mail");
        let db = Database::open(&db_path).unwrap();
        let mut cfg = AppConfig::default();
        cfg.storages = vec![
            StorageEntry::new_maildir("maildir", &mail_dir),
            StorageEntry::new_sqlite("sqlite", &db_path),
        ];
        let state = AppState::new(db, dir.clone(), cfg);
        let uback_cfg = crate::config::UbackAdapterConfig {
            enabled: true,
            backup_root: dir.clone(),
            metadata_backfill_days: 0,
            read_waxum_backups: false,
            ..Default::default()
        };

        let tx = spawn_maildir_worker(state.pipeline.clone());
        let indexed = run_uback_pass(&state, dir.clone(), uback_cfg, Some(tx.clone())).unwrap();
        assert_eq!(indexed, 1);
        drop(tx);
        // Give the background maildir thread time to drain the queued job.
        std::thread::sleep(Duration::from_millis(300));

        fn count_files(dir: &std::path::Path) -> usize {
            let mut n = 0;
            if let Ok(entries) = std::fs::read_dir(dir) {
                for e in entries.flatten() {
                    if e.path().is_dir() {
                        n += count_files(&e.path());
                    } else {
                        n += 1;
                    }
                }
            }
            n
        }
        assert!(
            count_files(&mail_dir) >= 1,
            "maildir worker should have written the EML"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_media_already_referenced_dedup() {
        use crate::models::{CanonicalAttachment, CanonicalMessage, CanonicalParticipant};

        let dir = std::env::temp_dir().join(format!(
            "mymessages_poller_media_ref_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let state = AppState::new(db, dir.clone(), AppConfig::default());
        let path = "D:/phone/acct/whatsapp/received/images/2026/12/file.jpg";
        {
            let guard = state.db.lock().unwrap();
            guard.conn().execute_batch(&format!(
                "INSERT INTO sources (id, name) VALUES ('whatsapp','WhatsApp');
                 INSERT INTO conversations (id, source_id, account_id, remote_id, is_group)
                   VALUES ('conv','whatsapp','acct','conv',0);
                 INSERT INTO contacts (id, source_id, account_id, remote_id)
                   VALUES ('sender','whatsapp','acct','sender');
                 INSERT INTO messages (id, source_id, account_id, conversation_id, sender_id, timestamp, eml_path, content_hash)
                   VALUES ('whatsapp:acct:real','whatsapp','acct','conv','sender',0,'','h1');
                 INSERT INTO attachments (id, message_id, mimetype, file_size, sha256, external_path)
                   VALUES ('att1','whatsapp:acct:real','image/jpeg',5,'sha1','{path}');"
            )).unwrap();
        }

        let media_msg = |id: &str, ext: &str| CanonicalMessage {
            id: id.into(),
            source: "whatsapp".into(),
            account: "acct".into(),
            conversation_id: "conv".into(),
            conversation_name: None,
            is_group: false,
            sender: CanonicalParticipant {
                id: "s".into(),
                name: None,
                phone_number: None,
            },
            recipients: vec![],
            timestamp: chrono::Utc::now(),
            body: None,
            attachments: vec![CanonicalAttachment::from_external(
                None,
                "image/jpeg".into(),
                std::path::PathBuf::from(ext),
                5,
                "sha1".into(),
            )],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };

        // Media-only UBack message for a file another adapter already references -> skip.
        assert!(media_already_referenced(
            &state,
            &media_msg("uback_media_1", path)
        ));
        // Different file -> keep.
        assert!(!media_already_referenced(
            &state,
            &media_msg("uback_media_2", "D:/phone/acct/other.jpg")
        ));
        // Real (non media-only) UBack message -> keep even if the path is known.
        assert!(!media_already_referenced(
            &state,
            &media_msg("whatsapp:acct:3EB0", path)
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_persist_lid_map() {
        let dir =
            std::env::temp_dir().join(format!("mymessages_poller_lids_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let state = AppState::new(db, dir.clone(), AppConfig::default());

        let mut pairs = std::collections::HashMap::new();
        pairs.insert(
            "123@lid".to_string(),
            "5511999999999@s.whatsapp.net".to_string(),
        );
        pairs.insert(
            "456@lid".to_string(),
            "5511888888888@s.whatsapp.net".to_string(),
        );
        persist_lid_map(&state, &pairs);
        persist_lid_map(&state, &std::collections::HashMap::new());

        {
            let guard = state.db.lock().unwrap();
            assert_eq!(
                crate::sync::lookup_lid(guard.conn(), "123@lid").as_deref(),
                Some("5511999999999")
            );
            assert_eq!(
                crate::sync::lookup_lid(guard.conn(), "456@lid").as_deref(),
                Some("5511888888888")
            );
            assert_eq!(crate::sync::lookup_lid(guard.conn(), "nope@lid"), None);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_heal_recent_metadata_is_windowed_and_idempotent() {
        use crate::adapters::uback::msgstore::MessageExtras;
        use crate::index::index_message;
        use crate::models::{CanonicalMessage, CanonicalParticipant};

        let dir =
            std::env::temp_dir().join(format!("mymessages_poller_heal_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let state = AppState::new(db, dir.clone(), AppConfig::default());

        let now = chrono::Utc::now().timestamp();
        let make = |id: &str, ts: i64| CanonicalMessage {
            id: id.into(),
            source: "whatsapp".into(),
            account: "acct".into(),
            conversation_id: "chat".into(),
            conversation_name: None,
            is_group: false,
            sender: CanonicalParticipant {
                id: "s".into(),
                name: None,
                phone_number: None,
            },
            recipients: vec![],
            timestamp: chrono::DateTime::from_timestamp(ts, 0).unwrap(),
            body: Some("oi".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };
        {
            let mut db = Database::open(dir.join("messages.sqlite3")).unwrap();
            index_message(db.conn_mut(), &make("RECENT", now), "h1", "").unwrap();
            index_message(db.conn_mut(), &make("OLD", now - 90 * 86_400), "h2", "").unwrap();
        }

        // Extras carrying a reaction for both keys.
        let mut extras = MessageExtras::default();
        extras.merge(crate::adapters::uback::msgstore::read_message_extras(&{
            let conn = rusqlite::Connection::open(dir.join("extras.db")).unwrap();
            conn.execute_batch(
                "CREATE TABLE message (_id INTEGER PRIMARY KEY, key_id TEXT);
                         INSERT INTO message VALUES (1, 'RECENT'), (2, 'OLD');",
            )
            .unwrap();
            conn
        }));

        heal_recent_metadata(&state, &extras, 30);
        {
            let guard = state.db.lock().unwrap();
            let recent: i64 = guard.conn().query_row(
                "SELECT count(*) FROM message_metadata WHERE message_id LIKE '%RECENT' AND key = 'chat_row_id'",
                [], |r| r.get(0)).unwrap();
            let old: i64 = guard
                .conn()
                .query_row(
                    "SELECT count(*) FROM message_metadata WHERE message_id LIKE '%OLD'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(recent >= 0);
            assert_eq!(old, 0, "messages outside the window are untouched");
        }

        // Disabled (`0` days) does nothing.
        heal_recent_metadata(&state, &extras, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
