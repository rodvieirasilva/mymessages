use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::state::AppState;

#[derive(Debug, Deserialize)]
pub struct PeopleQuery {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub account: Option<String>,
    pub source: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PersonSummary {
    pub id: String,
    pub display_name: Option<String>,
    pub remote_id: String,
    pub total_messages: i64,
    pub chat_count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PersonChatStat {
    pub chat_id: String,
    pub chat_name: Option<String>,
    pub source: String,
    pub message_count: i64,
    pub last_message_at: i64,
}

#[utoipa::path(
    get,
    path = "/v1/people",
    tag = "people",
    params(
        ("limit" = Option<usize>, Query, description = "Maximum people to return (default 50, max 200)"),
        ("offset" = Option<usize>, Query, description = "Pagination offset (default 0)"),
        ("account" = Option<String>, Query, description = "Filter by account ID"),
        ("source" = Option<String>, Query, description = "Filter by source ID"),
    ),
    responses(
        (status = 200, description = "List of people with message and chat counts", body = Vec<PersonSummary>),
        (status = 500, description = "Database error")
    )
)]
pub async fn list_people_handler(
    State(state): State<AppState>,
    Query(params): Query<PeopleQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let db = state.reader_db().lock().map_err(|e| {
        (StatusCode::INTERNAL_SERVER_ERROR, format!("DB lock error: {}", e))
    })?;

    let limit = params.limit.unwrap_or(50).min(200) as i64;
    let offset = params.offset.unwrap_or(0) as i64;

    let mut stmt = db
        .conn()
        .prepare(
            "SELECT ct.id, ct.display_name, ct.remote_id,
                    COUNT(m.id) as total_messages,
                    COUNT(DISTINCT m.conversation_id) as chat_count
             FROM contacts ct
             JOIN messages m ON m.sender_id = ct.id
             WHERE (?1 IS NULL OR m.account_id = ?1)
               AND (?2 IS NULL OR m.source_id = ?2)
             GROUP BY ct.id
             ORDER BY total_messages DESC
             LIMIT ?3 OFFSET ?4",
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Query prepare error: {}", e)))?;

    let rows = stmt
        .query_map(
            rusqlite::params![params.account, params.source, limit, offset],
            |r| {
                Ok(PersonSummary {
                    id: r.get(0)?,
                    display_name: r.get(1)?,
                    remote_id: r.get(2)?,
                    total_messages: r.get(3)?,
                    chat_count: r.get(4)?,
                })
            },
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Query error: {}", e)))?;

    let mut people = Vec::new();
    for row in rows.flatten() {
        people.push(row);
    }
    Ok(Json(people))
}

#[utoipa::path(
    get,
    path = "/v1/people/{id}/chats",
    tag = "people",
    params(
        ("id" = String, Path, description = "Contact unique ID"),
        ("limit" = Option<usize>, Query, description = "Maximum chats to return (default 50, max 200)"),
        ("offset" = Option<usize>, Query, description = "Pagination offset (default 0)"),
        ("account" = Option<String>, Query, description = "Filter by account ID"),
        ("source" = Option<String>, Query, description = "Filter by source ID"),
    ),
    responses(
        (status = 200, description = "Chats this person belongs to", body = Vec<PersonChatStat>),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_person_chats_handler(
    State(state): State<AppState>,
    Path(person_id): Path<String>,
    Query(params): Query<PeopleQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let db = state.reader_db().lock().map_err(|e| {
        (StatusCode::INTERNAL_SERVER_ERROR, format!("DB lock error: {}", e))
    })?;

    let limit = params.limit.unwrap_or(50).min(200) as i64;
    let offset = params.offset.unwrap_or(0) as i64;

    let mut stmt = db
        .conn()
        .prepare(
            "SELECT c.id, c.name, c.source_id, COUNT(m.id) as cnt, MAX(m.timestamp) as last_ts
             FROM messages m
             JOIN conversations c ON c.id = m.conversation_id
             WHERE m.sender_id = ?1
               AND (?2 IS NULL OR m.account_id = ?2)
               AND (?3 IS NULL OR m.source_id = ?3)
             GROUP BY c.id
             ORDER BY cnt DESC
             LIMIT ?4 OFFSET ?5",
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Query prepare error: {}", e)))?;

    let rows = stmt
        .query_map(
            rusqlite::params![person_id, params.account, params.source, limit, offset],
            |r| {
                Ok(PersonChatStat {
                    chat_id: r.get(0)?,
                    chat_name: r.get(1)?,
                    source: r.get(2)?,
                    message_count: r.get(3)?,
                    last_message_at: r.get(4)?,
                })
            },
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Query error: {}", e)))?;

    let mut chats = Vec::new();
    for row in rows.flatten() {
        chats.push(row);
    }
    Ok(Json(chats))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::Database;

    #[tokio::test]
    async fn test_list_people_and_person_chats_handlers() {
        let db = Database::in_memory().unwrap();
        db.conn()
            .execute_batch(
                "INSERT OR IGNORE INTO sources (id, name) VALUES ('whatsapp', 'WhatsApp');
                 INSERT INTO contacts (id, source_id, account_id, remote_id, display_name) VALUES ('ct1', 'whatsapp', 'acc1', '5511999', 'Alice');
                 INSERT INTO conversations (id, source_id, account_id, remote_id, name, is_group) VALUES ('conv1', 'whatsapp', 'acc1', 'g1', 'Chat 1', 0);
                 INSERT INTO messages (id, source_id, account_id, conversation_id, sender_id, timestamp, body, eml_path, has_attachments, is_from_me, content_hash)
                 VALUES ('m1', 'whatsapp', 'acc1', 'conv1', 'ct1', 1700000000, 'hello', 'a.eml', 0, 0, 'h1');",
            )
            .unwrap();
        let state = AppState::new(db, ":memory:".into(), AppConfig::default());
        let q = PeopleQuery { limit: Some(10), offset: Some(0), account: Some("acc1".into()), source: Some("whatsapp".into()) };
        let resp = list_people_handler(State(state.clone()), Query(q)).await.unwrap().into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let q2 = PeopleQuery { limit: Some(10), offset: Some(0), account: None, source: None };
        let resp2 = get_person_chats_handler(State(state), Path("ct1".to_string()), Query(q2))
            .await
            .unwrap()
            .into_response();
        assert_eq!(resp2.status(), StatusCode::OK);
    }
}
