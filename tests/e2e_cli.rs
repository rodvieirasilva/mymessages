//! Black-box CLI contract tests: spawn the compiled binary and assert exit
//! codes, stdout and clean stderr (see the CLI engineering checklist).

use mymessages::index::{Database, index_message};
use mymessages::models::{CanonicalMessage, CanonicalParticipant};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_mymessages")
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_config(dir: &std::path::Path, db_path: &std::path::Path) -> std::path::PathBuf {
    let cfg = dir.join("mymessages.toml");
    std::fs::write(
        &cfg,
        format!(
            "[[storages]]\nname = \"sqlite\"\ntype = \"sqlite\"\nenabled = true\npath = {:?}\n",
            db_path.to_string_lossy()
        ),
    )
    .unwrap();
    cfg
}

fn seed_vault(db_path: &std::path::Path) {
    let mut db = Database::open(db_path).unwrap();
    let msg = CanonicalMessage {
        id: "cli_msg_1".into(),
        source: "whatsapp".into(),
        account: "acct".into(),
        conversation_id: "chat_1".into(),
        conversation_name: Some("Alice".into()),
        is_group: false,
        sender: CanonicalParticipant {
            id: "u1".into(),
            name: Some("Alice".into()),
            phone_number: None,
        },
        recipients: vec![],
        timestamp: chrono::DateTime::from_timestamp(1_797_000_000, 0).unwrap(),
        body: Some("hello from the cli contract test".into()),
        attachments: vec![],
        reply_to_id: None,
        is_from_me: false,
        raw_payload: serde_json::json!({}),
    };
    index_message(db.conn_mut(), &msg, "cli_hash_1", "mail/x.eml").unwrap();
}

#[test]
fn test_cli_version_help_and_usage_errors() {
    // --version carries version + build metadata (UTC timestamp, commit).
    let out = Command::new(bin()).arg("--version").output().unwrap();
    assert!(out.status.success());
    let version = String::from_utf8_lossy(&out.stdout);
    assert!(version.contains(env!("CARGO_PKG_VERSION")), "{version}");
    assert!(version.contains("UTC"), "{version}");
    assert!(version.contains(env!("MYMESSAGES_GIT_SHA")), "{version}");
    assert!(out.stderr.is_empty());

    // --help documents the main commands.
    let out = Command::new(bin()).arg("--help").output().unwrap();
    assert!(out.status.success());
    let help = String::from_utf8_lossy(&out.stdout);
    for cmd in [
        "serve",
        "search",
        "mcp",
        "adapter",
        "storage",
        "stats",
        "update",
        "repair-timestamps",
    ] {
        assert!(help.contains(cmd), "help is missing {cmd}: {help}");
    }

    // Long --version includes the project URL for traceability.
    let out = Command::new(bin()).arg("--version").output().unwrap();
    assert!(out.status.success());
    let long_version = String::from_utf8_lossy(&out.stdout);
    assert!(
        long_version.contains("github.com/rodvieirasilva/mymessages"),
        "{long_version}"
    );

    // Shell completions and the man page are generated from the same CLI definition.
    let out = Command::new(bin())
        .args(["completions", "bash"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("mymessages"));
    let out = Command::new(bin()).arg("man").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains(".TH mymessages"));

    // Invalid usage exits with code 2 and a message on stderr.
    let out = Command::new(bin()).arg("not-a-command").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(!out.stderr.is_empty());
    assert!(out.stdout.is_empty());
}

#[test]
fn test_cli_storage_stats_search_json_and_repair() {
    let dir = temp_dir("mymessages_cli_e2e");
    let db_path = dir.join("messages.sqlite3");
    let cfg = write_config(&dir, &db_path);

    // Missing database is reported on stdout with exit 0.
    let out = Command::new(bin())
        .args(["stats", "--config", cfg.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("No database found"));

    seed_vault(&db_path);

    // storage list
    let out = Command::new(bin())
        .args(["storage", "list", "--config", cfg.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("sqlite"));

    // stats on a populated vault
    let out = Command::new(bin())
        .args(["stats", "--config", cfg.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success());
    let stats = String::from_utf8_lossy(&out.stdout);
    assert!(stats.contains("Total Messages"), "{stats}");

    // search --json is valid JSON with the seeded message
    let out = Command::new(bin())
        .args([
            "search",
            "hello",
            "--json",
            "--config",
            cfg.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json.as_array().unwrap().len(), 1);
    assert_eq!(json[0]["account"], "acct");

    // repair-timestamps --dry-run reports the millisecond row without changing it
    {
        let db = Database::open(&db_path).unwrap();
        db.conn()
            .execute("UPDATE messages SET timestamp = 1797000000000", [])
            .unwrap();
    }
    let out = Command::new(bin())
        .args([
            "repair-timestamps",
            "--config",
            cfg.to_str().unwrap(),
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 message(s)"));

    let out = Command::new(bin())
        .args(["repair-timestamps", "--config", cfg.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Repaired 1"));
    let db = Database::open(&db_path).unwrap();
    let ts: i64 = db
        .conn()
        .query_row("SELECT timestamp FROM messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ts, 1_797_000_000);

    let _ = std::fs::remove_dir_all(&dir);
}
