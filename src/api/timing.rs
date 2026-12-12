use axum::extract::{Request, State};
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use std::time::Instant;
use tracing::{debug, warn};

use crate::api::metrics::{SlowRequestSample, normalize_route_label};
use crate::api::state::AppState;

/// Reuse the caller's `X-Request-Id` (sanitized) or mint a short unique one, and
/// echo it on the response so logs and clients can correlate a request.
pub fn request_id(req: &Request) -> String {
    if let Some(id) = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.len() <= 128 && v.chars().all(|c| c.is_ascii_graphic()))
    {
        return id.to_string();
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("{:x}{:04x}", nanos, n & 0xffff)
}

/// Axum middleware that records wall-clock latency for every `/v1/*` request,
/// updates Prometheus counters/histograms/gauges, attaches `Server-Timing` and
/// `X-Request-Id`, and records slow requests when above `observability.slow_query_ms`.
pub async fn api_timing_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let request_id = request_id(&req);
    let path = req.uri().path().to_string();
    let is_api = path.starts_with("/v1/") || path.starts_with("/api/v1/");
    if !is_api {
        let mut resp = next.run(req).await;
        if let Ok(hv) = HeaderValue::from_str(&request_id) {
            resp.headers_mut().insert("x-request-id", hv);
        }
        return resp;
    }

    let method = req.method().as_str().to_string();
    let route = normalize_route_label(&path);
    let query = req
        .uri()
        .query()
        .map(|q| format!("?{}", q))
        .unwrap_or_default();

    state.metrics.inc_in_flight();
    let start = Instant::now();
    let mut resp = next.run(req).await;
    let elapsed_ms = start.elapsed().as_millis() as u64;
    state.metrics.dec_in_flight();

    let status = resp.status().as_u16();
    state
        .metrics
        .observe_http(&method, &route, status, elapsed_ms);

    let existing_timing = resp
        .headers()
        .get("server-timing")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let timing_val = format!("total;dur={}", elapsed_ms);
    let combined_timing = match &existing_timing {
        Some(ex) => format!("{}, {}", ex, timing_val),
        None => timing_val,
    };
    if let Ok(hv) = HeaderValue::from_str(&combined_timing) {
        resp.headers_mut().insert("server-timing", hv);
    }
    if let Ok(hv) = HeaderValue::from_str(&request_id) {
        resp.headers_mut().insert("x-request-id", hv);
    }

    let threshold = state.config.observability.slow_query_ms;
    if elapsed_ms >= threshold {
        warn!(
            "SLOW API {} {}{} -> {} in {}ms ({})",
            method, path, query, status, elapsed_ms, combined_timing
        );
        state.metrics.record_slow_sample(SlowRequestSample {
            method,
            route,
            status,
            duration_ms: elapsed_ms,
            server_timing: Some(combined_timing),
        });
    } else {
        debug!(
            "API {} {}{} -> {} in {}ms",
            method, path, query, status, elapsed_ms
        );
    }

    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    #[test]
    fn test_request_id_reuses_sanitized_header_or_generates() {
        let req = Request::builder()
            .header("x-request-id", "abc-123")
            .body(Body::empty())
            .unwrap();
        assert_eq!(request_id(&req), "abc-123");

        // Non-graphic values (spaces) are ignored.
        let req = Request::builder()
            .header("x-request-id", "bad value")
            .body(Body::empty())
            .unwrap();
        let generated = request_id(&req);
        assert_ne!(generated, "bad value");
        assert!(!generated.is_empty());
        assert!(generated.chars().all(|c| c.is_ascii_graphic()));

        let req = Request::builder().body(Body::empty()).unwrap();
        assert_ne!(request_id(&req), generated);
    }
}
