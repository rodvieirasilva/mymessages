use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

use crate::api::state::AppState;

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
    responses(
        (status = 200, description = "List of people with message and chat counts", body = Vec<PersonSummary>),
        (status = 500, description = "Database error")
    )
)]
pub async fn list_people_handler(State(state): State<AppState>) -> Result<impl IntoResponse, (StatusCode, String)> {
    let db = state.reader_db().lock().map_err(|e| {
        (StatusCode::INTERNAL_SERVER_ERROR, format!("DB lock error: {}", e))
    })?;

    let mut stmt = db
        .conn()
        .prepare(
            "SELECT ct.id, ct.display_name, ct.remote_id,
                    COUNT(m.id) as total_messages,
                    COUNT(DISTINCT m.conversation_id) as chat_count
             FROM contacts ct
             JOIN messages m ON m.sender_id = ct.id
             GROUP BY ct.id
             ORDER BY total_messages DESC
             LIMIT 200",
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Query prepare error: {}", e)))?;

    let rows = stmt
        .query_map([], |r| {
            Ok(PersonSummary {
                id: r.get(0)?,
                display_name: r.get(1)?,
                remote_id: r.get(2)?,
                total_messages: r.get(3)?,
                chat_count: r.get(4)?,
            })
        })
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
    ),
    responses(
        (status = 200, description = "Chats this person belongs to", body = Vec<PersonChatStat>),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_person_chats_handler(
    State(state): State<AppState>,
    Path(person_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let db = state.reader_db().lock().map_err(|e| {
        (StatusCode::INTERNAL_SERVER_ERROR, format!("DB lock error: {}", e))
    })?;

    let mut stmt = db
        .conn()
        .prepare(
            "SELECT c.id, c.name, c.source_id, COUNT(m.id) as cnt, MAX(m.timestamp) as last_ts
             FROM messages m
             JOIN conversations c ON c.id = m.conversation_id
             WHERE m.sender_id = ?1
             GROUP BY c.id
             ORDER BY cnt DESC",
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Query prepare error: {}", e)))?;

    let rows = stmt
        .query_map(rusqlite::params![person_id], |r| {
            Ok(PersonChatStat {
                chat_id: r.get(0)?,
                chat_name: r.get(1)?,
                source: r.get(2)?,
                message_count: r.get(3)?,
                last_message_at: r.get(4)?,
            })
        })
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
        let state = AppState::new(db, ":memory:".into(), AppConfig::default());
        let resp = list_people_handler(State(state.clone())).await.unwrap().into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let resp2 = get_person_chats_handler(State(state), Path("c1".to_string()))
            .await
            .unwrap()
            .into_response();
        assert_eq!(resp2.status(), StatusCode::OK);
    }
}
