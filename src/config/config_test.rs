use super::*;
use std::fs;
use std::path::PathBuf;

#[test]
fn test_config_storage_list() {
    let cfg = AppConfig::default();
    assert_eq!(cfg.storages.len(), 2);
    assert!(cfg.is_storage_enabled("maildir"));
    assert!(cfg.is_storage_enabled("sqlite"));

    let maildir_path = cfg.get_storage_path("maildir");
    assert_eq!(maildir_path, Some(PathBuf::from("./data/mail")));

    let toml_str = toml::to_string_pretty(&cfg).unwrap();
    assert!(toml_str.contains("[[storages]]"));
    assert!(toml_str.contains("name = \"maildir\""));

    let parsed: AppConfig = toml::from_str(&toml_str).unwrap();
    assert_eq!(cfg, parsed);
}

#[test]
fn test_config_save_and_load() {
    let temp_file = std::env::temp_dir().join(format!("test_cfg_list_{}.toml", std::process::id()));
    let mut cfg = AppConfig::default();
    cfg.storages.push(StorageEntry {
        name: "backup_maildir".into(),
        storage_type: StorageType::Maildir,
        enabled: false,
        path: "./backup/mail".into(),
    });
    cfg.save_to_file(&temp_file).unwrap();

    let loaded = AppConfig::load_from_file(&temp_file).unwrap();
    assert_eq!(loaded.storages.len(), 3);
    assert!(!loaded.is_storage_enabled("backup_maildir"));

    let _ = fs::remove_file(temp_file);
}

#[test]
fn test_external_media_path_remapping() {
    let mut cfg = AppConfig::default();
    cfg.external_media_path_mappings.insert(
        "/home/host/NAS/phone".to_string(),
        PathBuf::from("/data/phone"),
    );
    let mapped =
        cfg.resolve_external_media_path(Path::new("/home/host/NAS/phone/acct/whatsapp/IMG-1.jpg"));
    assert_eq!(mapped, PathBuf::from("/data/phone/acct/whatsapp/IMG-1.jpg"));
    assert!(
        cfg.allowed_media_roots()
            .contains(&PathBuf::from("/data/phone"))
    );
}

#[test]
fn test_waxum_telegram_config_and_identity_mapping() {
    let toml_str = r#"
[adapters.waxum]
enabled = true
webhook_path = "/v1/webhook/waxum"
api_url = "http://waxum.home.arpa"
api_key_env = "WAXUM_SUPERADMIN_TOKEN"
webhook_secret_env = "WAXUM_WEBHOOK_SECRET"
register_webhook = true
webhook_base_url = "http://mymessages.home.arpa"

[adapters.waxum.history]
enabled = true
days = 30
batch_size = 200
poll_interval_seconds = 300

[adapters.waxum.sessions.bob]
account = "phone_a"
media_dir = "./data/media/bob"

[adapters.waxum.sessions.backup]
media_dir = "./data/media/backup"
enabled = false

[adapters.telegram]
enabled = true
mcp_url = "http://telegram.home.arpa/mcp"
token_env = "TELEGRAM_MCP_HTTP_TOKEN"
media_dir = "./data/media/telegram"

[adapters.telegram.history]
enabled = true
days = 7
batch_size = 50
chats = ["8612105618"]

[accounts.identities.bob]
account = "phone_a"
phone = "5511999990000"
"#;
    let cfg: AppConfig = toml::from_str(&format!("{}\n{}", minimal_storages(), toml_str)).unwrap();
    let waxum = cfg.adapters.waxum.as_ref().unwrap();
    assert!(waxum.enabled);
    assert_eq!(waxum.history.days, 30);
    assert_eq!(waxum.history.batch_size, 200);
    assert_eq!(waxum.sessions.len(), 2);
    assert_eq!(waxum.sessions["bob"].account.as_deref(), Some("phone_a"));
    assert!(!crate::sync::waxum_sync::session_enabled(waxum, "backup"));
    assert!(crate::sync::waxum_sync::session_enabled(waxum, "bob"));
    assert!(
        cfg.allowed_media_roots()
            .contains(&PathBuf::from("./data/media/backup"))
    );
    let tg = cfg.adapters.telegram.as_ref().unwrap();
    assert_eq!(tg.history.chats, vec!["8612105618".to_string()]);
    assert!(
        cfg.allowed_media_roots()
            .contains(&PathBuf::from("./data/media/telegram"))
    );

    // Session/phone equivalence resolution.
    assert_eq!(cfg.accounts.resolve_account("bob", None), "phone_a");
    assert_eq!(
        cfg.accounts
            .resolve_account("unknown", Some("+55 11 99999-0000")),
        "phone_a"
    );
    assert_eq!(cfg.accounts.resolve_account("unknown", None), "unknown");
    // Upstream account names are matched case-insensitively.
    assert_eq!(cfg.accounts.resolve_account("BOB", None), "phone_a");
    assert_eq!(cfg.accounts.resolve_account("Bob", None), "phone_a");
    assert_eq!(
        cfg.accounts.resolve_phone("bob", None).as_deref(),
        Some("5511999990000")
    );
    assert_eq!(
        cfg.accounts
            .resolve_phone("x", Some("5511999990000@s.whatsapp.net"))
            .as_deref(),
        Some("5511999990000")
    );
}

fn minimal_storages() -> &'static str {
    r#"
[[storages]]
name = "sqlite"
type = "sqlite"
enabled = true
path = ":memory:"
"#
}
