use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags, backup::Backup};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{debug, info};

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path_ref = path.as_ref();
        info!("SQLite: opening {:?}", path_ref);
        let raw = path_ref.to_string_lossy();
        let (conn, journal_mode) = if raw.starts_with("file:") || raw.starts_with("sqlite://") {
            let uri = if let Some(rest) = raw.strip_prefix("sqlite://") {
                format!("file:{}", rest)
            } else {
                raw.to_string()
            };
            let jm = uri
                .split('?')
                .nth(1)
                .and_then(|q| {
                    q.split('&').find_map(|kv| {
                        let (k, v) = kv.split_once('=')?;
                        if k.eq_ignore_ascii_case("journal_mode") {
                            let up = v.trim().to_ascii_uppercase();
                            if matches!(
                                up.as_str(),
                                "DELETE" | "TRUNCATE" | "PERSIST" | "MEMORY" | "WAL" | "OFF"
                            ) {
                                return Some(up);
                            }
                        }
                        None
                    })
                })
                .unwrap_or_else(|| "DELETE".to_string());
            let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
                | rusqlite::OpenFlags::SQLITE_OPEN_URI;
            (Connection::open_with_flags(&uri, flags)?, jm)
        } else {
            (Connection::open(path_ref)?, "DELETE".to_string())
        };
        let db = Self { conn };
        db.init_schema(&journal_mode)?;
        info!("SQLite: schema ready");
        Ok(db)
    }

    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.init_schema("DELETE")?;
        Ok(db)
    }

    /// Open a separate read-only SQLite connection (ideal for concurrent WAL readers
    /// so HTTP `SELECT` queries never contend with the writer `Mutex`).
    pub fn open_read_only<P: AsRef<Path>>(path: P) -> Result<Self> {
        Self::open_read_only_with_config(path, &crate::config::IngestionConfig::default())
    }

    pub fn open_read_only_with_config<P: AsRef<Path>>(
        path: P,
        cfg: &crate::config::IngestionConfig,
    ) -> Result<Self> {
        let raw = path.as_ref().to_string_lossy();
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
        let conn = if raw.starts_with("file:") || raw.starts_with("sqlite://") {
            let uri = if let Some(rest) = raw.strip_prefix("sqlite://") {
                format!("file:{}", rest)
            } else {
                raw.to_string()
            };
            Connection::open_with_flags(&uri, flags)?
        } else {
            Connection::open_with_flags(path.as_ref(), OpenFlags::SQLITE_OPEN_READ_ONLY)?
        };
        let cache_kb = cfg.sqlite_read_cache_kb.max(1024);
        let mmap_bytes = cfg.sqlite_mmap_size_mb.saturating_mul(1_048_576);
        conn.execute_batch(&format!(
            "
            PRAGMA busy_timeout = {};
            PRAGMA cache_size = -{};
            PRAGMA mmap_size = {};
            PRAGMA temp_store = MEMORY;
            PRAGMA query_only = ON;
            ",
            cfg.sqlite_busy_timeout_ms, cache_kb, mmap_bytes
        ))?;
        Ok(Self { conn })
    }

    /// Open a `:memory:` SQLite database, hydrating it from `disk_path` if a valid
    /// database file already exists on disk.
    pub fn open_in_memory_from_disk<P: AsRef<Path>>(disk_path: P) -> Result<Self> {
        let path_ref = disk_path.as_ref();
        let mut mem_conn = Connection::open_in_memory()?;
        if path_ref.is_file()
            && std::fs::metadata(path_ref)
                .map(|m| m.len() > 0)
                .unwrap_or(false)
        {
            let src = Connection::open_with_flags(path_ref, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .with_context(|| {
                    format!("Failed to open disk DB {:?} for RAM hydration", path_ref)
                })?;
            let check: String = src.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
            if !check.eq_ignore_ascii_case("ok") {
                anyhow::bail!("SQLite integrity check failed: {}", check);
            }
            let backup = Backup::new(&src, &mut mem_conn)
                .context("Failed to initialize SQLite backup for RAM hydration")?;
            backup
                .run_to_completion(2000, Duration::from_millis(0), None)
                .context("Failed to copy disk DB into RAM")?;
        }
        let db = Self { conn: mem_conn };
        db.init_schema("MEMORY")?;
        Ok(db)
    }

    /// Snapshot this database into a local file using the SQLite Online Backup API.
    pub fn snapshot_to_file<P: AsRef<Path>>(&self, dest_path: P) -> Result<()> {
        let dest = dest_path.as_ref();
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let _ = std::fs::remove_file(dest);
        let mut dst_conn = Connection::open(dest)
            .with_context(|| format!("Failed to open snapshot target {:?}", dest))?;
        let backup = Backup::new(&self.conn, &mut dst_conn)
            .context("Failed to initialize SQLite backup for disk sync")?;
        backup
            .run_to_completion(2000, Duration::from_millis(0), None)
            .context("Failed to complete SQLite backup snapshot")?;
        Ok(())
    }

    /// Atomically sync an in-memory `Database` to `target_path`:
    /// 1. Snapshot RAM -> local temp file while holding the DB lock briefly.
    /// 2. Release lock, then copy local temp file -> `<target_path>.sync.tmp` and rename atomically.
    pub fn sync_to_disk(
        db: &Arc<Mutex<Database>>,
        target_path: &Path,
    ) -> Result<(u128, u128, u64)> {
        let local_tmp = std::env::temp_dir().join(format!(
            "mymessages_sync_{}_{}.sqlite3",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        ));

        let t_snap = Instant::now();
        {
            let guard = db
                .lock()
                .map_err(|e| anyhow::anyhow!("DB lock error: {}", e))?;
            guard.snapshot_to_file(&local_tmp)?;
        }
        let snap_ms = t_snap.elapsed().as_millis();

        let t_copy = Instant::now();
        let bytes = std::fs::metadata(&local_tmp).map(|m| m.len()).unwrap_or(0);
        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let remote_tmp = target_path.with_extension("sqlite3.sync.tmp");
        std::fs::copy(&local_tmp, &remote_tmp)
            .with_context(|| format!("Failed copying snapshot to {:?}", remote_tmp))?;
        if let Err(_rename_err) = std::fs::rename(&remote_tmp, target_path) {
            // Some SMB mounts reject atomic rename over an existing file
            std::fs::copy(&remote_tmp, target_path)
                .with_context(|| format!("Failed writing snapshot to {:?}", target_path))?;
            let _ = std::fs::remove_file(&remote_tmp);
        }
        let _ = std::fs::remove_file(&local_tmp);
        let copy_ms = t_copy.elapsed().as_millis();

        Ok((snap_ms, copy_ms, bytes))
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Lightweight O(1) startup check that verifies the DB header and schema table are readable.
    pub fn check_schema_readable(&self) -> Result<()> {
        let _: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| r.get(0))?;
        Ok(())
    }

    pub fn check_integrity(&self) -> Result<()> {
        let res: String = self
            .conn
            .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if res.eq_ignore_ascii_case("ok") {
            Ok(())
        } else {
            anyhow::bail!("SQLite integrity check failed: {}", res)
        }
    }

    pub fn apply_tuning(&self, cfg: &crate::config::IngestionConfig) -> Result<()> {
        let sync_mode = cfg.sanitized_synchronous();
        let cache_kb = cfg.sqlite_cache_kb.max(1024);
        let mmap_bytes = cfg.sqlite_mmap_size_mb.saturating_mul(1_048_576);
        debug!(
            "SQLite: tuning synchronous={} cache_kb={} mmap_bytes={} busy_timeout_ms={}",
            sync_mode, cache_kb, mmap_bytes, cfg.sqlite_busy_timeout_ms
        );
        self.conn.execute_batch(&format!(
            "PRAGMA synchronous = {}; PRAGMA cache_size = -{}; PRAGMA mmap_size = {}; PRAGMA busy_timeout = {};",
            sync_mode, cache_kb, mmap_bytes, cfg.sqlite_busy_timeout_ms
        ))?;
        Ok(())
    }

    fn init_schema(&self, journal_mode: &str) -> Result<()> {
        let defaults = crate::config::IngestionConfig::default();
        info!(
            "SQLite: setting journal_mode={} and base PRAGMAs",
            journal_mode
        );
        self.conn.execute_batch(&format!(
            "
            PRAGMA journal_mode = {};
            PRAGMA synchronous = {};
            PRAGMA busy_timeout = {};
            PRAGMA cache_size = -{};
            PRAGMA temp_store = MEMORY;
            PRAGMA mmap_size = 0;
            PRAGMA foreign_keys = ON;
            ",
            journal_mode,
            defaults.sanitized_synchronous(),
            defaults.sqlite_busy_timeout_ms,
            defaults.sqlite_cache_kb.max(1024),
        ))?;
        debug!("SQLite: base PRAGMAs applied; ensuring base schema");
        self.conn
            .execute_batch(
                "

            CREATE TABLE IF NOT EXISTS sources (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS accounts (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                source_id TEXT,
                created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS conversations (
                id TEXT PRIMARY KEY,
                source_id TEXT NOT NULL REFERENCES sources(id),
                account_id TEXT NOT NULL DEFAULT 'default',
                remote_id TEXT NOT NULL,
                name TEXT,
                is_group BOOLEAN NOT NULL DEFAULT 0,
                created_at TIMESTAMP,
                updated_at TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS contacts (
                id TEXT PRIMARY KEY,
                source_id TEXT NOT NULL REFERENCES sources(id),
                account_id TEXT NOT NULL DEFAULT 'default',
                remote_id TEXT NOT NULL,
                display_name TEXT,
                phone_number TEXT,
                avatar_url TEXT
            );

            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                source_id TEXT NOT NULL REFERENCES sources(id),
                account_id TEXT NOT NULL DEFAULT 'default',
                conversation_id TEXT NOT NULL REFERENCES conversations(id),
                sender_id TEXT NOT NULL REFERENCES contacts(id),
                timestamp INTEGER NOT NULL,
                body TEXT,
                has_attachments BOOLEAN NOT NULL DEFAULT 0,
                is_from_me BOOLEAN NOT NULL DEFAULT 0,
                reply_to_id TEXT,
                eml_path TEXT NOT NULL,
                content_hash TEXT NOT NULL UNIQUE,
                raw_json TEXT,
                created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS attachments (
                id TEXT PRIMARY KEY,
                message_id TEXT NOT NULL REFERENCES messages(id),
                filename TEXT,
                mimetype TEXT NOT NULL,
                file_size INTEGER NOT NULL,
                sha256 TEXT NOT NULL,
                media_type TEXT,
                duration_seconds INTEGER,
                external_path TEXT
            );

            CREATE TABLE IF NOT EXISTS indexed_hashes (
                content_hash TEXT PRIMARY KEY,
                indexed_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS message_metadata (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
                key TEXT NOT NULL,
                value TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_meta_key_val ON message_metadata(key, value);
            CREATE INDEX IF NOT EXISTS idx_meta_msg ON message_metadata(message_id);

            CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
                message_id UNINDEXED,
                conversation_name,
                sender_name,
                body,
                attachment_filenames,
                metadata_text,
                tokenize='unicode61 remove_diacritics 2'
            );
            ",
            )
            .context("Failed to initialize database schema")?;

        debug!("SQLite: base schema ensured; running migrations");
        self.run_migrations()?;
        debug!("SQLite: migrations complete");
        Ok(())
    }

    fn run_migrations(&self) -> Result<()> {
        ensure_column(
            &self.conn,
            "conversations",
            "account_id",
            "TEXT NOT NULL DEFAULT 'default'",
        )?;
        ensure_column(
            &self.conn,
            "contacts",
            "account_id",
            "TEXT NOT NULL DEFAULT 'default'",
        )?;
        ensure_column(
            &self.conn,
            "messages",
            "account_id",
            "TEXT NOT NULL DEFAULT 'default'",
        )?;
        ensure_column(&self.conn, "attachments", "external_path", "TEXT")?;

        self.conn.execute_batch(
            "
            CREATE INDEX IF NOT EXISTS idx_messages_account ON messages(account_id);
            CREATE INDEX IF NOT EXISTS idx_conversations_account ON conversations(account_id);
            ",
        )?;
        crate::index::migrations::run_migrations(&self.conn)?;
        Ok(())
    }
}

fn ensure_column(conn: &Connection, table: &str, column: &str, col_def: &str) -> Result<()> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({})", table))?;
    let cols: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(|r| r.ok())
        .collect();
    if !cols.iter().any(|c| c == column) {
        conn.execute(
            &format!("ALTER TABLE {} ADD COLUMN {} {}", table, column, col_def),
            [],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_database_init() {
        let db = Database::in_memory().unwrap();
        let mut stmt = db
            .conn()
            .prepare("SELECT name FROM sqlite_master WHERE type='table'")
            .unwrap();
        let tables: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();

        assert!(tables.contains(&"sources".to_string()));
        assert!(tables.contains(&"accounts".to_string()));
        assert!(tables.contains(&"messages".to_string()));
        assert!(tables.contains(&"messages_fts".to_string()));
    }

    #[test]
    fn test_database_open_uri() {
        let dir = std::env::temp_dir().join("mymessages_test_db_uri");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let uri = format!(
            "sqlite://{}/test.sqlite3?journal_mode=DELETE",
            dir.display()
        );
        let db = Database::open(&uri).unwrap();
        let count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sources", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
