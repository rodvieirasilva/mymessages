//! Coverage for the CLI command dispatcher (non-interactive commands only).

use super::*;
use crate::cli::{AdapterCommands, Commands, StorageCommands};
use crate::config::StorageEntry;
use crate::index::{Database, index_message};
use crate::models::{CanonicalAttachment, CanonicalMessage, CanonicalParticipant};
use crate::sync::test_http::TestHttpServer;
use chrono::Utc;

fn setup_vault(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let db_path = dir.join("messages.sqlite3");
    let mail_path = dir.join("mail");
    let mut db = Database::open(&db_path).unwrap();
    for (id, body, media) in [
        ("msg_1", "contract blueprint for the vault", true),
        ("msg_2", "lunch tomorrow", false),
    ] {
        let msg = CanonicalMessage {
            id: id.into(),
            source: "whatsapp".into(),
            account: "acct_a".into(),
            conversation_id: "chat_1".into(),
            conversation_name: Some("Alice".into()),
            is_group: false,
            sender: CanonicalParticipant {
                id: "u1".into(),
                name: Some("Alice".into()),
                phone_number: None,
            },
            recipients: vec![],
            timestamp: Utc::now(),
            body: Some(body.into()),
            attachments: if media {
                vec![CanonicalAttachment::new(
                    Some("plan.pdf".into()),
                    "application/pdf".into(),
                    b"pdf".to_vec(),
                )]
            } else {
                vec![]
            },
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };
        index_message(db.conn_mut(), &msg, &format!("hash_{}", id), "mail/x.eml").unwrap();
    }

    let mut cfg = AppConfig::default();
    cfg.storages = vec![
        StorageEntry::new_maildir("maildir", &mail_path),
        StorageEntry::new_sqlite("sqlite", &db_path),
    ];
    let cfg_path = dir.join("mymessages.toml");
    cfg.save_to_file(&cfg_path).unwrap();
    (cfg_path, db_path)
}

fn search_cmd(cfg: &std::path::Path, json: bool) -> Commands {
    Commands::Search {
        query: "contract".into(),
        config: Some(cfg.to_path_buf()),
        source: None,
        sources: None,
        account: None,
        accounts: None,
        chat: None,
        chat_ids: None,
        sender_ids: None,
        has_media: None,
        media_type: None,
        media_types: None,
        from_date: Some("2020-01-01".into()),
        to_date: Some("2099-01-01".into()),
        mode: Some("keyword".into()),
        fts_candidate_limit: Some(100),
        vector_top_k: None,
        vector_scan_limit: None,
        hybrid_weight: None,
        context_messages: Some(1),
        json,
        limit: 10,
        offset: 0,
    }
}

#[tokio::test]
async fn test_cli_search_stats_storage_and_adapter_list() {
    let dir = std::env::temp_dir().join(format!("mymessages_cli_handlers_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (cfg_path, _db_path) = setup_vault(&dir);

    execute_command(search_cmd(&cfg_path, true)).await.unwrap();
    execute_command(search_cmd(&cfg_path, false)).await.unwrap();
    execute_command(Commands::Stats {
        config: Some(cfg_path.clone()),
    })
    .await
    .unwrap();
    execute_command(Commands::Storage {
        command: StorageCommands::List {
            config: Some(cfg_path.clone()),
        },
    })
    .await
    .unwrap();
    execute_command(Commands::Adapter {
        command: AdapterCommands::List {
            config: Some(cfg_path.clone()),
        },
    })
    .await
    .unwrap();

    // Missing database is reported, not an error.
    let empty_cfg = dir.join("empty.toml");
    let mut cfg = AppConfig::default();
    cfg.storages = vec![StorageEntry::new_sqlite(
        "sqlite",
        dir.join("does-not-exist.sqlite3"),
    )];
    cfg.save_to_file(&empty_cfg).unwrap();
    execute_command(search_cmd(&empty_cfg, false))
        .await
        .unwrap();
    execute_command(Commands::Stats {
        config: Some(empty_cfg),
    })
    .await
    .unwrap();

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_cli_reindex_folder_and_maildir() {
    let dir = std::env::temp_dir().join(format!("mymessages_cli_reindex_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (_cfg_path, _db_path) = setup_vault(&dir);
    let cfg_path = dir.join("mymessages.toml");

    // Folder -> DB using the repo's sample messages.
    execute_command(Commands::Reindex {
        config: Some(cfg_path.clone()),
        from: "./tests/test_messages".into(),
        to: "db".into(),
    })
    .await
    .unwrap();

    // Maildir -> DB (empty maildir is a no-op report).
    execute_command(Commands::Reindex {
        config: Some(cfg_path),
        from: "maildir".into(),
        to: "db".into(),
    })
    .await
    .unwrap();

    // Clean up ./data if the command created it and it is empty.
    let _ = fs::remove_dir("./data");
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_cli_update_check_against_fake_github() {
    let server = TestHttpServer::spawn(|_method, path, _body| {
        if path.ends_with("/releases/latest") {
            (
                200,
                serde_json::json!({
                    "tag_name": "v99.0.0",
                    "name": "v99.0.0",
                    "html_url": "https://github.com/rodvieirasilva/mymessages/releases/tag/v99.0.0",
                    "published_at": "2026-01-01T00:00:00Z",
                    "assets": []
                })
                .to_string(),
            )
        } else {
            (404, "{}".to_string())
        }
    });
    execute_command(Commands::Update {
        check: true,
        repo: Some("rodvieirasilva/mymessages".into()),
        api_url: Some(server.base_url.clone()),
        config: None,
        timeout: Some(5),
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn test_cli_repair_timestamps_command() {
    let dir = std::env::temp_dir().join(format!("mymessages_cli_repair_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (cfg_path, db_path) = setup_vault(&dir);
    {
        let db = Database::open(&db_path).unwrap();
        db.conn()
            .execute(
                "UPDATE messages SET timestamp = 1797038803000 WHERE id LIKE '%msg_1'",
                [],
            )
            .unwrap();
    }

    execute_command(Commands::RepairTimestamps {
        config: Some(cfg_path.clone()),
        dry_run: true,
    })
    .await
    .unwrap();
    {
        let db = Database::open(&db_path).unwrap();
        let ts: i64 = db
            .conn()
            .query_row(
                "SELECT timestamp FROM messages WHERE id LIKE '%msg_1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ts, 1797038803000, "dry run must not change rows");
    }

    execute_command(Commands::RepairTimestamps {
        config: Some(cfg_path),
        dry_run: false,
    })
    .await
    .unwrap();
    let db = Database::open(&db_path).unwrap();
    let ts: i64 = db
        .conn()
        .query_row(
            "SELECT timestamp FROM messages WHERE id LIKE '%msg_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(ts, 1797038803);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_cli_merge_chat() {
    let dir = std::env::temp_dir().join(format!("mymessages_cli_merge_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (cfg_path, db_path) = setup_vault(&dir);

    // A second conversation with its own message.
    {
        let mut db = Database::open(&db_path).unwrap();
        let msg = CanonicalMessage {
            id: "msg_other_chat".into(),
            source: "whatsapp".into(),
            account: "acct_a".into(),
            conversation_id: "chat_2".into(),
            conversation_name: Some("Other".into()),
            is_group: false,
            sender: CanonicalParticipant {
                id: "u2".into(),
                name: Some("Bob".into()),
                phone_number: None,
            },
            recipients: vec![],
            timestamp: Utc::now(),
            body: Some("second chat".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };
        index_message(db.conn_mut(), &msg, "hash_other", "").unwrap();
    }

    let from = "whatsapp:acct_a:chat_2";
    let to = "whatsapp:acct_a:chat_1";
    execute_command(Commands::MergeChat {
        from: from.into(),
        to: to.into(),
        config: Some(cfg_path.clone()),
        dry_run: true,
    })
    .await
    .unwrap();

    execute_command(Commands::MergeChat {
        from: from.into(),
        to: to.into(),
        config: Some(cfg_path.clone()),
        dry_run: false,
    })
    .await
    .unwrap();

    let db = Database::open(&db_path).unwrap();
    let moved: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM messages WHERE conversation_id = ?1",
            [to],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(moved, 3);
    let old: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM conversations WHERE id = ?1",
            [from],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(old, 0);

    // Unknown target is an error.
    let err = execute_command(Commands::MergeChat {
        from: from.into(),
        to: "whatsapp:acct_a:nope".into(),
        config: Some(cfg_path),
        dry_run: false,
    })
    .await;
    assert!(err.is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_cli_repair_lid_chats() {
    let dir =
        std::env::temp_dir().join(format!("mymessages_cli_repair_lid_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("messages.sqlite3");
    {
        let mut db = Database::open(&db_path).unwrap();
        for (id, chat, hash) in [
            ("msg_pn", "5511888880000@s.whatsapp.net", "hash_pn"),
            ("msg_lid", "999@lid", "hash_lid"),
        ] {
            let msg = CanonicalMessage {
                id: id.into(),
                source: "whatsapp".into(),
                account: "acct_a".into(),
                conversation_id: chat.into(),
                conversation_name: None,
                is_group: false,
                sender: CanonicalParticipant {
                    id: chat.into(),
                    name: None,
                    phone_number: None,
                },
                recipients: vec![],
                timestamp: Utc::now(),
                body: Some("oi".into()),
                attachments: vec![],
                reply_to_id: None,
                is_from_me: false,
                raw_payload: serde_json::json!({}),
            };
            index_message(db.conn_mut(), &msg, hash, "").unwrap();
        }
        db.conn()
                .execute("INSERT INTO lid_map (lid, phone, source) VALUES ('999@lid','5511888880000','waxum')", [])
                .unwrap();
    }
    let mut cfg = AppConfig::default();
    cfg.storages = vec![StorageEntry::new_sqlite("sqlite", &db_path)];
    let cfg_path = dir.join("mymessages.toml");
    cfg.save_to_file(&cfg_path).unwrap();

    // Dry run reports but changes nothing.
    execute_command(Commands::RepairLidChats {
        config: Some(cfg_path.clone()),
        dry_run: true,
    })
    .await
    .unwrap();
    {
        let db = Database::open(&db_path).unwrap();
        let n: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM conversations WHERE remote_id='999@lid'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    execute_command(Commands::RepairLidChats {
        config: Some(cfg_path),
        dry_run: false,
    })
    .await
    .unwrap();
    let db = Database::open(&db_path).unwrap();
    let lid_convs: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM conversations WHERE remote_id='999@lid'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(lid_convs, 0);
    let merged: i64 = db.conn().query_row("SELECT count(*) FROM messages WHERE conversation_id LIKE '%5511888880000@s.whatsapp.net'", [], |r| r.get(0)).unwrap();
    assert_eq!(merged, 2);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_cli_backfill_metadata_from_msgstore() {
    let dir = std::env::temp_dir().join(format!("mymessages_cli_backfill_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // A phone backup tree with a full msgstore carrying the optional tables.
    let databases = dir.join("phone/acct/whatsapp/databases");
    fs::create_dir_all(&databases).unwrap();
    let conn = rusqlite::Connection::open(databases.join("msgstore.db")).unwrap();
    conn.execute_batch(
        "CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
         CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
         CREATE TABLE message (_id INTEGER PRIMARY KEY, key_id TEXT, starred INTEGER DEFAULT 0);
         CREATE TABLE message_quoted (message_row_id INTEGER, key_id TEXT);
         CREATE TABLE message_add_on (_id INTEGER PRIMARY KEY, parent_message_row_id INTEGER, sender_jid_row_id INTEGER, timestamp INTEGER);
         CREATE TABLE message_add_on_reaction (message_add_on_row_id INTEGER, reaction TEXT);
         INSERT INTO jid VALUES (1, '5511999990000@s.whatsapp.net');
         INSERT INTO message VALUES (1, 'KEY1', 1), (2, 'KEY2', 0);
         INSERT INTO message_add_on VALUES (10, 1, 1, 1700000001);
         INSERT INTO message_add_on_reaction VALUES (10, 'thumbs');
         INSERT INTO message_quoted VALUES (2, 'KEY1');",
    )
    .unwrap();
    drop(conn);

    // Vault already containing those messages (indexed before the extras existed).
    let db_path = dir.join("messages.sqlite3");
    {
        let mut db = Database::open(&db_path).unwrap();
        for id in ["KEY1", "KEY2"] {
            let msg = CanonicalMessage {
                id: id.into(),
                source: "whatsapp".into(),
                account: "acct".into(),
                conversation_id: "chat".into(),
                conversation_name: Some("Chat".into()),
                is_group: false,
                sender: CanonicalParticipant {
                    id: "s".into(),
                    name: None,
                    phone_number: None,
                },
                recipients: vec![],
                timestamp: Utc::now(),
                body: Some("oi".into()),
                attachments: vec![],
                reply_to_id: None,
                is_from_me: false,
                raw_payload: serde_json::json!({}),
            };
            index_message(db.conn_mut(), &msg, &format!("hash_{}", id), "").unwrap();
        }
    }

    let mut cfg = AppConfig::default();
    cfg.storages = vec![StorageEntry::new_sqlite("sqlite", &db_path)];
    cfg.adapters.uback = Some(crate::config::UbackAdapterConfig {
        enabled: true,
        backup_root: dir.join("phone"),
        ..Default::default()
    });
    let cfg_path = dir.join("mymessages.toml");
    cfg.save_to_file(&cfg_path).unwrap();

    // Dry run changes nothing.
    execute_command(Commands::BackfillMetadata {
        config: Some(cfg_path.clone()),
        dry_run: true,
    })
    .await
    .unwrap();
    {
        let db = Database::open(&db_path).unwrap();
        let n: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM message_metadata WHERE key LIKE 'reactions%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
    }

    execute_command(Commands::BackfillMetadata {
        config: Some(cfg_path),
        dry_run: false,
    })
    .await
    .unwrap();
    let db = Database::open(&db_path).unwrap();
    let n: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM message_metadata WHERE key LIKE 'reactions%' AND message_id LIKE '%KEY1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(n >= 2, "reactions metadata backfilled: {n}");
    let reply: Option<String> = db
        .conn()
        .query_row(
            "SELECT reply_to_id FROM messages WHERE id LIKE '%KEY2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(reply.as_deref(), Some("KEY1"));
    // The FTS metadata text was refreshed, so the new metadata is searchable.
    let hits = crate::index::search_messages(
        db.conn(),
        &crate::index::SearchQuery {
            query: "meta.starred:true".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].id.ends_with("KEY1"));

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_cli_prune_reaction_messages() {
    let dir = std::env::temp_dir().join(format!("mymessages_cli_prune_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let databases = dir.join("phone/acct/whatsapp/databases");
    fs::create_dir_all(&databases).unwrap();
    let conn = rusqlite::Connection::open(databases.join("msgstore.db")).unwrap();
    conn.execute_batch(
        "CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
         CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
         CREATE TABLE message (_id INTEGER PRIMARY KEY, key_id TEXT);
         CREATE TABLE message_add_on (_id INTEGER PRIMARY KEY, key_id TEXT, parent_message_row_id INTEGER);
         CREATE TABLE message_add_on_reaction (message_add_on_row_id INTEGER, reaction TEXT);
         INSERT INTO message VALUES (1, 'REAL_MSG'), (2, 'REACT_KEY'), (3, 'COLLIDING_KEY');
         INSERT INTO message_add_on (_id, key_id, parent_message_row_id) VALUES (10, 'REACT_KEY', 1), (11, 'COLLIDING_KEY', 3);
         INSERT INTO message_add_on_reaction VALUES (10, 'thumbs'), (11, 'thumbs');",
    )
    .unwrap();
    drop(conn);

    let db_path = dir.join("messages.sqlite3");
    {
        let mut db = Database::open(&db_path).unwrap();
        for (id, hash) in [("REAL_MSG", "h1"), ("REACT_KEY", "h2")] {
            let msg = CanonicalMessage {
                id: id.into(),
                source: "whatsapp".into(),
                account: "acct".into(),
                conversation_id: "chat".into(),
                conversation_name: Some("Chat".into()),
                is_group: false,
                sender: CanonicalParticipant {
                    id: "s".into(),
                    name: None,
                    phone_number: None,
                },
                recipients: vec![],
                timestamp: Utc::now(),
                body: Some("oi".into()),
                attachments: vec![],
                reply_to_id: None,
                is_from_me: false,
                raw_payload: serde_json::json!({}),
            };
            index_message(db.conn_mut(), &msg, hash, "").unwrap();
        }
    }

    let mut cfg = AppConfig::default();
    cfg.storages = vec![StorageEntry::new_sqlite("sqlite", &db_path)];
    cfg.adapters.uback = Some(crate::config::UbackAdapterConfig {
        enabled: true,
        backup_root: dir.join("phone"),
        ..Default::default()
    });
    let cfg_path = dir.join("mymessages.toml");
    cfg.save_to_file(&cfg_path).unwrap();

    execute_command(Commands::PruneReactions {
        config: Some(cfg_path.clone()),
        dry_run: true,
    })
    .await
    .unwrap();
    {
        let db = Database::open(&db_path).unwrap();
        let n: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM messages WHERE id LIKE '%REACT_KEY'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "dry run keeps the row");
    }

    execute_command(Commands::PruneReactions {
        config: Some(cfg_path),
        dry_run: false,
    })
    .await
    .unwrap();
    let db = Database::open(&db_path).unwrap();
    let reactions: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM messages WHERE id LIKE '%REACT_KEY'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(reactions, 0);
    let real: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM messages WHERE id LIKE '%REAL_MSG'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(real, 1);

    let _ = fs::remove_dir_all(&dir);
}
