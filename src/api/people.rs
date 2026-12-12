use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::state::AppState;

#[derive(Debug, Deserialize, Default)]
pub struct PeopleQuery {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub account: Option<String>,
    pub source: Option<String>,
    pub query: Option<String>,
    pub sort: Option<String>,
    pub include_chats: Option<bool>,
    pub chats_limit: Option<usize>,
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
pub struct PersonProfile {
    pub id: String,
    pub display_name: Option<String>,
    pub remote_id: String,
    pub total_messages: i64,
    pub chat_count: i64,
    pub first_seen: Option<i64>,
    pub last_seen: Option<i64>,
    pub sources: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chats: Option<Vec<PersonChatStat>>,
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
    let limit = params.limit.unwrap_or(50).min(200) as i64;
    let offset = params.offset.unwrap_or(0) as i64;
    let sort_key = params.sort.as_deref().unwrap_or("messages");
    let cache_key = format!(
        "people:{}:{}:{}:{}:{}:{}",
        params.account.as_deref().unwrap_or(""),
        params.source.as_deref().unwrap_or(""),
        params.query.as_deref().unwrap_or("").trim(),
        sort_key,
        limit,
        offset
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
    let sort_key_owned = sort_key.to_string();
    let (body, total_str) = tokio::task::spawn_blocking(move || {
        let db = state_bg.reader_db().lock().map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("DB lock error: {}", e),
            )
        })?;

        let q_pat = params
            .query
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s));

        let scope_ids = crate::index::resolve_account_scope(
            db.conn(),
            &state_bg.config.accounts.groups,
            params.account.as_deref(),
        )
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Account scope error: {}", e),
            )
        })?;
        let acct_json = crate::index::account_ids_json(scope_ids.as_deref());

        let order_by = match sort_key_owned.as_str() {
            "name" => "COALESCE(NULLIF(ct.display_name, ''), ct.remote_id) COLLATE NOCASE ASC",
            "chats" => "chat_count DESC, total_messages DESC",
            _ => "total_messages DESC",
        };

        let sql = format!(
            "WITH msg_agg AS (
                 SELECT contact_id, SUM(msg_count) as total_messages
                 FROM contact_stats
                 WHERE (?1 IS NULL OR account_id IN (SELECT value FROM json_each(?1)))
                   AND (?2 IS NULL OR source_id = ?2)
                 GROUP BY contact_id
             ),
             chat_agg AS (
                 SELECT contact_id, COUNT(*) as chat_count
                 FROM contact_conv_pairs
                 WHERE (?1 IS NULL OR account_id IN (SELECT value FROM json_each(?1)))
                   AND (?2 IS NULL OR source_id = ?2)
                 GROUP BY contact_id
             ),
             grouped AS (
                 SELECT ct.id, ct.display_name, ct.remote_id,
                        ma.total_messages,
                        COALESCE(ca.chat_count, 0) as chat_count
                 FROM contacts ct
                 JOIN msg_agg ma ON ma.contact_id = ct.id
                 LEFT JOIN chat_agg ca ON ca.contact_id = ct.id
                 WHERE (?3 IS NULL OR ct.display_name LIKE ?3 OR ct.remote_id LIKE ?3)
             )
             SELECT id, display_name, remote_id, total_messages, chat_count,
                    COUNT(*) OVER() AS total_count
             FROM grouped ct
             ORDER BY {order_by}
             LIMIT ?4 OFFSET ?5"
        );

        let mut stmt = db.conn().prepare(&sql).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Query prepare error: {}", e),
            )
        })?;

        let mut total: i64 = 0;
        let rows = stmt
            .query_map(
                rusqlite::params![acct_json.as_deref(), params.source, q_pat, limit, offset],
                |r| {
                    Ok((
                        PersonSummary {
                            id: r.get(0)?,
                            display_name: r.get(1)?,
                            remote_id: r.get(2)?,
                            total_messages: r.get(3)?,
                            chat_count: r.get(4)?,
                        },
                        r.get::<_, i64>(5)?,
                    ))
                },
            )
            .map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Query error: {}", e),
                )
            })?;

        let mut people = Vec::new();
        for (p, t) in rows.flatten() {
            total = t;
            people.push(p);
        }
        let body = serde_json::to_string(&people).unwrap_or_else(|_| "[]".into());
        let total_str = total.to_string();
        state_bg.cache_put(cache_key_bg, body.clone(), Some(total_str.clone()));
        Ok::<(String, String), (StatusCode, String)>((body, total_str))
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("People task error: {}", e),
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
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("DB lock error: {}", e),
        )
    })?;

    let limit = params.limit.unwrap_or(50).min(200) as i64;
    let offset = params.offset.unwrap_or(0) as i64;
    let scope_ids = crate::index::resolve_account_scope(
        db.conn(),
        &state.config.accounts.groups,
        params.account.as_deref(),
    )
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Account scope error: {}", e),
        )
    })?;
    let acct_json = crate::index::account_ids_json(scope_ids.as_deref());

    let mut stmt = db
        .conn()
        .prepare(
            "SELECT c.id, c.name, c.source_id, COUNT(m.id) as cnt, MAX(m.timestamp) as last_ts
             FROM messages m
             JOIN conversations c ON c.id = m.conversation_id
             WHERE m.sender_id = ?1
               AND (?2 IS NULL OR m.account_id IN (SELECT value FROM json_each(?2)))
               AND (?3 IS NULL OR m.source_id = ?3)
             GROUP BY c.id
             ORDER BY cnt DESC
             LIMIT ?4 OFFSET ?5",
        )
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Query prepare error: {}", e),
            )
        })?;

    let rows = stmt
        .query_map(
            rusqlite::params![
                person_id,
                acct_json.as_deref(),
                params.source,
                limit,
                offset
            ],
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
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Query error: {}", e),
            )
        })?;

    let mut chats = Vec::new();
    for row in rows.flatten() {
        chats.push(row);
    }
    Ok(Json(chats))
}

#[utoipa::path(
    get,
    path = "/v1/people/{id}",
    tag = "people",
    params(
        ("id" = String, Path, description = "Contact unique ID"),
        ("account" = Option<String>, Query, description = "Filter by account ID"),
        ("source" = Option<String>, Query, description = "Filter by source ID"),
    ),
    responses(
        (status = 200, description = "Summary profile for a contact", body = PersonProfile),
        (status = 404, description = "Contact not found"),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_person_profile_handler(
    State(state): State<AppState>,
    Path(person_id): Path<String>,
    Query(params): Query<PeopleQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let db = state.reader_db().lock().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("DB lock error: {}", e),
        )
    })?;
    let conn = db.conn();

    let (id, display_name, remote_id): (String, Option<String>, String) = conn
        .query_row(
            "SELECT id, display_name, remote_id FROM contacts WHERE id = ?1",
            [&person_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| (StatusCode::NOT_FOUND, "Person not found".into()))?;

    let scope_ids = crate::index::resolve_account_scope(
        conn,
        &state.config.accounts.groups,
        params.account.as_deref(),
    )
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Account scope error: {}", e),
        )
    })?;
    let acct_json = crate::index::account_ids_json(scope_ids.as_deref());

    let (total_messages, chat_count, first_seen, last_seen): (i64, i64, Option<i64>, Option<i64>) =
        conn.query_row(
            "SELECT COUNT(m.id), COUNT(DISTINCT m.conversation_id), MIN(m.timestamp), MAX(m.timestamp)
             FROM messages m
             WHERE m.sender_id = ?1
               AND (?2 IS NULL OR m.account_id IN (SELECT value FROM json_each(?2)))
               AND (?3 IS NULL OR m.source_id = ?3)",
            rusqlite::params![&person_id, acct_json.as_deref(), params.source],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap_or((0, 0, None, None));

    let sources: Vec<String> = conn
        .prepare(
            "SELECT DISTINCT source_id FROM messages
             WHERE sender_id = ?1
               AND (?2 IS NULL OR account_id IN (SELECT value FROM json_each(?2)))
               AND (?3 IS NULL OR source_id = ?3)
             ORDER BY source_id ASC",
        )
        .and_then(|mut s| {
            let rows = s.query_map(
                rusqlite::params![&person_id, acct_json.as_deref(), params.source],
                |r| r.get(0),
            )?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let chats = if params.include_chats.unwrap_or(false) {
        let c_limit = params.chats_limit.unwrap_or(50).min(200) as i64;
        let list: Vec<PersonChatStat> = conn
            .prepare(
                "SELECT c.id, c.name, c.source_id, COUNT(m.id) as cnt, MAX(m.timestamp) as last_ts
                 FROM messages m
                 JOIN conversations c ON c.id = m.conversation_id
                 WHERE m.sender_id = ?1
                   AND (?2 IS NULL OR m.account_id IN (SELECT value FROM json_each(?2)))
                   AND (?3 IS NULL OR m.source_id = ?3)
                 GROUP BY c.id
                 ORDER BY cnt DESC
                 LIMIT ?4",
            )
            .and_then(|mut s| {
                let rows = s.query_map(
                    rusqlite::params![&person_id, acct_json.as_deref(), params.source, c_limit],
                    |r| {
                        Ok(PersonChatStat {
                            chat_id: r.get(0)?,
                            chat_name: r.get(1)?,
                            source: r.get(2)?,
                            message_count: r.get(3)?,
                            last_message_at: r.get(4)?,
                        })
                    },
                )?;
                Ok(rows.flatten().collect())
            })
            .unwrap_or_default();
        Some(list)
    } else {
        None
    };

    Ok(Json(PersonProfile {
        id,
        display_name,
        remote_id,
        total_messages,
        chat_count,
        first_seen,
        last_seen,
        sources,
        chats,
    }))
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
        let q = PeopleQuery {
            limit: Some(10),
            offset: Some(0),
            account: Some("acc1".into()),
            source: Some("whatsapp".into()),
            query: Some("Alice".into()),
            sort: Some("name".into()),
            ..Default::default()
        };
        let resp = list_people_handler(State(state.clone()), Query(q))
            .await
            .unwrap()
            .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get("x-total-count")
                .and_then(|v| v.to_str().ok()),
            Some("1")
        );
        let q2 = PeopleQuery {
            limit: Some(10),
            offset: Some(0),
            ..Default::default()
        };
        let resp2 =
            get_person_chats_handler(State(state.clone()), Path("ct1".to_string()), Query(q2))
                .await
                .unwrap()
                .into_response();
        assert_eq!(resp2.status(), StatusCode::OK);
        let resp3 = get_person_profile_handler(
            State(state),
            Path("ct1".to_string()),
            Query(PeopleQuery {
                include_chats: Some(true),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_response();
        assert_eq!(resp3.status(), StatusCode::OK);
    }
}
