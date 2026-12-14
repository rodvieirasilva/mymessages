pub mod accounts;
pub mod attachments;
pub mod bootstrap;
pub mod chat_info;
pub mod chats;
pub mod debug_sql;
pub mod embeddings;
pub mod fields;
pub mod global_search;
pub mod health;
pub mod mcp;
pub mod metrics;
pub mod openapi;
pub mod people;
pub mod problem;
pub mod rate_limit;
pub mod search;
pub mod search_facets;
pub mod security_headers;
pub mod state;
pub mod static_assets;
pub mod stats;
pub mod timing;
pub mod webhook;

use axum::Router;
use axum::http::HeaderValue;
use axum::routing::{any, get, post};
use std::path::PathBuf;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::services::{ServeDir, ServeFile};

pub use state::AppState;

pub fn create_router(state: AppState, static_dir: Option<PathBuf>) -> Router {
    let origins = &state.config.server.cors_allowed_origins;
    let exposed = [
        axum::http::header::HeaderName::from_static("x-total-count"),
        axum::http::header::HeaderName::from_static("server-timing"),
    ];
    let cors = if origins.contains(&"*".to_string()) {
        CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any)
            .expose_headers(exposed)
    } else {
        let parsed_origins: Vec<HeaderValue> =
            origins.iter().filter_map(|s| s.parse().ok()).collect();
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(parsed_origins))
            .allow_methods(Any)
            .allow_headers(Any)
            .expose_headers(exposed)
    };

    let api_routes = Router::new()
        .route("/health", get(health::health_handler))
        .route("/healthz", get(health::health_handler))
        .route("/readyz", get(health::health_handler))
        .route("/bootstrap", get(bootstrap::bootstrap_handler))
        .route("/stats", get(stats::stats_handler))
        .route("/stats/activity", get(stats::stats_activity_handler))
        .route("/ingestion/status", get(stats::ingestion_status_handler))
        .route(
            "/embeddings/projection",
            get(embeddings::embeddings_projection_handler),
        )
        .route("/fields", get(fields::fields_handler))
        .route("/accounts", get(accounts::list_accounts_handler))
        .route("/accounts/tree", get(accounts::get_account_tree_handler))
        .route(
            "/accounts/{id}/alias",
            axum::routing::put(accounts::set_account_alias_handler),
        )
        .route("/search", any(search::search_unified_handler))
        .route("/search/facets", get(search_facets::search_facets_handler))
        .route("/search/global", get(global_search::global_search_handler))
        .route("/chats", get(chats::list_chats_handler))
        .route(
            "/chats/{id}/messages",
            get(chats::get_chat_messages_handler),
        )
        .route(
            "/chats/{id}/participants",
            get(chats::get_chat_participants_handler),
        )
        .route("/chats/{id}/info", get(chat_info::get_chat_info_handler))
        .route("/people", get(people::list_people_handler))
        .route("/people/{id}", get(people::get_person_profile_handler))
        .route("/people/{id}/chats", get(people::get_person_chats_handler))
        .route(
            "/attachments/{id}",
            get(attachments::get_attachment_handler),
        )
        .route("/debug/sql-plans", get(debug_sql::debug_sql_plans_handler))
        .route("/mcp", post(mcp::mcp_http_handler))
        .route(
            "/webhook/evolution",
            post(webhook::evolution_webhook_handler),
        )
        .route("/webhook/waha", post(webhook::waha_webhook_handler))
        .route("/webhook/waxum", post(webhook::waxum_webhook_handler))
        .route("/webhook/telegram", post(webhook::telegram_webhook_handler));

    let app = Router::new()
        .route("/health", get(health::health_handler))
        .route("/healthz", get(health::health_handler))
        .route("/readyz", get(health::health_handler))
        .route("/bootstrap", get(bootstrap::bootstrap_handler))
        .route("/metrics", get(metrics::prometheus_metrics_handler))
        .nest("/v1", api_routes.clone())
        .nest("/api/v1", api_routes)
        // Webhook media payloads (base64) can be large; cap everything at 32 MiB.
        .layer(RequestBodyLimitLayer::new(32 * 1024 * 1024))
        .layer(axum::middleware::from_fn(
            problem::problem_details_middleware,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            rate_limit::rate_limit_middleware,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            timing::api_timing_middleware,
        ))
        .with_state(state)
        .merge(openapi::swagger_ui())
        .layer(cors)
        .layer(axum::middleware::from_fn(
            security_headers::security_headers_middleware,
        ));

    if let Some(dir) = static_dir
        && dir.exists()
    {
        let index_file = dir.join("index.html");
        let serve_service = ServeDir::new(&dir).fallback(ServeFile::new(index_file));
        return app.fallback_service(serve_service);
    }

    app.fallback(static_assets::embedded_static_handler)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    use crate::config::AppConfig;
    use crate::index::Database;

    #[tokio::test]
    async fn test_api_routes_smoke() {
        let db = Database::in_memory().unwrap();
        let mut cfg = AppConfig::default();
        cfg.server.cors_allowed_origins = vec!["http://localhost:5173".into()];
        let state = AppState::new(db, std::env::temp_dir(), cfg);
        let router = create_router(state, None);

        // 1. Versioned routes (/v1) and legacy (/api/v1)
        for path in [
            "/v1/chats",
            "/api/v1/chats",
            "/v1/search?query=hello",
            "/v1/chats/chat_test/messages",
            "/healthz",
            "/readyz",
            "/v1/healthz",
        ] {
            let req = Request::builder().uri(path).body(Body::empty()).unwrap();
            let resp = router.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "Failed on route {}", path);
        }

        // 2. Attachment route (404 expected when ID not found)
        let att_req = Request::builder()
            .uri("/v1/attachments/unknown_att")
            .body(Body::empty())
            .unwrap();
        let att_resp = router.clone().oneshot(att_req).await.unwrap();
        assert_eq!(att_resp.status(), StatusCode::NOT_FOUND);

        // 3. Webhook endpoints
        let waha_req = Request::builder()
            .method("POST")
            .uri("/v1/webhook/waha")
            .header("Content-Type", "application/json")
            .body(Body::from(r#"{"event":"other"}"#))
            .unwrap();
        let waha_resp = router.clone().oneshot(waha_req).await.unwrap();
        assert_eq!(waha_resp.status(), StatusCode::OK);

        // 4. OpenAPI spec endpoint
        let openapi_req = Request::builder()
            .uri("/api-docs/openapi.json")
            .body(Body::empty())
            .unwrap();
        let openapi_resp = router.clone().oneshot(openapi_req).await.unwrap();
        assert_eq!(openapi_resp.status(), StatusCode::OK);

        // 5. Swagger UI endpoint & static UI assets
        let swagger_req = Request::builder()
            .uri("/swagger-ui/")
            .body(Body::empty())
            .unwrap();
        let swagger_resp = router.clone().oneshot(swagger_req).await.unwrap();
        assert_eq!(swagger_resp.status(), StatusCode::OK);

        let css_req = Request::builder()
            .uri("/swagger-ui/swagger-ui.css")
            .body(Body::empty())
            .unwrap();
        let css_resp = router.oneshot(css_req).await.unwrap();
        assert_eq!(css_resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_rate_limit_middleware_throttles_api_but_not_health_or_webhooks() {
        let db = Database::in_memory().unwrap();
        let mut cfg = AppConfig::default();
        cfg.server.rate_limit_per_second = 1;
        cfg.server.rate_limit_burst = 1;
        let state = AppState::new(db, std::env::temp_dir(), cfg);
        let router = create_router(state, None);

        let call = |method: &str, path: &str| {
            let router = router.clone();
            let method = method.to_string();
            let path = path.to_string();
            async move {
                let req = Request::builder()
                    .method(method.as_str())
                    .uri(path)
                    .body(Body::empty())
                    .unwrap();
                router.oneshot(req).await.unwrap()
            }
        };

        // One token: the first API call passes, the next is throttled.
        assert_eq!(call("GET", "/v1/chats").await.status(), StatusCode::OK);
        let throttled = call("GET", "/v1/chats").await;
        assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(throttled.headers().get("retry-after").unwrap(), "1");

        // Health and webhook receivers are exempt from the bucket.
        assert_eq!(call("GET", "/health").await.status(), StatusCode::OK);
        assert_ne!(
            call("GET", "/v1/webhook/waxum").await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
    }
}
