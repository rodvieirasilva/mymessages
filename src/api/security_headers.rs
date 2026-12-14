//! Baseline security headers for every response (CSP for the app and API;
//! the bundled Swagger UI is exempt because it needs inline scripts).

use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

/// Strict CSP for the single-page app: same-origin scripts, inline styles
/// (React style attributes), blob/data media from the vault.
pub const CSP: &str = "default-src 'self'; \
img-src 'self' data: blob:; \
media-src 'self' blob:; \
style-src 'self' 'unsafe-inline'; \
script-src 'self'; \
connect-src 'self'; \
object-src 'none'; \
frame-ancestors 'none'; \
base-uri 'self'; \
form-action 'self'";

pub async fn security_headers_middleware(req: Request, next: Next) -> Response {
    let is_swagger = req.uri().path().starts_with("/swagger-ui");
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    if !is_swagger && let Ok(v) = HeaderValue::from_str(CSP) {
        headers.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::routing::get;
    use tower::ServiceExt;

    #[tokio::test]
    async fn test_security_headers_on_app_but_not_swagger() {
        let router = Router::new()
            .route("/", get(|| async { "app" }))
            .route("/swagger-ui/", get(|| async { "swagger" }))
            .layer(axum::middleware::from_fn(security_headers_middleware));

        let resp = router
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(resp.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(resp.headers()[header::X_FRAME_OPTIONS], "DENY");
        assert!(
            resp.headers()[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .contains("script-src 'self'")
        );

        let resp = router
            .oneshot(
                Request::builder()
                    .uri("/swagger-ui/")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            resp.headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .is_none()
        );
        assert_eq!(resp.headers()[header::X_FRAME_OPTIONS], "DENY");
    }
}
