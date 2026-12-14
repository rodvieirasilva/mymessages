//! Waxum history pull + webhook registration.

use anyhow::{Result, bail};
use serde_json::Value;
use tracing::{info, warn};

use crate::api::state::AppState;
use crate::config::{AccountsConfig, CredentialsStore, WaxumAdapterConfig};
use crate::models::CanonicalMessage;
use crate::sync::waxum_api::WaxumApi;
use crate::sync::{
    IngestStatus, days_cutoff, default_media_dir, get_checkpoint, ingest_message,
    save_media_attachment, set_checkpoint,
};

fn wants_session(cfg: &WaxumAdapterConfig, session: &Value) -> bool {
    let id = session.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if !crate::sync::waxum_sync::session_enabled(cfg, id) {
        return false;
    }
    if cfg.history.accounts.is_empty() {
        return true;
    }
    let name = session.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let phone = session
        .get("phone_number")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    cfg.history
        .accounts
        .iter()
        .any(|a| a == id || a == name || (!phone.is_empty() && a == phone))
}

/// Canonical vault account for a waxum session: per-session override, then
/// `[accounts.identities]` (session name or phone), then the session id.
pub fn session_account(
    cfg: &WaxumAdapterConfig,
    accounts: &AccountsConfig,
    session_id: &str,
    phone: Option<&str>,
) -> String {
    if let Some(account) = cfg.sessions.get(session_id).and_then(|s| s.account.clone()) {
        return account;
    }
    accounts.resolve_account(session_id, phone)
}

/// Media destination for a waxum session: per-session only (each session has
/// its own account tree, mirroring UBack), falling back to `<data_dir>/media/waxum`.
pub fn session_media_dir(
    state: &AppState,
    cfg: &WaxumAdapterConfig,
    session_id: &str,
) -> std::path::PathBuf {
    cfg.sessions
        .get(session_id)
        .and_then(|s| s.media_dir.clone())
        .unwrap_or_else(|| default_media_dir(state, "waxum"))
}

pub fn session_enabled(cfg: &WaxumAdapterConfig, session_id: &str) -> bool {
    cfg.sessions
        .get(session_id)
        .and_then(|s| s.enabled)
        .unwrap_or(true)
}

/// WhatsApp addresses chats by LID now. For direct chats whose phone is known
/// (payload, config, learned map, stored contact, or waxum's own LID API), route
/// the message to the phone-number conversation so history stays in one chat.
pub fn resolve_lid_conversation(
    state: &AppState,
    cfg: Option<&WaxumAdapterConfig>,
    session_id: &str,
    msg: &mut CanonicalMessage,
) {
    if msg.is_group || !msg.conversation_id.ends_with("@lid") {
        return;
    }
    let lid = msg.conversation_id.clone();
    let with_db = |f: &dyn Fn(&rusqlite::Connection) -> Option<String>| -> Option<String> {
        state.db.lock().ok().and_then(|db| f(db.conn()))
    };

    let mut phone = msg
        .sender
        .phone_number
        .clone()
        .or_else(|| cfg.and_then(|c| c.lid_phone_map.get(&lid).cloned()))
        .or_else(|| with_db(&|conn| crate::sync::lookup_lid(conn, &lid)))
        .or_else(|| {
            with_db(&|conn| {
                conn.query_row(
                    "SELECT phone_number FROM contacts
                     WHERE remote_id = ?1 AND phone_number IS NOT NULL LIMIT 1",
                    [&lid],
                    |r| r.get(0),
                )
                .ok()
            })
        });

    // Nothing known locally: ask waxum (works with a single adapter configured).
    if phone.is_none()
        && let Some(cfg) = cfg
    {
        let api = WaxumApi::from_config(cfg);
        if let Ok(info) = api.get_contact_lid(session_id, &lid)
            && let Some(resolved) = info.get("phone_number").and_then(|p| p.as_str())
        {
            phone = Some(resolved.to_string());
        }
    }

    let Some(phone) = phone else { return };
    let pn: Option<(String, Option<String>)> = state.db.lock().ok().and_then(|db| {
        let conn = db.conn();
        let _ = crate::sync::remember_lid(conn, &lid, &phone, "waxum");
        conn.query_row(
            "SELECT remote_id, display_name FROM contacts
             WHERE (phone_number = ?1 OR remote_id = ?2) AND remote_id LIKE '%@s.whatsapp.net'
             ORDER BY display_name IS NULL LIMIT 1",
            rusqlite::params![phone, format!("{}@s.whatsapp.net", phone)],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .ok()
    });
    if let Some((pn_jid, name)) = pn {
        msg.conversation_id = pn_jid;
        if msg.conversation_name.is_none() {
            msg.conversation_name = name;
        }
    }
}

/// Download the media pointer of a waxum message (webhook `data.media` or a
/// history hit's `media`), persist it under `media_dir`, and swap in
/// zero-duplication attachments. Never fails the message: errors are logged.
pub fn download_waxum_media(
    state: &AppState,
    cfg: &WaxumAdapterConfig,
    session_id: &str,
    msg: &mut CanonicalMessage,
) -> Result<()> {
    let api = WaxumApi::from_config(cfg);
    download_waxum_media_with_api(state, cfg, &api, session_id, msg)
}

pub(crate) fn download_waxum_media_with_api(
    state: &AppState,
    cfg: &WaxumAdapterConfig,
    api: &WaxumApi,
    session_id: &str,
    msg: &mut CanonicalMessage,
) -> Result<()> {
    if !cfg.download_media {
        return Ok(());
    }
    let pointer = msg
        .raw_payload
        .get("data")
        .and_then(|d| d.get("media"))
        .or_else(|| msg.raw_payload.get("media"))
        .filter(|m| !m.is_null())
        .cloned();
    let Some(pointer) = pointer else {
        return Ok(());
    };
    let bytes = match api.download_media(session_id, &pointer) {
        Ok(bytes) => bytes,
        Err(e) => {
            warn!(
                "waxum media download failed for {} (will retry): {}",
                msg.id, e
            );
            if let Some(obj) = msg.raw_payload.as_object_mut() {
                obj.insert("media_pending".into(), pointer.clone());
            }
            return Ok(());
        }
    };
    let media_dir = session_media_dir(state, cfg, session_id);
    let mimetype = pointer
        .get("mimetype")
        .and_then(|m| m.as_str())
        .unwrap_or("application/octet-stream");
    let att = save_media_attachment(
        &crate::sync::MediaLocation {
            account_root: &media_dir,
            source: &msg.source,
            is_from_me: msg.is_from_me,
            timestamp: msg.timestamp,
        },
        &msg.id,
        0,
        None,
        mimetype,
        bytes,
    )?;
    msg.attachments = vec![att];
    Ok(())
}

/// One history pass over every configured waxum session. Returns messages indexed.
pub fn run_waxum_history_pass(
    state: &AppState,
    cfg: &WaxumAdapterConfig,
    accounts: &AccountsConfig,
) -> Result<usize> {
    if !cfg.history.enabled {
        return Ok(0);
    }
    let api = WaxumApi::from_config(cfg);
    if !api.has_token() {
        bail!(
            "waxum history sync needs {} (env or ~/.credentials)",
            cfg.api_key_env
        );
    }
    run_waxum_history_pass_with_api(state, cfg, accounts, &api)
}

pub(crate) fn run_waxum_history_pass_with_api(
    state: &AppState,
    cfg: &WaxumAdapterConfig,
    accounts: &AccountsConfig,
    api: &WaxumApi,
) -> Result<usize> {
    let cutoff = days_cutoff(cfg.history.days);
    let adapter =
        crate::adapters::WaxumAdapter::new().with_ignored_chats(cfg.ignored_chats.clone());
    let batch = cfg.history.batch_size.clamp(1, 200);
    let mut indexed = 0usize;

    for session in api.list_sessions()? {
        if !wants_session(cfg, &session) {
            continue;
        }
        let session_id = session
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("default")
            .to_string();
        let phone = session.get("phone_number").and_then(|v| v.as_str());
        let account = session_account(cfg, accounts, &session_id, phone);
        let checkpoint: Option<i64> = {
            let db = state
                .db
                .lock()
                .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
            get_checkpoint(db.conn(), "waxum", &session_id)?.and_then(|c| c.parse().ok())
        };

        if let Err(e) = retry_pending_media(state, cfg, api, &session_id, &account) {
            warn!("waxum pending media retry failed: {}", e);
        }

        let mut page_cursor: Option<i64> = None;
        let mut proto_cache: std::collections::HashMap<
            String,
            std::collections::HashMap<String, String>,
        > = std::collections::HashMap::new();
        let mut max_seq = checkpoint;
        let mut stop = false;
        let mut behind = 0usize;
        let overlap = cfg.history.overlap;
        let mut seen_chats: std::collections::HashSet<String> = std::collections::HashSet::new();
        while !stop {
            let (messages, next) = api.list_messages(&session_id, page_cursor, batch)?;
            if messages.is_empty() {
                break;
            }
            for hit in &messages {
                if let Some(chat) = hit.get("chat_jid").and_then(|c| c.as_str()) {
                    seen_chats.insert(chat.to_string());
                }
                let seq = hit.get("id").and_then(|v| v.as_i64());
                max_seq = max_seq.max(seq);
                if let (Some(seq), Some(cp)) = (seq, checkpoint)
                    && seq <= cp
                {
                    // Safe margin: keep going a few messages behind the cursor;
                    // duplicates are skipped below before any media download.
                    if behind >= overlap {
                        stop = true;
                        break;
                    }
                    behind += 1;
                }
                let ts = hit
                    .get("msg_timestamp")
                    .and_then(|t| t.as_str())
                    .and_then(|s| {
                        chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok()
                    })
                    .map(|n| n.and_utc());
                if let (Some(ts), Some(cut)) = (ts, cutoff)
                    && ts < cut
                {
                    stop = true;
                    break;
                }
                let Some(mut msg) = adapter.parse_message(&session_id, hit, hit.clone())? else {
                    continue;
                };
                msg.account = account.clone();
                msg.sender.phone_number =
                    accounts.resolve_contact_phone(msg.sender.phone_number.as_deref());
                msg.set_capture("polling");
                preserve_undecoded(api, &mut proto_cache, &session_id, hit, &mut msg);
                resolve_lid_conversation(state, Some(cfg), &session_id, &mut msg);
                if crate::sync::message_captured(state, &msg) {
                    continue;
                }
                if let Err(e) =
                    download_waxum_media_with_api(state, cfg, api, &session_id, &mut msg)
                {
                    warn!("waxum media handling failed for {}: {}", msg.id, e);
                }
                if ingest_message(state, &msg)?.status == IngestStatus::Indexed {
                    indexed += 1;
                }
            }
            match next {
                Some(cursor) if !stop => page_cursor = Some(cursor),
                _ => break,
            }
        }

        if let Some(seq) = max_seq {
            let db = state
                .db
                .lock()
                .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
            set_checkpoint(db.conn(), "waxum", &session_id, &seq.to_string())?;
        }
        refresh_group_names(state, api, &session_id, &seen_chats);
        // Quote/reactions waxum omits from payloads are healed from its store
        // for every recently active chat (webhook-only chats included).
        if cfg.download_media {
            let mut heal_chats = seen_chats.clone();
            heal_chats.extend(crate::sync::waxum_heal::recent_whatsapp_chats(
                state,
                crate::config::UBACK_HEAL_DAYS,
                20,
            ));
            crate::sync::waxum_heal::heal_recent_chats_logged(
                state,
                api,
                &session_id,
                &heal_chats,
                cfg.history.batch_size.max(50),
            );
        }
    }
    Ok(indexed)
}

/// Retry media that failed to download on an earlier pass (the message kept a
/// `media_pending` pointer in its raw payload).
fn retry_pending_media(
    state: &AppState,
    cfg: &WaxumAdapterConfig,
    api: &WaxumApi,
    session_id: &str,
    account: &str,
) -> Result<usize> {
    if !cfg.download_media {
        return Ok(0);
    }
    let pending: Vec<(String, i64, bool, String, String, String)> = {
        let db = state
            .db
            .lock()
            .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
        let mut stmt = db.conn().prepare(
            "SELECT m.raw_json, m.timestamp, m.is_from_me, m.id, a.id, a.mimetype
             FROM messages m JOIN attachments a ON a.message_id = m.id
             WHERE m.account_id = ?1
               AND a.external_path IS NULL
               AND m.raw_json LIKE '%media%'
             LIMIT 25",
        )?;
        let rows = stmt.query_map([account], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        rows.flatten().collect()
    };

    if !pending.is_empty() {
        info!(
            "Retrying {} pending waxum media attachment(s)",
            pending.len()
        );
    }
    let media_dir = session_media_dir(state, cfg, session_id);
    let mut retried = 0usize;
    for (raw_json, timestamp, is_from_me, msg_id, att_id, mimetype) in pending {
        let Ok(payload) = serde_json::from_str::<Value>(&raw_json) else {
            continue;
        };
        let pointer = payload
            .get("media_pending")
            .or_else(|| payload.get("data").and_then(|d| d.get("media")))
            .or_else(|| payload.get("media"))
            .filter(|p| p.is_object());
        let Some(pointer) = pointer else {
            continue;
        };
        let bytes = match api.download_media(session_id, pointer) {
            Ok(bytes) => bytes,
            Err(e) => {
                warn!("waxum pending media still failing for {}: {}", msg_id, e);
                continue;
            }
        };
        let att = save_media_attachment(
            &crate::sync::MediaLocation {
                account_root: &media_dir,
                source: "whatsapp",
                is_from_me,
                timestamp: chrono::DateTime::from_timestamp(timestamp, 0)
                    .unwrap_or_else(chrono::Utc::now),
            },
            &msg_id,
            0,
            None,
            &mimetype,
            bytes,
        )?;
        if let Some(path) = att.external_path.as_ref() {
            let db = state
                .db
                .lock()
                .map_err(|e| anyhow::anyhow!("DB lock: {}", e))?;
            db.conn().execute(
                "UPDATE attachments SET external_path = ?2 WHERE id = ?1",
                rusqlite::params![att_id, path.to_string_lossy()],
            )?;
            retried += 1;
        }
    }
    if retried > 0 {
        info!("Recovered {} pending waxum media file(s)", retried);
        state.invalidate_cache();
    }
    Ok(retried)
}

/// Keep the raw proto of messages we cannot decode yet (e.g. Meta AI rich
/// responses): the message is still stored, and `raw_proto` lives in
/// `messages.raw_json` so a future decoder can process it retroactively.
fn preserve_undecoded(
    api: &WaxumApi,
    proto_cache: &mut std::collections::HashMap<String, std::collections::HashMap<String, String>>,
    session_id: &str,
    hit: &Value,
    msg: &mut CanonicalMessage,
) {
    if msg.body.is_some() || !msg.attachments.is_empty() {
        return;
    }
    if let Some(obj) = msg.raw_payload.as_object_mut() {
        obj.insert("undecoded".into(), serde_json::json!(true));
    }
    let Some(chat) = hit.get("chat_jid").and_then(|c| c.as_str()) else {
        return;
    };
    let entries = proto_cache.entry(chat.to_string()).or_insert_with(|| {
        api.list_store_messages(session_id, chat, 200)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|m| {
                Some((
                    m.get("id")?.as_str()?.to_string(),
                    m.get("proto")?.as_str()?.to_string(),
                ))
            })
            .collect()
    });
    if let Some(proto) = entries.get(&msg.id)
        && let Some(obj) = msg.raw_payload.as_object_mut()
    {
        obj.insert("raw_proto".into(), serde_json::json!(proto));
    }
}

/// Fill missing/synthesized group names from waxum's chat store
/// (`GET /sessions/{id}/store/chats/{jid}`), once per chat per pass.
fn refresh_group_names(
    state: &AppState,
    api: &WaxumApi,
    session_id: &str,
    seen_chats: &std::collections::HashSet<String>,
) {
    let mut candidates: std::collections::HashSet<String> = seen_chats
        .iter()
        .filter(|c| c.ends_with("@g.us"))
        .cloned()
        .collect();
    // Also retry groups whose stored name is still missing/synthesized from earlier
    // passes (the history checkpoint means they may never reappear in `seen_chats`).
    if let Ok(db) = state.db.lock()
        && let Ok(mut stmt) = db.conn().prepare(
            "SELECT DISTINCT remote_id FROM conversations
             WHERE remote_id LIKE '%@g.us'
               AND (name IS NULL OR trim(name) = '' OR name LIKE 'Group %')
             LIMIT 100",
        )
        && let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0))
    {
        candidates.extend(rows.flatten());
    }

    for chat in &candidates {
        let needs_name = {
            let Ok(db) = state.db.lock() else { continue };
            db.conn()
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM conversations WHERE remote_id = ?1 AND (name IS NULL OR trim(name) = '' OR name LIKE 'Group %'))",
                    [chat.as_str()],
                    |r| r.get::<_, bool>(0),
                )
                .unwrap_or(false)
        };
        if !needs_name {
            continue;
        }
        let name = api
            .get_store_chat(session_id, chat)
            .ok()
            .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(str::to_string))
            .or_else(|| {
                api.get_group_info(session_id, chat).ok().and_then(|v| {
                    v.get("subject")
                        .and_then(|n| n.as_str())
                        .map(str::to_string)
                })
            })
            .filter(|n| !n.trim().is_empty());
        let Some(name) = name else {
            continue;
        };
        if let Ok(db) = state.db.lock() {
            let _ = db.conn().execute(
                "UPDATE conversations SET name = ?2
                 WHERE remote_id = ?1 AND (name IS NULL OR trim(name) = '' OR name LIKE 'Group %')",
                [chat.as_str(), name.as_str()],
            );
        }
    }
}

/// Register our webhook URL on every waxum session that lacks it.
pub fn ensure_waxum_webhooks(cfg: &WaxumAdapterConfig) -> Result<usize> {
    if !cfg.enabled || !cfg.register_webhook {
        return Ok(0);
    }
    let Some(base) = cfg
        .webhook_base_url
        .as_deref()
        .filter(|u| !u.trim().is_empty())
    else {
        info!("waxum webhook registration skipped: [adapters.waxum] webhook_base_url is not set");
        return Ok(0);
    };
    let api = WaxumApi::from_config(cfg);
    if !api.has_token() {
        bail!("waxum webhook registration needs {}", cfg.api_key_env);
    }
    let secret = match cfg.webhook_secret_env.as_deref() {
        Some(env) => Some(CredentialsStore::load(None).get(env).ok_or_else(|| {
            anyhow::anyhow!(
                "{} is not set; refusing to register an unsigned webhook",
                env
            )
        })?),
        None => None,
    };
    ensure_waxum_webhooks_with_api(cfg, &api, base, secret.as_deref())
}

pub(crate) fn ensure_waxum_webhooks_with_api(
    cfg: &WaxumAdapterConfig,
    api: &WaxumApi,
    base: &str,
    secret: Option<&str>,
) -> Result<usize> {
    let url = format!("{}{}", base.trim_end_matches('/'), cfg.webhook_path);
    let mut registered = 0usize;
    for session in api.list_sessions()? {
        let session_id = session
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("default");
        let hooks = api.list_webhooks(session_id)?;
        let exists = hooks
            .iter()
            .any(|h| h.get("url").and_then(|u| u.as_str()) == Some(url.as_str()));
        if !exists {
            api.register_webhook(session_id, &url, secret)?;
            info!(
                "Registered waxum webhook {} on session '{}'",
                url, session_id
            );
            registered += 1;
        }
    }
    Ok(registered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppConfig, HistorySyncConfig, IdentityMapping, StorageEntry};
    use crate::index::Database;
    use crate::sync::test_http::TestHttpServer;
    use serde_json::json;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn test_state(dir: &std::path::Path) -> AppState {
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let mut cfg = AppConfig::default();
        cfg.storages = vec![
            StorageEntry::new_maildir("maildir", dir.join("mail")),
            StorageEntry::new_sqlite("sqlite", dir.join("messages.sqlite3")),
        ];
        AppState::new(db, dir.to_path_buf(), cfg)
    }

    fn test_cfg(api_url: &str, media_dir: &std::path::Path) -> WaxumAdapterConfig {
        let mut cfg = WaxumAdapterConfig {
            enabled: true,
            api_url: api_url.to_string(),
            download_media: true,
            history: HistorySyncConfig {
                enabled: true,
                days: 7,
                batch_size: 10,
                poll_interval_seconds: 60,
                accounts: vec!["bob".into()],
                chats: vec![],
                overlap: 0,
            },
            ..Default::default()
        };
        cfg.sessions.insert(
            "bob".into(),
            crate::config::WaxumSessionConfig {
                account: None,
                media_dir: Some(media_dir.to_path_buf()),
                enabled: None,
            },
        );
        cfg
    }

    #[test]
    fn test_waxum_history_pull_checkpoint_cutoff_and_media() {
        let now = chrono::Utc::now();
        let recent = (now - chrono::Duration::hours(1))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let old = (now - chrono::Duration::days(10))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let page_calls = Arc::new(AtomicUsize::new(0));
        let media_calls = Arc::new(AtomicUsize::new(0));
        let server = TestHttpServer::spawn({
            let page_calls = page_calls.clone();
            let media_calls = media_calls.clone();
            move |method, path, _body| {
                match (method, path) {
                ("GET", "/api/v1/sessions") => (
                    200,
                    json!({"sessions":[{"id":"bob","name":"bob","phone_number":"5511999990000"}],"total":1})
                        .to_string(),
                ),
                ("GET", p) if p.starts_with("/api/v1/sessions/bob/messages") => {
                    page_calls.fetch_add(1, Ordering::SeqCst);
                    (
                        200,
                        json!({
                            "messages": [
                                {"id":100,"message_id":"M100","chat_jid":"5511999999999@s.whatsapp.net","sender_jid":"5511999999999@s.whatsapp.net","direction":"in","msg_type":"image","caption":"photo","msg_timestamp":recent,
                                 "media":{"direct_path":"/v/x","media_key":"k","file_sha256":"a","file_enc_sha256":"b","file_length":5,"media_type":"image","mimetype":"image/jpeg"}},
                                {"id":99,"message_id":"M99","chat_jid":"5511999999999@s.whatsapp.net","sender_jid":"5511999999999@s.whatsapp.net","direction":"in","msg_type":"text","body":"too old","msg_timestamp":old}
                            ],
                            "count": 2,
                            "next_cursor": 99
                        })
                        .to_string(),
                    )
                }
                ("POST", "/api/v1/sessions/bob/media/download") => {
                    media_calls.fetch_add(1, Ordering::SeqCst);
                    (200, json!({"data":"aGVsbG8=","size":5}).to_string())
                }
                _ => (404, "{}".to_string()),
            }
            }
        });

        let dir =
            std::env::temp_dir().join(format!("mymessages_waxum_pull_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        let media_dir = dir.join("media");
        let cfg = test_cfg(&server.base_url, &media_dir);
        let api = WaxumApi::new(&server.base_url, Some("test-token"));
        let mut accounts = AccountsConfig::default();
        accounts.identities.insert(
            "bob".into(),
            IdentityMapping {
                account: Some("phone_a".into()),
                phone: Some("5511999990000".into()),
            },
        );

        let indexed = run_waxum_history_pass_with_api(&state, &cfg, &accounts, &api).unwrap();
        assert_eq!(
            indexed, 1,
            "only the recent message is inside the 7-day window"
        );
        assert_eq!(media_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            page_calls.load(Ordering::SeqCst),
            1,
            "cutoff stops before the next page"
        );

        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let (account, body): (String, String) = db
            .conn()
            .query_row(
                "SELECT account_id, coalesce(body,'') FROM messages",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(account, "phone_a");
        assert_eq!(body, "photo");
        let cursor: String = db
            .conn()
            .query_row(
                "SELECT cursor FROM sync_checkpoints WHERE adapter='waxum' AND scope='bob'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cursor, "100");
        let capture: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM message_metadata WHERE key='capture' AND value='polling'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(capture, 1);
        let media_files = std::fs::read_dir(media_dir.join("whatsapp"))
            .unwrap()
            .count();
        assert_eq!(media_files, 1);

        // Second pass stops at the stored checkpoint after one page.
        page_calls.store(0, Ordering::SeqCst);
        let indexed_again = run_waxum_history_pass_with_api(&state, &cfg, &accounts, &api).unwrap();
        assert_eq!(indexed_again, 0);
        assert_eq!(page_calls.load(Ordering::SeqCst), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_refresh_group_names_from_waxum_store() {
        let server = TestHttpServer::spawn(|method, path, _body| {
            if method == "GET" && path.starts_with("/api/v1/sessions/bob/store/chats/") {
                let name = if path.contains("456") {
                    serde_json::Value::Null
                } else {
                    json!("Caixinha de Natal")
                };
                (200, json!({"jid":"123@g.us","name":name}).to_string())
            } else if method == "GET" && path.starts_with("/api/v1/sessions/bob/groups/") {
                (
                    200,
                    json!({"jid":"456@g.us","subject":"homelab"}).to_string(),
                )
            } else {
                (404, "{}".to_string())
            }
        });
        let dir =
            std::env::temp_dir().join(format!("mymessages_waxum_names_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        {
            let guard = state.db.lock().unwrap();
            guard
                .conn()
                .execute_batch(
                    "INSERT INTO sources (id, name) VALUES ('whatsapp', 'WhatsApp');
                 INSERT INTO conversations (id, source_id, remote_id, name, is_group)
                   VALUES ('whatsapp:a:123@g.us', 'whatsapp', '123@g.us', 'Group 123', 1),
                          ('whatsapp:a:456@g.us', 'whatsapp', '456@g.us', NULL, 1);",
                )
                .unwrap();
        }
        let api = WaxumApi::new(&server.base_url, Some("test-token"));
        let seen: std::collections::HashSet<String> =
            ["123@g.us".to_string()].into_iter().collect();
        refresh_group_names(&state, &api, "bob", &seen);
        let name: String = state
            .db
            .lock()
            .unwrap()
            .conn()
            .query_row(
                "SELECT name FROM conversations WHERE remote_id='123@g.us'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(name, "Caixinha de Natal");
        let group_name: String = state
            .db
            .lock()
            .unwrap()
            .conn()
            .query_row(
                "SELECT name FROM conversations WHERE remote_id='456@g.us'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(group_name, "homelab");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_waxum_undecoded_message_keeps_raw_proto() {
        let recent = (chrono::Utc::now() - chrono::Duration::hours(1))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let server = TestHttpServer::spawn(move |method, path, _body| match (method, path) {
            ("GET", "/api/v1/sessions") => (200, json!({"sessions":[{"id":"bob"}]}).to_string()),
            ("GET", p) if p.starts_with("/api/v1/sessions/bob/messages") => (
                200,
                json!({"messages":[{
                    "id":100,"message_id":"M100",
                    "chat_jid":"123@bot","sender_jid":"123@bot",
                    "direction":"in","msg_type":"unknown","msg_timestamp":recent
                }],"count":1,"next_cursor":null})
                .to_string(),
            ),
            ("GET", p) if p.contains("/store/chats/") && p.contains("/messages") => (
                200,
                json!([{"id":"M100","kind":"unknown","proto":"cHJvdG8tYmFzZTY0"}]).to_string(),
            ),
            _ => (404, "{}".to_string()),
        });

        let dir =
            std::env::temp_dir().join(format!("mymessages_waxum_undecoded_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        let cfg = test_cfg(&server.base_url, &dir.join("media"));
        let api = WaxumApi::new(&server.base_url, Some("test-token"));

        assert_eq!(
            run_waxum_history_pass_with_api(&state, &cfg, &AccountsConfig::default(), &api)
                .unwrap(),
            1
        );
        let guard = state.db.lock().unwrap();
        let raw: String = guard
            .conn()
            .query_row("SELECT raw_json FROM messages LIMIT 1", [], |r| r.get(0))
            .unwrap();
        assert!(raw.contains("raw_proto"), "{raw}");
        assert!(raw.contains("cHJvdG8tYmFzZTY0"));
        let undecoded: i64 = guard
            .conn()
            .query_row(
                "SELECT count(*) FROM message_metadata WHERE key='undecoded' AND value='true'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(undecoded, 1);
        drop(guard);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_waxum_cursor_overlap_rechecks_behind_cursor_without_media_redownload() {
        let recent = (chrono::Utc::now() - chrono::Duration::hours(1))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let media_calls = Arc::new(AtomicUsize::new(0));
        let server = TestHttpServer::spawn({
            let media_calls = media_calls.clone();
            move |method, path, _body| match (method, path) {
                ("GET", "/api/v1/sessions") => {
                    (200, json!({"sessions":[{"id":"bob"}]}).to_string())
                }
                ("GET", p) if p.starts_with("/api/v1/sessions/bob/messages") => {
                    let hit = |i: i64| {
                        json!({
                            "id": i,
                            "message_id": format!("M{}", i),
                            "chat_jid": "5511999999999@s.whatsapp.net",
                            "sender_jid": "5511999999999@s.whatsapp.net",
                            "direction": "in",
                            "msg_type": "image",
                            "msg_timestamp": recent,
                            "media": {"direct_path":"/v/x","media_key":"k","file_sha256":"a","file_enc_sha256":"b","file_length":5,"media_type":"image","mimetype":"image/jpeg"}
                        })
                    };
                    (200, json!({"messages":[hit(100), hit(99), hit(98)], "count":3, "next_cursor":null}).to_string())
                }
                ("POST", p) if p.contains("/media/download") => {
                    media_calls.fetch_add(1, Ordering::SeqCst);
                    (200, json!({"data":"aGVsbG8=","size":5}).to_string())
                }
                _ => (404, "{}".to_string()),
            }
        });

        let dir =
            std::env::temp_dir().join(format!("mymessages_waxum_overlap_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        let cfg = test_cfg(&server.base_url, &dir.join("media"));
        let api = WaxumApi::new(&server.base_url, Some("test-token"));

        let first = run_waxum_history_pass_with_api(&state, &cfg, &AccountsConfig::default(), &api)
            .unwrap();
        assert_eq!(first, 3);
        assert_eq!(media_calls.load(Ordering::SeqCst), 3);

        // Without overlap the pass stops at the cursor.
        let second =
            run_waxum_history_pass_with_api(&state, &cfg, &AccountsConfig::default(), &api)
                .unwrap();
        assert_eq!(second, 0);

        // With overlap the messages behind the cursor are re-read but skipped
        // before downloading their media again.
        media_calls.store(0, Ordering::SeqCst);
        let mut overlap_cfg = cfg.clone();
        overlap_cfg.history.overlap = 5;
        let third =
            run_waxum_history_pass_with_api(&state, &overlap_cfg, &AccountsConfig::default(), &api)
                .unwrap();
        assert_eq!(third, 0);
        assert_eq!(media_calls.load(Ordering::SeqCst), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_waxum_media_download_failure_is_retried() {
        let recent = (chrono::Utc::now() - chrono::Duration::hours(1))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let media_calls = Arc::new(AtomicUsize::new(0));
        let server = TestHttpServer::spawn({
            let media_calls = media_calls.clone();
            move |method, path, _body| {
                match (method, path) {
                ("GET", "/api/v1/sessions") => {
                    (200, json!({"sessions":[{"id":"bob"}]}).to_string())
                }
                ("GET", p) if p.starts_with("/api/v1/sessions/bob/messages") => (
                    200,
                    json!({"messages":[{
                        "id":100,"message_id":"M100",
                        "chat_jid":"5511999999999@s.whatsapp.net",
                        "sender_jid":"5511999999999@s.whatsapp.net",
                        "direction":"in","msg_type":"image","msg_timestamp":recent,
                        "media":{"direct_path":"/v/x","media_key":"k","file_sha256":"a","file_enc_sha256":"b","file_length":5,"media_type":"image","mimetype":"image/jpeg"}
                    }],"count":1,"next_cursor":null})
                    .to_string(),
                ),
                ("POST", p) if p.contains("/media/download") => {
                    let n = media_calls.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        (500, "{}".to_string())
                    } else {
                        (200, json!({"data":"aGVsbG8=","size":5}).to_string())
                    }
                }
                _ => (404, "{}".to_string()),
            }
            }
        });

        let dir =
            std::env::temp_dir().join(format!("mymessages_waxum_retry_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        let cfg = test_cfg(&server.base_url, &dir.join("media"));
        let api = WaxumApi::new(&server.base_url, Some("test-token"));

        // First pass: the download fails, the message is stored with a pending pointer.
        assert_eq!(
            run_waxum_history_pass_with_api(&state, &cfg, &AccountsConfig::default(), &api)
                .unwrap(),
            1
        );
        assert_eq!(media_calls.load(Ordering::SeqCst), 1);
        {
            let guard = state.db.lock().unwrap();
            let ext: Option<String> = guard
                .conn()
                .query_row("SELECT external_path FROM attachments LIMIT 1", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(ext, None);
            let raw: String = guard
                .conn()
                .query_row("SELECT raw_json FROM messages LIMIT 1", [], |r| r.get(0))
                .unwrap();
            assert!(raw.contains("media_pending"), "{raw}");
        }

        // Second pass: the cursor stops the walk, but the pending media is retried.
        assert_eq!(
            run_waxum_history_pass_with_api(&state, &cfg, &AccountsConfig::default(), &api)
                .unwrap(),
            0
        );
        assert_eq!(media_calls.load(Ordering::SeqCst), 2);
        let guard = state.db.lock().unwrap();
        let ext: Option<String> = guard
            .conn()
            .query_row("SELECT external_path FROM attachments LIMIT 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        let ext = ext.expect("attachment should be recovered");
        assert!(std::path::Path::new(&ext).exists());
        drop(guard);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_resolve_lid_conversation_merges_into_phone_chat() {
        let dir = std::env::temp_dir().join(format!("mymessages_waxum_lid_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        {
            let guard = state.db.lock().unwrap();
            guard.conn().execute_batch(
                "INSERT INTO sources (id, name) VALUES ('whatsapp','WhatsApp');
                 INSERT INTO contacts (id, source_id, account_id, remote_id, display_name, phone_number)
                   VALUES ('whatsapp:a:136305098883231@lid','whatsapp','a','136305098883231@lid', NULL, '5511888880000'),
                          ('whatsapp:a:5511888880000@s.whatsapp.net','whatsapp','a','5511888880000@s.whatsapp.net','Alice','5511888880000');",
            ).unwrap();
        }

        // LID direct chat with a known phone -> merged into the phone conversation.
        let mut msg = make_msg("136305098883231@lid", Some("5511888880000"), false);
        resolve_lid_conversation(&state, None, "bob", &mut msg);
        assert_eq!(msg.conversation_id, "5511888880000@s.whatsapp.net");
        assert_eq!(msg.conversation_name.as_deref(), Some("Alice"));

        // The pair is remembered for later messages and the WhatsApp jid_map.
        let mapped: String = state
            .db
            .lock()
            .unwrap()
            .conn()
            .query_row(
                "SELECT phone FROM lid_map WHERE lid='136305098883231@lid'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(mapped, "5511888880000");

        // Phone from the stored LID contact when the payload has none.
        let mut msg2 = make_msg("136305098883231@lid", None, false);
        resolve_lid_conversation(&state, None, "bob", &mut msg2);
        assert_eq!(msg2.conversation_id, "5511888880000@s.whatsapp.net");

        // Even without the contact phone, the learned lid_map resolves it.
        state
            .db
            .lock()
            .unwrap()
            .conn()
            .execute("UPDATE contacts SET phone_number=NULL", [])
            .unwrap();
        let mut msg2b = make_msg("136305098883231@lid", None, false);
        resolve_lid_conversation(&state, None, "bob", &mut msg2b);
        assert_eq!(msg2b.conversation_id, "5511888880000@s.whatsapp.net");

        // Explicit LID mapping (no stored contact phone needed).
        let mut cfg = AppConfig::default();
        cfg.adapters.waxum = Some(WaxumAdapterConfig {
            lid_phone_map: [("999@lid".to_string(), "5511888880000".to_string())].into(),
            ..Default::default()
        });
        let state2 = AppState::new(
            Database::open(dir.join("db2.sqlite3")).unwrap(),
            dir.clone(),
            cfg,
        );
        {
            let guard = state2.db.lock().unwrap();
            guard.conn().execute_batch(
                "INSERT INTO sources (id, name) VALUES ('whatsapp','WhatsApp');
                 INSERT INTO contacts (id, source_id, account_id, remote_id, display_name, phone_number)
                   VALUES ('whatsapp:a:5511888880000@s.whatsapp.net','whatsapp','a','5511888880000@s.whatsapp.net','Alice',NULL);",
            ).unwrap();
        }
        let mut msg3 = make_msg("999@lid", None, false);
        resolve_lid_conversation(
            &state2,
            state2.config.adapters.waxum.as_ref(),
            "bob",
            &mut msg3,
        );
        assert_eq!(msg3.conversation_id, "5511888880000@s.whatsapp.net");

        // Groups and already-resolved chats are untouched.
        let mut group = make_msg("120363@g.us", Some("5511888880000"), true);
        resolve_lid_conversation(&state, None, "bob", &mut group);
        assert_eq!(group.conversation_id, "120363@g.us");
        let mut normal = make_msg("5511888880000@s.whatsapp.net", Some("5511888880000"), false);
        resolve_lid_conversation(&state, None, "bob", &mut normal);
        assert_eq!(normal.conversation_id, "5511888880000@s.whatsapp.net");

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn make_msg(chat: &str, phone: Option<&str>, is_group: bool) -> CanonicalMessage {
        use crate::models::CanonicalParticipant;
        CanonicalMessage {
            id: "m1".into(),
            source: "whatsapp".into(),
            account: "a".into(),
            conversation_id: chat.into(),
            conversation_name: None,
            is_group,
            sender: CanonicalParticipant {
                id: chat.into(),
                name: None,
                phone_number: phone.map(str::to_string),
            },
            recipients: vec![],
            timestamp: chrono::Utc::now(),
            body: Some("oi".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        }
    }

    #[test]
    fn test_resolve_lid_conversation_uses_waxum_api_when_mapping_missing() {
        let server = TestHttpServer::spawn(|method, path, _body| {
            if method == "GET"
                && path.starts_with("/api/v1/sessions/rodrigo/contacts/")
                && path.ends_with("/lid")
            {
                (
                    200,
                    json!({"lid":"999","phone_number":"5511888880000","learning_source":"other"})
                        .to_string(),
                )
            } else {
                (404, "{}".to_string())
            }
        });
        let dir =
            std::env::temp_dir().join(format!("mymessages_waxum_lid_api_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);
        {
            let guard = state.db.lock().unwrap();
            guard.conn().execute_batch(
                "INSERT INTO sources (id, name) VALUES ('whatsapp','WhatsApp');
                 INSERT INTO contacts (id, source_id, account_id, remote_id, display_name, phone_number)
                   VALUES ('whatsapp:a:5511888880000@s.whatsapp.net','whatsapp','a','5511888880000@s.whatsapp.net','Alice',NULL);",
            ).unwrap();
        }
        let cfg = WaxumAdapterConfig {
            api_url: server.base_url.clone(),
            ..Default::default()
        };
        let mut msg = make_msg("999@lid", None, false);
        resolve_lid_conversation(&state, Some(&cfg), "rodrigo", &mut msg);
        assert_eq!(msg.conversation_id, "5511888880000@s.whatsapp.net");
        assert_eq!(msg.conversation_name.as_deref(), Some("Alice"));
        let learned: String = state
            .db
            .lock()
            .unwrap()
            .conn()
            .query_row("SELECT phone FROM lid_map WHERE lid='999@lid'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(learned, "5511888880000");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ensure_waxum_webhooks_registers_missing_only() {
        let hooks: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let posts = Arc::new(AtomicUsize::new(0));
        let server = TestHttpServer::spawn({
            let hooks = hooks.clone();
            let posts = posts.clone();
            move |method, path, body| match (method, path) {
                ("GET", "/api/v1/sessions") => {
                    (200, json!({"sessions":[{"id":"bob"}]}).to_string())
                }
                ("GET", "/api/v1/sessions/bob/webhooks") => {
                    let list: Vec<Value> = hooks
                        .lock()
                        .unwrap()
                        .iter()
                        .map(|u| json!({"id":"w1","url":u,"events":["all"],"enabled":true}))
                        .collect();
                    (
                        200,
                        json!({"webhooks": list, "count": list.len()}).to_string(),
                    )
                }
                ("POST", "/api/v1/sessions/bob/webhooks") => {
                    posts.fetch_add(1, Ordering::SeqCst);
                    let v: Value = serde_json::from_str(body).unwrap();
                    assert_eq!(v["secret"], "s3cret");
                    hooks
                        .lock()
                        .unwrap()
                        .push(v["url"].as_str().unwrap().to_string());
                    (200, json!({"id":"w1"}).to_string())
                }
                _ => (404, "{}".to_string()),
            }
        });

        let cfg = WaxumAdapterConfig {
            enabled: true,
            api_url: server.base_url.clone(),
            webhook_base_url: Some("http://mymessages.home.arpa".into()),
            ..Default::default()
        };
        let api = WaxumApi::new(&server.base_url, Some("test-token"));
        assert_eq!(
            ensure_waxum_webhooks_with_api(
                &cfg,
                &api,
                "http://mymessages.home.arpa",
                Some("s3cret")
            )
            .unwrap(),
            1
        );
        assert_eq!(
            ensure_waxum_webhooks_with_api(
                &cfg,
                &api,
                "http://mymessages.home.arpa",
                Some("s3cret")
            )
            .unwrap(),
            0
        );
        assert_eq!(posts.load(Ordering::SeqCst), 1);
        assert_eq!(
            hooks.lock().unwrap()[0],
            "http://mymessages.home.arpa/v1/webhook/waxum"
        );
    }

    #[test]
    fn test_waxum_multi_session_destinations() {
        use base64::Engine;
        let recent = (chrono::Utc::now() - chrono::Duration::hours(1))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let server = TestHttpServer::spawn(move |method, path, _body| match (method, path) {
            ("GET", "/api/v1/sessions") => (
                200,
                json!({"sessions":[
                    {"id":"bob","phone_number":"5511999990000"},
                    {"id":"backup","phone_number":"5511888888888"},
                    {"id":"disabled"}
                ]})
                .to_string(),
            ),
            ("GET", p) if p.starts_with("/api/v1/sessions/") && p.contains("/messages") => {
                let sid = p.split('/').nth(4).unwrap_or("");
                let seq = if sid == "bob" { 50 } else { 60 };
                (
                    200,
                    json!({"messages":[{
                        "id":seq,"message_id":format!("M_{}", sid),
                        "chat_jid":"5511999999999@s.whatsapp.net",
                        "sender_jid":"5511999999999@s.whatsapp.net",
                        "direction":"in","msg_type":"image","msg_timestamp":recent,
                        "media":{"direct_path":"/v/x","media_key":"k","file_sha256":"a","file_enc_sha256":"b","file_length":3,"media_type":"image","mimetype":"image/png"}
                    }],"count":1,"next_cursor":null})
                    .to_string(),
                )
            }
            ("POST", p) if p.contains("/media/download") => {
                let sid = p.split('/').nth(4).unwrap_or("");
                let bytes = if sid == "bob" {
                    b"bob-bytes".to_vec()
                } else {
                    b"backup-bytes".to_vec()
                };
                (
                    200,
                    json!({
                        "data": base64::engine::general_purpose::STANDARD.encode(&bytes),
                        "size": bytes.len()
                    })
                    .to_string(),
                )
            }
            _ => (404, "{}".to_string()),
        });

        let dir =
            std::env::temp_dir().join(format!("mymessages_waxum_multi_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = test_state(&dir);

        let mut cfg = test_cfg(&server.base_url, &dir.join("fallback"));
        cfg.history.accounts = vec![];
        for (session, account, media) in [
            ("bob", "acct_bob", "bob_media"),
            ("backup", "acct_backup", "backup_media"),
        ] {
            cfg.sessions.insert(
                session.to_string(),
                crate::config::WaxumSessionConfig {
                    account: Some(account.to_string()),
                    media_dir: Some(dir.join(media)),
                    enabled: None,
                },
            );
        }
        cfg.sessions.insert(
            "disabled".to_string(),
            crate::config::WaxumSessionConfig {
                enabled: Some(false),
                ..Default::default()
            },
        );

        let api = WaxumApi::new(&server.base_url, Some("test-token"));
        let indexed =
            run_waxum_history_pass_with_api(&state, &cfg, &AccountsConfig::default(), &api)
                .unwrap();
        assert_eq!(indexed, 2, "disabled session skipped, two sessions indexed");

        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let mut stmt = db
            .conn()
            .prepare("SELECT DISTINCT account_id FROM messages ORDER BY account_id")
            .unwrap();
        let accounts: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(accounts, vec!["acct_backup", "acct_bob"]);

        let count = |p: &std::path::Path| -> usize {
            fn walk(dir: &std::path::Path, n: &mut usize) {
                if let Ok(entries) = std::fs::read_dir(dir) {
                    for e in entries.flatten() {
                        if e.path().is_dir() {
                            walk(&e.path(), n);
                        } else {
                            *n += 1;
                        }
                    }
                }
            }
            let mut n = 0;
            walk(p, &mut n);
            n
        };
        assert_eq!(count(&dir.join("bob_media")), 1);
        assert_eq!(count(&dir.join("backup_media")), 1);
        assert_eq!(count(&dir.join("fallback")), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
