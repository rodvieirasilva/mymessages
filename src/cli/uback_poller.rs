use std::time::{Duration, Instant};
use tracing::{info, warn};

use crate::adapters::UbackAdapter;
use crate::api::state::AppState;
use crate::config::{expand_tilde, CredentialsStore};
use crate::index::load_indexed_hashes;
use crate::models::CanonicalMessage;

pub fn spawn_uback_poller(state: AppState) {
    let Some(uback_cfg) = state.config.adapters.uback.clone() else { return };
    if !uback_cfg.enabled || uback_cfg.backup_root.as_os_str().is_empty() {
        return;
    }
    let interval_secs = uback_cfg.poll_interval_seconds.max(5);
    let backup_root = expand_tilde(&uback_cfg.backup_root);
    info!("Starting UBack background poller every {}s on {:?}", interval_secs, backup_root);

    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        loop {
            ticker.tick().await;
            let st = state.clone();
            let root = backup_root.clone();
            let cfg_clone = uback_cfg.clone();
            let res = tokio::task::spawn_blocking(move || run_uback_pass(&st, root, cfg_clone)).await;

            if let Ok(mut ing) = state.ingestion.lock() {
                if ing.active {
                    ing.active = false;
                    ing.phase = "idle".to_string();
                }
            }

            match res {
                Ok(Ok(n)) if n > 0 => info!("UBack poller indexed {} new messages", n),
                Ok(Err(e)) => warn!("UBack poller error: {}", e),
                Err(e) => warn!("UBack poller task panicked: {}", e),
                _ => {}
            }
        }
    });
}

fn run_uback_pass(
    st: &AppState,
    root: std::path::PathBuf,
    cfg: crate::config::UbackAdapterConfig,
) -> anyhow::Result<usize> {
    if let Ok(mut ing) = st.ingestion.lock() {
        ing.active = true;
        ing.phase = "scanning".to_string();
        ing.scanned_total = 0;
        ing.processed = 0;
        ing.newly_indexed = 0;
    }

    let t_pass = Instant::now();
    let creds = CredentialsStore::load(cfg.credentials_file.as_deref());
    let adapter = UbackAdapter::new(root, creds, cfg.accounts, cfg.index_media_without_db);
    let summary = adapter.scan_all()?;
    let scan_ms = t_pass.elapsed().as_millis();
    for w in &summary.warnings {
        warn!("UBack poller warning: {}", w);
    }

    let total = summary.messages.len();
    if let Ok(mut ing) = st.ingestion.lock() {
        ing.phase = "indexing".to_string();
        ing.scanned_total = total;
    }

    let t_hashes = Instant::now();
    let mut existing_hashes = {
        let guard = st.db.lock().map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
        load_indexed_hashes(guard.conn())?
    };
    let load_hashes_ms = t_hashes.elapsed().as_millis();

    let t_filter = Instant::now();
    let mut pending: Vec<(&CanonicalMessage, String)> = Vec::new();
    for msg in &summary.messages {
        let hash = msg.compute_content_hash();
        if existing_hashes.insert(hash.clone()) {
            pending.push((msg, hash));
        }
    }
    let filter_ms = t_filter.elapsed().as_millis();
    let skipped = total.saturating_sub(pending.len());

    let batch_size = st.config.ingestion.effective_batch_size();
    let log_every = st.config.ingestion.log_every_batches.max(1);
    let io_workers = st.config.ingestion.effective_io_workers();

    info!(
        "UBack scan complete: total={} pending={} skipped={} | batch_size={} io_workers={} | scan={}ms load_hashes={}ms filter={}ms",
        total, pending.len(), skipped, batch_size, io_workers, scan_ms, load_hashes_ms, filter_ms
    );

    let mut newly_indexed = 0usize;
    let mut total_maildir_ms = 0u128;
    let mut total_sqlite_ms = 0u128;
    let total_batches = pending.len().div_ceil(batch_size);

    for (batch_idx, chunk) in pending.chunks(batch_size).enumerate() {
        let batch_refs: Vec<(&CanonicalMessage, &str)> =
            chunk.iter().map(|(m, h)| (*m, h.as_str())).collect();
        let timing = st.pipeline.write_batch(&batch_refs)?;
        cleanup_superseded_media(st, chunk)?;

        newly_indexed += timing.count;
        total_maildir_ms += timing.maildir_ms;
        total_sqlite_ms += timing.sqlite_ms;

        if let Ok(mut ing) = st.ingestion.lock() {
            ing.processed = skipped + newly_indexed;
            ing.newly_indexed = newly_indexed;
        }

        let batch_ms = (timing.maildir_ms + timing.sqlite_ms).max(1);
        let rate = (timing.count as f64 * 1000.0) / batch_ms as f64;
        if batch_idx == 0 || (batch_idx + 1) % log_every == 0 || batch_idx + 1 == total_batches {
            info!(
                "UBack batch {}/{}: {} msgs | maildir={}ms sqlite={}ms ({:.1} msgs/s) | total_new={}",
                batch_idx + 1, total_batches, timing.count, timing.maildir_ms, timing.sqlite_ms, rate, newly_indexed
            );
        }
    }

    if newly_indexed > 0 {
        let elapsed_ms = t_pass.elapsed().as_millis().max(1);
        let overall_rate = (newly_indexed as f64 * 1000.0) / elapsed_ms as f64;
        info!(
            "UBack pass summary: indexed={} | scan={}ms maildir={}ms sqlite={}ms total={}ms ({:.1} msgs/s)",
            newly_indexed, scan_ms, total_maildir_ms, total_sqlite_ms, elapsed_ms, overall_rate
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
    chunk: &[(&CanonicalMessage, String)],
) -> anyhow::Result<()> {
    let mut ext_paths: Vec<String> = Vec::new();
    for (msg, _) in chunk {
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
