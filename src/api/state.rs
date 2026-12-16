use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use utoipa::ToSchema;

use crate::api::metrics::MetricsRegistry;
use crate::config::AppConfig;
use crate::index::Database;
use crate::storage::{MaildirStorage, StoragePipeline};

#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct IngestionStatus {
    pub active: bool,
    pub phase: String,
    pub scanned_total: usize,
    pub processed: usize,
    pub newly_indexed: usize,
    pub last_completed_at: Option<i64>,
}

struct BoundedResponseCache {
    max_entries: usize,
    order: VecDeque<String>,
    entries: HashMap<String, (String, Option<String>)>,
}

impl BoundedResponseCache {
    fn new(max_entries: usize) -> Self {
        Self {
            max_entries,
            order: VecDeque::new(),
            entries: HashMap::new(),
        }
    }

    fn get(&self, key: &str) -> Option<(String, Option<String>)> {
        if self.max_entries == 0 {
            return None;
        }
        self.entries.get(key).cloned()
    }

    fn put(&mut self, key: String, body: String, total: Option<String>) {
        if self.max_entries == 0 {
            return;
        }
        if !self.entries.contains_key(&key) {
            while self.order.len() >= self.max_entries {
                if let Some(oldest) = self.order.pop_front() {
                    self.entries.remove(&oldest);
                }
            }
            self.order.push_back(key.clone());
        }
        self.entries.insert(key, (body, total));
    }

    fn clear(&mut self) {
        self.order.clear();
        self.entries.clear();
    }
}

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Mutex<Database>>,
    pub read_db: Option<Arc<Mutex<Database>>>,
    read_pool: Vec<Arc<Mutex<Database>>>,
    read_rr: Arc<AtomicUsize>,
    response_cache: Arc<Mutex<BoundedResponseCache>>,
    pub storage: Arc<MaildirStorage>,
    pub pipeline: Arc<StoragePipeline>,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub config: AppConfig,
    pub ingestion: Arc<Mutex<IngestionStatus>>,
    pub db_dirty: Arc<AtomicBool>,
    pub metrics: Arc<MetricsRegistry>,
    pub rate_limiter: Arc<crate::api::rate_limit::RateLimiter>,
    pub update_status: Arc<Mutex<crate::cli::update::UpdateStatus>>,
    /// Process start, for uptime in /healthz.
    pub started_at: std::time::Instant,
}

impl AppState {
    pub fn new(db: Database, data_dir: PathBuf, config: AppConfig) -> Self {
        let storage = Arc::new(MaildirStorage::new(&data_dir));
        let db_arc = Arc::new(Mutex::new(db));
        let pipeline = Arc::new(StoragePipeline::from_config(
            &config,
            db_arc.clone(),
            storage.clone(),
        ));
        let db_path = config
            .get_storage_path("sqlite")
            .unwrap_or_else(|| data_dir.join("messages.sqlite3"));

        let mut read_pool = Vec::new();
        if config.ingestion.separate_read_connection && !config.ingestion.memory_mode {
            let pool_size = config.ingestion.sqlite_read_pool_size.clamp(1, 16);
            tracing::info!(
                "AppState: opening {} read-only SQLite connection(s) for {:?}",
                pool_size,
                db_path
            );
            for _ in 0..pool_size {
                if let Ok(rdb) = Database::open_read_only_with_config(&db_path, &config.ingestion) {
                    read_pool.push(Arc::new(Mutex::new(rdb)));
                } else {
                    break;
                }
            }
            tracing::info!(
                "AppState: {} read-only connection(s) ready",
                read_pool.len()
            );
        }
        let read_db = read_pool.first().cloned();

        let metrics = Arc::new(MetricsRegistry::new_with_limits(
            config.observability.prometheus_enabled,
            config.observability.max_slow_samples,
        ));
        let response_cache_entries = config.server.response_cache_entries;
        let config_rate_limit = (
            config.server.rate_limit_per_second,
            config.server.rate_limit_burst,
        );
        let initial_update = if crate::cli::update::debug_forced_latest_version().is_some() {
            crate::cli::update::check_for_update(&config.server.update_repo, None, None)
                .unwrap_or_else(|_| {
                    crate::cli::update::UpdateStatus::current_only(&config.server.update_repo)
                })
        } else {
            crate::cli::update::UpdateStatus::current_only(&config.server.update_repo)
        };

        Self {
            db: db_arc,
            read_db,
            read_pool,
            read_rr: Arc::new(AtomicUsize::new(0)),
            response_cache: Arc::new(Mutex::new(BoundedResponseCache::new(
                response_cache_entries,
            ))),
            storage,
            pipeline,
            data_dir,
            db_path,
            config,
            ingestion: Arc::new(Mutex::new(IngestionStatus {
                active: false,
                phase: "idle".to_string(),
                ..Default::default()
            })),
            db_dirty: Arc::new(AtomicBool::new(false)),
            metrics,
            rate_limiter: Arc::new(crate::api::rate_limit::RateLimiter::new(
                config_rate_limit.0,
                config_rate_limit.1,
            )),
            update_status: Arc::new(Mutex::new(initial_update)),
            started_at: std::time::Instant::now(),
        }
    }

    /// Pick an idle read-only connection from the pool (or round-robin if all busy),
    /// falling back to `db` when separate read connections are disabled.
    pub fn reader_db(&self) -> &Arc<Mutex<Database>> {
        if self.read_pool.is_empty() {
            return &self.db;
        }
        for conn in &self.read_pool {
            if conn.try_lock().is_ok() {
                return conn;
            }
        }
        let idx = self.read_rr.fetch_add(1, Ordering::Relaxed) % self.read_pool.len();
        &self.read_pool[idx]
    }

    pub fn cache_get(&self, key: &str) -> Option<(String, Option<String>)> {
        let res = self.response_cache.lock().ok().and_then(|c| c.get(key));
        if res.is_some() {
            self.metrics.record_cache_hit();
        } else {
            self.metrics.record_cache_miss();
        }
        res
    }

    pub fn cache_put(&self, key: String, body: String, total: Option<String>) {
        if let Ok(mut c) = self.response_cache.lock() {
            c.put(key, body, total);
            self.metrics.set_cache_entries(c.entries.len());
        }
    }

    pub fn invalidate_cache(&self) {
        if let Ok(mut c) = self.response_cache.lock() {
            c.clear();
            self.metrics.set_cache_entries(0);
        }
    }
}
