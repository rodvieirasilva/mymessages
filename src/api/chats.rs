use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;

use crate::api::state::AppState;
use crate::index::{ChatSummary, SearchResult, get_chat_messages_window};

#[derive(Debug, Deserialize)]
pub struct ChatMessagesQuery {
    pub limit: Option<usize>,
    pub before: Option<i64>,
    pub after: Option<i64>,
    pub around: Option<i64>,
}

#[derive(Debug, Deserialize, Default)]
pub struct ChatsFilter {
    pub source: Option<String>,
    pub account: Option<String>,
    pub query: Option<String>,
    pub has_media: Option<bool>,
    pub media_type: Option<String>,
    pub is_from_me: Option<bool>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub include_last_message: Option<bool>,
}

#[utoipa::path(
    get,
    path = "/v1/chats",
    tag = "chats",
    params(
        ("source" = Option<String>, Query, description = "Filter conversations by source ID (e.g. whatsapp)"),
        ("account" = Option<String>, Query, description = "Filter conversations by account ID"),
        ("query" = Option<String>, Query, description = "Filter conversations by name, remote ID, or message text")
    ),
    responses(
        (status = 200, description = "List of conversation summaries", body = Vec<ChatSummary>),
        (status = 500, description = "Database error")
    )
)]
pub async fn list_chats_handler(
    State(state): State<AppState>,
    Query(params): Query<ChatsFilter>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let include_last = params.include_last_message.unwrap_or(true);
    let cache_key = format!(
        "chats:{}:{}:{}:{:?}:{}:{:?}:{:?}:{:?}:{}",
        params.source.as_deref().unwrap_or(""),
        params.account.as_deref().unwrap_or(""),
        params.query.as_deref().unwrap_or("").trim(),
        params.has_media,
        params.media_type.as_deref().unwrap_or(""),
        params.is_from_me,
        params.limit,
        params.offset,
        include_last
    );
    if let Some((body, total_hdr)) = state.cache_get(&cache_key) {
        return Ok((
            [
                (
                    axum::http::header::CONTENT_TYPE,
                    "application/json".to_string(),
                ),
                (
                    axum::http::header::HeaderName::from_static("x-total-count"),
                    total_hdr.unwrap_or_else(|| "0".into()),
                ),
            ],
            body,
        ));
    }

    let state_bg = state.clone();
    let cache_key_bg = cache_key.clone();
    let (body, total_str) = tokio::task::spawn_blocking(move || {
        let db = state_bg.reader_db().lock().map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("DB lock error: {}", e),
            )
        })?;

        let scope_ids = crate::index::resolve_account_scope(
            db.conn(),
            &state_bg.config.accounts.groups,
            params.account.as_deref(),
        )
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to resolve account scope: {}", e),
            )
        })?;

        let (chats, total) = crate::index::list_chats_paginated(
            db.conn(),
            params.source.as_deref(),
            None,
            scope_ids.as_deref(),
            params.query.as_deref(),
            params.has_media,
            params.media_type.as_deref(),
            params.is_from_me,
            params.limit,
            params.offset,
            include_last,
        )
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to list chats: {}", e),
            )
        })?;

        let body = serde_json::to_string(&chats).unwrap_or_else(|_| "[]".into());
        let total_str = total.to_string();
        state_bg.cache_put(cache_key_bg, body.clone(), Some(total_str.clone()));
        Ok::<(String, String), (StatusCode, String)>((body, total_str))
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Chats task error: {}", e),
        )
    })??;
    Ok((
        [
            (
                axum::http::header::CONTENT_TYPE,
                "application/json".to_string(),
            ),
            (
                axum::http::header::HeaderName::from_static("x-total-count"),
                total_str,
            ),
        ],
        body,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/chats/{id}/messages",
    tag = "chats",
    params(
        ("id" = String, Path, description = "Conversation unique ID"),
        ("limit" = Option<usize>, Query, description = "Maximum messages to return (default 50)"),
        ("before" = Option<i64>, Query, description = "Fetch messages older than this timestamp"),
        ("after" = Option<i64>, Query, description = "Fetch messages newer than this timestamp"),
        ("around" = Option<i64>, Query, description = "Fetch messages centered around this timestamp"),
    ),
    responses(
        (status = 200, description = "List of messages in conversation", body = Vec<SearchResult>),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_chat_messages_handler(
    State(state): State<AppState>,
    Path(chat_id): Path<String>,
    Query(params): Query<ChatMessagesQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let limit = params.limit.unwrap_or(50);
    let messages = tokio::task::spawn_blocking(move || {
        let db = state.reader_db().lock().map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("DB lock error: {}", e),
            )
        })?;
        get_chat_messages_window(
            db.conn(),
            &chat_id,
            limit,
            params.before,
            params.after,
            params.around,
        )
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to get chat messages: {}", e),
            )
        })
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Messages task error: {}", e),
        )
    })??;

    Ok(Json(messages))
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct ChatParticipant {
    pub id: String,
    pub display_name: Option<String>,
    pub remote_id: String,
    pub message_count: i64,
}

#[utoipa::path(
    get,
    path = "/v1/chats/{id}/participants",
    tag = "chats",
    params(
        ("id" = String, Path, description = "Conversation unique ID"),
    ),
    responses(
        (status = 200, description = "List of participants in conversation", body = Vec<ChatParticipant>),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_chat_participants_handler(
    State(state): State<AppState>,
    Path(chat_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let db = state.reader_db().lock().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("DB lock error: {}", e),
        )
    })?;

    let mut stmt = db
        .conn()
        .prepare(
            "SELECT ct.id, ct.display_name, ct.remote_id, COUNT(m.id) as cnt
             FROM messages m
             JOIN contacts ct ON ct.id = m.sender_id
             WHERE m.conversation_id = ?1
             GROUP BY ct.id
             ORDER BY cnt DESC",
        )
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Query prepare error: {}", e),
            )
        })?;

    let rows = stmt
        .query_map(rusqlite::params![chat_id], |r| {
            Ok(ChatParticipant {
                id: r.get(0)?,
                display_name: r.get(1)?,
                remote_id: r.get(2)?,
                message_count: r.get(3)?,
            })
        })
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Query error: {}", e),
            )
        })?;

    let mut participants = Vec::new();
    for row in rows.flatten() {
        participants.push(row);
    }
    Ok(Json(participants))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::Database;

    #[tokio::test]
    async fn test_list_and_get_chat_messages_handler() {
        let db = Database::in_memory().unwrap();
        let state = AppState::new(db, std::env::temp_dir(), AppConfig::default());

        let resp_list = list_chats_handler(
            State(state.clone()),
            Query(ChatsFilter {
                limit: Some(50),
                offset: Some(0),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp_list.into_response().status(), StatusCode::OK);

        let resp_list_filter = list_chats_handler(
            State(state.clone()),
            Query(ChatsFilter {
                source: Some("whatsapp".into()),
                account: Some("default".into()),
                query: Some("test".into()),
                has_media: Some(false),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp_list_filter.into_response().status(), StatusCode::OK);

        let resp_msgs = get_chat_messages_handler(
            State(state),
            Path("chat_123".into()),
            Query(ChatMessagesQuery {
                limit: Some(10),
                before: None,
                after: None,
                around: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp_msgs.into_response().status(), StatusCode::OK);
    }
}
