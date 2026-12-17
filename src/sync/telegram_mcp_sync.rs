//! Telegram history pull (via telegram-mcp) + event subscription.

use anyhow::{Result, bail};
use serde_json::Value;
use tracing::{info, warn};

use crate::api::state::AppState;
use crate::config::{AccountsConfig, CredentialsStore, TelegramAdapterConfig};
use crate::sync::telegram_mcp_api::TelegramMcp;
use crate::sync::{
    IngestStatus, days_cutoff, default_media_dir, get_checkpoint, ingest_message,
    save_media_attachment, set_checkpoint,
};

fn configured_chats(state: &AppState, cfg: &TelegramAdapterConfig) -> Result<Vec<String>> {
    if !cfg.history.chats.is_empty() {
        return Ok(cfg.history.chats.clone());
    }
    // Bots cannot list dialogs, so fall back to chats already in the vault.
    let db = state
        .db
        .lock()
        .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
    let mut stmt = db.conn().prepare(
        "SELECT remote_id FROM conversations WHERE source_id = 'telegram' ORDER BY updated_at DESC LIMIT 500",
    )?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.flatten().collect())
}

/// One history pass over configured/discovered Telegram chats. Returns messages indexed.
pub fn run_telegram_history_pass(
    state: &AppState,
    cfg: &TelegramAdapterConfig,
    accounts: &AccountsConfig,
) -> Result<usize> {
    if !cfg.history.enabled {
        return Ok(0);
    }
    let mcp = TelegramMcp::from_config(cfg);
    if !mcp.has_token() {
        bail!(
            "telegram history sync needs an MCP token: set [adapters.telegram] token or {} (env or ~/.credentials)",
            cfg.token_env
        );
    }
    mcp.initialize()?;
    run_telegram_history_pass_with_mcp(state, cfg, accounts, &mcp)
}

pub(crate) fn run_telegram_history_pass_with_mcp(
    state: &AppState,
    cfg: &TelegramAdapterConfig,
    accounts: &AccountsConfig,
    mcp: &TelegramMcp,
) -> Result<usize> {
    let chats = configured_chats(state, cfg)?;
    if chats.is_empty() {
        warn!(
            "telegram history sync: no chats configured ([adapters.telegram.history] chats) and none indexed yet"
        );
        return Ok(0);
    }

    let media_dir = cfg
        .media_dir
        .clone()
        .unwrap_or_else(|| default_media_dir(state, "telegram"));
    let cutoff = days_cutoff(cfg.history.days);
    let adapter = crate::adapters::TelegramAdapter::new();
    let upstream_account = cfg
        .history
        .accounts
        .first()
        .cloned()
        .unwrap_or_else(|| "telegram".into());
    let account = accounts.resolve_account(&upstream_account, None);
    let batch = cfg.history.batch_size.clamp(1, 100);
    let mut indexed = 0usize;

    for chat in chats {
        match pull_history(
            state, cfg, mcp, &adapter, &account, accounts, &chat, batch, cutoff, &media_dir,
        ) {
            Ok(n) => indexed += n,
            Err(e) => {
                warn!(
                    "telegram history pull for {} unavailable ({}); falling back to the event log",
                    chat, e
                );
                match pull_events(
                    state, cfg, mcp, &adapter, &account, accounts, &chat, batch, &media_dir,
                ) {
                    Ok(n) => indexed += n,
                    Err(e) => warn!("telegram event pull for {} failed: {}", chat, e),
                }
            }
        }
    }
    Ok(indexed)
}

#[allow(clippy::too_many_arguments)]
fn pull_history(
    state: &AppState,
    cfg: &TelegramAdapterConfig,
    mcp: &TelegramMcp,
    adapter: &crate::adapters::TelegramAdapter,
    account: &str,
    accounts: &AccountsConfig,
    chat: &str,
    batch: usize,
    cutoff: Option<chrono::DateTime<chrono::Utc>>,
    media_dir: &std::path::Path,
) -> Result<usize> {
    let checkpoint: Option<i64> = {
        let db = state
            .db
            .lock()
            .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
        get_checkpoint(db.conn(), "telegram", chat)?.and_then(|c| c.parse().ok())
    };
    // Safe margin: re-read a few messages behind the cursor; captured ones are
    // skipped before any media download.
    let overlap = cfg.history.overlap as i64;
    let mut after = checkpoint.map(|c| (c - overlap).max(0));
    let mut newest = checkpoint;
    let mut failed_min: Option<i64> = None;
    let mut indexed = 0usize;
    for _ in 0..100 {
        let text = mcp.call_tool(
            "get_messages_after",
            serde_json::json!({ "chat_id": chat, "after_id": after, "limit": batch }),
        )?;
        let page: Value = serde_json::from_str(&text)
            .map_err(|_| anyhow::anyhow!("{}", text.chars().take(200).collect::<String>()))?;
        let messages = page
            .get("messages")
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default();
        if messages.is_empty() {
            break;
        }
        let mut reached_cutoff = false;
        for record in &messages {
            // get_messages_after records omit chat_id (it lives on the page envelope).
            let mut record = record.clone();
            if record.get("chat_id").is_none() {
                record["chat_id"] = Value::String(chat.to_string());
            }
            let record = &record;
            newest = newest.max(record.get("id").and_then(|v| v.as_i64()));
            if let (Some(ts), Some(cut)) = (record_date(record), cutoff)
                && ts < cut
            {
                reached_cutoff = true;
                continue;
            }
            match process_record(
                state, cfg, mcp, adapter, account, accounts, record, media_dir,
            ) {
                Ok(Some(n)) => indexed += n,
                Ok(None) => {}
                Err(e) => {
                    warn!(
                        "telegram message {} failed: {}",
                        record.get("id").map(|v| v.to_string()).unwrap_or_default(),
                        e
                    );
                    if let Some(id) = record.get("id").and_then(|v| v.as_i64()) {
                        failed_min = Some(failed_min.map_or(id, |m: i64| m.min(id)));
                    }
                }
            }
        }
        after = page
            .get("next_after_id")
            .and_then(|v| v.as_i64())
            .or_else(|| {
                messages
                    .iter()
                    .filter_map(|m| m.get("id").and_then(|v| v.as_i64()))
                    .max()
            });
        let has_more = page
            .get("has_more")
            .and_then(|h| h.as_bool())
            .unwrap_or(false);
        if !has_more || reached_cutoff {
            break;
        }
    }
    if let Some(id) = newest {
        // A failed message rewinds the cursor just before it, so the next pass
        // retries it instead of silently moving past it.
        let cursor = next_cursor(id, failed_min);
        if cursor < id {
            warn!(
                "telegram cursor for {} moved back to {} (failed at {})",
                chat,
                cursor,
                failed_min.unwrap_or(0)
            );
        }
        let db = state
            .db
            .lock()
            .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
        set_checkpoint(db.conn(), "telegram", chat, &cursor.to_string())?;
    }
    Ok(indexed)
}

/// Fallback for bot sessions (client history methods are forbidden): read the
/// event log ring, which carries ids/sender/date but no text.
#[allow(clippy::too_many_arguments)]
fn pull_events(
    state: &AppState,
    cfg: &TelegramAdapterConfig,
    mcp: &TelegramMcp,
    adapter: &crate::adapters::TelegramAdapter,
    account: &str,
    accounts: &AccountsConfig,
    chat: &str,
    batch: usize,
    media_dir: &std::path::Path,
) -> Result<usize> {
    let scope = format!("{}:events", chat);
    let cursor = {
        let db = state
            .db
            .lock()
            .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
        get_checkpoint(db.conn(), "telegram", &scope)?
    };
    let (boot, seq) = cursor
        .as_deref()
        .and_then(|c| c.split_once(':'))
        .map(|(b, s)| (Some(b.to_string()), s.parse::<i64>().unwrap_or(0)))
        .unwrap_or((None, -1));
    let after_seq = if seq > 0 {
        (seq - cfg.history.overlap as i64).max(0)
    } else {
        seq
    };
    let mut params = serde_json::json!({ "chat_id": chat, "after_seq": after_seq, "timeout": 1, "limit": batch });
    if let Some(boot) = &boot {
        params["boot"] = Value::String(boot.clone());
    }
    let text = mcp.call_tool("wait_for_events", params)?;
    let page: Value = serde_json::from_str(&text).unwrap_or(Value::String(text.clone()));
    let events = page
        .get("events")
        .and_then(|e| e.as_array())
        .cloned()
        .or_else(|| page.as_array().cloned())
        .unwrap_or_default();
    let mut indexed = 0usize;
    let mut last_seq = seq;
    let mut had_failure = false;
    for event in &events {
        if let Some(seq) = event.get("seq").and_then(|s| s.as_i64()) {
            last_seq = last_seq.max(seq);
        }
        let record = serde_json::json!({
            "chat_id": event.get("chat_id"),
            "message_id": event.get("message_id"),
            "date": event.get("date"),
            "sender_id": event.get("sender_id"),
            "sender_name": event.get("sender_name"),
            "out": event.get("out"),
            "reply_to": event.get("reply_to"),
        });
        match process_record(
            state, cfg, mcp, adapter, account, accounts, &record, media_dir,
        ) {
            Ok(Some(n)) => indexed += n,
            Ok(None) => {}
            Err(e) => {
                warn!("telegram event failed: {}", e);
                had_failure = true;
            }
        }
    }
    if had_failure {
        // Keep the old cursor so the failed event is retried on the next pass.
        return Ok(indexed);
    }
    // The server reports the log head even when nothing matched this chat.
    if let Some(server_last) = page.get("last_seq").and_then(|v| v.as_i64()) {
        last_seq = last_seq.max(server_last);
    }
    if page.get("gap").and_then(|g| g.as_bool()) == Some(true) {
        warn!(
            "telegram event log gap for {} - some events were dropped",
            chat
        );
    }
    if last_seq >= 0 {
        let boot = page
            .get("boot")
            .and_then(|b| b.as_str())
            .map(str::to_string)
            .or_else(|| boot.clone())
            .unwrap_or_default();
        let db = state
            .db
            .lock()
            .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
        set_checkpoint(
            db.conn(),
            "telegram",
            &scope,
            &format!("{}:{}", boot, last_seq),
        )?;
    }
    Ok(indexed)
}

/// Cursor to commit after a pass: the newest message, or just before the
/// oldest failed one so the next pass retries it.
fn next_cursor(newest: i64, failed_min: Option<i64>) -> i64 {
    match failed_min {
        Some(failed) => newest.min(failed.saturating_sub(1).max(0)),
        None => newest,
    }
}

fn record_date(record: &Value) -> Option<chrono::DateTime<chrono::Utc>> {
    let raw = record.get("date")?;
    if let Some(secs) = raw.as_i64() {
        return chrono::DateTime::from_timestamp(crate::models::message::timestamp_secs(secs), 0);
    }
    raw.as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&chrono::Utc))
}

#[allow(clippy::too_many_arguments)]
fn process_record(
    state: &AppState,
    cfg: &TelegramAdapterConfig,
    mcp: &TelegramMcp,
    adapter: &crate::adapters::TelegramAdapter,
    account: &str,
    accounts: &AccountsConfig,
    record: &Value,
    media_dir: &std::path::Path,
) -> Result<Option<usize>> {
    let Some(mut msg) = adapter.parse_record(record, record.clone())? else {
        return Ok(None);
    };
    msg.account = account.to_string();
    msg.sender.phone_number = accounts.resolve_contact_phone(msg.sender.phone_number.as_deref());
    msg.set_capture("polling");
    if crate::sync::message_captured(state, &msg) {
        return Ok(None);
    }

    if cfg.download_media
        && !msg.attachments.is_empty()
        && let Ok(text) = mcp.call_tool(
            "download_media",
            serde_json::json!({
                "chat_id": record.get("chat_id").cloned().unwrap_or(Value::Null),
                "message_id": record.get("id").cloned().unwrap_or(Value::Null),
                "include_metadata": true
            }),
        )
    {
        let meta: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let mimetype = msg.attachments[0].mimetype.clone();
        let filename = meta
            .get("filename")
            .and_then(|f| f.as_str())
            .map(str::to_string)
            .or_else(|| msg.attachments[0].filename.clone());
        let bytes = meta
            .get("url")
            .and_then(|u| u.as_str())
            .and_then(|url| fetch_bytes(url).ok())
            .unwrap_or_default();
        let saved = save_media_attachment(
            &crate::sync::MediaLocation {
                account_root: media_dir,
                source: &msg.source,
                is_from_me: msg.is_from_me,
                timestamp: msg.timestamp,
            },
            &msg.id,
            0,
            filename,
            &mimetype,
            bytes,
        )?;
        msg.attachments = vec![saved];
    }

    match ingest_message(state, &msg)?.status {
        IngestStatus::Indexed => Ok(Some(1)),
        IngestStatus::Duplicate => Ok(None),
    }
}

fn fetch_bytes(url: &str) -> Result<Vec<u8>> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(60))
        .build();
    let resp = agent.get(url).call()?;
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut resp.into_reader(), &mut buf)?;
    Ok(buf)
}

/// Subscribe the Telegram MCP event stream to our webhook when a public HTTPS
/// callback is configured (telegram-mcp refuses private/LAN addresses).
pub fn ensure_telegram_events(cfg: &TelegramAdapterConfig) -> Result<bool> {
    if !cfg.enabled {
        return Ok(false);
    }
    let Some(base) = cfg
        .webhook_base_url
        .as_deref()
        .filter(|u| u.starts_with("https://"))
    else {
        info!(
            "telegram webhook subscription skipped: set [adapters.telegram] webhook_base_url to a public HTTPS URL (telegram-mcp rejects private addresses); history sync covers deliveries instead"
        );
        return Ok(false);
    };
    let Some(secret) = cfg
        .resolve_webhook_secret(&CredentialsStore::load(None))
        .ok()
        .flatten()
    else {
        warn!(
            "telegram webhook subscription skipped: no webhook secret configured ([adapters.telegram] webhook_secret or webhook_secret_env, needs a whsec_ secret)"
        );
        return Ok(false);
    };
    let mcp = TelegramMcp::from_config(cfg);
    mcp.initialize()?;
    let url = format!("{}{}", base.trim_end_matches('/'), cfg.webhook_path);
    mcp.subscribe_events(&url, &secret, &cfg.history.chats)?;
    info!("Subscribed telegram-mcp message events to {}", url);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppConfig, HistorySyncConfig, StorageEntry};
    use crate::index::Database;
    use crate::sync::test_http::TestHttpServer;
    use serde_json::json;

    fn test_state(dir: &std::path::Path) -> AppState {
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let mut cfg = AppConfig::default();
        cfg.storages = vec![
            StorageEntry::new_maildir("maildir", dir.join("mail")),
            StorageEntry::new_sqlite("sqlite", dir.join("messages.sqlite3")),
        ];
        AppState::new(db, dir.to_path_buf(), cfg)
    }

    fn test_cfg(mcp_url: &str, media_dir: &std::path::Path) -> TelegramAdapterConfig {
        TelegramAdapterConfig {
            enabled: true,
            mcp_url: mcp_url.to_string(),
            media_dir: Some(media_dir.to_path_buf()),
            download_media: true,
            history: HistorySyncConfig {
                enabled: true,
                days: 7,
                batch_size: 10,
                poll_interval_seconds: 60,
                accounts: vec!["sfvs".into()],
                chats: vec!["42".into()],
                overlap: 0,
            },
            ..Default::default()
        }
    }

    /// Answer MCP JSON-RPC frames in SSE form, echoing the request id.
    fn mcp_frame(body: &str, result: Value) -> String {
        let req: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        format!(
            "event: message\ndata: {}\n\n",
            json!({"jsonrpc":"2.0","id":id,"result":result})
        )
    }

    fn tool_text(body: &str, text: &str) -> String {
        mcp_frame(body, json!({"content":[{"type":"text","text":text}]}))
    }

    #[test]
    fn test_telegram_history_pull_and_media() {
        let server = TestHttpServer::spawn(|method, _path, body| {
            if method != "POST" {
                return (404, String::new());
            }
            let req: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            match req.get("method").and_then(|m| m.as_str()).unwrap_or("") {
                "initialize" => (
                    200,
                    mcp_frame(
                        body,
                        json!({"protocolVersion":"2025-03-26","capabilities":{}}),
                    ),
                ),
                "notifications/initialized" => (200, String::new()),
                "tools/call" => {
                    let name = req["params"]["name"].as_str().unwrap_or("");
                    if name == "get_messages_after" {
                        let page = json!({
                            "chat_id": 42,
                            "chat_type": "private",
                            "has_more": false,
                            "messages": [{
                                "id": 7,
                                "sender": "Bob",
                                "sender_id": 42,
                                "date": "2026-12-11T20:00:00Z",
                                "text": "hello from telegram",
                                "media": "photo",
                                "out": false
                            }]
                        });
                        (200, tool_text(body, &page.to_string()))
                    } else {
                        (
                            200,
                            tool_text(body, &json!({"filename":"photo.jpg"}).to_string()),
                        )
                    }
                }
                _ => (200, mcp_frame(body, json!({}))),
            }
        });

        let dir = std::env::temp_dir().join(format!("mymessages_tg_pull_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        let cfg = test_cfg(&format!("{}/mcp", server.base_url), &dir.join("media"));
        let mcp = TelegramMcp::for_test(&format!("{}/mcp", server.base_url), Some("t"));
        let mut accounts = AccountsConfig::default();
        accounts.identities.insert(
            "sfvs".into(),
            crate::config::IdentityMapping {
                account: Some("phone_a".into()),
                phone: None,
            },
        );

        let indexed = run_telegram_history_pass_with_mcp(&state, &cfg, &accounts, &mcp).unwrap();
        assert_eq!(indexed, 1);
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let (source, account, body): (String, String, String) = db
            .conn()
            .query_row(
                "SELECT source_id, account_id, coalesce(body,'') FROM messages",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (source.as_str(), account.as_str(), body.as_str()),
            ("telegram", "phone_a", "hello from telegram")
        );
        let cursor: String = db
            .conn()
            .query_row(
                "SELECT cursor FROM sync_checkpoints WHERE adapter='telegram' AND scope='42'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cursor, "7");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_telegram_cursor_overlap_rechecks_behind_cursor() {
        let requested = std::sync::Arc::new(std::sync::Mutex::new(Vec::<i64>::new()));
        let server = TestHttpServer::spawn({
            let requested = requested.clone();
            move |method, _path, body| {
                if method != "POST" {
                    return (404, String::new());
                }
                let req: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                match req.get("method").and_then(|m| m.as_str()).unwrap_or("") {
                    "initialize" => (
                        200,
                        mcp_frame(body, json!({"protocolVersion":"2025-03-26"})),
                    ),
                    "notifications/initialized" => (200, String::new()),
                    "tools/call" => {
                        let name = req["params"]["name"].as_str().unwrap_or("");
                        if name == "get_messages_after" {
                            requested.lock().unwrap().push(
                                req["params"]["arguments"]["after_id"]
                                    .as_i64()
                                    .unwrap_or(-1),
                            );
                            (
                                200,
                                tool_text(
                                    body,
                                    &json!({"chat_id":42,"has_more":false,"messages":[]})
                                        .to_string(),
                                ),
                            )
                        } else {
                            (200, tool_text(body, "{}"))
                        }
                    }
                    _ => (200, mcp_frame(body, json!({}))),
                }
            }
        });

        let dir =
            std::env::temp_dir().join(format!("mymessages_tg_overlap_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        let cfg = test_cfg(&format!("{}/mcp", server.base_url), &dir.join("media"));
        {
            let guard = state.db.lock().unwrap();
            set_checkpoint(guard.conn(), "telegram", "42", "10").unwrap();
        }
        let mcp = TelegramMcp::for_test(&format!("{}/mcp", server.base_url), Some("t"));

        run_telegram_history_pass_with_mcp(&state, &cfg, &AccountsConfig::default(), &mcp).unwrap();
        assert_eq!(
            *requested.lock().unwrap(),
            vec![10],
            "no overlap by default"
        );

        requested.lock().unwrap().clear();
        let mut overlap_cfg = cfg.clone();
        overlap_cfg.history.overlap = 4;
        run_telegram_history_pass_with_mcp(&state, &overlap_cfg, &AccountsConfig::default(), &mcp)
            .unwrap();
        assert_eq!(
            *requested.lock().unwrap(),
            vec![6],
            "re-reads 4 messages behind the cursor"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_telegram_event_log_fallback_for_bot_sessions() {
        let server = TestHttpServer::spawn(|method, _path, body| {
            if method != "POST" {
                return (404, String::new());
            }
            let req: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            match req.get("method").and_then(|m| m.as_str()).unwrap_or("") {
                "initialize" => (
                    200,
                    mcp_frame(body, json!({"protocolVersion":"2025-03-26"})),
                ),
                "notifications/initialized" => (200, String::new()),
                "tools/call" => {
                    let name = req["params"]["name"].as_str().unwrap_or("");
                    if name == "get_messages_after" {
                        (200, tool_text(body, "Error: BotMethodInvalid"))
                    } else if name == "wait_for_events" {
                        let after = req["params"]["arguments"]["after_seq"]
                            .as_i64()
                            .unwrap_or(-1);
                        let page = if after < 0 {
                            json!({
                                "boot": "abc123",
                                "gap": false,
                                "events": [{
                                    "seq": 5,
                                    "chat_id": 42,
                                    "message_id": 9,
                                    "date": "2026-12-11T20:10:00Z",
                                    "sender_id": 42,
                                    "sender_name": "Eve"
                                }],
                                "last_seq": 5
                            })
                        } else {
                            // No event for this chat, but the log head advanced and a gap was reported.
                            json!({"boot": "abc123", "gap": true, "events": [], "last_seq": 9})
                        };
                        (200, tool_text(body, &page.to_string()))
                    } else {
                        (200, tool_text(body, "{}"))
                    }
                }
                _ => (200, mcp_frame(body, json!({}))),
            }
        });

        let dir = std::env::temp_dir().join(format!("mymessages_tg_events_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        let cfg = test_cfg(&format!("{}/mcp", server.base_url), &dir.join("media"));
        let mcp = TelegramMcp::for_test(&format!("{}/mcp", server.base_url), Some("t"));

        let indexed =
            run_telegram_history_pass_with_mcp(&state, &cfg, &AccountsConfig::default(), &mcp)
                .unwrap();
        assert_eq!(indexed, 1);
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let sender: String = db
            .conn()
            .query_row(
                "SELECT coalesce(display_name,'') FROM contacts WHERE remote_id='42'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(sender, "Eve");
        let cursor: String = db
            .conn()
            .query_row("SELECT cursor FROM sync_checkpoints WHERE adapter='telegram' AND scope='42:events'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(cursor, "abc123:5");

        // Second pass: no events, but the server head (last_seq) still advances the cursor.
        let indexed_again =
            run_telegram_history_pass_with_mcp(&state, &cfg, &AccountsConfig::default(), &mcp)
                .unwrap();
        assert_eq!(indexed_again, 0);
        let cursor: String = db
            .conn()
            .query_row("SELECT cursor FROM sync_checkpoints WHERE adapter='telegram' AND scope='42:events'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(cursor, "abc123:9");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ensure_telegram_events_skips_without_https_callback() {
        let cfg = TelegramAdapterConfig::default();
        assert!(!ensure_telegram_events(&cfg).unwrap());
    }

    #[test]
    fn test_next_cursor_rewinds_to_failed_message() {
        assert_eq!(next_cursor(7, None), 7);
        assert_eq!(next_cursor(7, Some(6)), 5);
        assert_eq!(next_cursor(7, Some(3)), 2);
        assert_eq!(next_cursor(7, Some(0)), 0);
    }
}
