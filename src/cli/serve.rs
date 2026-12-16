use anyhow::{Context, Result};
use axum::response::IntoResponse;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tracing::{error, info, warn};

use crate::api::create_router;
use crate::api::state::AppState;
use crate::cli::uback_poller::spawn_uback_poller;
use crate::cli::watchdog::spawn_watchdog;
use crate::config::{AppConfig, expand_tilde};
use crate::index::{Database, get_vault_stats};

pub async fn run_serve_command(
    config: Option<PathBuf>,
    port: Option<u16>,
    host: Option<String>,
    data_dir: Option<PathBuf>,
    readonly: bool,
) -> Result<()> {
    run_serve_command_with_shutdown(config, port, host, data_dir, readonly, shutdown_signal()).await
}

/// Same as [`run_serve_command`] but with an injectable shutdown future (tests,
/// embedders). Resolves after the HTTP server stops and storage is flushed.
pub async fn run_serve_command_with_shutdown<F>(
    config: Option<PathBuf>,
    port: Option<u16>,
    host: Option<String>,
    data_dir: Option<PathBuf>,
    readonly: bool,
    shutdown: F,
) -> Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let t_start = std::time::Instant::now();
    info!(
        "serve: starting up (config={:?}, port={:?}, host={:?}, readonly={})",
        config, port, host, readonly
    );
    let t_cfg = std::time::Instant::now();
    let mut cfg = AppConfig::load_or_default(config.as_deref());
    info!(
        "serve: configuration loaded in {}ms (host={}, port={}, static_dir={:?})",
        t_cfg.elapsed().as_millis(),
        cfg.server.host,
        cfg.server.port,
        cfg.server.static_dir
    );
    if let Some(h) = host {
        cfg.server.host = h;
    }
    if let Some(p) = port {
        cfg.server.port = p;
    }
    if readonly {
        cfg.server.readonly = true;
    }
    if let Some(tmp) = std::env::var_os("MYMESSAGES_TMP_DIR")
        .map(PathBuf::from)
        .or_else(|| cfg.server.tmp_dir.clone())
    {
        let expanded = expand_tilde(&tmp);
        fs::create_dir_all(&expanded)
            .with_context(|| format!("Failed to create tmp_dir {:?}", expanded))?;
        unsafe {
            std::env::set_var("TMPDIR", &expanded);
        }
        info!("Using TMPDIR: {:?}", expanded);
    }
    let base_data_dir = data_dir.unwrap_or_else(|| {
        std::env::var("MYMESSAGES_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("./data"))
    });

    fs::create_dir_all(&base_data_dir)
        .with_context(|| format!("Failed to create data dir {:?}", base_data_dir))?;
    info!("serve: data dir ready at {:?}", base_data_dir);

    let db_path = cfg
        .get_storage_path("sqlite")
        .unwrap_or_else(|| base_data_dir.join("messages.sqlite3"));
    let memory_mode = cfg.ingestion.memory_mode;
    let static_opt = cfg.server.static_dir.clone().filter(|p| p.exists());
    let addr = format!("{}:{}", cfg.server.host, cfg.server.port);

    info!("serve: binding HTTP listener on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    info!(
        "HTTP listener bound on http://{} (startup={}ms) — loading database {:?} (memory_mode={})...",
        addr,
        t_start.elapsed().as_millis(),
        db_path,
        memory_mode
    );

    let ready_app: std::sync::Arc<tokio::sync::RwLock<Option<axum::Router>>> =
        std::sync::Arc::new(tokio::sync::RwLock::new(None));
    let ready_app_bg = ready_app.clone();
    let shutdown_state_slot: std::sync::Arc<std::sync::Mutex<Option<AppState>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    let shutdown_state_bg = shutdown_state_slot.clone();

    let static_boot = static_opt.clone();
    tokio::spawn(async move {
        let t_db = std::time::Instant::now();
        let db_path_c = db_path.clone();
        let cfg_c = cfg.clone();
        info!("serve: opening database {:?} in background task", db_path_c);
        let db_res = tokio::task::spawn_blocking(move || {
            let db = open_or_recover_db(
                &db_path_c,
                memory_mode,
                cfg_c.ingestion.check_integrity_on_startup,
            )?;
            info!(
                "serve: database opened in {}ms; applying SQLite tuning",
                t_db.elapsed().as_millis()
            );
            db.apply_tuning(&cfg_c.ingestion)?;
            info!("serve: SQLite tuning applied; syncing account aliases/groups");
            if !cfg_c.server.readonly {
                if !cfg_c.accounts.aliases.is_empty()
                    && let Err(e) =
                        crate::index::sync_account_aliases(db.conn(), &cfg_c.accounts.aliases)
                {
                    warn!("Failed to sync account aliases: {}", e);
                }
                if !cfg_c.accounts.groups.is_empty()
                    && let Err(e) =
                        crate::index::sync_account_groups(db.conn(), &cfg_c.accounts.groups)
                {
                    warn!("Failed to sync account groups: {}", e);
                }
            }
            info!("serve: building application state");
            let state = AppState::new(db, base_data_dir, cfg_c);
            Ok::<AppState, anyhow::Error>(state)
        })
        .await;

        match db_res {
            Ok(Ok(state)) => {
                let db_open_ms = t_db.elapsed().as_millis();
                if memory_mode {
                    info!(
                        "SQLite running in RAM memory_mode (syncing atomically to {:?} every {}s)",
                        db_path,
                        state.config.ingestion.disk_sync_interval_seconds.max(5)
                    );
                }
                if let Ok(mut slot) = shutdown_state_bg.lock() {
                    *slot = Some(state.clone());
                }

                // Publish the full HTTP router BEFORE spawning background pollers/backfills
                // so the Web UI leaves the SplashScreen immediately without contending on state.db.
                let full_router = create_router(state.clone(), static_opt);
                *ready_app_bg.write().await = Some(full_router);
                info!(
                    "Database ready in {}ms (total_startup={}ms) — serving full API on http://{}",
                    db_open_ms,
                    t_start.elapsed().as_millis(),
                    addr
                );

                spawn_watchdog(state.clone());
                if state.config.server.readonly {
                    info!(
                        "Server running in READ-ONLY mode: all ingestion pollers, webhooks, and background embeddings are disabled."
                    );
                } else {
                    spawn_uback_poller(state.clone());
                    crate::cli::history_poller::spawn_history_sync_pollers(state.clone());
                    crate::cli::history_poller::spawn_webhook_registration(state.clone());
                    crate::cli::maintenance::spawn_maintenance(state.clone());
                    if state.config.ingestion.memory_mode {
                        spawn_disk_sync_worker(state.clone());
                    }
                    if state.config.search.vector.enabled
                        && state.config.search.vector.index_in_background
                    {
                        spawn_embedding_backfill_worker(state.clone());
                    }
                }

                let warm_state = state.clone();
                tokio::task::spawn_blocking(move || {
                    let t_warm = std::time::Instant::now();
                    crate::api::stats::warm_dashboard_stats_cache(&warm_state);
                    info!(
                        "Pre-warmed Dashboard stats cache in {}ms",
                        t_warm.elapsed().as_millis()
                    );
                });

                if state.config.server.check_for_updates {
                    let upd_state = state.clone();
                    tokio::task::spawn_blocking(move || {
                        let repo = upd_state.config.server.update_repo.clone();
                        let timeout_secs = upd_state.config.server.update_check_timeout_seconds;
                        if let Ok(status) = crate::cli::update::check_for_update_with_timeout(
                            &repo,
                            None,
                            None,
                            timeout_secs,
                        ) {
                            if status.update_available {
                                info!(
                                    "Update available: v{} -> v{} ({})",
                                    status.current_version,
                                    status.latest_version.as_deref().unwrap_or("?"),
                                    status.release_url
                                );
                            }
                            if let Ok(mut guard) = upd_state.update_status.lock() {
                                *guard = status;
                            }
                        }
                    });
                }

                let t_stats_state = state.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let t_stats = std::time::Instant::now();
                    if let Ok(guard) = t_stats_state.db.lock() {
                        match get_vault_stats(guard.conn(), &t_stats_state.db_path) {
                            Ok(stats) => {
                                info!(
                                    "Vault DB: {} ({:.2} MB) — {} messages across {} chats (stats={}ms)",
                                    stats.db_path,
                                    stats.db_size_bytes as f64 / 1_048_576.0,
                                    stats.total_messages,
                                    stats.total_chats,
                                    t_stats.elapsed().as_millis()
                                );
                                for s in &stats.sources {
                                    info!("  Source '{}': {} messages, {} chats", s.source, s.message_count, s.chat_count);
                                }
                            }
                            Err(e) => warn!("Failed to read initial vault stats: {}", e),
                        }
                    }
                })
                .await;
            }
            Ok(Err(e)) => error!("Failed to open database: {}", e),
            Err(e) => error!("Database init task panicked: {}", e),
        }
    });

    let app = axum::Router::new().fallback(move |req: axum::extract::Request| {
        let ready_app = ready_app.clone();
        let static_boot = static_boot.clone();
        async move {
            if let Some(router) = ready_app.read().await.as_ref() {
                use tower::ServiceExt;
                return router.clone().oneshot(req).await.into_response();
            }
            let path = req.uri().path();
            let elapsed_ms = t_start.elapsed().as_millis() as u64;
            if path == "/health"
                || path == "/v1/health"
                || path == "/api/v1/health"
                || path == "/healthz"
                || path == "/readyz"
            {
                return (
                    axum::http::StatusCode::OK,
                    axum::Json(serde_json::json!({
                        "status": "loading",
                        "phase": "opening_database",
                        "elapsed_ms": elapsed_ms,
                        "message": "Database is loading..."
                    })),
                )
                    .into_response();
            }
            if path.starts_with("/v1/") || path.starts_with("/api/v1/") {
                return (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    axum::Json(serde_json::json!({
                        "status": "loading",
                        "phase": "opening_database",
                        "elapsed_ms": elapsed_ms,
                        "message": "Database is loading, please wait..."
                    })),
                )
                    .into_response();
            }
            if let Some(dir) = static_boot.filter(|d| d.exists()) {
                use tower::ServiceExt;
                let index_file = dir.join("index.html");
                let svc = tower_http::services::ServeDir::new(&dir)
                    .fallback(tower_http::services::ServeFile::new(index_file));
                svc.oneshot(req).await.into_response()
            } else {
                crate::api::static_assets::embedded_static_handler(req)
                    .await
                    .into_response()
            }
        }
    });

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await?;

    info!("Shutting down cleanly: persisting SQLite DB and cleaning temp files...");
    let shutdown_state_opt = shutdown_state_slot.lock().ok().and_then(|mut g| g.take());
    if let Some(shutdown_state) = shutdown_state_opt {
        if shutdown_state.config.ingestion.memory_mode {
            if shutdown_state.db_dirty.swap(false, Ordering::AcqRel)
                || !shutdown_state.db_path.exists()
            {
                match Database::sync_to_disk(&shutdown_state.db, &shutdown_state.db_path) {
                    Ok((snap_ms, copy_ms, bytes)) => info!(
                        "Final RAM -> disk sync complete: {:.2} MB (snapshot={}ms copy={}ms)",
                        bytes as f64 / 1_048_576.0,
                        snap_ms,
                        copy_ms
                    ),
                    Err(e) => warn!("Final RAM -> disk sync failed: {}", e),
                }
            }
        } else if let Ok(guard) = shutdown_state.db.lock() {
            let _ = guard
                .conn()
                .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA optimize;");
        }
    }
    cleanup_temp_files();
    info!("Shutdown complete.");
    Ok(())
}

/// Probes the database on an interval and exits when it stays locked, so a
/// supervisor restarts a hung process instead of leaving it "green".
fn spawn_watchdog(state: AppState) {
    let cfg = state.config.watchdog.clone();
    if !cfg.enabled {
        return;
    }
    let interval = Duration::from_secs(cfg.interval_seconds.max(5));
    let max_failures = cfg.max_failures.max(1);
    info!(
        "Watchdog enabled: probing the database every {}s, exiting after {} consecutive failures",
        interval.as_secs(),
        max_failures
    );
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        let mut failures: u32 = 0;
        loop {
            ticker.tick().await;
            let db = state.reader_db().clone();
            let ok = tokio::task::spawn_blocking(move || match db.try_lock() {
                Ok(guard) => guard
                    .conn()
                    .query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
                    .is_ok(),
                Err(_) => false,
            })
            .await
            .unwrap_or(false);
            if ok {
                if failures > 0 {
                    info!(
                        "Watchdog: database responsive again after {} failed checks",
                        failures
                    );
                }
                failures = 0;
                continue;
            }
            failures += 1;
            warn!(
                "Watchdog: database unresponsive ({}/{})",
                failures, max_failures
            );
            if failures >= max_failures {
                error!(
                    "Watchdog: database unresponsive for {} checks - exiting (code 70) so the supervisor can restart",
                    failures
                );
                std::process::exit(70);
            }
        }
    });
}

fn spawn_embedding_backfill_worker(state: AppState) {
    let vec_cfg = state.config.search.vector.clone();
    let Ok(Some(provider)) = crate::index::embeddings::create_embedding_provider(&vec_cfg) else {
        return;
    };
    info!(
        "Starting background vector embedding backfill (provider={}, model={}, batch_size={})",
        provider.provider_name(),
        provider.model_name(),
        vec_cfg.batch_size
    );
    let interval_secs = vec_cfg.backfill_interval_seconds.max(1);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        loop {
            ticker.tick().await;
            let db_arc = state.db.clone();
            let prov = provider.clone();
            let batch_size = vec_cfg.batch_size.max(1);
            let res = tokio::task::spawn_blocking(move || -> anyhow::Result<usize> {
                let rows = {
                    let guard = db_arc
                        .lock()
                        .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
                    crate::index::vector::fetch_unembedded_messages(
                        guard.conn(),
                        prov.model_name(),
                        batch_size,
                    )?
                };
                if rows.is_empty() {
                    return Ok(0);
                }
                let texts: Vec<&str> = rows.iter().map(|(_, b)| b.as_str()).collect();
                let vectors = prov.embed_batch(&texts)?;
                let mut guard = db_arc
                    .lock()
                    .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
                crate::index::vector::insert_embeddings_batch(
                    guard.conn_mut(),
                    prov.model_name(),
                    &rows,
                    &vectors,
                )
            })
            .await;
            if let Ok(Err(e)) = res {
                warn!("Vector embedding backfill error: {}", e);
            }
        }
    });
}

fn spawn_disk_sync_worker(state: AppState) {
    let interval_secs = state.config.ingestion.disk_sync_interval_seconds.max(5);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        ticker.tick().await; // skip immediate tick on startup
        loop {
            ticker.tick().await;
            if !state.db_dirty.swap(false, Ordering::AcqRel) {
                continue;
            }
            let db = state.db.clone();
            let target = state.db_path.clone();
            let dirty_flag = state.db_dirty.clone();
            let res =
                tokio::task::spawn_blocking(move || Database::sync_to_disk(&db, &target)).await;
            match res {
                Ok(Ok((snap_ms, copy_ms, bytes))) => info!(
                    "RAM -> disk sync complete: {:.2} MB | snapshot={}ms copy={}ms",
                    bytes as f64 / 1_048_576.0,
                    snap_ms,
                    copy_ms
                ),
                Ok(Err(e)) => {
                    warn!("RAM -> disk sync failed (will retry): {}", e);
                    dirty_flag.store(true, Ordering::Relaxed);
                }
                Err(e) => {
                    warn!("RAM -> disk sync task panicked: {}", e);
                    dirty_flag.store(true, Ordering::Relaxed);
                }
            }
        }
    });
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

fn cleanup_temp_files() {
    if let Ok(entries) = fs::read_dir(std::env::temp_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("mymessages_dec_") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

fn open_or_recover_db(
    db_path: &std::path::Path,
    memory_mode: bool,
    check_integrity_on_startup: bool,
) -> Result<Database> {
    let try_open = || -> Result<Database> {
        if memory_mode {
            Database::open_in_memory_from_disk(db_path)
        } else {
            let db = Database::open(db_path)?;
            if check_integrity_on_startup {
                db.check_integrity()?;
            } else {
                db.check_schema_readable()?;
            }
            Ok(db)
        }
    };
    match try_open() {
        Ok(db) => Ok(db),
        Err(e) => {
            let msg = e.to_string();
            if db_path.exists()
                && (msg.contains("malformed")
                    || msg.contains("corrupt")
                    || msg.contains("not a database")
                    || msg.contains("integrity check failed"))
            {
                let ts = chrono::Utc::now().timestamp();
                let backup = db_path.with_extension(format!("sqlite3.corrupt.{}.bak", ts));
                warn!(
                    "Database {:?} is corrupted ({}). Backing up to {:?} and recreating fresh DB...",
                    db_path, msg, backup
                );
                let _ = fs::rename(db_path, &backup);
                let base = db_path.to_string_lossy();
                let _ = fs::remove_file(format!("{}-wal", base));
                let _ = fs::remove_file(format!("{}-shm", base));
                if memory_mode {
                    Database::open_in_memory_from_disk(db_path)
                } else {
                    Database::open(db_path)
                }
            } else {
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_open_or_recover_corrupt_db() {
        let dir = std::env::temp_dir().join("mymessages_test_corrupt_recover");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("messages.sqlite3");
        fs::write(&db_path, b"not a valid sqlite database file at all!!!").unwrap();

        let db = open_or_recover_db(&db_path, false, false).unwrap();
        assert!(db.check_integrity().is_ok());
        let has_backup = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".corrupt."));
        assert!(has_backup);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cleanup_temp_files() {
        let tmp = std::env::temp_dir().join("mymessages_dec_unit_test_cleanup.sqlite");
        fs::write(&tmp, b"tmp").unwrap();
        assert!(tmp.exists());
        cleanup_temp_files();
        assert!(!tmp.exists());
    }
}

#[path = "serve_test.rs"]
#[cfg(test)]
mod lifecycle_tests;
