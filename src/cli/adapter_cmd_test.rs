//! Coverage for `adapter run` / `adapter list` CLI branches.

use super::*;
use crate::cli::AdapterCommands;
use crate::config::{StorageEntry, TelegramAdapterConfig, WaxumAdapterConfig};
use std::fs;

fn run_cmd(name: &str, cfg: &std::path::Path, path: Option<std::path::PathBuf>) -> AdapterCommands {
    AdapterCommands::Run {
        name: name.into(),
        config: Some(cfg.to_path_buf()),
        path,
        credentials: None,
        account: None,
        index_media_without_db: false,
    }
}

#[test]
fn test_adapter_run_folder_uback_and_unreachable_webhook_adapters() {
    let dir = std::env::temp_dir().join(format!("mymessages_adapter_cmd_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // A tiny UBack account with an SMS snapshot.
    let sms_dir = dir.join("uback/acct1/snapshots/sms");
    fs::create_dir_all(&sms_dir).unwrap();
    fs::write(
        sms_dir.join("sms.json"),
        r#"[{"address":"+5511999998888","body":"Oi adapter cmd","date":1730000000000,"type":1}]"#,
    )
    .unwrap();

    let db_path = dir.join("messages.sqlite3");
    let mut cfg = AppConfig::default();
    cfg.storages = vec![
        StorageEntry::new_maildir("maildir", dir.join("mail")),
        StorageEntry::new_sqlite("sqlite", &db_path),
    ];
    cfg.adapters.folder = Some(crate::config::FolderAdapterConfig {
        enabled: true,
        folder_path: "./tests/test_messages".into(),
        file_pattern: "*.json".into(),
    });
    cfg.adapters.uback = Some(crate::config::UbackAdapterConfig::default());
    // Unreachable services + missing tokens: the run must fail fast without network.
    cfg.adapters.waxum = Some(WaxumAdapterConfig {
        enabled: true,
        api_url: "http://127.0.0.1:1".into(),
        api_key_env: "MYMESSAGES_TEST_MISSING_TOKEN".into(),
        ..Default::default()
    });
    cfg.adapters.telegram = Some(TelegramAdapterConfig {
        enabled: true,
        mcp_url: "http://127.0.0.1:1/mcp".into(),
        token_env: "MYMESSAGES_TEST_MISSING_TOKEN".into(),
        ..Default::default()
    });
    let cfg_path = dir.join("mymessages.toml");
    cfg.save_to_file(&cfg_path).unwrap();

    // Folder adapter from the configured path.
    execute_adapter_command(run_cmd("folder", &cfg_path, None)).unwrap();
    // UBack adapter from an explicit path.
    execute_adapter_command(run_cmd("uback", &cfg_path, Some(dir.join("uback")))).unwrap();
    // Webhook-driven adapters without credentials fail (and print why upstream).
    assert!(execute_adapter_command(run_cmd("waxum", &cfg_path, None)).is_err());
    assert!(execute_adapter_command(run_cmd("telegram", &cfg_path, None)).is_err());
    // Other names fall through to the "start serve" hint.
    execute_adapter_command(run_cmd("evolution", &cfg_path, None)).unwrap();

    let _ = fs::remove_dir_all(&dir);
}
