use axum::extract::Request;
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use std::time::Instant;
use tracing::{debug, warn};

const SLOW_REQUEST_MS: u128 = 250;

/// Axum middleware that records wall-clock latency for every `/v1/*` request,
/// attaches a standard `Server-Timing` header (visible in DevTools Network tab),
/// and logs slow endpoints with query strings for quick diagnosis.
pub async fn api_timing_middleware(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let is_api = path.starts_with("/v1/") || path.starts_with("/api/v1/");
    if !is_api {
        return next.run(req).await;
    }

    let method = req.method().clone();
    let query = req
        .uri()
        .query()
        .map(|q| format!("?{}", q))
        .unwrap_or_default();
    let start = Instant::now();
    let mut resp = next.run(req).await;
    let elapsed_ms = start.elapsed().as_millis();
    let status = resp.status().as_u16();

    let timing_val = format!("total;dur={}", elapsed_ms);
    if let Ok(hv) = HeaderValue::from_str(&timing_val) {
        if let Some(existing) = resp.headers().get("server-timing").and_then(|v| v.to_str().ok()) {
            let combined = format!("{}, {}", existing, timing_val);
            if let Ok(chv) = HeaderValue::from_str(&combined) {
                resp.headers_mut().insert("server-timing", chv);
            }
        } else {
            resp.headers_mut().insert("server-timing", hv);
        }
    }

    if elapsed_ms >= SLOW_REQUEST_MS {
        warn!(
            "SLOW API {} {}{} -> {} in {}ms",
            method, path, query, status, elapsed_ms
        );
    } else {
        debug!("API {} {}{} -> {} in {}ms", method, path, query, status, elapsed_ms);
    }

    resp
}
