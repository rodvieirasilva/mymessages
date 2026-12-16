use anyhow::Result;
use rusqlite::Connection;

pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "001_perf_indexes",
        sql: "
            CREATE INDEX IF NOT EXISTS idx_messages_conv_ts ON messages(conversation_id, timestamp DESC);
            CREATE INDEX IF NOT EXISTS idx_messages_source ON messages(source_id);
            CREATE INDEX IF NOT EXISTS idx_attachments_msg ON attachments(message_id);
        ",
    },
    Migration {
        version: 2,
        name: "002_join_indexes",
        sql: "
            CREATE INDEX IF NOT EXISTS idx_messages_sender ON messages(sender_id);
            CREATE INDEX IF NOT EXISTS idx_messages_source_conv ON messages(source_id, conversation_id);
            CREATE INDEX IF NOT EXISTS idx_messages_account_ts ON messages(account_id, timestamp DESC);
            CREATE INDEX IF NOT EXISTS idx_attachments_ext_path ON attachments(external_path);
            CREATE INDEX IF NOT EXISTS idx_conversations_source_acct ON conversations(source_id, account_id);
        ",
    },
    Migration {
        version: 3,
        name: "003_search_indexes",
        sql: "
            CREATE INDEX IF NOT EXISTS idx_messages_ts ON messages(timestamp DESC);
            CREATE INDEX IF NOT EXISTS idx_messages_source_ts ON messages(source_id, timestamp DESC);
        ",
    },
    Migration {
        version: 4,
        name: "004_vector_embeddings",
        sql: "
            CREATE TABLE IF NOT EXISTS message_embeddings (
                message_id TEXT PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
                model TEXT NOT NULL,
                dimensions INTEGER NOT NULL,
                vector BLOB NOT NULL,
                updated_at INTEGER NOT NULL DEFAULT (unixepoch())
            );
            CREATE INDEX IF NOT EXISTS idx_embeddings_model ON message_embeddings(model);
        ",
    },
    Migration {
        version: 5,
        name: "005_account_aliases",
        sql: "
            CREATE TABLE IF NOT EXISTS account_aliases (
                account_id TEXT PRIMARY KEY,
                alias TEXT NOT NULL,
                created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
                updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            );
        ",
    },
    Migration {
        version: 11,
        name: "011_sync_checkpoints",
        sql: "
            CREATE TABLE IF NOT EXISTS sync_checkpoints (
                adapter TEXT NOT NULL,
                scope TEXT NOT NULL,
                cursor TEXT NOT NULL,
                updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
                PRIMARY KEY (adapter, scope)
            );
        ",
    },
    Migration {
        version: 12,
        name: "012_attachments_sha_index",
        sql: "
            CREATE INDEX IF NOT EXISTS idx_attachments_sha ON attachments(sha256);
        ",
    },
    Migration {
        version: 14,
        name: "014_reaction_lookup_indexes",
        sql: "
            CREATE INDEX IF NOT EXISTS idx_meta_key_msg_value ON message_metadata(key, message_id, value);
            CREATE INDEX IF NOT EXISTS idx_messages_conversation_ts ON messages(conversation_id, timestamp DESC, id);
            CREATE INDEX IF NOT EXISTS idx_attachments_message_media ON attachments(message_id, media_type, duration_seconds);
        ",
    },
];

const LID_MAP_SQL: &str = "
    CREATE TABLE IF NOT EXISTS lid_map (
        lid TEXT PRIMARY KEY,
        phone TEXT NOT NULL,
        source TEXT,
        created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
        updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
    );
";

const TIMESTAMP_TABLES: &[&str] = &[
    "sources",
    "accounts",
    "conversations",
    "contacts",
    "messages",
    "attachments",
    "indexed_hashes",
    "message_metadata",
    "message_embeddings",
    "account_aliases",
    "sync_checkpoints",
];

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .flatten()
        .collect();
    Ok(cols.iter().any(|c| c.eq_ignore_ascii_case(column)))
}

fn apply_table_timestamps_migration(conn: &Connection) -> Result<()> {
    for table in TIMESTAMP_TABLES {
        if !has_column(conn, table, "created_at")? {
            conn.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN created_at TIMESTAMP;"
            ))?;
        }
        if !has_column(conn, table, "updated_at")? {
            conn.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN updated_at TIMESTAMP;"
            ))?;
        }
    }
    Ok(())
}

const ACCOUNT_GROUPS_SQL: &str = "
    CREATE TABLE IF NOT EXISTS account_groups (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        parent_id TEXT REFERENCES account_groups(id) ON DELETE CASCADE,
        sort_order INTEGER NOT NULL DEFAULT 0,
        created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
        updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
    );
    CREATE INDEX IF NOT EXISTS idx_account_groups_parent
        ON account_groups(parent_id, sort_order, name);
    CREATE TABLE IF NOT EXISTS account_group_members (
        group_id TEXT NOT NULL REFERENCES account_groups(id) ON DELETE CASCADE,
        account_id TEXT NOT NULL,
        sort_order INTEGER NOT NULL DEFAULT 0,
        created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
        updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
        PRIMARY KEY (group_id, account_id)
    );
    CREATE INDEX IF NOT EXISTS idx_account_group_members_acct
        ON account_group_members(account_id);
";

pub fn run_migrations(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at INTEGER NOT NULL DEFAULT (unixepoch())
        );",
    )?;

    for m in MIGRATIONS {
        let already: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
            [m.version],
            |r| r.get(0),
        )?;
        if !already {
            tracing::info!(
                "SQLite: applying migration {} ({}) - this can take a while on large DBs",
                m.version,
                m.name
            );
            conn.execute_batch(m.sql)?;
            conn.execute(
                "INSERT INTO schema_migrations (version, name) VALUES (?1, ?2)",
                rusqlite::params![m.version, m.name],
            )?;
            tracing::info!("SQLite: migration {} applied", m.version);
        }
    }

    let v6_done: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = 6)",
        [],
        |r| r.get(0),
    )?;
    if !v6_done {
        apply_table_timestamps_migration(conn)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, name) VALUES (6, '006_table_timestamps')",
            [],
        )?;
    }

    let v7_done: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = 7)",
        [],
        |r| r.get(0),
    )?;
    if !v7_done {
        conn.execute_batch(ACCOUNT_GROUPS_SQL)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, name) VALUES (7, '007_account_groups')",
            [],
        )?;
    }

    let v8_done: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = 8)",
        [],
        |r| r.get(0),
    )?;
    if !v8_done {
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_messages_account_source ON messages(account_id, source_id);
             CREATE INDEX IF NOT EXISTS idx_conversations_account ON conversations(account_id);",
        )?;
        conn.execute(
            "INSERT INTO schema_migrations (version, name) VALUES (8, '008_account_source_index')",
            [],
        )?;
    }

    let v9_done: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = 9)",
        [],
        |r| r.get(0),
    )?;
    if !v9_done {
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_attachments_media_msg ON attachments(media_type, message_id);
             CREATE INDEX IF NOT EXISTS idx_messages_acct_ts_from ON messages(account_id, timestamp, is_from_me);
             CREATE INDEX IF NOT EXISTS idx_embeddings_msg_id ON message_embeddings(message_id);",
        )?;
        conn.execute(
            "INSERT INTO schema_migrations (version, name) VALUES (9, '009_perf_covering_indexes')",
            [],
        )?;
    }

    let v10_done: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = 10)",
        [],
        |r| r.get(0),
    )?;
    if !v10_done {
        conn.execute_batch(crate::index::materialized::MATERIALIZED_STATS_SCHEMA_SQL)?;
        crate::index::materialized::backfill_materialized_stats(conn)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, name) VALUES (10, '010_materialized_stats')",
            [],
        )?;
    }
    let v13_done: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = 13)",
        [],
        |r| r.get(0),
    )?;
    if !v13_done {
        conn.execute_batch(LID_MAP_SQL)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, name) VALUES (13, '013_lid_map')",
            [],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::Database;

    #[test]
    fn test_run_migrations_idempotent() {
        let db = Database::in_memory().unwrap();
        run_migrations(db.conn()).unwrap();
        let count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, (MIGRATIONS.len() + 6) as i64);
        for table in TIMESTAMP_TABLES {
            assert!(
                has_column(db.conn(), table, "created_at").unwrap(),
                "{table} missing created_at"
            );
            assert!(
                has_column(db.conn(), table, "updated_at").unwrap(),
                "{table} missing updated_at"
            );
        }
        for table in ["account_groups", "account_group_members"] {
            assert!(
                has_column(db.conn(), table, "created_at").unwrap(),
                "{table} missing created_at"
            );
            assert!(
                has_column(db.conn(), table, "updated_at").unwrap(),
                "{table} missing updated_at"
            );
        }
    }
}
