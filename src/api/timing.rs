use axum::extract::{Request, State};
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use std::time::Instant;
use tracing::{debug, warn};

use crate::api::metrics::{normalize_route_label, SlowRequestSample};
use crate::api::state::AppState;

/// Axum middleware that records wall-clock latency for every `/v1/*` request,
/// updates Prometheus counters/histograms/gauges, attaches `Server-Timing`,
/// and records slow requests when above `observability.slow_query_ms`.
pub async fn api_timing_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    let is_api = path.starts_with("/v1/") || path.starts_with("/api/v1/");
    if !is_api {
        return next.run(req).await;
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
    state.metrics.observe_http(&method, &route, status, elapsed_ms);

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
        debug!("API {} {}{} -> {} in {}ms", method, path, query, status, elapsed_ms);
    }

    resp
}
