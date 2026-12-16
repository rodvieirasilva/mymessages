pub mod adapters;

/// Default window for self-healing of missing message metadata (days).
pub const UBACK_HEAL_DAYS: u64 = 30;
pub mod credentials;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub use adapters::{
    AdaptersConfig, EvolutionAdapterConfig, FolderAdapterConfig, HistorySyncConfig,
    TelegramAdapterConfig, UbackAdapterConfig, WahaAdapterConfig, WaxumAdapterConfig,
    WaxumSessionConfig,
};
pub use credentials::{CredentialsStore, expand_tilde};

fn default_update_repo() -> String {
    crate::cli::update::DEFAULT_GITHUB_REPO.to_string()
}
fn default_response_cache_entries() -> usize {
    64
}
fn default_update_check_timeout_seconds() -> u64 {
    5
}
fn default_update_download_timeout_seconds() -> u64 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub static_dir: Option<PathBuf>,
    #[serde(default)]
    pub tmp_dir: Option<PathBuf>,
    pub cors_allowed_origins: Vec<String>,
    /// Disable all ingestion (pollers, background embeddings, webhooks) and serve strictly read-only.
    #[serde(default)]
    pub readonly: bool,
    /// Periodically check GitHub Releases for newer versions (non-blocking, cached).
    #[serde(default = "default_true")]
    pub check_for_updates: bool,
    /// GitHub repository (`owner/name`) checked for updates and linked in the UI.
    #[serde(default = "default_update_repo")]
    pub update_repo: String,
    /// Max bounded in-memory HTTP response cache entries (`0` disables caching, default 64).
    #[serde(default = "default_response_cache_entries")]
    pub response_cache_entries: usize,
    /// HTTP timeout in seconds when checking GitHub Releases for updates (default 5).
    #[serde(default = "default_update_check_timeout_seconds")]
    pub update_check_timeout_seconds: u64,
    /// HTTP timeout in seconds when downloading a release binary during `mymessages update` (default 60).
    #[serde(default = "default_update_download_timeout_seconds")]
    pub update_download_timeout_seconds: u64,
    /// Max API requests per second per client IP (`0` = disabled).
    #[serde(default)]
    pub rate_limit_per_second: u32,
    /// Burst allowance for the rate limiter (defaults to the per-second rate).
    #[serde(default)]
    pub rate_limit_burst: u32,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".into(),
            port: 8765,
            static_dir: None,
            tmp_dir: None,
            cors_allowed_origins: vec!["*".into()],
            readonly: false,
            check_for_updates: true,
            update_repo: default_update_repo(),
            response_cache_entries: default_response_cache_entries(),
            update_check_timeout_seconds: default_update_check_timeout_seconds(),
            update_download_timeout_seconds: default_update_download_timeout_seconds(),
            rate_limit_per_second: 0,
            rate_limit_burst: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StorageType {
    Maildir,
    Sqlite,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StorageEntry {
    pub name: String,
    #[serde(rename = "type")]
    pub storage_type: StorageType,
    pub enabled: bool,
    pub path: PathBuf,
}

impl StorageEntry {
    pub fn new_maildir<P: Into<PathBuf>>(name: &str, path: P) -> Self {
        Self {
            name: name.into(),
            storage_type: StorageType::Maildir,
            enabled: true,
            path: path.into(),
        }
    }

    pub fn new_sqlite<P: Into<PathBuf>>(name: &str, path: P) -> Self {
        Self {
            name: name.into(),
            storage_type: StorageType::Sqlite,
            enabled: true,
            path: path.into(),
        }
    }
}

fn default_batch_size() -> usize {
    500
}
fn default_parallel_threshold() -> usize {
    4
}
fn default_log_every_batches() -> usize {
    5
}
fn default_sqlite_cache_kb() -> i64 {
    32_000
}
fn default_sqlite_read_cache_kb() -> i64 {
    8_000
}
fn default_sqlite_read_pool_size() -> usize {
    4
}
fn default_sqlite_busy_timeout_ms() -> u64 {
    5_000
}
fn default_sqlite_synchronous() -> String {
    "NORMAL".to_string()
}
fn default_disk_sync_interval_seconds() -> u64 {
    60
}
fn default_batch_yield_ms() -> u64 {
    5
}
fn default_max_metadata_entries() -> usize {
    100
}
fn default_max_metadata_value_len() -> usize {
    500
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IngestionConfig {
    /// Messages grouped per Maildir + SQLite batch transaction.
    #[serde(default = "default_batch_size")]
    pub batch_size: usize,
    /// Parallel I/O worker threads for Maildir writes. `0` = auto-detect CPU cores.
    #[serde(default)]
    pub io_workers: usize,
    /// Minimum batch size before fanning out across parallel worker threads.
    #[serde(default = "default_parallel_threshold")]
    pub parallel_threshold: usize,
    /// Emit timing breakdown logs every N batches.
    #[serde(default = "default_log_every_batches")]
    pub log_every_batches: usize,
    /// SQLite page cache size in KiB (default 32000 = ~32 MB).
    #[serde(default = "default_sqlite_cache_kb")]
    pub sqlite_cache_kb: i64,
    /// SQLite PRAGMA synchronous mode (OFF | NORMAL | FULL | EXTRA).
    #[serde(default = "default_sqlite_synchronous")]
    pub sqlite_synchronous: String,
    /// Run SQLite in RAM (`:memory:`) and atomically sync snapshots to disk on an interval & shutdown.
    #[serde(default)]
    pub memory_mode: bool,
    /// Interval in seconds between background RAM -> disk snapshots when `memory_mode = true`.
    #[serde(default = "default_disk_sync_interval_seconds")]
    pub disk_sync_interval_seconds: u64,
    /// Brief pause (ms) between ingestion batches so HTTP search queries never starve.
    #[serde(default = "default_batch_yield_ms")]
    pub batch_yield_ms: u64,
    /// Open a separate read-only SQLite connection for HTTP queries (lock-free reads in WAL mode).
    #[serde(default)]
    pub separate_read_connection: bool,
    /// Number of read-only SQLite connections in the HTTP read pool (default 4, max 16).
    #[serde(default = "default_sqlite_read_pool_size")]
    pub sqlite_read_pool_size: usize,
    /// SQLite page cache size in KiB per read-only connection (default 8000 = ~8 MB).
    #[serde(default = "default_sqlite_read_cache_kb")]
    pub sqlite_read_cache_kb: i64,
    /// SQLite `PRAGMA mmap_size` in MiB (default 0 = disabled, safer over network filesystems; set 256 on local NVMe).
    #[serde(default)]
    pub sqlite_mmap_size_mb: u64,
    /// SQLite `PRAGMA busy_timeout` in milliseconds (default 5000).
    #[serde(default = "default_sqlite_busy_timeout_ms")]
    pub sqlite_busy_timeout_ms: u64,
    /// Run full `PRAGMA quick_check(1)` B-tree scan on startup (default false; slow on large DBs / network shares).
    #[serde(default)]
    pub check_integrity_on_startup: bool,
    /// Maximum flattened JSON metadata pairs indexed per message (default 100).
    #[serde(default = "default_max_metadata_entries")]
    pub max_metadata_entries: usize,
    /// Maximum length in bytes of a single indexed metadata value (default 500).
    #[serde(default = "default_max_metadata_value_len")]
    pub max_metadata_value_len: usize,
}

impl Default for IngestionConfig {
    fn default() -> Self {
        Self {
            batch_size: default_batch_size(),
            io_workers: 0,
            parallel_threshold: default_parallel_threshold(),
            log_every_batches: default_log_every_batches(),
            sqlite_cache_kb: default_sqlite_cache_kb(),
            sqlite_synchronous: default_sqlite_synchronous(),
            memory_mode: false,
            disk_sync_interval_seconds: default_disk_sync_interval_seconds(),
            batch_yield_ms: default_batch_yield_ms(),
            separate_read_connection: false,
            sqlite_read_pool_size: default_sqlite_read_pool_size(),
            sqlite_read_cache_kb: default_sqlite_read_cache_kb(),
            sqlite_mmap_size_mb: 0,
            sqlite_busy_timeout_ms: default_sqlite_busy_timeout_ms(),
            check_integrity_on_startup: false,
            max_metadata_entries: default_max_metadata_entries(),
            max_metadata_value_len: default_max_metadata_value_len(),
        }
    }
}

impl IngestionConfig {
    pub fn effective_io_workers(&self) -> usize {
        if self.io_workers > 0 {
            self.io_workers
        } else {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
        }
    }

    pub fn effective_batch_size(&self) -> usize {
        self.batch_size.max(1)
    }

    pub fn sanitized_synchronous(&self) -> &'static str {
        match self.sqlite_synchronous.trim().to_ascii_uppercase().as_str() {
            "OFF" => "OFF",
            "FULL" => "FULL",
            "EXTRA" => "EXTRA",
            _ => "NORMAL",
        }
    }
}

fn default_vector_provider() -> String {
    "local".to_string()
}
fn default_vector_model() -> String {
    "local-minilm-384".to_string()
}
fn default_vector_endpoint() -> String {
    "http://127.0.0.1:11434".to_string()
}
fn default_vector_dimensions() -> usize {
    384
}
fn default_vector_batch_size() -> usize {
    64
}
fn default_vector_backfill_interval_seconds() -> u64 {
    10
}
fn default_hybrid_weight() -> f32 {
    0.5
}
fn default_true() -> bool {
    true
}
fn default_languages() -> Vec<String> {
    vec!["pt".to_string(), "en".to_string()]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LanguageSearchConfig {
    /// Active languages for stop-word filtering, phonetic normalization, and synonyms.
    /// Supported codes: `"pt"`, `"en"`, `"es"`, `"fr"`, `"de"`, `"all"`, or `[]`.
    #[serde(default = "default_languages")]
    pub languages: Vec<String>,
    /// Enable phonetic normalization (e.g., Carolina/Karolina -> KRLN).
    #[serde(default = "default_true")]
    pub phonetic_enabled: bool,
    /// Enable language-specific stop-word filtering.
    #[serde(default = "default_true")]
    pub stop_words_enabled: bool,
    /// Enable multilingual synonym expansion for FTS5 terms.
    #[serde(default = "default_true")]
    pub synonyms_enabled: bool,
    /// Additional user-defined stop words (case- and accent-insensitive).
    #[serde(default)]
    pub extra_stop_words: Vec<String>,
    /// Additional user-defined synonym groups (e.g., `[["zap", "whatsapp"]]`).
    #[serde(default)]
    pub extra_synonyms: Vec<Vec<String>>,
}

impl Default for LanguageSearchConfig {
    fn default() -> Self {
        Self {
            languages: default_languages(),
            phonetic_enabled: true,
            stop_words_enabled: true,
            synonyms_enabled: true,
            extra_stop_words: Vec::new(),
            extra_synonyms: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VectorSearchConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Embedding provider: "local" (native Rust), "ollama", or "openai" (OpenAI-compatible HTTP).
    #[serde(default = "default_vector_provider")]
    pub provider: String,
    #[serde(default = "default_vector_model")]
    pub model: String,
    #[serde(default = "default_vector_endpoint")]
    pub endpoint: String,
    /// Optional env var name holding an API key for OpenAI-compatible endpoints.
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default = "default_vector_dimensions")]
    pub dimensions: usize,
    #[serde(default = "default_vector_batch_size")]
    pub batch_size: usize,
    /// Weight for Reciprocal Rank Fusion (0.0 = FTS5 only, 1.0 = vector only).
    #[serde(default = "default_hybrid_weight")]
    pub hybrid_weight: f32,
    #[serde(default = "default_true")]
    pub index_in_background: bool,
    /// Polling interval in seconds for background vector embedding backfill (default 10).
    #[serde(default = "default_vector_backfill_interval_seconds")]
    pub backfill_interval_seconds: u64,
}

impl Default for VectorSearchConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: default_vector_provider(),
            model: default_vector_model(),
            endpoint: default_vector_endpoint(),
            api_key_env: None,
            dimensions: default_vector_dimensions(),
            batch_size: default_vector_batch_size(),
            hybrid_weight: default_hybrid_weight(),
            index_in_background: true,
            backfill_interval_seconds: default_vector_backfill_interval_seconds(),
        }
    }
}

fn default_fts_candidate_limit() -> usize {
    500
}
fn default_vector_top_k() -> usize {
    50
}
fn default_vector_scan_limit() -> usize {
    5000
}
fn default_global_default_limit() -> usize {
    8
}
fn default_facets_sample_limit() -> usize {
    2000
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SearchConfig {
    #[serde(default = "default_true")]
    pub fts5_enabled: bool,
    /// Max FTS5 candidates fetched before timestamp sorting (default 500).
    #[serde(default = "default_fts_candidate_limit")]
    pub fts_candidate_limit: usize,
    /// Max top-K vector similarity results in semantic/hybrid search (default 50).
    #[serde(default = "default_vector_top_k")]
    pub vector_top_k: usize,
    /// Max embedding rows scanned in Pass 1 of vector search (default 5000; 0 = unlimited).
    #[serde(default = "default_vector_scan_limit")]
    pub vector_scan_limit: usize,
    /// Default per-group result limit (`messages`, `chats`, `people`) in `/v1/search/global` (default 8).
    #[serde(default = "default_global_default_limit")]
    pub global_default_limit: usize,
    /// Max matched rows sampled when computing search facets (default 2000).
    #[serde(default = "default_facets_sample_limit")]
    pub facets_sample_limit: usize,
    #[serde(default)]
    pub vector: VectorSearchConfig,
    #[serde(default)]
    pub language: LanguageSearchConfig,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            fts5_enabled: true,
            fts_candidate_limit: default_fts_candidate_limit(),
            vector_top_k: default_vector_top_k(),
            vector_scan_limit: default_vector_scan_limit(),
            global_default_limit: default_global_default_limit(),
            facets_sample_limit: default_facets_sample_limit(),
            vector: VectorSearchConfig::default(),
            language: LanguageSearchConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountGroupConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct IdentityMapping {
    /// Canonical mymessages account id this upstream session/account is stored under.
    #[serde(default)]
    pub account: Option<String>,
    /// Phone number (E.164 digits) that identifies the same person across platforms.
    #[serde(default)]
    pub phone: Option<String>,
}

impl IdentityMapping {
    /// True when `raw` matches this mapping's phone (digits only, ignoring `+`/spaces).
    pub fn matches_phone(&self, raw: &str) -> bool {
        let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
        self.phone
            .as_deref()
            .map(|p| {
                let p: String = p.chars().filter(|c| c.is_ascii_digit()).collect();
                !p.is_empty()
                    && !digits.is_empty()
                    && (p == digits || p.ends_with(&digits) || digits.ends_with(&p))
            })
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountsConfig {
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
    #[serde(default)]
    pub groups: Vec<AccountGroupConfig>,
    /// Cross-platform identity equivalence, e.g. `bob = { account = "phone_a", phone = "5511999990000" }`.
    /// Keys are upstream session/account names (waxum session, telegram account, JID, LID...).
    #[serde(default)]
    pub identities: BTreeMap<String, IdentityMapping>,
}

impl AccountsConfig {
    /// Canonical account id for an upstream session/account name.
    /// Falls back to the first identity whose phone matches `phone_hint`, then to `upstream`.
    /// Identity entry for `upstream`, exact first then case-insensitive
    /// (`Rodrigo`, `rodrigo` and `RODRIGO` are the same upstream account).
    fn identity(&self, upstream: &str) -> Option<&IdentityMapping> {
        self.identities.get(upstream).or_else(|| {
            self.identities
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(upstream))
                .map(|(_, v)| v)
        })
    }

    pub fn resolve_account(&self, upstream: &str, phone_hint: Option<&str>) -> String {
        if let Some(m) = self.identity(upstream)
            && let Some(acct) = &m.account
        {
            return acct.clone();
        }
        if let Some(phone) = phone_hint {
            for m in self.identities.values() {
                if let Some(acct) = &m.account
                    && m.matches_phone(phone)
                {
                    return acct.clone();
                }
            }
        }
        upstream.to_string()
    }

    /// Canonical phone number for an upstream session/account name or raw phone/JID.
    pub fn resolve_phone(&self, upstream: &str, phone_hint: Option<&str>) -> Option<String> {
        if let Some(m) = self.identity(upstream)
            && m.phone.is_some()
        {
            return m.phone.clone();
        }
        self.resolve_contact_phone(phone_hint)
    }

    /// Canonical phone for a *contact* (never the session's own number):
    /// matches a known identity by phone suffix, else normalizes the digits.
    pub fn resolve_contact_phone(&self, phone_hint: Option<&str>) -> Option<String> {
        let hint = phone_hint?;
        if let Some(m) = self.identities.values().find(|m| m.matches_phone(hint))
            && m.phone.is_some()
        {
            return m.phone.clone();
        }
        crate::models::canonical_phone(hint)
    }
}

fn default_slow_query_ms() -> u64 {
    250
}
fn default_max_slow_samples() -> usize {
    50
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ObservabilityConfig {
    /// Expose Prometheus metrics at `GET /metrics` (default: true).
    #[serde(default = "default_true")]
    pub prometheus_enabled: bool,
    /// Enable SQL `EXPLAIN QUERY PLAN` debug endpoint at `GET /v1/debug/sql-plans` (default: false).
    #[serde(default)]
    pub debug_sql_explain: bool,
    /// Threshold in milliseconds to log slow HTTP API requests as `WARN` (default: 250).
    #[serde(default = "default_slow_query_ms")]
    pub slow_query_ms: u64,
    /// Maximum recent slow request samples kept in memory for diagnostics (default: 50).
    #[serde(default = "default_max_slow_samples")]
    pub max_slow_samples: usize,
}

impl Default for ObservabilityConfig {
    fn default() -> Self {
        Self {
            prometheus_enabled: true,
            debug_sql_explain: false,
            slow_query_ms: default_slow_query_ms(),
            max_slow_samples: default_max_slow_samples(),
        }
    }
}

/// Self-watchdog: probe the database and exit when it stays unresponsive, so
/// a supervisor (process-compose, herdr, Task Scheduler) can restart a hung
/// process. Off by default.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WatchdogConfig {
    /// Enable the watchdog (default: false).
    #[serde(default)]
    pub enabled: bool,
    /// Seconds between database probes (default: 60, minimum 5).
    #[serde(default = "default_watchdog_interval")]
    pub interval_seconds: u64,
    /// Consecutive failed probes before exiting with code 70 (default: 5).
    #[serde(default = "default_watchdog_max_failures")]
    pub max_failures: u32,
}

fn default_watchdog_interval() -> u64 {
    60
}
fn default_watchdog_max_failures() -> u32 {
    5
}

impl Default for WatchdogConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_seconds: default_watchdog_interval(),
            max_failures: default_watchdog_max_failures(),
        }
    }
}

/// Periodic background maintenance (0 hours = disabled for that job).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MaintenanceConfig {
    /// Re-read every UBack msgstore/delta and heal missing metadata, every N hours.
    #[serde(default = "default_metadata_backfill_hours")]
    pub metadata_backfill_hours: u64,
    /// Window in days for that pass (`0` = whole history).
    #[serde(default = "default_metadata_backfill_window")]
    pub metadata_backfill_days: u64,
    /// Merge LID-split conversations into their phone chat, every N hours.
    #[serde(default = "default_repair_lid_hours")]
    pub repair_lid_chats_hours: u64,
}

fn default_metadata_backfill_hours() -> u64 {
    24
}
fn default_metadata_backfill_window() -> u64 {
    30
}
fn default_repair_lid_hours() -> u64 {
    168
}

impl Default for MaintenanceConfig {
    fn default() -> Self {
        Self {
            metadata_backfill_hours: default_metadata_backfill_hours(),
            metadata_backfill_days: default_metadata_backfill_window(),
            repair_lid_chats_hours: default_repair_lid_hours(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppConfig {
    #[serde(default)]
    pub server: ServerConfig,
    pub storages: Vec<StorageEntry>,
    #[serde(default)]
    pub adapters: AdaptersConfig,
    #[serde(default)]
    pub accounts: AccountsConfig,
    #[serde(default)]
    pub ingestion: IngestionConfig,
    #[serde(default)]
    pub search: SearchConfig,
    #[serde(default)]
    pub observability: ObservabilityConfig,
    #[serde(default)]
    pub maintenance: MaintenanceConfig,
    #[serde(default)]
    pub watchdog: WatchdogConfig,
    #[serde(default)]
    pub external_media_roots: Vec<PathBuf>,
    /// Rewrite indexed `external_path` prefixes when the runner (e.g. Docker) mounts
    /// the same media directory at a different path than the indexer.
    #[serde(default)]
    pub external_media_path_mappings: BTreeMap<String, PathBuf>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            server: ServerConfig::default(),
            storages: vec![
                StorageEntry::new_maildir("maildir", "./data/mail"),
                StorageEntry::new_sqlite("sqlite", "./data/messages.sqlite3"),
            ],
            adapters: AdaptersConfig::default(),
            accounts: AccountsConfig::default(),
            ingestion: IngestionConfig::default(),
            search: SearchConfig::default(),
            observability: ObservabilityConfig::default(),
            maintenance: MaintenanceConfig::default(),
            watchdog: WatchdogConfig::default(),
            external_media_roots: Vec::new(),
            external_media_path_mappings: BTreeMap::new(),
        }
    }
}

impl AppConfig {
    pub fn get_storage(&self, name: &str) -> Option<&StorageEntry> {
        self.storages.iter().find(|s| s.name == name)
    }

    pub fn is_storage_enabled(&self, name: &str) -> bool {
        self.get_storage(name).map(|s| s.enabled).unwrap_or(false)
    }

    pub fn get_storage_path(&self, name: &str) -> Option<PathBuf> {
        self.get_storage(name).map(|s| s.path.clone())
    }

    /// Return all allowed filesystem roots from which external zero-duplication
    /// attachments may be served safely via `/v1/attachments/{id}`.
    pub fn allowed_media_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        for p in &self.external_media_roots {
            if !p.as_os_str().is_empty() {
                roots.push(expand_tilde(p));
            }
        }
        for target in self.external_media_path_mappings.values() {
            if !target.as_os_str().is_empty() {
                roots.push(expand_tilde(target));
            }
        }
        if let Some(ref uback) = self.adapters.uback
            && !uback.backup_root.as_os_str().is_empty()
        {
            roots.push(expand_tilde(&uback.backup_root));
        }
        if let Ok(env_root) = std::env::var("MYMESSAGES_UBACK_ROOT")
            && !env_root.trim().is_empty()
        {
            roots.push(expand_tilde(Path::new(env_root.trim())));
        }
        if let Some(waxum) = &self.adapters.waxum {
            for session in waxum.sessions.values() {
                if let Some(dir) = &session.media_dir {
                    roots.push(expand_tilde(dir));
                }
            }
        }
        if let Some(telegram) = &self.adapters.telegram
            && let Some(dir) = &telegram.media_dir
        {
            roots.push(expand_tilde(dir));
        }
        roots
    }

    /// Remap an indexed `external_path` using `external_media_path_mappings`
    /// (longest matching prefix wins). Falls back to `raw` unchanged if no mapping matches.
    pub fn resolve_external_media_path(&self, raw: &Path) -> PathBuf {
        let mut pairs: Vec<(PathBuf, PathBuf)> = self
            .external_media_path_mappings
            .iter()
            .filter(|(k, v)| !k.trim().is_empty() && !v.as_os_str().is_empty())
            .map(|(k, v)| (expand_tilde(Path::new(k)), expand_tilde(v)))
            .collect();
        pairs.sort_by_key(|(from, _)| std::cmp::Reverse(from.as_os_str().len()));

        for (from_prefix, to_prefix) in pairs {
            if let Ok(rel) = raw.strip_prefix(&from_prefix) {
                return to_prefix.join(rel);
            }
        }
        raw.to_path_buf()
    }

    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let content = fs::read_to_string(path.as_ref())
            .with_context(|| format!("Failed to read config file {:?}", path.as_ref()))?;
        let config: Self = toml::from_str(&content)
            .with_context(|| format!("Failed to parse TOML config from {:?}", path.as_ref()))?;
        Ok(config)
    }

    pub fn load_or_default(path_opt: Option<&Path>) -> Self {
        if let Some(path) = path_opt
            && path.exists()
            && let Ok(cfg) = Self::load_from_file(path)
        {
            return cfg;
        }

        let default_path = Path::new("mymessages.toml");
        if default_path.exists()
            && let Ok(cfg) = Self::load_from_file(default_path)
        {
            return cfg;
        }

        Self::default()
    }

    pub fn save_to_file<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        let content = toml::to_string_pretty(self)?;
        fs::write(path.as_ref(), content)?;
        Ok(())
    }
}

#[path = "config_test.rs"]
#[cfg(test)]
mod tests;
