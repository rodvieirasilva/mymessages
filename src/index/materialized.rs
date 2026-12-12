use anyhow::Result;
use rusqlite::Connection;

/// Trigger-maintained materialized summary tables (Migration 010).
/// Keeps `/v1/stats`, `/v1/chats`, `/v1/people`, and `/v1/bootstrap` at O(chats/contacts)
/// (~3k-10k rows) instead of scanning millions of `messages` rows.
pub const MATERIALIZED_STATS_SCHEMA_SQL: &str = "
    CREATE TABLE IF NOT EXISTS conversation_stats (
        conversation_id TEXT PRIMARY KEY,
        account_id TEXT NOT NULL,
        source_id TEXT NOT NULL,
        msg_count INTEGER NOT NULL DEFAULT 0,
        sent_count INTEGER NOT NULL DEFAULT 0,
        received_count INTEGER NOT NULL DEFAULT 0,
        media_msg_count INTEGER NOT NULL DEFAULT 0,
        first_ts INTEGER,
        last_ts INTEGER
    );
    CREATE INDEX IF NOT EXISTS idx_conv_stats_acct_last
        ON conversation_stats(account_id, last_ts DESC);
    CREATE INDEX IF NOT EXISTS idx_conv_stats_last
        ON conversation_stats(last_ts DESC);

    CREATE TABLE IF NOT EXISTS contact_stats (
        contact_id TEXT NOT NULL,
        account_id TEXT NOT NULL,
        source_id TEXT NOT NULL,
        msg_count INTEGER NOT NULL DEFAULT 0,
        first_ts INTEGER,
        last_ts INTEGER,
        PRIMARY KEY (contact_id, account_id, source_id)
    );
    CREATE INDEX IF NOT EXISTS idx_contact_stats_acct_src
        ON contact_stats(account_id, source_id);

    CREATE TABLE IF NOT EXISTS contact_conv_pairs (
        contact_id TEXT NOT NULL,
        conversation_id TEXT NOT NULL,
        account_id TEXT NOT NULL,
        source_id TEXT NOT NULL,
        msg_count INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (contact_id, conversation_id)
    );
    CREATE INDEX IF NOT EXISTS idx_contact_conv_acct_src
        ON contact_conv_pairs(account_id, source_id, contact_id);

    CREATE TABLE IF NOT EXISTS monthly_stats (
        account_id TEXT NOT NULL,
        source_id TEXT NOT NULL,
        month TEXT NOT NULL,
        sent INTEGER NOT NULL DEFAULT 0,
        received INTEGER NOT NULL DEFAULT 0,
        total INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (account_id, source_id, month)
    );
    CREATE INDEX IF NOT EXISTS idx_monthly_stats_month
        ON monthly_stats(month DESC);

    CREATE TRIGGER IF NOT EXISTS trg_messages_ai_stats
    AFTER INSERT ON messages
    BEGIN
        INSERT INTO conversation_stats (
            conversation_id, account_id, source_id, msg_count, sent_count, received_count, media_msg_count, first_ts, last_ts
        ) VALUES (
            NEW.conversation_id, NEW.account_id, NEW.source_id, 1,
            CASE WHEN NEW.is_from_me = 1 THEN 1 ELSE 0 END,
            CASE WHEN NEW.is_from_me = 0 THEN 1 ELSE 0 END,
            CASE WHEN NEW.has_attachments = 1 THEN 1 ELSE 0 END,
            NEW.timestamp, NEW.timestamp
        )
        ON CONFLICT(conversation_id) DO UPDATE SET
            msg_count = msg_count + 1,
            sent_count = sent_count + CASE WHEN NEW.is_from_me = 1 THEN 1 ELSE 0 END,
            received_count = received_count + CASE WHEN NEW.is_from_me = 0 THEN 1 ELSE 0 END,
            media_msg_count = media_msg_count + CASE WHEN NEW.has_attachments = 1 THEN 1 ELSE 0 END,
            first_ts = CASE WHEN first_ts IS NULL OR NEW.timestamp < first_ts THEN NEW.timestamp ELSE first_ts END,
            last_ts = CASE WHEN last_ts IS NULL OR NEW.timestamp > last_ts THEN NEW.timestamp ELSE last_ts END;

        INSERT INTO contact_stats (contact_id, account_id, source_id, msg_count, first_ts, last_ts)
        VALUES (NEW.sender_id, NEW.account_id, NEW.source_id, 1, NEW.timestamp, NEW.timestamp)
        ON CONFLICT(contact_id, account_id, source_id) DO UPDATE SET
            msg_count = msg_count + 1,
            first_ts = CASE WHEN first_ts IS NULL OR NEW.timestamp < first_ts THEN NEW.timestamp ELSE first_ts END,
            last_ts = CASE WHEN last_ts IS NULL OR NEW.timestamp > last_ts THEN NEW.timestamp ELSE last_ts END;

        INSERT INTO contact_conv_pairs (contact_id, conversation_id, account_id, source_id, msg_count)
        VALUES (NEW.sender_id, NEW.conversation_id, NEW.account_id, NEW.source_id, 1)
        ON CONFLICT(contact_id, conversation_id) DO UPDATE SET
            msg_count = msg_count + 1;

        INSERT INTO monthly_stats (account_id, source_id, month, sent, received, total)
        VALUES (
            NEW.account_id, NEW.source_id, strftime('%Y-%m', NEW.timestamp, 'unixepoch'),
            CASE WHEN NEW.is_from_me = 1 THEN 1 ELSE 0 END,
            CASE WHEN NEW.is_from_me = 0 THEN 1 ELSE 0 END,
            1
        )
        ON CONFLICT(account_id, source_id, month) DO UPDATE SET
            sent = sent + CASE WHEN NEW.is_from_me = 1 THEN 1 ELSE 0 END,
            received = received + CASE WHEN NEW.is_from_me = 0 THEN 1 ELSE 0 END,
            total = total + 1;
    END;

    CREATE TRIGGER IF NOT EXISTS trg_messages_ad_stats
    AFTER DELETE ON messages
    BEGIN
        UPDATE conversation_stats SET
            msg_count = MAX(0, msg_count - 1),
            sent_count = MAX(0, sent_count - CASE WHEN OLD.is_from_me = 1 THEN 1 ELSE 0 END),
            received_count = MAX(0, received_count - CASE WHEN OLD.is_from_me = 0 THEN 1 ELSE 0 END),
            media_msg_count = MAX(0, media_msg_count - CASE WHEN OLD.has_attachments = 1 THEN 1 ELSE 0 END)
        WHERE conversation_id = OLD.conversation_id;
        DELETE FROM conversation_stats WHERE conversation_id = OLD.conversation_id AND msg_count <= 0;

        UPDATE contact_stats SET msg_count = MAX(0, msg_count - 1)
        WHERE contact_id = OLD.sender_id AND account_id = OLD.account_id AND source_id = OLD.source_id;
        DELETE FROM contact_stats WHERE contact_id = OLD.sender_id AND account_id = OLD.account_id AND source_id = OLD.source_id AND msg_count <= 0;

        UPDATE contact_conv_pairs SET msg_count = MAX(0, msg_count - 1)
        WHERE contact_id = OLD.sender_id AND conversation_id = OLD.conversation_id;
        DELETE FROM contact_conv_pairs WHERE contact_id = OLD.sender_id AND conversation_id = OLD.conversation_id AND msg_count <= 0;

        UPDATE monthly_stats SET
            sent = MAX(0, sent - CASE WHEN OLD.is_from_me = 1 THEN 1 ELSE 0 END),
            received = MAX(0, received - CASE WHEN OLD.is_from_me = 0 THEN 1 ELSE 0 END),
            total = MAX(0, total - 1)
        WHERE account_id = OLD.account_id AND source_id = OLD.source_id AND month = strftime('%Y-%m', OLD.timestamp, 'unixepoch');
        DELETE FROM monthly_stats WHERE total <= 0;
    END;
";

pub fn backfill_materialized_stats(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        DELETE FROM conversation_stats;
        INSERT INTO conversation_stats (
            conversation_id, account_id, source_id, msg_count, sent_count, received_count, media_msg_count, first_ts, last_ts
        )
        SELECT conversation_id, account_id, source_id, COUNT(*),
               COALESCE(SUM(CASE WHEN is_from_me = 1 THEN 1 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN is_from_me = 0 THEN 1 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN has_attachments = 1 THEN 1 ELSE 0 END), 0),
               MIN(timestamp), MAX(timestamp)
        FROM messages
        GROUP BY conversation_id;

        DELETE FROM contact_stats;
        INSERT INTO contact_stats (contact_id, account_id, source_id, msg_count, first_ts, last_ts)
        SELECT sender_id, account_id, source_id, COUNT(*), MIN(timestamp), MAX(timestamp)
        FROM messages
        GROUP BY sender_id, account_id, source_id;

        DELETE FROM contact_conv_pairs;
        INSERT INTO contact_conv_pairs (contact_id, conversation_id, account_id, source_id, msg_count)
        SELECT sender_id, conversation_id, account_id, source_id, COUNT(*)
        FROM messages
        GROUP BY sender_id, conversation_id;

        DELETE FROM monthly_stats;
        INSERT INTO monthly_stats (account_id, source_id, month, sent, received, total)
        SELECT account_id, source_id, strftime('%Y-%m', timestamp, 'unixepoch'),
               COALESCE(SUM(CASE WHEN is_from_me = 1 THEN 1 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN is_from_me = 0 THEN 1 ELSE 0 END), 0),
               COUNT(*)
        FROM messages
        GROUP BY account_id, source_id, strftime('%Y-%m', timestamp, 'unixepoch');
        ",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::Database;

    #[test]
    fn test_materialized_stats_exact_parity_with_raw_messages() {
        let db = Database::in_memory().unwrap();
        let conn = db.conn();
        conn.execute_batch(
            "INSERT OR IGNORE INTO sources (id, name) VALUES ('whatsapp', 'WhatsApp'), ('telegram', 'Telegram');
             INSERT INTO contacts (id, source_id, account_id, remote_id, display_name) VALUES
               ('ct1', 'whatsapp', 'acct1', '111', 'Alice'),
               ('ct2', 'telegram', 'acct2', '222', 'Bob');
             INSERT INTO conversations (id, source_id, account_id, remote_id, name, is_group) VALUES
               ('conv1', 'whatsapp', 'acct1', 'g1', 'Chat 1', 0),
               ('conv2', 'whatsapp', 'acct1', 'g2', 'Chat 2', 1),
               ('conv3', 'telegram', 'acct2', 'g3', 'Chat 3', 0);
             INSERT INTO messages (id, source_id, account_id, conversation_id, sender_id, timestamp, body, eml_path, has_attachments, is_from_me, content_hash) VALUES
               ('m1', 'whatsapp', 'acct1', 'conv1', 'ct1', 1704067200, 'hi', '1.eml', 0, 0, 'h1'),
               ('m2', 'whatsapp', 'acct1', 'conv1', 'ct1', 1704153600, 'yo', '2.eml', 1, 1, 'h2'),
               ('m3', 'whatsapp', 'acct1', 'conv2', 'ct1', 1706745600, 'hey', '3.eml', 0, 0, 'h3'),
               ('m4', 'telegram', 'acct2', 'conv3', 'ct2', 1706832000, 'sup', '4.eml', 1, 1, 'h4');",
        )
        .unwrap();

        let assert_parity = |c: &Connection| {
            let raw: (i64, i64, i64, i64) = c
                .query_row(
                    "SELECT COUNT(*), SUM(CASE WHEN is_from_me=1 THEN 1 ELSE 0 END),
                            SUM(CASE WHEN is_from_me=0 THEN 1 ELSE 0 END),
                            SUM(CASE WHEN has_attachments=1 THEN 1 ELSE 0 END)
                     FROM messages",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .unwrap();
            let mat: (i64, i64, i64, i64) = c
                .query_row(
                    "SELECT SUM(msg_count), SUM(sent_count), SUM(received_count), SUM(media_msg_count) FROM conversation_stats",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .unwrap();
            assert_eq!(raw, mat);

            let raw_ct1_chats: i64 = c
                .query_row(
                    "SELECT COUNT(DISTINCT conversation_id) FROM messages WHERE sender_id = 'ct1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            let mat_ct1_chats: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM contact_conv_pairs WHERE contact_id = 'ct1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(raw_ct1_chats, mat_ct1_chats);

            let raw_months: i64 = c
                .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
                .unwrap();
            let mat_months: i64 = c
                .query_row("SELECT SUM(total) FROM monthly_stats", [], |r| r.get(0))
                .unwrap();
            assert_eq!(raw_months, mat_months);
        };

        // 1. Trigger-maintained parity after INSERT
        assert_parity(conn);
        // 2. Trigger-maintained parity after DELETE
        conn.execute("DELETE FROM messages WHERE id = 'm2'", [])
            .unwrap();
        assert_parity(conn);
        // 3. Backfill parity
        backfill_materialized_stats(conn).unwrap();
        assert_parity(conn);
    }
}
