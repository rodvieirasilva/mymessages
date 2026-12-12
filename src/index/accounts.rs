use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AccountSummary {
    pub id: String,
    pub name: String,
    pub alias: Option<String>,
    pub display_name: String,
    pub sources: Vec<String>,
    pub message_count: i64,
    pub chat_count: i64,
}

/// Persist configured account aliases into SQLite `account_aliases`.
pub fn sync_account_aliases(conn: &Connection, aliases: &BTreeMap<String, String>) -> Result<()> {
    let mut stmt = conn.prepare(
        "INSERT INTO account_aliases (account_id, alias, created_at, updated_at)
         VALUES (?1, ?2, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
         ON CONFLICT(account_id) DO UPDATE SET alias = excluded.alias, updated_at = CURRENT_TIMESTAMP",
    )?;
    for (account_id, alias) in aliases {
        let trimmed = alias.trim();
        if !account_id.trim().is_empty() && !trimmed.is_empty() {
            stmt.execute(rusqlite::params![account_id.trim(), trimmed])?;
        }
    }
    Ok(())
}

/// Set or clear a single account alias in SQLite `account_aliases`.
pub fn set_account_alias(
    conn: &Connection,
    account_id: &str,
    alias: &str,
) -> Result<Option<String>> {
    let trimmed = alias.trim();
    if trimmed.is_empty() {
        conn.execute(
            "DELETE FROM account_aliases WHERE account_id = ?1",
            [account_id],
        )?;
        Ok(None)
    } else {
        conn.execute(
            "INSERT INTO account_aliases (account_id, alias, created_at, updated_at)
             VALUES (?1, ?2, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
             ON CONFLICT(account_id) DO UPDATE SET alias = excluded.alias, updated_at = CURRENT_TIMESTAMP",
            rusqlite::params![account_id, trimmed],
        )?;
        Ok(Some(trimmed.to_string()))
    }
}

pub fn list_accounts(conn: &Connection) -> Result<Vec<AccountSummary>> {
    list_accounts_with_aliases(conn, &BTreeMap::new())
}

pub fn list_accounts_with_aliases(
    conn: &Connection,
    config_aliases: &BTreeMap<String, String>,
) -> Result<Vec<AccountSummary>> {
    let sql = "
        WITH msg_stats AS (
            SELECT account_id,
                   GROUP_CONCAT(DISTINCT source_id) AS sources_csv,
                   SUM(msg_count) AS msg_count
            FROM conversation_stats
            GROUP BY account_id
        ),
        chat_stats AS (
            SELECT account_id, COUNT(*) AS chat_count
            FROM conversations
            GROUP BY account_id
        )
        SELECT
            a.id,
            a.name,
            aa.alias,
            COALESCE(ms.sources_csv, '') AS sources_csv,
            COALESCE(ms.msg_count, 0) AS msg_count,
            COALESCE(cs.chat_count, 0) AS chat_count
        FROM accounts a
        LEFT JOIN account_aliases aa ON aa.account_id = a.id
        LEFT JOIN msg_stats ms ON ms.account_id = a.id
        LEFT JOIN chat_stats cs ON cs.account_id = a.id
        ORDER BY msg_count DESC, a.id ASC
    ";

    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |row| {
        let id: String = row.get(0)?;
        let name: String = row.get(1)?;
        let db_alias: Option<String> = row.get(2)?;
        let sources_csv: String = row.get(3)?;
        let sources: Vec<String> = sources_csv
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        let cfg_alias = config_aliases
            .get(&id)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let effective_alias = cfg_alias.or_else(|| db_alias.filter(|s| !s.trim().is_empty()));
        let display_name = effective_alias.clone().unwrap_or_else(|| {
            if name.trim().is_empty() {
                id.clone()
            } else {
                name.clone()
            }
        });
        Ok(AccountSummary {
            id,
            name,
            alias: effective_alias,
            display_name,
            sources,
            message_count: row.get(4)?,
            chat_count: row.get(5)?,
        })
    })?;

    let mut accounts = Vec::new();
    for row in rows {
        accounts.push(row?);
    }
    Ok(accounts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{Database, index_message};
    use crate::models::{CanonicalMessage, CanonicalParticipant};
    use chrono::Utc;

    #[test]
    fn test_list_accounts_cross_account() {
        let mut db = Database::in_memory().unwrap();
        for (acct, mid) in [
            ("alice_phone", "m1"),
            ("bob_phone", "m2"),
            ("alice_phone", "m3"),
        ] {
            let msg = CanonicalMessage {
                id: mid.into(),
                source: "whatsapp".into(),
                account: acct.into(),
                conversation_id: "c1@s.whatsapp.net".into(),
                conversation_name: Some("Chat".into()),
                is_group: false,
                sender: CanonicalParticipant {
                    id: "u1".into(),
                    name: Some("User".into()),
                    phone_number: None,
                },
                recipients: vec![],
                timestamp: Utc::now(),
                body: Some("hello".into()),
                attachments: vec![],
                reply_to_id: None,
                is_from_me: false,
                raw_payload: serde_json::json!({}),
            };
            index_message(db.conn_mut(), &msg, &format!("h_{}", mid), "mail/test.eml").unwrap();
        }

        let accounts = list_accounts(db.conn()).unwrap();
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].id, "alice_phone");
        assert_eq!(accounts[0].message_count, 2);
        assert_eq!(accounts[0].sources, vec!["whatsapp"]);
        assert_eq!(accounts[1].id, "bob_phone");
        assert_eq!(accounts[1].message_count, 1);
    }
}
