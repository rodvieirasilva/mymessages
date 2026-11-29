use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use serde::Serialize;
use utoipa::ToSchema;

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

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Mutex<Database>>,
    pub read_db: Option<Arc<Mutex<Database>>>,
    pub storage: Arc<MaildirStorage>,
    pub pipeline: Arc<StoragePipeline>,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub config: AppConfig,
    pub ingestion: Arc<Mutex<IngestionStatus>>,
    pub db_dirty: Arc<AtomicBool>,
}

impl AppState {
    pub fn new(db: Database, data_dir: PathBuf, config: AppConfig) -> Self {
        let storage = Arc::new(MaildirStorage::new(&data_dir));
        let db_arc = Arc::new(Mutex::new(db));
        let pipeline = Arc::new(StoragePipeline::from_config(&config, db_arc.clone(), storage.clone()));
        let db_path = config
            .get_storage_path("sqlite")
            .unwrap_or_else(|| data_dir.join("messages.sqlite3"));

        let read_db = if config.ingestion.separate_read_connection && !config.ingestion.memory_mode {
            Database::open_read_only(&db_path)
                .ok()
                .map(|rdb| Arc::new(Mutex::new(rdb)))
        } else {
            None
        };

        Self {
            db: db_arc,
            read_db,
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
        }
    }

    /// Return the dedicated read-only connection when enabled, falling back to `db`.
    pub fn reader_db(&self) -> &Arc<Mutex<Database>> {
        self.read_db.as_ref().unwrap_or(&self.db)
    }
}
