use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;

use crate::api::state::AppState;
use crate::index::pca::{EmbeddingPoint, project_embeddings_pca_for_accounts};

#[derive(Debug, Deserialize, Default)]
pub struct ProjectionParams {
    pub source: Option<String>,
    pub account: Option<String>,
    pub limit: Option<usize>,
}

#[utoipa::path(
    get,
    path = "/v1/embeddings/projection",
    tag = "search",
    params(
        ("source" = Option<String>, Query, description = "Optional source filter (e.g. whatsapp, telegram, sms)"),
        ("account" = Option<String>, Query, description = "Optional account or group ID filter"),
        ("limit" = Option<usize>, Query, description = "Maximum points to project (default 500, max 2000)"),
    ),
    responses(
        (status = 200, description = "2D PCA projection of message embeddings", body = Vec<EmbeddingPoint>),
        (status = 400, description = "Vector embeddings are disabled")
    )
)]
pub async fn embeddings_projection_handler(
    State(state): State<AppState>,
    Query(params): Query<ProjectionParams>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    if !state.config.search.vector.enabled {
        return Err((
            StatusCode::BAD_REQUEST,
            "Vector search is disabled in configuration".into(),
        ));
    }
    let points = tokio::task::spawn_blocking(move || {
        let guard = state.reader_db().lock().map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("DB lock error: {}", e),
            )
        })?;
        let scope = crate::index::resolve_account_scope(
            guard.conn(),
            &state.config.accounts.groups,
            params.account.as_deref(),
        )
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Account scope error: {}", e),
            )
        })?;
        project_embeddings_pca_for_accounts(
            guard.conn(),
            &state.config.search.vector.model,
            params.source.as_deref(),
            scope.as_deref(),
            params.limit.unwrap_or(500),
        )
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("PCA projection failed: {}", e),
            )
        })
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("PCA task error: {}", e),
        )
    })??;

    Ok(Json(points))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::embeddings::LocalRustEmbeddingProvider;
    use crate::index::vector::backfill_embeddings_batch;
    use crate::index::{Database, index_message};
    use crate::models::{CanonicalMessage, CanonicalParticipant};
    use chrono::Utc;

    #[tokio::test]
    async fn test_embeddings_projection_handler() {
        let disabled_state = AppState::new(
            Database::in_memory().unwrap(),
            std::env::temp_dir(),
            AppConfig::default(),
        );
        let Err((code, _)) = embeddings_projection_handler(
            State(disabled_state),
            Query(ProjectionParams {
                source: None,
                account: None,
                limit: None,
            }),
        )
        .await
        else {
            panic!("expected 400 Bad Request");
        };
        assert_eq!(code, StatusCode::BAD_REQUEST);

        let mut db = Database::in_memory().unwrap();
        let msg = CanonicalMessage {
            id: "emb_api_1".into(),
            source: "whatsapp".into(),
            account: "default".into(),
            conversation_id: "c1".into(),
            conversation_name: Some("Chat".into()),
            is_group: false,
            sender: CanonicalParticipant {
                id: "u1".into(),
                name: Some("Alice".into()),
                phone_number: None,
            },
            recipients: vec![],
            timestamp: Utc::now(),
            body: Some("Hello vector projection".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };
        let h = msg.compute_content_hash();
        index_message(db.conn_mut(), &msg, &h, "").unwrap();
        let prov = LocalRustEmbeddingProvider::new("local-minilm-384", 64);
        backfill_embeddings_batch(db.conn_mut(), &prov, 10).unwrap();

        let mut cfg = AppConfig::default();
        cfg.search.vector.enabled = true;
        cfg.search.vector.model = "local-minilm-384".into();
        let state = AppState::new(db, std::env::temp_dir(), cfg);
        let resp = embeddings_projection_handler(
            State(state),
            Query(ProjectionParams {
                source: Some("whatsapp".into()),
                account: Some("default".into()),
                limit: Some(10),
            }),
        )
        .await
        .unwrap()
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
    }
}
