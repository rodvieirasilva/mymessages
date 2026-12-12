use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Serialize;
use utoipa::ToSchema;

use crate::api::state::{AppState, IngestionStatus};
use crate::cli::update::UpdateStatus;
use crate::index::{
    AccountSummary, AccountTreeNode, build_account_tree, list_accounts_with_aliases,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct BootstrapResponse {
    pub status: &'static str,
    pub version: &'static str,
    pub build_time: &'static str,
    pub commit: &'static str,
    pub accounts: Vec<AccountSummary>,
    pub tree: Vec<AccountTreeNode>,
    pub ingestion: IngestionStatus,
    pub update: UpdateStatus,
}

#[utoipa::path(
    get,
    path = "/v1/bootstrap",
    tag = "accounts",
    responses(
        (status = 200, description = "Single-call BFF bootstrap payload (health, accounts, account tree, ingestion status)", body = BootstrapResponse),
        (status = 500, description = "Database error")
    )
)]
pub async fn bootstrap_handler(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let ingestion = state
        .ingestion
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    let update = state
        .update_status
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| UpdateStatus::current_only(&state.config.server.update_repo));

    if let Some((cached_json, _)) = state.cache_get("bootstrap")
        && let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&cached_json)
    {
        val["ingestion"] = serde_json::to_value(&ingestion).unwrap_or_default();
        val["update"] = serde_json::to_value(&update).unwrap_or_default();
        if let Ok(body) = serde_json::to_string(&val) {
            return Ok((
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                body,
            ));
        }
    }

    let db = state.reader_db().lock().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("DB lock error: {}", e),
        )
    })?;
    let accounts =
        list_accounts_with_aliases(db.conn(), &state.config.accounts.aliases).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to list accounts: {}", e),
            )
        })?;
    let tree = build_account_tree(
        db.conn(),
        &state.config.accounts.aliases,
        &state.config.accounts.groups,
    )
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to build account tree: {}", e),
        )
    })?;

    let payload = BootstrapResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        build_time: option_env!("MYMESSAGES_BUILD_TIME").unwrap_or("unknown"),
        commit: option_env!("MYMESSAGES_GIT_SHA").unwrap_or("unknown"),
        accounts,
        tree,
        ingestion,
        update,
    };
    let body = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into());
    state.cache_put("bootstrap".into(), body.clone(), None);
    Ok((
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        body,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::Database;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn test_bootstrap_handler() {
        let db = Database::in_memory().unwrap();
        let state = AppState::new(db, std::env::temp_dir(), AppConfig::default());
        let resp = bootstrap_handler(State(state))
            .await
            .unwrap()
            .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["status"], "ok");
        assert!(v["accounts"].is_array());
        assert!(v["tree"].is_array());
    }
}
