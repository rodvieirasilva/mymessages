use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::state::AppState;
use crate::index::{
    AccountSummary, AccountTreeNode, build_account_tree, list_accounts_with_aliases,
    set_account_alias,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetAliasRequest {
    pub alias: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetAliasResponse {
    pub account_id: String,
    pub alias: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/accounts",
    tag = "accounts",
    responses(
        (status = 200, description = "List of indexed accounts with aliases, message and chat counts", body = Vec<AccountSummary>),
        (status = 500, description = "Database error")
    )
)]
pub async fn list_accounts_handler(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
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

    Ok(Json(accounts))
}

#[utoipa::path(
    get,
    path = "/v1/accounts/tree",
    tag = "accounts",
    responses(
        (status = 200, description = "Hierarchical account TreeView (nested groups + leaf accounts)", body = Vec<AccountTreeNode>),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_account_tree_handler(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let db = state.reader_db().lock().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("DB lock error: {}", e),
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

    Ok(Json(tree))
}

#[utoipa::path(
    put,
    path = "/v1/accounts/{id}/alias",
    tag = "accounts",
    params(
        ("id" = String, Path, description = "Account unique ID")
    ),
    request_body = SetAliasRequest,
    responses(
        (status = 200, description = "Updated account alias", body = SetAliasResponse),
        (status = 403, description = "Server running in readonly mode"),
        (status = 500, description = "Database error")
    )
)]
pub async fn set_account_alias_handler(
    State(state): State<AppState>,
    Path(account_id): Path<String>,
    Json(body): Json<SetAliasRequest>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    if state.config.server.readonly {
        return Err((StatusCode::FORBIDDEN, "Server is in readonly mode".into()));
    }
    let db = state.db.lock().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("DB lock error: {}", e),
        )
    })?;
    let saved = set_account_alias(db.conn(), &account_id, &body.alias).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to set alias: {}", e),
        )
    })?;
    state
        .db_dirty
        .store(true, std::sync::atomic::Ordering::Release);
    state.invalidate_cache();
    Ok(Json(SetAliasResponse {
        account_id,
        alias: saved,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::Database;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn test_list_accounts_handler_and_alias() {
        let mut db = Database::in_memory().unwrap();
        db.conn_mut()
            .execute_batch(
                "INSERT OR IGNORE INTO accounts (id, name) VALUES ('acc1', '5511999999999');",
            )
            .unwrap();
        let mut cfg = AppConfig::default();
        cfg.accounts.aliases.insert("acc1".into(), "Alex".into());
        let state = AppState::new(db, std::env::temp_dir(), cfg);

        let resp = list_accounts_handler(State(state.clone()))
            .await
            .unwrap()
            .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let list: Vec<AccountSummary> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].display_name, "Alex");

        let upd = set_account_alias_handler(
            State(state.clone()),
            Path("acc1".into()),
            Json(SetAliasRequest {
                alias: "Carolina".into(),
            }),
        )
        .await
        .unwrap()
        .into_response();
        assert_eq!(upd.status(), StatusCode::OK);

        let tree_resp = get_account_tree_handler(State(state))
            .await
            .unwrap()
            .into_response();
        assert_eq!(tree_resp.status(), StatusCode::OK);
        let tree_bytes = to_bytes(tree_resp.into_body(), usize::MAX).await.unwrap();
        let tree: Vec<AccountTreeNode> = serde_json::from_slice(&tree_bytes).unwrap();
        assert_eq!(tree.len(), 1);
    }
}
