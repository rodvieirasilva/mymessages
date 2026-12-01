use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

use crate::api::state::AppState;
use crate::index::fts::build_search_from_and_where;
use crate::index::SearchQuery;

#[derive(Debug, Serialize, ToSchema)]
pub struct ChatFacetBucket {
    pub id: String,
    pub name: Option<String>,
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SenderFacetBucket {
    pub id: String,
    pub name: Option<String>,
    pub remote_id: String,
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ValueFacetBucket {
    pub value: String,
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DirectionCounts {
    pub sent: i64,
    pub received: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SearchFacetsResponse {
    pub total_matches: i64,
    pub chats: Vec<ChatFacetBucket>,
    pub senders: Vec<SenderFacetBucket>,
    pub sources: Vec<ValueFacetBucket>,
    pub media_types: Vec<ValueFacetBucket>,
    pub directions: DirectionCounts,
}

pub fn compute_search_facets(
    conn: &rusqlite::Connection,
    compiled: &crate::index::CompiledQuery,
) -> Result<SearchFacetsResponse, String> {
    compute_search_facets_with_limit(conn, compiled, 2000)
}

pub fn compute_search_facets_with_limit(
    conn: &rusqlite::Connection,
    compiled: &crate::index::CompiledQuery,
    sample_limit: usize,
) -> Result<SearchFacetsResponse, String> {
    let (from_joins, where_sql, params, _) = build_search_from_and_where(compiled);
    let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|b| &**b).collect();
    let lim = sample_limit.clamp(50, 10_000);

    let cte = format!(
        "WITH matched AS (
            SELECT m.id, m.conversation_id, c.name AS chat_name, m.sender_id,
                   ct.display_name AS sender_name, ct.remote_id AS sender_remote,
                   m.source_id, m.is_from_me
            {from_joins}{where_sql}
            LIMIT {lim}
        )"
    );

    let (total_matches, sent, received): (i64, i64, i64) = conn
        .prepare(&format!(
            "{cte} SELECT COUNT(*),
                    COALESCE(SUM(CASE WHEN is_from_me = 1 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN is_from_me = 0 THEN 1 ELSE 0 END), 0)
             FROM matched"
        ))
        .and_then(|mut s| s.query_row(&param_refs[..], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))))
        .map_err(|e| format!("Facet query failed: {}", e))?;

    let chats = conn
        .prepare(&format!(
            "{cte} SELECT conversation_id, chat_name, COUNT(*) as cnt
             FROM matched GROUP BY conversation_id ORDER BY cnt DESC LIMIT 10"
        ))
        .and_then(|mut s| {
            let rows = s.query_map(&param_refs[..], |r| {
                Ok(ChatFacetBucket { id: r.get(0)?, name: r.get(1)?, count: r.get(2)? })
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let senders = conn
        .prepare(&format!(
            "{cte} SELECT sender_id, sender_name, sender_remote, COUNT(*) as cnt
             FROM matched GROUP BY sender_id ORDER BY cnt DESC LIMIT 10"
        ))
        .and_then(|mut s| {
            let rows = s.query_map(&param_refs[..], |r| {
                Ok(SenderFacetBucket {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    remote_id: r.get(2)?,
                    count: r.get(3)?,
                })
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let sources = conn
        .prepare(&format!(
            "{cte} SELECT source_id, COUNT(*) as cnt FROM matched GROUP BY source_id ORDER BY cnt DESC"
        ))
        .and_then(|mut s| {
            let rows = s.query_map(&param_refs[..], |r| {
                Ok(ValueFacetBucket { value: r.get(0)?, count: r.get(1)? })
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let media_types = conn
        .prepare(&format!(
            "{cte} SELECT COALESCE(NULLIF(a.media_type, ''), 'unknown') AS mt, COUNT(*) as cnt
             FROM attachments a JOIN matched m ON m.id = a.message_id
             GROUP BY mt ORDER BY cnt DESC"
        ))
        .and_then(|mut s| {
            let rows = s.query_map(&param_refs[..], |r| {
                Ok(ValueFacetBucket { value: r.get(0)?, count: r.get(1)? })
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    Ok(SearchFacetsResponse {
        total_matches,
        chats,
        senders,
        sources,
        media_types,
        directions: DirectionCounts { sent, received },
    })
}

#[utoipa::path(
    get,
    path = "/v1/search/facets",
    tag = "search",
    params(
        ("query" = Option<String>, Query, description = "Search query string"),
        ("source" = Option<String>, Query, description = "Filter by source"),
        ("account" = Option<String>, Query, description = "Filter by account ID"),
        ("chat_id" = Option<String>, Query, description = "Filter by chat ID"),
        ("sender_id" = Option<String>, Query, description = "Filter by sender contact ID"),
        ("media_type" = Option<String>, Query, description = "Filter by media type"),
        ("is_from_me" = Option<bool>, Query, description = "Filter by direction"),
    ),
    responses(
        (status = 200, description = "Contextual facet buckets for the active search", body = SearchFacetsResponse),
        (status = 500, description = "Database error")
    )
)]
pub async fn search_facets_handler(
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let db = state.reader_db().lock().map_err(|e| {
        (StatusCode::INTERNAL_SERVER_ERROR, format!("DB lock error: {}", e))
    })?;
    let conn = db.conn();
    let mut compiled = q.to_compiled();
    crate::index::apply_account_scope_to_query(
        conn,
        &state.config.accounts.groups,
        &mut compiled,
    )
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Account scope error: {}", e)))?;
    let facets = compute_search_facets(conn, &compiled)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(facets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::{index_message, Database};
    use crate::models::{CanonicalMessage, CanonicalParticipant};
    use axum::body::to_bytes;
    use chrono::Utc;

    #[tokio::test]
    async fn test_search_facets_handler() {
        let mut db = Database::in_memory().unwrap();
        let msg = CanonicalMessage {
            id: "m1".into(),
            source: "whatsapp".into(),
            account: "alex".into(),
            conversation_id: "c1".into(),
            conversation_name: Some("Engineering".into()),
            is_group: true,
            sender: CanonicalParticipant { id: "alice".into(), name: Some("Alice".into()), phone_number: None },
            recipients: vec![],
            timestamp: Utc::now(),
            body: Some("quarterly test report".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };
        index_message(db.conn_mut(), &msg, "h1", "1.eml").unwrap();
        let state = AppState::new(db, std::env::temp_dir(), AppConfig::default());
        let resp = search_facets_handler(
            State(state),
            Query(SearchQuery { query: "test".into(), ..Default::default() }),
        )
        .await
        .unwrap()
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data["total_matches"], 1);
        assert_eq!(data["chats"][0]["name"], "Engineering");
        assert_eq!(data["senders"][0]["name"], "Alice");
    }
}
