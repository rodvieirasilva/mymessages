use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use super::CredentialsStore;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EvolutionAdapterConfig {
    pub enabled: bool,
    pub webhook_path: String,
}

impl Default for EvolutionAdapterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            webhook_path: "/api/v1/webhook/evolution".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FolderAdapterConfig {
    pub enabled: bool,
    pub folder_path: PathBuf,
    pub file_pattern: String,
}

impl Default for FolderAdapterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            folder_path: "./tests/test_messages".into(),
            file_pattern: "*.json".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WahaAdapterConfig {
    pub enabled: bool,
    pub webhook_path: String,
    pub api_url: String,
    pub api_key: Option<String>,
}

impl Default for WahaAdapterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            webhook_path: "/api/v1/webhook/waha".into(),
            api_url: "http://127.0.0.1:8768".into(),
            api_key: None,
        }
    }
}

fn default_poll_interval() -> u64 {
    30
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct UbackAdapterConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub backup_root: PathBuf,
    #[serde(default)]
    pub credentials_file: Option<PathBuf>,
    #[serde(default)]
    pub accounts: Vec<String>,
    #[serde(default)]
    pub index_media_without_db: bool,
    #[serde(default = "default_poll_interval")]
    pub poll_interval_seconds: u64,
    /// After each scan, re-apply rich metadata (quotes, reactions, edits...) to
    /// messages from the last N days that are missing it (`0` disables).
    #[serde(default = "default_metadata_backfill_days")]
    pub metadata_backfill_days: u64,
    /// Also read UBack backups of the waxum gateway database
    /// (`<account>/services/waxum/*/waxum.db`) as a message source.
    #[serde(default = "default_true")]
    pub read_waxum_backups: bool,
}

fn default_metadata_backfill_days() -> u64 {
    30
}

/// How much history a pull-based adapter backfills, and how often.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistorySyncConfig {
    /// Pull stored history from the upstream API/MCP server.
    #[serde(default)]
    pub enabled: bool,
    /// Only pull messages newer than this many days (0 = everything upstream has).
    #[serde(default = "default_history_days")]
    pub days: u64,
    /// Messages fetched per upstream page.
    #[serde(default = "default_history_batch_size")]
    pub batch_size: usize,
    /// Seconds between history sync passes (`0` runs once at startup).
    #[serde(default = "default_poll_interval")]
    pub poll_interval_seconds: u64,
    /// Upstream sessions/accounts to pull from (empty = all discovered).
    #[serde(default)]
    pub accounts: Vec<String>,
    /// Chat ids to pull for adapters that cannot list chats (telegram bots).
    /// Empty = discover from already-indexed conversations.
    #[serde(default)]
    pub chats: Vec<String>,
    /// Safe margin: re-process this many messages behind the stored cursor on
    /// every pass. Duplicates are skipped by id/hash dedup, so a small overlap
    /// protects against a message lost between indexing and cursor commit.
    #[serde(default = "default_overlap")]
    pub overlap: usize,
}

fn default_history_days() -> u64 {
    7
}

fn default_history_batch_size() -> usize {
    100
}

fn default_overlap() -> usize {
    20
}

impl Default for HistorySyncConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            days: default_history_days(),
            batch_size: default_history_batch_size(),
            poll_interval_seconds: default_poll_interval(),
            accounts: Vec::new(),
            chats: Vec::new(),
            overlap: default_overlap(),
        }
    }
}

/// Per-session override so a multi-session waxum can route each session to its
/// own vault account and media destination.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WaxumSessionConfig {
    /// Canonical vault account for this session (overrides `[accounts.identities]`).
    pub account: Option<String>,
    /// Media destination for this session (overrides `[adapters.waxum] media_dir`).
    pub media_dir: Option<PathBuf>,
    /// `Some(false)` skips this session entirely.
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WaxumAdapterConfig {
    pub enabled: bool,
    pub webhook_path: String,
    pub api_url: String,
    /// Env var (or credentials file key) holding the superadmin bearer token.
    #[serde(default = "default_waxum_api_key_env")]
    pub api_key_env: String,
    /// Literal superadmin bearer token; takes precedence over `api_key_env`.
    /// Use it where env vars are unavailable (e.g. a Windows service).
    #[serde(default)]
    pub api_key: Option<String>,
    /// Env var holding the HMAC secret shared with waxum's webhook config.
    #[serde(default)]
    pub webhook_secret_env: Option<String>,
    /// Literal HMAC secret; takes precedence over `webhook_secret_env`.
    #[serde(default)]
    pub webhook_secret: Option<String>,
    /// Register the webhook on every configured session at startup.
    #[serde(default = "default_true")]
    pub register_webhook: bool,
    #[serde(default)]
    pub history: HistorySyncConfig,
    /// Download media referenced by history messages (needs a reachable waxum API).
    #[serde(default = "default_true")]
    pub download_media: bool,
    /// Chat JIDs skipped by history sync and webhooks (`status@broadcast` is always skipped).
    #[serde(default = "default_ignored_chats")]
    pub ignored_chats: Vec<String>,
    /// Public base URL waxum can reach (e.g. `http://mymessages.home.arpa`) for webhook registration.
    #[serde(default)]
    pub webhook_base_url: Option<String>,
    /// Per-session destinations (account + media dir), keyed by waxum session id/name.
    #[serde(default)]
    pub sessions: std::collections::BTreeMap<String, WaxumSessionConfig>,
    /// WhatsApp LID -> phone number of the same person, e.g.
    /// `"136305098883231@lid" = "5511888880000"`. Used to file LID messages into
    /// the person's phone-number conversation instead of a separate chat.
    #[serde(default)]
    pub lid_phone_map: std::collections::BTreeMap<String, String>,
}

fn default_ignored_chats() -> Vec<String> {
    vec!["status@broadcast".into()]
}

fn default_waxum_api_key_env() -> String {
    "WAXUM_SUPERADMIN_TOKEN".into()
}

fn default_true() -> bool {
    true
}

impl Default for WaxumAdapterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            webhook_path: "/v1/webhook/waxum".into(),
            api_url: "http://127.0.0.1:3451".into(),
            api_key_env: default_waxum_api_key_env(),
            api_key: None,
            webhook_secret_env: None,
            webhook_secret: None,
            register_webhook: true,
            history: HistorySyncConfig::default(),
            download_media: true,
            ignored_chats: default_ignored_chats(),
            webhook_base_url: None,
            sessions: Default::default(),
            lid_phone_map: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TelegramAdapterConfig {
    pub enabled: bool,
    pub webhook_path: String,
    /// MCP HTTP endpoint of the telegram-mcp server (Streamable HTTP transport).
    pub mcp_url: String,
    /// Env var (or credentials file key) holding the MCP bearer token.
    #[serde(default = "default_telegram_token_env")]
    pub token_env: String,
    /// Literal MCP bearer token; takes precedence over `token_env`.
    #[serde(default)]
    pub token: Option<String>,
    /// Env var holding the HMAC secret used to verify pushed webhook payloads.
    #[serde(default)]
    pub webhook_secret_env: Option<String>,
    /// Literal HMAC secret; takes precedence over `webhook_secret_env`.
    #[serde(default)]
    pub webhook_secret: Option<String>,
    #[serde(default)]
    pub history: HistorySyncConfig,
    /// Download media referenced by history messages.
    #[serde(default = "default_true")]
    pub download_media: bool,
    /// Where downloaded media is stored (zero-duplication: indexed by external_path).
    /// Defaults to `<data_dir>/media/telegram` at runtime when unset.
    #[serde(default)]
    pub media_dir: Option<PathBuf>,
    /// Public HTTPS base URL for telegram-mcp webhook delivery (it only accepts
    /// public HTTPS callbacks). Left unset, events are pulled by history sync instead.
    #[serde(default)]
    pub webhook_base_url: Option<String>,
}

fn default_telegram_token_env() -> String {
    "TELEGRAM_MCP_HTTP_TOKEN".into()
}

impl Default for TelegramAdapterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            webhook_path: "/v1/webhook/telegram".into(),
            mcp_url: "http://127.0.0.1:8765/mcp".into(),
            token_env: default_telegram_token_env(),
            token: None,
            webhook_secret_env: None,
            webhook_secret: None,
            history: HistorySyncConfig::default(),
            download_media: true,
            media_dir: None,
            webhook_base_url: None,
        }
    }
}

fn non_empty(value: Option<&String>) -> Option<String> {
    value
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn non_empty_name(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

impl WaxumAdapterConfig {
    /// Superadmin token: the literal `api_key` wins, else the env/credentials
    /// entry named by `api_key_env`.
    pub fn resolve_api_key(&self, creds: &CredentialsStore) -> Option<String> {
        non_empty(self.api_key.as_ref()).or_else(|| {
            creds
                .get(&self.api_key_env)
                .filter(|t| !t.trim().is_empty())
        })
    }

    /// Webhook HMAC secret; `Err` when an env name is configured but unset.
    pub fn resolve_webhook_secret(
        &self,
        creds: &CredentialsStore,
    ) -> Result<Option<String>, String> {
        if let Some(secret) = non_empty(self.webhook_secret.as_ref()) {
            return Ok(Some(secret));
        }
        match non_empty_name(self.webhook_secret_env.as_deref()) {
            Some(env) => creds
                .get(env)
                .map(Some)
                .ok_or_else(|| format!("waxum webhook secret env {} is not set", env)),
            None => Ok(None),
        }
    }
}

impl TelegramAdapterConfig {
    /// MCP token: the literal `token` wins, else the env/credentials entry
    /// named by `token_env`.
    pub fn resolve_token(&self, creds: &CredentialsStore) -> Option<String> {
        non_empty(self.token.as_ref())
            .or_else(|| creds.get(&self.token_env).filter(|t| !t.trim().is_empty()))
    }

    /// Webhook HMAC secret; `Err` when an env name is configured but unset.
    pub fn resolve_webhook_secret(
        &self,
        creds: &CredentialsStore,
    ) -> Result<Option<String>, String> {
        if let Some(secret) = non_empty(self.webhook_secret.as_ref()) {
            return Ok(Some(secret));
        }
        match non_empty_name(self.webhook_secret_env.as_deref()) {
            Some(env) => creds
                .get(env)
                .map(Some)
                .ok_or_else(|| format!("telegram webhook secret env {} is not set", env)),
            None => Ok(None),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct AdaptersConfig {
    pub evolution: EvolutionAdapterConfig,
    pub waha: WahaAdapterConfig,
    pub folder: Option<FolderAdapterConfig>,
    #[serde(default)]
    pub uback: Option<UbackAdapterConfig>,
    #[serde(default)]
    pub waxum: Option<WaxumAdapterConfig>,
    #[serde(default)]
    pub telegram: Option<TelegramAdapterConfig>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn creds(pairs: &[(&str, &str)]) -> CredentialsStore {
        CredentialsStore::from_map(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<HashMap<_, _>>(),
        )
    }

    #[test]
    fn test_literal_secrets_parse_from_toml() {
        let cfg: WaxumAdapterConfig =
            toml::from_str("api_key = \"tok\"\nwebhook_secret = \"whsec\"\n").unwrap();
        assert_eq!(cfg.api_key.as_deref(), Some("tok"));
        assert_eq!(cfg.webhook_secret.as_deref(), Some("whsec"));
        let tg: TelegramAdapterConfig = toml::from_str("token = \"mcp\"\n").unwrap();
        assert_eq!(tg.token.as_deref(), Some("mcp"));
    }

    #[test]
    fn test_waxum_api_key_prefers_literal_over_env() {
        let store = creds(&[("WAXUM_SUPERADMIN_TOKEN", "from-env")]);
        let mut cfg = WaxumAdapterConfig::default();
        assert_eq!(cfg.resolve_api_key(&store).as_deref(), Some("from-env"));
        cfg.api_key = Some("literal".into());
        assert_eq!(cfg.resolve_api_key(&store).as_deref(), Some("literal"));
        cfg.api_key = Some("   ".into());
        assert_eq!(cfg.resolve_api_key(&store).as_deref(), Some("from-env"));
    }

    #[test]
    fn test_waxum_webhook_secret_resolution() {
        let store = creds(&[("WH_SECRET", "from-env")]);
        let mut cfg = WaxumAdapterConfig::default();
        assert_eq!(cfg.resolve_webhook_secret(&store), Ok(None));
        cfg.webhook_secret_env = Some("MISSING".into());
        assert!(
            cfg.resolve_webhook_secret(&store)
                .unwrap_err()
                .contains("MISSING")
        );
        cfg.webhook_secret_env = Some("WH_SECRET".into());
        assert_eq!(
            cfg.resolve_webhook_secret(&store),
            Ok(Some("from-env".into()))
        );
        cfg.webhook_secret = Some("literal".into());
        assert_eq!(
            cfg.resolve_webhook_secret(&store),
            Ok(Some("literal".into()))
        );
    }

    #[test]
    fn test_telegram_token_prefers_literal_over_env() {
        let store = creds(&[("TELEGRAM_MCP_HTTP_TOKEN", "from-env")]);
        let mut cfg = TelegramAdapterConfig::default();
        assert_eq!(cfg.resolve_token(&store).as_deref(), Some("from-env"));
        cfg.token = Some("literal".into());
        assert_eq!(cfg.resolve_token(&store).as_deref(), Some("literal"));
        assert_eq!(cfg.resolve_webhook_secret(&store), Ok(None));
    }
}
