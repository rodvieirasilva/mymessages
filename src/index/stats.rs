use std::path::Path;
use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SourceStats {
    pub source: String,
    pub message_count: i64,
    pub chat_count: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VaultStats {
    pub db_path: String,
    pub db_size_bytes: u64,
    pub total_messages: i64,
    pub total_chats: i64,
    pub sources: Vec<SourceStats>,
}

pub fn get_vault_stats(conn: &Connection, db_path: &Path) -> Result<VaultStats> {
    get_vault_stats_for_accounts(conn, db_path, None)
}

pub fn get_vault_stats_for_account(
    conn: &Connection,
    db_path: &Path,
    account: Option<&str>,
) -> Result<VaultStats> {
    let single = account.map(|a| vec![a.to_string()]);
    get_vault_stats_for_accounts(conn, db_path, single.as_deref())
}

pub fn get_vault_stats_for_accounts(
    conn: &Connection,
    db_path: &Path,
    accounts: Option<&[String]>,
) -> Result<VaultStats> {
    let acct_json = crate::index::account_groups::account_ids_json(accounts);
    let raw_path = db_path.to_string_lossy();
    let fs_path_str = raw_path
        .strip_prefix("file://")
        .or_else(|| raw_path.strip_prefix("sqlite://"))
        .unwrap_or(&raw_path);
    let fs_path_str = fs_path_str.split('?').next().unwrap_or(fs_path_str);
    let db_size_bytes = std::fs::metadata(fs_path_str).map(|m| m.len()).unwrap_or(0);
    let total_messages: i64 = conn.query_row(
        "SELECT COUNT(*) FROM messages WHERE (?1 IS NULL OR account_id IN (SELECT value FROM json_each(?1)))",
        rusqlite::params![acct_json.as_deref()],
        |r| r.get(0),
    )?;
    let total_chats: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT conversation_id) FROM messages WHERE (?1 IS NULL OR account_id IN (SELECT value FROM json_each(?1)))",
        rusqlite::params![acct_json.as_deref()],
        |r| r.get(0),
    )?;

    let mut stmt = conn.prepare(
        "SELECT source_id, COUNT(*) as msg_cnt, COUNT(DISTINCT conversation_id) as chat_cnt
         FROM messages
         WHERE (?1 IS NULL OR account_id IN (SELECT value FROM json_each(?1)))
         GROUP BY source_id
         ORDER BY msg_cnt DESC",
    )?;
    let sources = stmt
        .query_map(rusqlite::params![acct_json.as_deref()], |row| {
            Ok(SourceStats {
                source: row.get(0)?,
                message_count: row.get(1)?,
                chat_count: row.get(2)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    Ok(VaultStats {
        db_path: db_path.display().to_string(),
        db_size_bytes,
        total_messages,
        total_chats,
        sources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::Database;

    #[test]
    fn test_get_vault_stats_empty_db() {
        let db_path = std::env::temp_dir().join("mymessages_test_stats.sqlite3");
        let _ = std::fs::remove_file(&db_path);
        let db = Database::open(&db_path).unwrap();
        let stats = get_vault_stats(db.conn(), &db_path).unwrap();
        assert_eq!(stats.total_messages, 0);
        assert_eq!(stats.total_chats, 0);
        assert!(stats.sources.is_empty());
        assert!(stats.db_size_bytes > 0);
        let _ = std::fs::remove_file(&db_path);
    }
}
