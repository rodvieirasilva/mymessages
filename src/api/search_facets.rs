use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Serialize;
use utoipa::ToSchema;

use crate::api::state::AppState;
use crate::index::SearchQuery;
use crate::index::fts::build_search_from_and_where;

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
    use std::collections::HashMap;

    let (from_joins, where_sql, params, _) = build_search_from_and_where(compiled);
    let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|b| &**b).collect();
    let lim = sample_limit.clamp(50, 10_000);

    // Single SQL pass over at most `lim` matched rows (replaces 5 repeated CTE scans).
    let sql = format!(
        "SELECT m.id, m.conversation_id, c.name, m.sender_id,
                ct.display_name, ct.remote_id, m.source_id, m.is_from_me, m.has_attachments
         {from_joins}{where_sql}
         LIMIT {lim}"
    );

    let mut total_matches: i64 = 0;
    let mut sent: i64 = 0;
    let mut received: i64 = 0;
    let mut chat_counts: HashMap<String, (Option<String>, i64)> = HashMap::new();
    let mut sender_counts: HashMap<String, (Option<String>, String, i64)> = HashMap::new();
    let mut source_counts: HashMap<String, i64> = HashMap::new();
    let mut att_msg_ids: Vec<String> = Vec::new();

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Facet query failed: {}", e))?;
    let mut rows = stmt
        .query(&param_refs[..])
        .map_err(|e| format!("Facet query failed: {}", e))?;
    while let Some(r) = rows
        .next()
        .map_err(|e| format!("Facet row failed: {}", e))?
    {
        total_matches += 1;
        let msg_id: String = r.get(0).unwrap_or_default();
        let conv_id: String = r.get(1).unwrap_or_default();
        let chat_name: Option<String> = r.get(2).unwrap_or(None);
        let sender_id: String = r.get(3).unwrap_or_default();
        let sender_name: Option<String> = r.get(4).unwrap_or(None);
        let sender_remote: String = r.get(5).unwrap_or_default();
        let source_id: String = r.get(6).unwrap_or_default();
        let is_from_me: bool = r.get(7).unwrap_or(false);
        let has_attachments: bool = r.get(8).unwrap_or(false);

        if is_from_me {
            sent += 1;
        } else {
            received += 1;
        }
        chat_counts
            .entry(conv_id)
            .and_modify(|(_, c)| *c += 1)
            .or_insert((chat_name, 1));
        sender_counts
            .entry(sender_id)
            .and_modify(|(_, _, c)| *c += 1)
            .or_insert((sender_name, sender_remote, 1));
        *source_counts.entry(source_id).or_insert(0) += 1;
        if has_attachments {
            att_msg_ids.push(msg_id);
        }
    }

    let mut chats: Vec<ChatFacetBucket> = chat_counts
        .into_iter()
        .map(|(id, (name, count))| ChatFacetBucket { id, name, count })
        .collect();
    chats.sort_by_key(|a| std::cmp::Reverse(a.count));
    chats.truncate(10);

    let mut senders: Vec<SenderFacetBucket> = sender_counts
        .into_iter()
        .map(|(id, (name, remote_id, count))| SenderFacetBucket {
            id,
            name,
            remote_id,
            count,
        })
        .collect();
    senders.sort_by_key(|a| std::cmp::Reverse(a.count));
    senders.truncate(10);

    let mut sources: Vec<ValueFacetBucket> = source_counts
        .into_iter()
        .map(|(value, count)| ValueFacetBucket { value, count })
        .collect();
    sources.sort_by_key(|a| std::cmp::Reverse(a.count));

    let media_types = if att_msg_ids.is_empty() {
        Vec::new()
    } else {
        let ids_json = serde_json::to_string(&att_msg_ids).unwrap_or_else(|_| "[]".into());
        conn.prepare(
            "SELECT COALESCE(NULLIF(a.media_type, ''), 'unknown') AS mt, COUNT(*) as cnt
             FROM attachments a
             WHERE a.message_id IN (SELECT value FROM json_each(?1))
             GROUP BY mt ORDER BY cnt DESC",
        )
        .and_then(|mut s| {
            let rows = s.query_map([&ids_json], |r| {
                Ok(ValueFacetBucket {
                    value: r.get(0)?,
                    count: r.get(1)?,
                })
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default()
    };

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
    let facets = tokio::task::spawn_blocking(move || {
        let db = state.reader_db().lock().map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("DB lock error: {}", e),
            )
        })?;
        let conn = db.conn();
        let mut compiled = q.to_compiled();
        crate::index::apply_account_scope_to_query(
            conn,
            &state.config.accounts.groups,
            &mut compiled,
        )
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Account scope error: {}", e),
            )
        })?;
        let lim = q
            .facets_sample_limit
            .unwrap_or(state.config.search.facets_sample_limit);
        compute_search_facets_with_limit(conn, &compiled, lim)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Facets task error: {}", e),
        )
    })??;
    Ok(Json(facets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::{Database, index_message};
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
            sender: CanonicalParticipant {
                id: "alice".into(),
                name: Some("Alice".into()),
                phone_number: None,
            },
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
            Query(SearchQuery {
                query: "test".into(),
                ..Default::default()
            }),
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
