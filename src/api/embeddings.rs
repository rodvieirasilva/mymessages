use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;

use crate::api::state::AppState;
use crate::index::pca::{project_embeddings_pca, EmbeddingPoint};

#[derive(Debug, Deserialize)]
pub struct ProjectionParams {
    pub source: Option<String>,
    pub limit: Option<usize>,
}

#[utoipa::path(
    get,
    path = "/v1/embeddings/projection",
    tag = "search",
    params(
        ("source" = Option<String>, Query, description = "Optional source filter (e.g. whatsapp, telegram, sms)"),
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
    let guard = state
        .db
        .lock()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("DB lock error: {}", e)))?;
    let points = project_embeddings_pca(
        guard.conn(),
        &state.config.search.vector.model,
        params.source.as_deref(),
        params.limit.unwrap_or(500),
    )
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("PCA projection failed: {}", e)))?;

    Ok(Json(points))
}
