use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{info, warn};

use crate::adapters::UbackAdapter;
use crate::api::state::AppState;
use crate::config::{expand_tilde, CredentialsStore};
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
    let Some(uback_cfg) = state.config.adapters.uback.clone() else { return };
    if !uback_cfg.enabled || uback_cfg.backup_root.as_os_str().is_empty() {
        return;
    }
    let interval_secs = uback_cfg.poll_interval_seconds.max(5);
    let backup_root = expand_tilde(&uback_cfg.backup_root);
    info!("Starting UBack background poller every {}s on {:?}", interval_secs, backup_root);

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

            if let Ok(mut ing) = state.ingestion.lock() {
                if ing.active {
                    ing.active = false;
                    ing.phase = "idle".to_string();
                }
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
        let guard = st.db.lock().map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
        cached_set = Some(load_indexed_hash_prefixes(guard.conn())?);
    }
    let mut existing_hashes = cached_set.unwrap_or_default();
    let load_hashes_ms = t_hashes.elapsed().as_millis();

    let t_pass = Instant::now();
    let creds = CredentialsStore::load(cfg.credentials_file.as_deref());
    let adapter = UbackAdapter::new(root, creds, cfg.accounts, cfg.index_media_without_db);
    let summary = adapter.scan_all_filtered(&existing_hashes)?;
    let scan_ms = t_pass.elapsed().as_millis();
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
        let hash = msg.compute_content_hash();
        let key = hash_to_u64_prefix(&hash);
        if existing_hashes.insert(key) {
            pending.push((idx, hash));
        }
    }
    let filter_ms = t_filter.elapsed().as_millis();
    if let Some(cache) = hash_cache {
        if let Ok(mut g) = cache.lock() {
            *g = Some(existing_hashes);
        }
    }
    let skipped = total.saturating_sub(pending.len());

    let batch_size = st.config.ingestion.effective_batch_size();
    let log_every = st.config.ingestion.log_every_batches.max(1);
    let io_workers = st.config.ingestion.effective_io_workers();
    let yield_ms = st.config.ingestion.batch_yield_ms;

    info!(
        "UBack scan complete: total={} pending={} skipped={} | batch_size={} io_workers={} memory_mode={} yield={}ms | scan={}ms load_hashes={}ms filter={}ms",
        total, pending.len(), skipped, batch_size, io_workers, st.config.ingestion.memory_mode, yield_ms, scan_ms, load_hashes_ms, filter_ms
    );

    // Dispatch Maildir .eml generation to the independent background worker in parallel!
    if let Some(ref tx) = maildir_tx {
        if !pending.is_empty() {
            let _ = tx.send(MaildirJob {
                messages: Arc::clone(&messages),
                pending: pending.clone(),
                batch_size,
                log_every,
            });
            info!("UBack queued {} messages for independent background Maildir export", pending.len());
        }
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
                batch_idx + 1, total_batches, chunk.len(), sqlite_ms, rate, newly_indexed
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
    let mut guard = st.db.lock().map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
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
        let dir = std::env::temp_dir().join(format!("mymessages_poller_unit_{}", std::process::id()));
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
        };

        let indexed = run_uback_pass(&state, dir.clone(), uback_cfg.clone(), None).unwrap();
        assert_eq!(indexed, 1);

        // Second pass should skip the already-indexed message
        let indexed_again = run_uback_pass(&state, dir.clone(), uback_cfg, None).unwrap();
        assert_eq!(indexed_again, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
