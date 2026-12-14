use rusqlite::Connection;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use super::crypt15::tests::encrypt_crypt15_for_test;
use super::*;

fn create_synthetic_msgstore(path: &Path, chat_jid: &str, body: &str, media_rel: Option<&str>) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "
        CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
        CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
        CREATE TABLE message (
            _id INTEGER PRIMARY KEY, chat_row_id INTEGER, from_me INTEGER,
            key_id TEXT, sender_jid_row_id INTEGER, timestamp INTEGER, text_data TEXT
        );
        CREATE TABLE message_media (
            _id INTEGER PRIMARY KEY, message_row_id INTEGER, file_path TEXT,
            mime_type TEXT, media_name TEXT, media_caption TEXT,
            file_size INTEGER, media_duration INTEGER, file_hash TEXT
        );
        ",
    )
    .unwrap();

    conn.execute(
        "INSERT INTO jid (_id, raw_string) VALUES (1, ?1)",
        [chat_jid],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO chat (_id, jid_row_id, subject) VALUES (1, 1, NULL)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO message (_id, chat_row_id, from_me, key_id, sender_jid_row_id, timestamp, text_data)
         VALUES (1, 1, 0, 'WA_MSG_1', 1, 1740000000000, ?1)",
        [body],
    )
    .unwrap();

    if let Some(rel) = media_rel {
        let fname = rel.rsplit('/').next().unwrap_or("IMG.jpg");
        conn.execute(
            "INSERT INTO message_media (_id, message_row_id, file_path, mime_type, media_name, file_size, file_hash)
             VALUES (1, 1, ?1, 'image/jpeg', ?2, 12, 'hash_img_1')",
            [rel, fname],
        )
        .unwrap();
    }
}

fn create_synthetic_wa_db(path: &Path, jid: &str, display_name: &str) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE wa_contacts (_id INTEGER PRIMARY KEY, jid TEXT, display_name TEXT, number TEXT);",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO wa_contacts (_id, jid, display_name, number) VALUES (1, ?1, ?2, '+5511999990000')",
        [jid, display_name],
    )
    .unwrap();
}

#[test]
fn test_read_chat_subjects_from_msgstore() {
    let dir =
        std::env::temp_dir().join(format!("mymessages_uback_subjects_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // Modern schema: chat.jid_row_id -> jid.raw_string
    let db = dir.join("msgstore.db");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
         CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
         CREATE TABLE message_view_once_media (message_row_id INTEGER, state INTEGER);",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO jid (_id, raw_string) VALUES (1, '123@g.us')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO chat (_id, jid_row_id, subject) VALUES (1, 1, 'Friendly Group')",
        [],
    )
    .unwrap();
    drop(conn);
    let subjects = msgstore::read_chat_subjects(&db);
    assert_eq!(
        subjects.get("123@g.us").map(String::as_str),
        Some("Friendly Group")
    );

    // Legacy schema: chat.key_remote_jid
    let legacy = dir.join("legacy.db");
    let conn = Connection::open(&legacy).unwrap();
    conn.execute_batch(
        "CREATE TABLE chat (_id INTEGER PRIMARY KEY, key_remote_jid TEXT, subject TEXT);",
    )
    .unwrap();
    conn.execute("INSERT INTO chat (_id, key_remote_jid, subject) VALUES (1, '456@s.whatsapp.net', 'Legacy Chat')", []).unwrap();
    drop(conn);
    let subjects = msgstore::read_chat_subjects(&legacy);
    assert_eq!(
        subjects.get("456@s.whatsapp.net").map(String::as_str),
        Some("Legacy Chat")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_uback_multi_account_crypt15_zero_duplication() {
    let root = std::env::temp_dir().join(format!("mymessages_uback_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);

    let key_a = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let key_b = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    let acct_a = root.join("phone_alpha/whatsapp");
    fs::create_dir_all(acct_a.join("databases/2025/02")).unwrap();
    fs::create_dir_all(acct_a.join("backups/2025/02")).unwrap();
    fs::create_dir_all(acct_a.join("received/images/2025/02")).unwrap();

    let media_file = acct_a.join("received/images/2025/02/IMG-20250219-WA0001.jpg");
    fs::write(&media_file, b"fakejpegdata").unwrap();

    let raw_msg_a = root.join("tmp_msg_a.db");
    create_synthetic_msgstore(
        &raw_msg_a,
        "5511999990000@s.whatsapp.net",
        "Check this receipt photo",
        Some("Media/WhatsApp Images/IMG-20250219-WA0001.jpg"),
    );
    let enc_msg_a = encrypt_crypt15_for_test(
        &fs::read(&raw_msg_a).unwrap(),
        key_a,
        &[3u8; 16],
        true,
        false,
    );
    fs::write(
        acct_a.join("databases/2025/02/msgstore.db.crypt15"),
        enc_msg_a,
    )
    .unwrap();

    let raw_wa_a = root.join("tmp_wa_a.db");
    create_synthetic_wa_db(&raw_wa_a, "5511999990000@s.whatsapp.net", "Alice Contact");
    let enc_wa_a = encrypt_crypt15_for_test(
        &fs::read(&raw_wa_a).unwrap(),
        key_a,
        &[4u8; 16],
        false,
        true,
    );
    fs::write(acct_a.join("backups/2025/02/wa.db.crypt15"), enc_wa_a).unwrap();

    let acct_b = root.join("phone_beta/whatsapp");
    fs::create_dir_all(acct_b.join("databases/2025/03")).unwrap();
    let raw_msg_b = root.join("tmp_msg_b.db");
    create_synthetic_msgstore(
        &raw_msg_b,
        "5511888880000@s.whatsapp.net",
        "Second account message",
        None,
    );
    let enc_msg_b = encrypt_crypt15_for_test(
        &fs::read(&raw_msg_b).unwrap(),
        key_b,
        &[5u8; 12],
        false,
        false,
    );
    fs::write(
        acct_b.join("databases/2025/03/msgstore.db.crypt15"),
        enc_msg_b,
    )
    .unwrap();

    let mut cred_map = HashMap::new();
    cred_map.insert("WHATSAPP_64DIGI_phone_alpha".into(), key_a.into());
    cred_map.insert("WHATSAPP_64DIGI_phone_beta".into(), key_b.into());
    let creds = CredentialsStore::from_map(cred_map);

    let adapter = UbackAdapter::new(root.clone(), creds, Vec::new(), false);
    let summary = adapter.scan_all().unwrap();

    assert_eq!(summary.accounts_scanned, vec!["phone_alpha", "phone_beta"]);
    assert_eq!(summary.messages.len(), 2);

    let m_a = summary
        .messages
        .iter()
        .find(|m| m.account == "phone_alpha")
        .unwrap();
    assert_eq!(m_a.source, "whatsapp");
    assert_eq!(m_a.conversation_name.as_deref(), Some("Alice Contact"));
    assert_eq!(m_a.attachments.len(), 1);
    assert!(m_a.attachments[0].is_external());
    assert!(m_a.attachments[0].data.is_empty());
    assert_eq!(
        m_a.attachments[0].external_path.as_deref(),
        Some(media_file.as_path())
    );

    let m_b = summary
        .messages
        .iter()
        .find(|m| m.account == "phone_beta")
        .unwrap();
    assert_eq!(m_b.body.as_deref(), Some("Second account message"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_uback_media_only_mode_without_db() {
    let root =
        std::env::temp_dir().join(format!("mymessages_uback_mediaonly_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);

    let sent_dir = root.join("device_only/whatsapp/sent/documents/2025/05");
    fs::create_dir_all(&sent_dir).unwrap();
    let pdf = sent_dir.join("invoice.pdf");
    fs::write(&pdf, b"%PDF-1.4").unwrap();

    let adapter = UbackAdapter::new(root.clone(), CredentialsStore::default(), Vec::new(), true);
    let summary = adapter.scan_all().unwrap();
    assert_eq!(summary.messages.len(), 1);
    assert_eq!(summary.messages[0].account, "device_only");
    assert!(summary.messages[0].is_from_me);
    assert_eq!(
        summary.messages[0].attachments[0].external_path.as_deref(),
        Some(pdf.as_path())
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_uback_incremental_sqlite_deltas_with_optional_tables() {
    let root = std::env::temp_dir().join(format!("mymessages_uback_deltas_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);

    let acct = root.join("phone_delta/whatsapp");
    fs::create_dir_all(acct.join("deltas/2026/01")).unwrap();
    fs::create_dir_all(acct.join("deltas/2026/02")).unwrap();
    fs::create_dir_all(acct.join("received/images/2026/02")).unwrap();

    // Delta 1: text-only delta WITHOUT message_media table (matches UBack Option 1A)
    let delta1 = acct.join("deltas/2026/01/msgstore_delta_20260115_1_10.db");
    let conn1 = Connection::open(&delta1).unwrap();
    conn1.execute_batch(
        "CREATE TABLE delta_meta (scope TEXT, source_file TEXT, exported_at_ms INT, from_row_id INT, to_row_id INT, message_count INT, message_table TEXT);
         CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
         CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
         CREATE TABLE message_view_once_media (message_row_id INTEGER, state INTEGER);
         CREATE TABLE message (_id INTEGER PRIMARY KEY, chat_row_id INTEGER, from_me INTEGER, key_id TEXT, sender_jid_row_id INTEGER, timestamp INTEGER, text_data TEXT);
         INSERT INTO jid VALUES (1, '5511000999@s.whatsapp.net');
         INSERT INTO chat VALUES (1, 1, 'Delta Chat');
         INSERT INTO message VALUES (1, 1, 0, 'DELTA_MSG_1', 1, 1768435200000, 'Archived message later deleted on phone');
         INSERT INTO message VALUES (2, 1, 0, 'VIEW_ONCE_MSG', 1, 1768435300000, NULL);
         INSERT INTO message_view_once_media VALUES (2, 2);",
    ).unwrap();
    drop(conn1);

    // Delta 2: newer delta WITH media linked to received/images/2026/02/
    let img_path = acct.join("received/images/2026/02/IMG-20260201-WA0002.jpg");
    fs::write(&img_path, b"delta_img_bytes").unwrap();
    let delta2 = acct.join("deltas/2026/02/msgstore_delta_20260201_11_20.db");
    create_synthetic_msgstore(
        &delta2,
        "5511000999@s.whatsapp.net",
        "Newer delta photo",
        Some("Media/WhatsApp Images/IMG-20260201-WA0002.jpg"),
    );

    let adapter = UbackAdapter::new(root.clone(), CredentialsStore::default(), vec![], false);
    let summary = adapter.scan_all().unwrap();
    assert_eq!(summary.accounts_scanned, vec!["phone_delta"]);
    // 2 normal messages + the view-once stub (kept, flagged, no media).
    assert_eq!(summary.messages.len(), 3);
    assert!(
        summary
            .messages
            .iter()
            .any(|m| m.body.as_deref() == Some("Archived message later deleted on phone"))
    );

    let view_once = summary
        .messages
        .iter()
        .find(|m| m.id == "VIEW_ONCE_MSG")
        .expect("view-once stub is kept");
    assert_eq!(view_once.raw_payload["view_once"], true);
    assert!(view_once.body.is_none());
    assert!(view_once.attachments.is_empty());

    let m2 = summary
        .messages
        .iter()
        .find(|m| m.body.as_deref() == Some("Newer delta photo"))
        .unwrap();
    assert_eq!(m2.attachments.len(), 1);
    assert_eq!(
        m2.attachments[0].external_path.as_deref(),
        Some(img_path.as_path())
    );
    assert!(m2.attachments[0].data.is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_read_message_extras_quoted_reactions_polls_calls_flags() {
    use crate::models::CanonicalParticipant;
    let dir = std::env::temp_dir().join(format!("mymessages_uback_extras_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("msgstore.db");
    let conn = Connection::open(&db_path).unwrap();
    conn.execute_batch(
        "CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
         CREATE TABLE message (_id INTEGER PRIMARY KEY, key_id TEXT, starred INTEGER DEFAULT 0, status INTEGER);
         CREATE TABLE message_quoted (message_row_id INTEGER, key_id TEXT);
         CREATE TABLE message_edit_info (message_row_id INTEGER, edited_timestamp INTEGER);
         CREATE TABLE message_revoked (message_row_id INTEGER, revoked_key_id TEXT);
         CREATE TABLE message_add_on (_id INTEGER PRIMARY KEY, parent_message_row_id INTEGER, sender_jid_row_id INTEGER, timestamp INTEGER, key_id TEXT);
         CREATE TABLE message_add_on_reaction (message_add_on_row_id INTEGER, reaction TEXT);
         CREATE TABLE message_poll_option (_id INTEGER PRIMARY KEY, message_row_id INTEGER, option_name TEXT, vote_total INTEGER);
         CREATE TABLE call_log (_id INTEGER PRIMARY KEY, call_result INTEGER, duration INTEGER, video_call INTEGER);
         CREATE TABLE message_call_log (message_row_id INTEGER, call_log_row_id INTEGER);
         CREATE TABLE message_system (message_row_id INTEGER, action_type INTEGER);
         CREATE TABLE receipt_user (message_row_id INTEGER, receipt_user_jid_row_id INTEGER, receipt_timestamp INTEGER, read_timestamp INTEGER, played_timestamp INTEGER);
         CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
         CREATE TABLE message_view_once_media (message_row_id INTEGER, state INTEGER);
         INSERT INTO jid VALUES (1, '5511999990000@s.whatsapp.net');
         INSERT INTO chat (_id, jid_row_id, subject) VALUES (1, 1, 'Friendly Chat');
         INSERT INTO message (_id, key_id, starred, status) VALUES (1, 'KEY1', 1, 0), (2, 'KEY2', 0, 13), (3, 'KEY3', 0, 0), (4, 'REACTION_KEY', 0, 0), (5, 'VIEW_ONCE_KEY', 0, 0);
         INSERT INTO message_view_once_media VALUES (5, 2);
         INSERT INTO message_quoted VALUES (2, 'KEY1');
         INSERT INTO message_edit_info VALUES (1, 1700000000);
         INSERT INTO message_revoked VALUES (2, 'KEY1');
         INSERT INTO message_add_on VALUES (10, 1, 1, 1700000001, 'REACTION_KEY'), (11, 3, 1, 1700000002, 'KEY3');
         INSERT INTO message_add_on_reaction VALUES (10, 'thumbs'), (11, 'heart');
         INSERT INTO message_poll_option VALUES (1, 2, 'Yes', 3), (2, 2, 'No', 1);
         INSERT INTO call_log VALUES (1, 4, 42, 1);
         INSERT INTO message_call_log VALUES (1, 1);
         INSERT INTO message_system VALUES (2, 7);
         INSERT INTO receipt_user VALUES (1, 100, 1700000100, 1700000200, 0), (1, 101, 1700000101, 1700000201, 1700000300);",
    )
    .unwrap();
    drop(conn);

    let base = |id: &str| CanonicalMessage {
        id: id.into(),
        source: "whatsapp".into(),
        account: "acct".into(),
        conversation_id: "chat".into(),
        conversation_name: None,
        is_group: false,
        sender: CanonicalParticipant {
            id: "s".into(),
            name: None,
            phone_number: None,
        },
        recipients: vec![],
        timestamp: chrono::Utc::now(),
        body: Some("oi".into()),
        attachments: vec![],
        reply_to_id: None,
        is_from_me: false,
        raw_payload: serde_json::json!({"adapter": "uback"}),
    };

    let conn =
        Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let extras = msgstore::read_message_extras(&conn);
    let reaction_keys = msgstore::read_reaction_key_ids(&conn);
    // KEY3's message row IS the add-on's parent (a real message that got a
    // reaction) - only the standalone reaction copy is prunable.
    assert!(reaction_keys.contains("REACTION_KEY"));
    assert!(!reaction_keys.contains("KEY3"));
    assert_eq!(reaction_keys.len(), 1);
    assert!(!extras.is_empty());

    // A delta context reads names, LID pairs and extras with one open.
    let ctx = msgstore::read_delta_context(&db_path);
    assert_eq!(
        ctx.chat_names
            .get("5511999990000@s.whatsapp.net")
            .map(String::as_str),
        Some("Friendly Chat")
    );
    let mut merged = msgstore::MessageExtras::default();
    merged.merge(ctx.extras);
    assert!(merged.view_once_keys().contains("VIEW_ONCE_KEY"));
    assert!(merged.message_keys().contains(&"VIEW_ONCE_KEY".to_string()));
    let mut m1 = base("KEY1");
    // Receipts are only aggregated for the full msgstore (the delta context
    // skips them), so apply the full extras here.
    extras.apply(&mut m1);
    assert_eq!(m1.raw_payload["starred"], true);
    assert_eq!(m1.raw_payload["edited"], true);
    assert_eq!(m1.raw_payload["edited_at"], 1700000000);
    assert_eq!(m1.raw_payload["receipts.delivered_at"], 1700000101);
    assert_eq!(m1.raw_payload["receipts.read_at"], 1700000201);
    assert_eq!(m1.raw_payload["receipts.played_at"], 1700000300);
    assert_eq!(m1.raw_payload["receipts.read_by"], 2);
    assert_eq!(m1.raw_payload["status"], 0);
    merged.apply(&mut m1);
    assert_eq!(m1.raw_payload["reactions"][0]["reaction"], "thumbs");
    assert_eq!(
        m1.raw_payload["reactions"][0]["sender"],
        "5511999990000@s.whatsapp.net"
    );
    assert_eq!(m1.raw_payload["call"]["duration"], 42);
    assert_eq!(m1.raw_payload["call"]["video"], true);
    assert_eq!(m1.raw_payload["adapter"], "uback");

    let mut m2 = base("KEY2");
    extras.apply(&mut m2);
    assert_eq!(m2.reply_to_id.as_deref(), Some("KEY1"));
    assert_eq!(m2.raw_payload["revoked"], true);
    assert_eq!(m2.raw_payload["poll_options"][0]["option"], "Yes");
    assert_eq!(m2.raw_payload["poll_options"][0]["votes"], 3);
    assert_eq!(m2.raw_payload["system_action"], 7);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_uback_sms_snapshots() {
    let root = std::env::temp_dir().join(format!("mymessages_uback_sms_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);

    let sms_dir = root.join("phone_sms/snapshots/sms/2026/02");
    let contacts_dir = root.join("phone_sms/snapshots/contacts/2026/02");
    fs::create_dir_all(&sms_dir).unwrap();
    fs::create_dir_all(&contacts_dir).unwrap();
    fs::write(
        contacts_dir.join("contacts_20260220.vcf"),
        "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Alice Smith\r\nTEL:+55 11 99999-1111\r\nEND:VCARD\r\n",
    )
    .unwrap();
    fs::write(
        sms_dir.join("sms_20260220.json"),
        serde_json::json!([
            { "address": "+5511999991111", "body": "Your verification code is 1234", "dateMs": 1740000000000i64, "type": 1 },
            { "address": "+5511999991111", "body": "Thanks, got it!", "dateMs": 1740000060000i64, "type": 2 }
        ])
        .to_string(),
    )
    .unwrap();

    let adapter = UbackAdapter::new(root.clone(), CredentialsStore::default(), vec![], false);
    let summary = adapter.scan_all().unwrap();
    assert_eq!(summary.accounts_scanned, vec!["phone_sms"]);
    assert_eq!(summary.messages.len(), 2);
    assert_eq!(summary.messages[0].source, "sms");
    assert_eq!(summary.messages[0].account, "phone_sms");
    assert_eq!(
        summary.messages[0].conversation_name.as_deref(),
        Some("Alice Smith")
    );
    assert!(summary.messages[0].is_from_me);
    assert_eq!(
        summary.messages[1].sender.name.as_deref(),
        Some("Alice Smith")
    );
    assert!(!summary.messages[1].is_from_me);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_waxum_service_backup_is_a_deduplicated_source() {
    let root =
        std::env::temp_dir().join(format!("mymessages_uback_waxum_src_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let acct = root.join("device_one");
    fs::create_dir_all(acct.join("whatsapp")).unwrap();
    let waxum_dir = acct.join("services/waxum/20261214_000234");
    fs::create_dir_all(&waxum_dir).unwrap();

    // Same message key exists in the WhatsApp delta and in waxum's database.
    let conn = Connection::open(waxum_dir.join("waxum.db")).unwrap();
    conn.execute_batch(
        "CREATE TABLE sessions (id TEXT PRIMARY KEY, phone_number TEXT);
         CREATE TABLE contacts (jid TEXT, phone TEXT, lid_jid TEXT, full_name TEXT, push_name TEXT);
         CREATE TABLE messages (id INTEGER PRIMARY KEY, message_id TEXT, session_id TEXT,
            chat_jid TEXT, sender_jid TEXT, direction TEXT, msg_type TEXT, body TEXT, msg_timestamp TEXT,
            direct_path TEXT, media_key TEXT, file_sha256 TEXT, file_enc_sha256 TEXT);
         INSERT INTO sessions VALUES ('bob', '5511999990000');
         INSERT INTO contacts VALUES ('5511888880000@s.whatsapp.net', '5511888880000', '999@lid', 'Alice', NULL);
         INSERT INTO messages (message_id, session_id, chat_jid, sender_jid, direction, msg_type, body, msg_timestamp)
           VALUES ('SHARED_KEY', 'bob', '5511888880000@s.whatsapp.net', '5511888880000@s.whatsapp.net', 'in', 'text', 'from waxum db', '2026-12-13 10:00:00'),
                  ('WAXUM_ONLY', 'bob', '5511888880000@s.whatsapp.net', '5511888880000@s.whatsapp.net', 'in', 'text', 'only in waxum', '2026-12-13 10:01:00');",
    )
    .unwrap();
    drop(conn);

    // A WhatsApp delta carrying SHARED_KEY too.
    let wa = acct.join("whatsapp");
    fs::create_dir_all(wa.join("deltas/2026/12")).unwrap();
    let delta = wa.join("deltas/2026/12/msgstore_delta_20261214_1_10.db");
    let conn = Connection::open(&delta).unwrap();
    conn.execute_batch(
        "CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
         CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
         CREATE TABLE message (_id INTEGER PRIMARY KEY, chat_row_id INTEGER, from_me INTEGER, key_id TEXT, sender_jid_row_id INTEGER, timestamp INTEGER, text_data TEXT);
         INSERT INTO jid VALUES (1, '5511888880000@s.whatsapp.net');
         INSERT INTO chat VALUES (1, 1, 'Alice');
         INSERT INTO message VALUES (1, 1, 0, 'SHARED_KEY', 1, 1768435200000, 'from whatsapp delta');",
    )
    .unwrap();
    drop(conn);

    let mut accounts = crate::config::AccountsConfig::default();
    // The waxum session belongs to the same vault account as the backup folder,
    // so the shared message key resolves to one canonical id.
    accounts.identities.insert(
        "bob".into(),
        crate::config::IdentityMapping {
            account: Some("device_one".into()),
            phone: Some("5511999990000".into()),
        },
    );
    let adapter = UbackAdapter::new(root.clone(), CredentialsStore::default(), vec![], false)
        .with_accounts(accounts)
        .with_waxum_backups(true);
    let summary = adapter.scan_all().unwrap();

    // SHARED_KEY stored once (WhatsApp delta wins), WAXUM_ONLY recovered from waxum.
    let ids: Vec<&str> = summary.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids.iter().filter(|id| **id == "SHARED_KEY").count(),
        1,
        "{ids:?}"
    );
    assert!(ids.contains(&"WAXUM_ONLY"), "{ids:?}");
    let waxum_only = summary
        .messages
        .iter()
        .find(|m| m.id == "WAXUM_ONLY")
        .unwrap();
    assert_eq!(waxum_only.account, "device_one");
    assert_eq!(waxum_only.raw_payload["capture"], "backup");

    // Disabled -> waxum database is ignored.
    let adapter_off = UbackAdapter::new(root.clone(), CredentialsStore::default(), vec![], false)
        .with_accounts(crate::config::AccountsConfig::default())
        .with_waxum_backups(false);
    let summary_off = adapter_off.scan_all().unwrap();
    assert!(!summary_off.messages.iter().any(|m| m.id == "WAXUM_ONLY"));

    let _ = fs::remove_dir_all(&root);
}
