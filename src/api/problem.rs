//! RFC 9457 (`application/problem+json`) error bodies for the HTTP API.
//!
//! Handlers keep returning `(StatusCode, String)`; this middleware rewrites
//! plain-text API errors into a structured problem document so every client
//! sees one stable shape: `{type, title, status, detail, instance}`.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

const MAX_ERROR_BODY: usize = 64 * 1024;

pub async fn problem_details_middleware(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let is_api = path.starts_with("/v1/") || path.starts_with("/api/v1/");
    let resp = next.run(req).await;

    if !is_api || !resp.status().is_client_error() && !resp.status().is_server_error() {
        return resp;
    }
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    // Already structured (JSON bodies, e.g. the 429 from the rate limiter).
    if content_type.starts_with("application/json")
        || content_type.starts_with("application/problem+json")
    {
        return resp;
    }

    let status = resp.status();
    let (mut parts, body) = resp.into_parts();
    let bytes = to_bytes(body, MAX_ERROR_BODY).await.unwrap_or_default();
    let detail = String::from_utf8_lossy(&bytes).trim().to_string();

    let mut problem = serde_json::json!({
        "type": "about:blank",
        "title": status.canonical_reason().unwrap_or("Error"),
        "status": status.as_u16(),
        "instance": path,
    });
    if !detail.is_empty() {
        problem["detail"] = detail.into();
    }

    parts.headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/problem+json"),
    );
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(problem.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body as TestBody;
    use axum::http::StatusCode;
    use axum::routing::get;
    use tower::ServiceExt;

    async fn send(router: Router, path: &str) -> Response {
        router
            .oneshot(
                Request::builder()
                    .uri(path)
                    .body(TestBody::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_plain_api_errors_become_problem_json() {
        let router = Router::new()
            .route(
                "/v1/fail",
                get(|| async { (StatusCode::FORBIDDEN, "adapter is disabled") }),
            )
            .route("/v1/ok", get(|| async { "fine" }))
            .route(
                "/other",
                get(|| async { (StatusCode::NOT_FOUND, "not api") }),
            )
            .layer(axum::middleware::from_fn(problem_details_middleware));

        let resp = send(router.clone(), "/v1/fail").await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/problem+json"
        );
        let bytes = to_bytes(resp.into_body(), MAX_ERROR_BODY).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["status"], 403);
        assert_eq!(json["title"], "Forbidden");
        assert_eq!(json["detail"], "adapter is disabled");
        assert_eq!(json["instance"], "/v1/fail");

        // Success responses and non-API paths are untouched.
        let resp = send(router.clone(), "/v1/ok").await;
        assert_eq!(resp.status(), StatusCode::OK);
        let resp = send(router, "/other").await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }
}
