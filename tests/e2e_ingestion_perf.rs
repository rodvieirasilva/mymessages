use chrono::{TimeZone, Utc};
use rusqlite::Connection;
use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mymessages::adapters::uback::media_index::UbackMediaIndex;
use mymessages::adapters::uback::msgstore::{read_lid_map, read_msgstore, read_msgstore_with_lids};
use mymessages::adapters::uback::wa_contacts::WaContact;
use mymessages::config::{AppConfig, StorageEntry};
use mymessages::index::{Database, load_indexed_hashes};
use mymessages::models::{CanonicalMessage, CanonicalParticipant};
use mymessages::storage::{MaildirStorage, StoragePipeline};

fn make_sample_messages(count: usize) -> Vec<(CanonicalMessage, String)> {
    (0..count)
        .map(|i| {
            let msg = CanonicalMessage {
                id: format!("perf_msg_{}", i),
                source: if i % 3 == 0 { "telegram" } else { "whatsapp" }.to_string(),
                account: "perf_acct".to_string(),
                conversation_id: format!("chat_{}@s.whatsapp.net", i % 20),
                conversation_name: Some(format!("Chat {}", i % 20)),
                is_group: i % 4 == 0,
                sender: CanonicalParticipant {
                    id: format!("55119999{:05}@s.whatsapp.net", i % 50),
                    name: Some(format!("Sender {}", i % 50)),
                    phone_number: Some(format!("55119999{:05}", i % 50)),
                },
                recipients: vec![],
                timestamp: Utc.timestamp_opt(1_700_000_000 + i as i64, 0).unwrap(),
                body: Some(format!(
                    "Benchmark message body #{} with searchable text",
                    i
                )),
                attachments: vec![],
                reply_to_id: None,
                is_from_me: i % 2 == 0,
                raw_payload: serde_json::json!({ "bench": true, "seq": i }),
            };
            let hash = msg.compute_content_hash();
            (msg, hash)
        })
        .collect()
}

#[test]
fn test_ingestion_bottleneck_single_vs_batch() {
    let base = std::env::temp_dir().join(format!("mymessages_perf_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let single_dir = base.join("single");
    let batch_dir = base.join("batch");
    fs::create_dir_all(&single_dir).unwrap();
    fs::create_dir_all(&batch_dir).unwrap();

    let count = 200usize;
    let items = make_sample_messages(count);

    // 1. Single-message ingestion (old behavior)
    let db_single = Arc::new(Mutex::new(
        Database::open(single_dir.join("messages.sqlite3")).unwrap(),
    ));
    let mail_single = Arc::new(MaildirStorage::new(single_dir.join("mail")));
    let mut cfg_s = AppConfig::default();
    cfg_s.storages = vec![
        StorageEntry::new_maildir("maildir", single_dir.join("mail")),
        StorageEntry::new_sqlite("sqlite", single_dir.join("messages.sqlite3")),
    ];
    let pipe_single = StoragePipeline::from_config(&cfg_s, db_single.clone(), mail_single);

    let t_single = Instant::now();
    for (msg, hash) in &items {
        pipe_single.write_all(msg, hash).unwrap();
    }
    let single_ms = t_single.elapsed().as_millis().max(1);

    // 2. Batch ingestion (parallel Maildir + single SQLite transaction + preloaded hash set)
    let db_batch = Arc::new(Mutex::new(
        Database::open(batch_dir.join("messages.sqlite3")).unwrap(),
    ));
    let mail_batch = Arc::new(MaildirStorage::new(batch_dir.join("mail")));
    let mut cfg_b = AppConfig::default();
    cfg_b.storages = vec![
        StorageEntry::new_maildir("maildir", batch_dir.join("mail")),
        StorageEntry::new_sqlite("sqlite", batch_dir.join("messages.sqlite3")),
    ];
    let pipe_batch = StoragePipeline::from_config(&cfg_b, db_batch.clone(), mail_batch);

    let t_batch = Instant::now();
    let refs: Vec<(&CanonicalMessage, &str)> = items.iter().map(|(m, h)| (m, h.as_str())).collect();
    let timing = pipe_batch.write_batch(&refs).unwrap();
    let batch_ms = t_batch.elapsed().as_millis().max(1);

    let single_rate = (count as f64 * 1000.0) / single_ms as f64;
    let batch_rate = (count as f64 * 1000.0) / batch_ms as f64;
    eprintln!(
        "[PERF] {} msgs | single={}ms ({:.0} msgs/s) | batch={}ms (maildir={}ms sqlite={}ms, {:.0} msgs/s) | speedup={:.1}x",
        count,
        single_ms,
        single_rate,
        batch_ms,
        timing.maildir_ms,
        timing.sqlite_ms,
        batch_rate,
        single_ms as f64 / batch_ms as f64
    );

    // Verify all messages and hashes are persisted identically
    let loaded_hashes = load_indexed_hashes(db_batch.lock().unwrap().conn()).unwrap();
    assert_eq!(loaded_hashes.len(), count);
    let msg_count: i64 = db_batch
        .lock()
        .unwrap()
        .conn()
        .query_row("SELECT count(*) FROM messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(msg_count, count as i64);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_msgstore_lid_resolution_via_jid_map() {
    let dir = std::env::temp_dir().join(format!("mymessages_lid_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("msgstore.db");

    let conn = Connection::open(&db_path).unwrap();
    conn.execute_batch(
        "
        CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
        CREATE TABLE jid_map (lid_row_id INTEGER PRIMARY KEY, jid_row_id INTEGER NOT NULL);
        CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
        CREATE TABLE message (
            _id INTEGER PRIMARY KEY,
            key_id TEXT,
            chat_row_id INTEGER,
            from_me INTEGER,
            sender_jid_row_id INTEGER,
            timestamp INTEGER,
            text_data TEXT
        );
        INSERT INTO jid (_id, raw_string) VALUES
            (1, '120363000000@g.us'),
            (2, '2658651881663@lid'),
            (3, '5511999998888@s.whatsapp.net'),
            (4, '9988776655443@lid'),
            (5, '5521988887777@s.whatsapp.net');
        INSERT INTO jid_map (lid_row_id, jid_row_id) VALUES (2, 3), (4, 5);
        INSERT INTO chat (_id, jid_row_id, subject) VALUES (10, 1, 'Family Group');
        INSERT INTO message (_id, key_id, chat_row_id, from_me, sender_jid_row_id, timestamp, text_data) VALUES
            (100, 'm1', 10, 0, 2, 1730000000000, 'Oi do contato no VCF'),
            (101, 'm2', 10, 0, 4, 1730000001000, 'Oi sem VCF mas com numero real');
        ",
    )
    .unwrap();
    drop(conn);

    let mut contacts = HashMap::new();
    contacts.insert(
        "5511999998888".to_string(),
        WaContact {
            display_name: Some("Maria Silva".to_string()),
            phone_number: Some("+55 11 99999-8888".to_string()),
        },
    );
    let media_index = UbackMediaIndex::default();

    let msgs = read_msgstore(&db_path, "acct", "whatsapp", &contacts, &media_index).unwrap();
    assert_eq!(msgs.len(), 2);

    // Message 1: @lid resolved via jid_map -> phone -> VCF contact name!
    assert_eq!(msgs[0].sender.id, "5511999998888@s.whatsapp.net");
    assert_eq!(msgs[0].sender.name.as_deref(), Some("Maria Silva"));
    assert_eq!(
        msgs[0].sender.phone_number.as_deref(),
        Some("+55 11 99999-8888")
    );

    // Message 2: @lid resolved via jid_map -> real phone number even without VCF!
    assert_eq!(msgs[1].sender.id, "5521988887777@s.whatsapp.net");
    assert_eq!(msgs[1].sender.name.as_deref(), Some("5521988887777"));
    assert_eq!(
        msgs[1].sender.phone_number.as_deref(),
        Some("5521988887777")
    );

    // Now test cross-DB lid_map: a delta DB with NO jid_map table still resolves @lid using full msgstore's lid_map!
    let lid_map = read_lid_map(&db_path);
    assert_eq!(
        lid_map.get("2658651881663@lid").map(|s| s.as_str()),
        Some("5511999998888@s.whatsapp.net")
    );

    let delta_path = dir.join("msgstore_delta.db");
    let dconn = Connection::open(&delta_path).unwrap();
    dconn.execute_batch(
        "
        CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
        CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
        CREATE TABLE message (
            _id INTEGER PRIMARY KEY, key_id TEXT, chat_row_id INTEGER,
            from_me INTEGER, sender_jid_row_id INTEGER, timestamp INTEGER, text_data TEXT
        );
        INSERT INTO jid (_id, raw_string) VALUES (1, '120363000000@g.us'), (2, '2658651881663@lid');
        INSERT INTO chat (_id, jid_row_id, subject) VALUES (10, 1, 'Family Group');
        INSERT INTO message (_id, key_id, chat_row_id, from_me, sender_jid_row_id, timestamp, text_data)
            VALUES (200, 'delta_m1', 10, 0, 2, 1730000005000, 'Delta msg from LID');
        ",
    )
    .unwrap();
    drop(dconn);

    let delta_msgs = read_msgstore_with_lids(
        &delta_path,
        "acct",
        "whatsapp",
        &contacts,
        &media_index,
        &lid_map,
    )
    .unwrap();
    assert_eq!(delta_msgs.len(), 1);
    assert_eq!(delta_msgs[0].sender.id, "5511999998888@s.whatsapp.net");
    assert_eq!(delta_msgs[0].sender.name.as_deref(), Some("Maria Silva"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_independent_sqlite_and_maildir_parallel_sinks() {
    let dir = std::env::temp_dir().join(format!("mymessages_split_sinks_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let db = Arc::new(Mutex::new(
        Database::open(dir.join("messages.sqlite3")).unwrap(),
    ));
    let mail = Arc::new(MaildirStorage::new(dir.join("mail")));
    let mut cfg = AppConfig::default();
    cfg.storages = vec![
        StorageEntry::new_maildir("maildir", dir.join("mail")),
        StorageEntry::new_sqlite("sqlite", dir.join("messages.sqlite3")),
    ];
    let pipeline = Arc::new(StoragePipeline::from_config(&cfg, db.clone(), mail));
    let items = make_sample_messages(50);

    // 1. Write SQLite independently with deterministic expected_eml_path
    let expected_paths: Vec<String> = items
        .iter()
        .map(|(m, h)| pipeline.expected_eml_path(m, h))
        .collect();
    let idx_refs: Vec<(&CanonicalMessage, &str, &str)> = items
        .iter()
        .zip(expected_paths.iter())
        .map(|((m, h), p)| (m, h.as_str(), p.as_str()))
        .collect();
    pipeline.write_index_batch(&idx_refs).unwrap();

    // 2. Write Maildir independently
    let file_refs: Vec<(&CanonicalMessage, &str)> =
        items.iter().map(|(m, h)| (m, h.as_str())).collect();
    pipeline.write_file_batch(&file_refs).unwrap();

    // Verify every SQLite eml_path matches an actual file written by the independent Maildir sink!
    let guard = db.lock().unwrap();
    let mut stmt = guard
        .conn()
        .prepare("SELECT eml_path FROM messages")
        .unwrap();
    let db_paths: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(db_paths.len(), 50);
    for rel in &db_paths {
        assert!(!rel.is_empty());
        assert!(
            dir.join(rel).exists(),
            "Expected EML file at {:?}",
            dir.join(rel)
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_memory_mode_sync_to_disk_and_rehydrate() {
    let dir = std::env::temp_dir().join(format!("mymessages_mem_sync_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let disk_path = dir.join("messages.sqlite3");

    // 1. Start fresh in memory_mode and index 100 messages
    let mem_db = Arc::new(Mutex::new(
        Database::open_in_memory_from_disk(&disk_path).unwrap(),
    ));
    let items = make_sample_messages(100);
    {
        let mut guard = mem_db.lock().unwrap();
        let refs: Vec<(&CanonicalMessage, &str, &str)> =
            items.iter().map(|(m, h)| (m, h.as_str(), "")).collect();
        mymessages::index::index_messages_batch(guard.conn_mut(), &refs).unwrap();
    }

    // 2. Sync RAM -> disk atomically
    let (snap_ms, copy_ms, bytes) = Database::sync_to_disk(&mem_db, &disk_path).unwrap();
    assert!(bytes > 0);
    assert!(disk_path.exists());
    eprintln!(
        "[MEM_SYNC] 100 msgs -> {} bytes (snap={}ms copy={}ms)",
        bytes, snap_ms, copy_ms
    );

    // 3. Rehydrate a brand-new RAM DB from the synced disk file and verify search + count
    let restored = Database::open_in_memory_from_disk(&disk_path).unwrap();
    let count: i64 = restored
        .conn()
        .query_row("SELECT count(*) FROM messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 100);

    let results = mymessages::index::search_messages(
        restored.conn(),
        &mymessages::index::SearchQuery {
            query: String::new(),
            source: Some("whatsapp".into()),
            limit: Some(10),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(results.len(), 10);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_e2e_cross_host_media_path_remapping() {
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use mymessages::api::{create_router, state::AppState};
    use mymessages::models::CanonicalAttachment;
    use tower::ServiceExt;

    let dir = std::env::temp_dir().join(format!("mymessages_e2e_remap_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    let indexer_root = dir.join("host_nas").join("phone");
    let runner_root = dir.join("docker_mount").join("phone");
    let rel_file = "acct/whatsapp/Media/IMG-test.jpg";
    let indexer_file = indexer_root.join(rel_file);
    fs::create_dir_all(indexer_file.parent().unwrap()).unwrap();
    let payload = b"JPEG_BINARY_CONTENT_12345";
    fs::write(&indexer_file, payload).unwrap();

    // 1. Indexer stores message with host path `indexer_file`
    let db_path = dir.join("messages.sqlite3");
    let db = Database::open(&db_path).unwrap();
    let mut cfg = AppConfig::default();
    cfg.storages = vec![StorageEntry::new_sqlite("sqlite", &db_path)];
    let msg = CanonicalMessage {
        id: "remap_msg_1".into(),
        source: "whatsapp".into(),
        account: "acct".into(),
        conversation_id: "chat_1".into(),
        conversation_name: Some("Remap Chat".into()),
        is_group: false,
        sender: CanonicalParticipant {
            id: "u1".into(),
            name: Some("Alice".into()),
            phone_number: None,
        },
        recipients: vec![],
        timestamp: Utc::now(),
        body: Some("Photo".into()),
        attachments: vec![CanonicalAttachment::from_external(
            Some("IMG-test.jpg".into()),
            "image/jpeg".into(),
            indexer_file.clone(),
            payload.len() as u64,
            "sha_remap_1".into(),
        )],
        reply_to_id: None,
        is_from_me: false,
        raw_payload: serde_json::json!({}),
    };
    let hash = msg.compute_content_hash();
    {
        let mut db_mut = db;
        mymessages::index::index_messages_batch(db_mut.conn_mut(), &[(&msg, hash.as_str(), "")])
            .unwrap();
    }

    // 2. Simulate Runner (Docker) where the same files are mounted at `runner_root` instead of `indexer_root`
    fs::create_dir_all(runner_root.parent().unwrap()).unwrap();
    fs::rename(&indexer_root, &runner_root).unwrap();
    assert!(!indexer_file.exists());

    let mut runner_cfg = AppConfig::default();
    runner_cfg.storages = vec![StorageEntry::new_sqlite("sqlite", &db_path)];
    runner_cfg.external_media_path_mappings.insert(
        indexer_root.to_string_lossy().to_string(),
        runner_root.clone(),
    );

    let runner_db = Database::open(&db_path).unwrap();
    let att_id: String = runner_db
        .conn()
        .query_row("SELECT id FROM attachments LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let state = AppState::new(runner_db, dir.clone(), runner_cfg);
    let app = create_router(state, None);

    let resp = app
        .oneshot(
            Request::builder()
                .uri(format!("/v1/attachments/{}", att_id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&body[..], payload);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_e2e_hybrid_vector_search_and_validation() {
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use mymessages::api::{create_router, state::AppState};
    use mymessages::index::embeddings::LocalRustEmbeddingProvider;
    use mymessages::index::vector::backfill_embeddings_batch;
    use tower::ServiceExt;

    let mut db = Database::in_memory().unwrap();
    let msg = CanonicalMessage {
        id: "vec_e2e_1".into(),
        source: "whatsapp".into(),
        account: "acct".into(),
        conversation_id: "chat_vec".into(),
        conversation_name: Some("Vector Chat".into()),
        is_group: false,
        sender: CanonicalParticipant {
            id: "u1".into(),
            name: Some("Alice".into()),
            phone_number: None,
        },
        recipients: vec![],
        timestamp: Utc::now(),
        body: Some("Contrato de aluguel residencial".into()),
        attachments: vec![],
        reply_to_id: None,
        is_from_me: false,
        raw_payload: serde_json::json!({}),
    };
    let hash = msg.compute_content_hash();
    mymessages::index::index_messages_batch(db.conn_mut(), &[(&msg, hash.as_str(), "")]).unwrap();

    // 1. Disabled vector search + use_vector=true -> 400 Bad Request
    let disabled_state = AppState::new(
        Database::in_memory().unwrap(),
        std::env::temp_dir(),
        AppConfig::default(),
    );
    let app_disabled = create_router(disabled_state, None);
    let resp_bad = app_disabled
        .oneshot(
            Request::builder()
                .uri("/v1/search?query=contrato&use_vector=true")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);

    // 2. Enabled local vector search + backfill + hybrid merge_results=true -> 200 OK
    let provider = LocalRustEmbeddingProvider::new("local-minilm-384", 64);
    backfill_embeddings_batch(db.conn_mut(), &provider, 10).unwrap();
    let mut cfg = AppConfig::default();
    cfg.search.vector.enabled = true;
    cfg.search.vector.provider = "local".into();
    cfg.search.vector.model = "local-minilm-384".into();
    cfg.search.vector.dimensions = 64;
    let state = AppState::new(db, std::env::temp_dir(), cfg);
    let app = create_router(state, None);
    let resp_ok = app
        .oneshot(
            Request::builder()
                .uri("/v1/search?query=contrato&use_fts5=true&use_vector=true&merge_results=true")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_ok.status(), StatusCode::OK);
}

#[test]
fn test_e2e_embedding_toggle_lifecycle() {
    use mymessages::index::embeddings::create_embedding_provider;
    use mymessages::index::vector::backfill_embeddings_batch;

    let mut db = Database::in_memory().unwrap();
    let mut cfg = AppConfig::default();
    cfg.search.vector.provider = "local".into();
    cfg.search.vector.model = "local-minilm-384".into();
    cfg.search.vector.dimensions = 64;

    let make_msg = |id: &str, body: &str| CanonicalMessage {
        id: id.into(),
        source: "whatsapp".into(),
        account: "acct".into(),
        conversation_id: "chat_toggle".into(),
        conversation_name: Some("Toggle Chat".into()),
        is_group: false,
        sender: CanonicalParticipant {
            id: "u1".into(),
            name: Some("Bob".into()),
            phone_number: None,
        },
        recipients: vec![],
        timestamp: Utc::now(),
        body: Some(body.into()),
        attachments: vec![],
        reply_to_id: None,
        is_from_me: false,
        raw_payload: serde_json::json!({}),
    };

    // 1. Disabled: ingest 2 messages -> 0 embeddings
    cfg.search.vector.enabled = false;
    let m1 = make_msg("tog_1", "First message before embeddings");
    let m2 = make_msg("tog_2", "Second message before embeddings");
    let h1 = m1.compute_content_hash();
    let h2 = m2.compute_content_hash();
    mymessages::index::index_messages_batch(
        db.conn_mut(),
        &[(&m1, h1.as_str(), ""), (&m2, h2.as_str(), "")],
    )
    .unwrap();
    assert!(
        create_embedding_provider(&cfg.search.vector)
            .unwrap()
            .is_none()
    );
    let cnt: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM message_embeddings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(cnt, 0);

    // 2. Enabled: backfill -> 2 embeddings
    cfg.search.vector.enabled = true;
    let prov = create_embedding_provider(&cfg.search.vector)
        .unwrap()
        .unwrap();
    assert_eq!(
        backfill_embeddings_batch(db.conn_mut(), prov.as_ref(), 10).unwrap(),
        2
    );
    let cnt: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM message_embeddings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(cnt, 2);

    // 3. Disabled again: ingest 3rd message -> still 2 embeddings
    cfg.search.vector.enabled = false;
    let m3 = make_msg("tog_3", "Third message while disabled");
    let h3 = m3.compute_content_hash();
    mymessages::index::index_messages_batch(db.conn_mut(), &[(&m3, h3.as_str(), "")]).unwrap();
    assert!(
        create_embedding_provider(&cfg.search.vector)
            .unwrap()
            .is_none()
    );
    let cnt: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM message_embeddings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(cnt, 2);

    // 4. Re-enabled: backfill -> all 3 messages embedded
    cfg.search.vector.enabled = true;
    let prov2 = create_embedding_provider(&cfg.search.vector)
        .unwrap()
        .unwrap();
    assert_eq!(
        backfill_embeddings_batch(db.conn_mut(), prov2.as_ref(), 10).unwrap(),
        1
    );
    let cnt: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM message_embeddings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(cnt, 3);
}

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn test_e2e_separate_read_connection_and_readonly_mode() {
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use mymessages::api::{create_router, state::AppState};
    use tower::ServiceExt;

    let dir = std::env::temp_dir().join(format!("mymessages_e2e_wal_ro_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("messages.sqlite3");
    let db_uri = format!("file://{}?journal_mode=WAL", db_path.display());

    let mut db = Database::open(&db_uri).unwrap();
    let msg = CanonicalMessage {
        id: "wal_ro_1".into(),
        source: "whatsapp".into(),
        account: "acct".into(),
        conversation_id: "chat_wal".into(),
        conversation_name: Some("WAL Chat".into()),
        is_group: false,
        sender: CanonicalParticipant {
            id: "u1".into(),
            name: Some("Alice".into()),
            phone_number: None,
        },
        recipients: vec![],
        timestamp: Utc::now(),
        body: Some("Concurrent WAL read test".into()),
        attachments: vec![],
        reply_to_id: None,
        is_from_me: false,
        raw_payload: serde_json::json!({}),
    };
    let hash = msg.compute_content_hash();
    mymessages::index::index_messages_batch(db.conn_mut(), &[(&msg, hash.as_str(), "")]).unwrap();

    let mut cfg = AppConfig::default();
    cfg.storages = vec![StorageEntry::new_sqlite("sqlite", &db_uri)];
    cfg.ingestion.separate_read_connection = true;
    cfg.server.readonly = true;

    let state = AppState::new(db, dir.clone(), cfg);
    assert!(
        state.read_db.is_some(),
        "separate_read_connection should open read_db in WAL mode"
    );

    // Even if the write `db` mutex is held, `reader_db()` serves `/v1/search` and `/v1/stats`!
    let _write_guard = state.db.lock().unwrap();
    let app = create_router(state.clone(), None);
    let resp_search = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/search?query=Concurrent")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_search.status(), StatusCode::OK);

    let resp_stats = app
        .oneshot(
            Request::builder()
                .uri("/v1/stats")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_stats.status(), StatusCode::OK);

    let _ = fs::remove_dir_all(&dir);
}
