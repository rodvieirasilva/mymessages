use axum::Json;
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{Method, StatusCode};
use axum::response::IntoResponse;

use crate::api::state::AppState;
use crate::index::fts::attach_context_windows;
use crate::index::search_models::effective_search_config;
use crate::index::vector::{SearchExecError, execute_hybrid_search, resolve_search_mode};
use crate::index::{SearchQuery, SearchRequest, SearchResult};

#[utoipa::path(
    get,
    path = "/v1/search",
    tag = "search",
    params(
        ("query" = Option<String>, Query, description = "Lucene query string (e.g. 'contract from:Alice account:phone_a after:2024-01-01')"),
        ("source" = Option<String>, Query, description = "Filter by source (e.g. whatsapp)"),
        ("sources" = Option<String>, Query, description = "Comma-separated list of source IDs"),
        ("account" = Option<String>, Query, description = "Filter by account or group ID"),
        ("accounts" = Option<String>, Query, description = "Comma-separated list of account or group IDs"),
        ("chat_id" = Option<String>, Query, description = "Filter by conversation ID"),
        ("chat_ids" = Option<String>, Query, description = "Comma-separated list of conversation IDs"),
        ("sender_id" = Option<String>, Query, description = "Filter by sender contact ID"),
        ("sender_ids" = Option<String>, Query, description = "Comma-separated list of sender contact IDs"),
        ("has_media" = Option<bool>, Query, description = "Filter messages that contain attachments"),
        ("media_type" = Option<String>, Query, description = "Filter by media type (image, audio, video, document)"),
        ("media_types" = Option<String>, Query, description = "Comma-separated list of media types"),
        ("is_from_me" = Option<bool>, Query, description = "Filter by outgoing (true) or incoming (false)"),
        ("from_date" = Option<String>, Query, description = "Messages on/after this date (YYYY-MM-DD, RFC 3339 or unix seconds)"),
        ("to_date" = Option<String>, Query, description = "Messages up to this date (YYYY-MM-DD includes the whole day)"),
        ("mode" = Option<String>, Query, description = "Search mode: keyword (default), hybrid, or semantic"),
        ("fts_candidate_limit" = Option<usize>, Query, description = "Per-request override for max FTS5 candidates"),
        ("vector_top_k" = Option<usize>, Query, description = "Per-request override for vector top-K results"),
        ("vector_scan_limit" = Option<usize>, Query, description = "Per-request override for Pass 1 embedding scan cap (0 = unlimited)"),
        ("hybrid_weight" = Option<f32>, Query, description = "Per-request override for RRF vector weight (0.0-1.0)"),
        ("context_messages" = Option<usize>, Query, description = "Attach +/-N surrounding messages from the same chat inline (max 10)"),
        ("limit" = Option<usize>, Query, description = "Maximum number of messages to return (default 50)"),
        ("offset" = Option<usize>, Query, description = "Offset for pagination (default 0)"),
    ),
    responses(
        (status = 200, description = "Matching search results. Supports GET with params, or QUERY/POST with JSON Query DSL body.", body = Vec<SearchResult>),
        (status = 400, description = "Malformed JSON query body"),
        (status = 500, description = "Internal database search error")
    )
)]
pub async fn search_unified_handler(
    method: Method,
    State(state): State<AppState>,
    Query(get_params): Query<SearchQuery>,
    body_bytes: Bytes,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let mut compiled = if method.as_str() == "QUERY" || method == Method::POST {
        if !body_bytes.is_empty() {
            let req: SearchRequest = serde_json::from_slice(&body_bytes).map_err(|e| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Invalid JSON query body: {}", e),
                )
            })?;
            req.compile()
        } else {
            get_params.to_compiled()
        }
    } else if method == Method::GET {
        get_params.to_compiled()
    } else {
        return Err((
            StatusCode::METHOD_NOT_ALLOWED,
            "Method not allowed. Use GET, POST, or QUERY.".into(),
        ));
    };

    let results = tokio::task::spawn_blocking(move || {
        let db = state.reader_db().lock().map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("DB lock error: {}", e),
            )
        })?;
        crate::index::apply_account_scope_to_query(
            db.conn(),
            &state.config.accounts.groups,
            &mut compiled,
        )
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Account scope error: {}", e),
            )
        })?;

        let search_cfg = effective_search_config(
            &state.config.search,
            get_params.fts_candidate_limit,
            get_params.vector_top_k,
            get_params.vector_scan_limit,
            get_params.hybrid_weight,
        );
        let (eff_fts, eff_vec) = resolve_search_mode(
            get_params.mode.as_deref(),
            get_params.use_fts5,
            get_params.use_vector,
        );

        let mut results = execute_hybrid_search(
            db.conn(),
            &search_cfg,
            &compiled,
            &get_params.query,
            eff_fts,
            eff_vec,
            get_params.merge_results,
        )
        .map_err(|e| match e {
            SearchExecError::InvalidRequest(msg) => (StatusCode::BAD_REQUEST, msg),
            SearchExecError::Internal(err) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Search failed: {}", err),
            ),
        })?;
        if let Some(ctx) = get_params.context_messages.filter(|&n| n > 0) {
            attach_context_windows(db.conn(), &mut results, ctx).map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Context error: {}", e),
                )
            })?;
        }
        Ok::<Vec<SearchResult>, (StatusCode, String)>(results)
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Search task error: {}", e),
        )
    })??;

    Ok(Json(results))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::Database;
    use serde_json::json;

    #[tokio::test]
    async fn test_search_handler_get_post_and_query() {
        let db = Database::in_memory().unwrap();
        let state = AppState::new(db, std::env::temp_dir(), AppConfig::default());

        // 1. GET
        let query = SearchQuery {
            query: "rust".into(),
            ..Default::default()
        };
        let resp_get = search_unified_handler(
            Method::GET,
            State(state.clone()),
            Query(query),
            Bytes::new(),
        )
        .await
        .unwrap();
        assert_eq!(resp_get.into_response().status(), StatusCode::OK);

        // 2. QUERY method with Elasticsearch JSON body
        let query_method = Method::from_bytes(b"QUERY").unwrap();
        let json_body = json!({
            "query": {
                "bool": {
                    "must": [{ "match": { "body": "rust" } }],
                    "filter": [{ "term": { "source": "whatsapp" } }]
                }
            }
        });
        let body_bytes = Bytes::from(serde_json::to_vec(&json_body).unwrap());
        let resp_query = search_unified_handler(
            query_method,
            State(state.clone()),
            Query(SearchQuery::default()),
            body_bytes,
        )
        .await
        .unwrap();
        assert_eq!(resp_query.into_response().status(), StatusCode::OK);

        // 3. POST method with JSON body
        let post_body =
            Bytes::from(serde_json::to_vec(&json!({ "query_string": "test from:Alice" })).unwrap());
        let resp_post = search_unified_handler(
            Method::POST,
            State(state.clone()),
            Query(SearchQuery::default()),
            post_body,
        )
        .await
        .unwrap();
        assert_eq!(resp_post.into_response().status(), StatusCode::OK);

        // 4. Invalid method
        let resp_err = search_unified_handler(
            Method::DELETE,
            State(state),
            Query(SearchQuery::default()),
            Bytes::new(),
        )
        .await;
        assert_eq!(resp_err.err().unwrap().0, StatusCode::METHOD_NOT_ALLOWED);
    }
}
