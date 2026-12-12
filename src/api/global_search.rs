use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::people::PersonSummary;
use crate::api::search_facets::{SearchFacetsResponse, compute_search_facets_with_limit};
use crate::api::state::AppState;
use crate::index::fts::attach_context_windows;
use crate::index::search_models::effective_search_config;
use crate::index::vector::{execute_hybrid_search, resolve_search_mode};
use crate::index::{ChatSummary, SearchQuery, SearchResult};

#[derive(Debug, Deserialize, Default)]
pub struct GlobalSearchQuery {
    #[serde(default)]
    pub query: String,
    pub account: Option<String>,
    pub accounts: Option<String>,
    pub source: Option<String>,
    pub sources: Option<String>,
    pub chat_id: Option<String>,
    pub chat_ids: Option<String>,
    pub sender_id: Option<String>,
    pub sender_ids: Option<String>,
    pub has_media: Option<bool>,
    pub media_type: Option<String>,
    pub media_types: Option<String>,
    pub is_from_me: Option<bool>,
    pub limit: Option<usize>,
    pub include_facets: Option<bool>,
    /// Search mode: "keyword" (default, FTS5), "hybrid" (FTS5 + vector RRF), or "semantic" (pure vector).
    pub mode: Option<String>,
    pub use_fts5: Option<bool>,
    pub use_vector: Option<bool>,
    pub merge_results: Option<bool>,
    pub fts_candidate_limit: Option<usize>,
    pub vector_top_k: Option<usize>,
    pub vector_scan_limit: Option<usize>,
    pub hybrid_weight: Option<f32>,
    pub facets_sample_limit: Option<usize>,
    pub context_messages: Option<usize>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GlobalSearchResponse {
    pub messages: Vec<SearchResult>,
    pub chats: Vec<ChatSummary>,
    pub people: Vec<PersonSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facets: Option<SearchFacetsResponse>,
}

#[utoipa::path(
    get,
    path = "/v1/search/global",
    tag = "search",
    params(
        ("query" = Option<String>, Query, description = "Global search string"),
        ("account" = Option<String>, Query, description = "Filter by account ID"),
        ("source" = Option<String>, Query, description = "Filter by source ID"),
        ("limit" = Option<usize>, Query, description = "Items per entity group (default 8)"),
        ("include_facets" = Option<bool>, Query, description = "Include contextual search facets in the response (default false)"),
    ),
    responses(
        (status = 200, description = "Unified results across messages, chats, and people", body = GlobalSearchResponse),
        (status = 500, description = "Database error")
    )
)]
pub async fn global_search_handler(
    State(state): State<AppState>,
    Query(q): Query<GlobalSearchQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let resp = tokio::task::spawn_blocking(move || {
        let db = state.reader_db().lock().map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("DB lock error: {}", e),
            )
        })?;
        let conn = db.conn();
        let default_lim = state.config.search.global_default_limit.clamp(1, 50);
        let per_group = q.limit.unwrap_or(default_lim).clamp(1, 50);

        let msg_query = SearchQuery {
            query: q.query.clone(),
            source: q.source.clone(),
            sources: q.sources.clone(),
            account: q.account.clone(),
            accounts: q.accounts.clone(),
            chat_id: q.chat_id.clone(),
            chat_ids: q.chat_ids.clone(),
            sender_id: q.sender_id.clone(),
            sender_ids: q.sender_ids.clone(),
            has_media: q.has_media,
            media_type: q.media_type.clone(),
            media_types: q.media_types.clone(),
            is_from_me: q.is_from_me,
            limit: Some(per_group),
            ..Default::default()
        };
        let mut compiled = msg_query.to_compiled();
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
        let acct_json = crate::index::account_ids_json(compiled.account_ids.as_deref());
        let search_cfg = effective_search_config(
            &state.config.search,
            q.fts_candidate_limit,
            q.vector_top_k,
            q.vector_scan_limit,
            q.hybrid_weight,
        );
        let (eff_fts, eff_vec) = resolve_search_mode(
            q.mode.as_deref(),
            q.use_fts5,
            Some(q.use_vector.unwrap_or(false)),
        );
        let mut messages = execute_hybrid_search(
            conn,
            &search_cfg,
            &compiled,
            &q.query,
            eff_fts,
            eff_vec,
            q.merge_results,
        )
        .unwrap_or_default();
        if let Some(ctx) = q.context_messages.filter(|&n| n > 0) {
            let _ = attach_context_windows(conn, &mut messages, ctx);
        }

        let clean_q = q.query.trim();
        let query_opt = if clean_q.is_empty() {
            None
        } else {
            Some(clean_q)
        };
        let (chats, _) = crate::index::list_chats_paginated(
            conn,
            q.source.as_deref(),
            None,
            compiled.account_ids.as_deref(),
            query_opt,
            q.has_media,
            q.media_type.as_deref(),
            q.is_from_me,
            Some(per_group),
            Some(0),
            false,
        )
        .unwrap_or_default();

        let like_pat = query_opt.map(|s| format!("%{}%", s));
        let people = conn
            .prepare(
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
                 )
                 SELECT ct.id, ct.display_name, ct.remote_id,
                        ma.total_messages,
                        COALESCE(ca.chat_count, 0) as chat_count
                 FROM contacts ct
                 JOIN msg_agg ma ON ma.contact_id = ct.id
                 LEFT JOIN chat_agg ca ON ca.contact_id = ct.id
                 WHERE (?3 IS NULL OR ct.display_name LIKE ?3 OR ct.remote_id LIKE ?3)
                 ORDER BY ma.total_messages DESC
                 LIMIT ?4",
            )
            .and_then(|mut stmt| {
                let rows = stmt.query_map(
                    rusqlite::params![acct_json.as_deref(), q.source, like_pat, per_group as i64],
                    |r| {
                        Ok(PersonSummary {
                            id: r.get(0)?,
                            display_name: r.get(1)?,
                            remote_id: r.get(2)?,
                            total_messages: r.get(3)?,
                            chat_count: r.get(4)?,
                        })
                    },
                )?;
                Ok(rows.flatten().collect())
            })
            .unwrap_or_default();

        let facets = if q.include_facets.unwrap_or(false) {
            let lim = q
                .facets_sample_limit
                .unwrap_or(state.config.search.facets_sample_limit);
            compute_search_facets_with_limit(conn, &compiled, lim).ok()
        } else {
            None
        };

        Ok::<GlobalSearchResponse, (StatusCode, String)>(GlobalSearchResponse {
            messages,
            chats,
            people,
            facets,
        })
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Global search task error: {}", e),
        )
    })??;

    Ok(Json(resp))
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
    async fn test_global_search_handler() {
        let mut db = Database::in_memory().unwrap();
        let msg = CanonicalMessage {
            id: "m1".into(),
            source: "whatsapp".into(),
            account: "alex".into(),
            conversation_id: "c1".into(),
            conversation_name: Some("Alice Chat".into()),
            is_group: false,
            sender: CanonicalParticipant {
                id: "alice".into(),
                name: Some("Alice".into()),
                phone_number: None,
            },
            recipients: vec![],
            timestamp: Utc::now(),
            body: Some("hello Alice test".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };
        index_message(db.conn_mut(), &msg, "h1", "1.eml").unwrap();
        let state = AppState::new(db, std::env::temp_dir(), AppConfig::default());
        let resp = global_search_handler(
            State(state),
            Query(GlobalSearchQuery {
                query: "Alice".into(),
                include_facets: Some(true),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data["people"].as_array().unwrap().len(), 1);
        assert_eq!(data["chats"].as_array().unwrap().len(), 1);
        assert_eq!(data["messages"].as_array().unwrap().len(), 1);
    }
}
