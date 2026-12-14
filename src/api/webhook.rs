use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

use crate::adapters::SourceAdapter;
use crate::adapters::evolution::EvolutionApiAdapter;
use crate::adapters::telegram_mcp::TelegramAdapter;
use crate::adapters::waha::WahaAdapter;
use crate::adapters::waxum::WaxumAdapter;
use crate::api::state::AppState;
use crate::models::CanonicalMessage;

#[derive(Debug, Serialize, ToSchema)]
pub struct WebhookResult {
    pub status: String,
    pub message_id: Option<String>,
    pub content_hash: Option<String>,
    pub eml_path: Option<String>,
}

impl WebhookResult {
    pub fn ignored() -> Self {
        Self {
            status: "ignored".into(),
            message_id: None,
            content_hash: None,
            eml_path: None,
        }
    }
}

/// Verify an optional HMAC-SHA256 webhook signature.
///
/// Accepted schemes (all over the raw JSON body):
/// - `X-Webhook-Signature: sha256=<hex>` (waxum, timestamp-prefixed variant below)
/// - `X-Webhook-Signature: sha256=<hex>` over `<timestamp>.<body>` when `X-Webhook-Timestamp` is set (waxum)
/// - `webhook-signature: v1,<base64>` over `<event_id>.<timestamp>.<body>` (telegram-mcp Events protocol)
fn verify_webhook_secret(
    headers: &axum::http::HeaderMap,
    body: &[u8],
    secret_env: Option<&str>,
    label: &str,
) -> Result<(), (StatusCode, String)> {
    let Some(env_name) = secret_env.filter(|s| !s.trim().is_empty()) else {
        return Ok(());
    };
    let creds = crate::config::CredentialsStore::load(None);
    let Some(secret) = creds.get(env_name) else {
        return Err((
            StatusCode::UNAUTHORIZED,
            format!("{} webhook secret env {} is not set", label, env_name),
        ));
    };
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let timestamp = header("x-webhook-timestamp");
    let signed_body = match &timestamp {
        Some(ts) => [ts.as_bytes(), b".", body].concat(),
        None => body.to_vec(),
    };

    let provided =
        header("x-webhook-signature").map(|v| v.trim_start_matches("sha256=").to_string());
    if let Some(sig) = provided {
        if hmac_hex_matches(&secret, &signed_body, &sig) {
            return Ok(());
        }
        return Err((
            StatusCode::UNAUTHORIZED,
            format!("Invalid {} webhook signature", label),
        ));
    }

    if let Some(sig_header) = header("webhook-signature") {
        let event_id = header("webhook-id").unwrap_or_default();
        let ts = timestamp.clone().unwrap_or_default();
        let signed = [event_id.as_bytes(), b".", ts.as_bytes(), b".", body].concat();
        for part in sig_header.split(' ') {
            let encoded = part.trim_start_matches("v1,");
            if hmac_b64_matches(&secret, &signed, encoded) {
                return Ok(());
            }
        }
        return Err((
            StatusCode::UNAUTHORIZED,
            format!("Invalid {} webhook signature", label),
        ));
    }

    Err((
        StatusCode::UNAUTHORIZED,
        format!("Missing {} webhook signature header", label),
    ))
}

fn hmac_hex_matches(secret: &str, data: &[u8], expected_hex: &str) -> bool {
    let Ok(expected) = hex::decode(expected_hex.trim()) else {
        return false;
    };
    let computed = hmac_sha256(secret.as_bytes(), data);
    constant_time_eq(&computed, &expected)
}

fn hmac_b64_matches(secret: &str, data: &[u8], expected_b64: &str) -> bool {
    use base64::Engine;
    let Ok(expected) = base64::engine::general_purpose::STANDARD.decode(expected_b64.trim()) else {
        return false;
    };
    let computed = hmac_sha256(secret.as_bytes(), data);
    constant_time_eq(&computed, &expected)
}

/// Minimal HMAC-SHA256 (RFC 2104) over the `sha2` dependency already used by the hasher.
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut block_key = [0u8; 64];
    if key.len() > 64 {
        let digest = Sha256::digest(key);
        block_key[..32].copy_from_slice(&digest);
    } else {
        block_key[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block_key.map(|b| b ^ 0x36));
    inner.update(data);
    let inner_digest = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(block_key.map(|b| b ^ 0x5c));
    outer.update(inner_digest);
    outer.finalize().into()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn ingest_message(
    state: &AppState,
    msg: &CanonicalMessage,
) -> Result<WebhookResult, (StatusCode, String)> {
    let content_hash = msg.compute_content_hash();
    let report = crate::sync::ingest_message(state, msg).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Storage pipeline error: {}", e),
        )
    })?;
    Ok(WebhookResult {
        status: match report.status {
            crate::sync::IngestStatus::Indexed => "indexed",
            crate::sync::IngestStatus::Duplicate => "duplicate_skipped",
        }
        .into(),
        message_id: Some(msg.id.clone()),
        content_hash: Some(content_hash),
        eml_path: report.eml_path,
    })
}

#[utoipa::path(
    post,
    path = "/v1/webhook/evolution",
    tag = "webhook",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Webhook processed successfully", body = WebhookResult),
        (status = 400, description = "Invalid webhook payload"),
        (status = 403, description = "Evolution adapter is disabled"),
        (status = 500, description = "Database or storage pipeline error")
    )
)]
pub async fn evolution_webhook_handler(
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    if !state.config.adapters.evolution.enabled {
        return Err((
            StatusCode::FORBIDDEN,
            "Evolution API adapter is disabled".into(),
        ));
    }

    let adapter = EvolutionApiAdapter::new();
    let mut msg = match adapter.parse_webhook(&payload) {
        Ok(Some(m)) => m,
        Ok(None) => return Ok(Json(WebhookResult::ignored())),
        Err(e) => {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Failed to parse webhook: {}", e),
            ));
        }
    };
    msg.set_capture("webhook");

    let res = ingest_message(&state, &msg)?;
    Ok(Json(res))
}

#[utoipa::path(
    post,
    path = "/v1/webhook/waha",
    tag = "webhook",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "WAHA webhook processed successfully", body = WebhookResult),
        (status = 400, description = "Invalid webhook payload"),
        (status = 403, description = "WAHA adapter is disabled"),
        (status = 500, description = "Database or storage pipeline error")
    )
)]
pub async fn waha_webhook_handler(
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    if !state.config.adapters.waha.enabled {
        return Err((StatusCode::FORBIDDEN, "WAHA adapter is disabled".into()));
    }

    let adapter = WahaAdapter::new();
    let mut msg = match adapter.parse_webhook(&payload) {
        Ok(Some(m)) => m,
        Ok(None) => return Ok(Json(WebhookResult::ignored())),
        Err(e) => {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Failed to parse WAHA webhook: {}", e),
            ));
        }
    };
    msg.set_capture("webhook");

    let res = ingest_message(&state, &msg)?;
    Ok(Json(res))
}

#[utoipa::path(
    post,
    path = "/v1/webhook/waxum",
    tag = "webhook",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Waxum webhook processed successfully", body = WebhookResult),
        (status = 400, description = "Invalid webhook payload"),
        (status = 401, description = "Missing or invalid webhook signature"),
        (status = 403, description = "Waxum adapter is disabled"),
        (status = 500, description = "Database or storage pipeline error")
    )
)]
pub async fn waxum_webhook_handler(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let Some(cfg) = state.config.adapters.waxum.clone() else {
        return Err((
            StatusCode::FORBIDDEN,
            "Waxum adapter is not configured".into(),
        ));
    };
    if !cfg.enabled {
        return Err((StatusCode::FORBIDDEN, "Waxum adapter is disabled".into()));
    }
    verify_webhook_secret(&headers, &body, cfg.webhook_secret_env.as_deref(), "waxum")?;
    let payload: Value = serde_json::from_slice(&body)
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Invalid JSON body: {}", e)))?;

    let adapter = WaxumAdapter::new().with_ignored_chats(cfg.ignored_chats.clone());
    let mut msg = match adapter.parse_webhook(&payload) {
        Ok(Some(m)) => m,
        Ok(None) => return Ok(Json(WebhookResult::ignored())),
        Err(e) => {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Failed to parse waxum webhook: {}", e),
            ));
        }
    };
    let session = msg.account.clone();
    msg.account = crate::sync::waxum_sync::session_account(
        &cfg,
        &state.config.accounts,
        &session,
        msg.sender.phone_number.as_deref(),
    );
    msg.sender.phone_number = state
        .config
        .accounts
        .resolve_contact_phone(msg.sender.phone_number.as_deref());
    msg.set_capture("webhook");
    crate::sync::waxum_sync::resolve_lid_conversation(&state, Some(&cfg), &session, &mut msg);

    // Answer first: the media is downloaded afterwards, in the background.
    let res = ingest_message(&state, &msg)?;
    if cfg.download_media {
        spawn_media_download(state.clone(), cfg.clone(), session.clone(), msg.clone());
    }
    Ok(Json(res))
}

/// Download webhook media after the response was sent and attach the stored
/// files to the already indexed message (a later sync pass retries failures).
fn spawn_media_download(
    state: AppState,
    cfg: crate::config::WaxumAdapterConfig,
    session: String,
    msg: crate::models::CanonicalMessage,
) {
    tokio::task::spawn_blocking(move || {
        let mut enriched = msg;
        if let Err(e) =
            crate::sync::waxum_sync::download_waxum_media(&state, &cfg, &session, &mut enriched)
        {
            tracing::warn!("waxum webhook media handling failed: {}", e);
            return;
        }
        let Ok(db) = state.db.lock() else { return };
        for att in &enriched.attachments {
            let Some(path) = &att.external_path else {
                continue;
            };
            let _ = db.conn().execute(
                "UPDATE attachments SET external_path = ?2, file_size = ?3
                 WHERE message_id = ?1 AND external_path IS NULL",
                rusqlite::params![
                    enriched_full_id(&enriched),
                    path.to_string_lossy(),
                    att.file_size as i64
                ],
            );
        }
    });
}

fn enriched_full_id(msg: &crate::models::CanonicalMessage) -> String {
    crate::models::scoped_id(&msg.source, &msg.account, &msg.id)
}

#[utoipa::path(
    post,
    path = "/v1/webhook/telegram",
    tag = "webhook",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Telegram webhook processed successfully", body = WebhookResult),
        (status = 400, description = "Invalid webhook payload"),
        (status = 401, description = "Missing or invalid webhook signature"),
        (status = 403, description = "Telegram adapter is disabled"),
        (status = 500, description = "Database or storage pipeline error")
    )
)]
pub async fn telegram_webhook_handler(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let Some(cfg) = state.config.adapters.telegram.clone() else {
        return Err((
            StatusCode::FORBIDDEN,
            "Telegram adapter is not configured".into(),
        ));
    };
    if !cfg.enabled {
        return Err((StatusCode::FORBIDDEN, "Telegram adapter is disabled".into()));
    }
    verify_webhook_secret(
        &headers,
        &body,
        cfg.webhook_secret_env.as_deref(),
        "telegram",
    )?;
    let payload: Value = serde_json::from_slice(&body)
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Invalid JSON body: {}", e)))?;

    let adapter = TelegramAdapter::new();
    let mut msg = match adapter.parse_webhook(&payload) {
        Ok(Some(m)) => m,
        Ok(None) => return Ok(Json(WebhookResult::ignored())),
        Err(e) => {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Failed to parse telegram webhook: {}", e),
            ));
        }
    };
    let upstream = msg.account.clone();
    msg.account = state.config.accounts.resolve_account(&upstream, None);
    msg.sender.phone_number = state
        .config
        .accounts
        .resolve_contact_phone(msg.sender.phone_number.as_deref());
    msg.set_capture("webhook");
    // Push events from telegram-mcp only carry ids; history sync fetches the
    // full message. Ingesting an id-only stub would block that richer pull.
    if msg.body.is_none() && msg.attachments.is_empty() {
        return Ok(Json(WebhookResult::ignored()));
    }

    let res = ingest_message(&state, &msg)?;
    Ok(Json(res))
}

#[path = "webhook_test.rs"]
#[cfg(test)]
mod tests;
