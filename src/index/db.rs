use std::path::Path;
use anyhow::{Context, Result};
use rusqlite::Connection;

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path_ref = path.as_ref();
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
                            if matches!(up.as_str(), "DELETE" | "TRUNCATE" | "PERSIST" | "MEMORY" | "WAL" | "OFF") {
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
        Ok(db)
    }

    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.init_schema("DELETE")?;
        Ok(db)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn check_integrity(&self) -> Result<()> {
        let res: String = self.conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if res.eq_ignore_ascii_case("ok") {
            Ok(())
        } else {
            anyhow::bail!("SQLite integrity check failed: {}", res)
        }
    }

    pub fn apply_tuning(&self, cfg: &crate::config::IngestionConfig) -> Result<()> {
        let sync_mode = cfg.sanitized_synchronous();
        let cache_kb = cfg.sqlite_cache_kb.max(1024);
        self.conn.execute_batch(&format!(
            "PRAGMA synchronous = {}; PRAGMA cache_size = -{};",
            sync_mode, cache_kb
        ))?;
        Ok(())
    }

    fn init_schema(&self, journal_mode: &str) -> Result<()> {
        self.conn.execute_batch(&format!(
            "
            PRAGMA journal_mode = {};
            PRAGMA synchronous = NORMAL;
            PRAGMA cache_size = -32000;
            PRAGMA temp_store = MEMORY;
            PRAGMA foreign_keys = ON;
            ",
            journal_mode
        ))?;
        self.conn.execute_batch(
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
        ).context("Failed to initialize database schema")?;

        self.run_migrations()?;
        Ok(())
    }

    fn run_migrations(&self) -> Result<()> {
        ensure_column(&self.conn, "conversations", "account_id", "TEXT NOT NULL DEFAULT 'default'")?;
        ensure_column(&self.conn, "contacts", "account_id", "TEXT NOT NULL DEFAULT 'default'")?;
        ensure_column(&self.conn, "messages", "account_id", "TEXT NOT NULL DEFAULT 'default'")?;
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
        conn.execute(&format!("ALTER TABLE {} ADD COLUMN {} {}", table, column, col_def), [])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_database_init() {
        let db = Database::in_memory().unwrap();
        let mut stmt = db.conn().prepare("SELECT name FROM sqlite_master WHERE type='table'").unwrap();
        let tables: Vec<String> = stmt.query_map([], |row| row.get(0)).unwrap().map(|r| r.unwrap()).collect();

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
        let uri = format!("sqlite://{}/test.sqlite3?journal_mode=DELETE", dir.display());
        let db = Database::open(&uri).unwrap();
        let count: i64 = db.conn().query_row("SELECT COUNT(*) FROM sources", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
