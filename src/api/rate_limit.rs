//! Per-client token-bucket rate limiting for the HTTP API.
//!
//! Configurable via `[server] rate_limit_per_second` / `rate_limit_burst`
//! (`0` disables it). Health probes and webhook receivers are exempt: webhooks
//! must never be dropped because a burst of UI traffic drained the bucket.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Mutex;
use std::time::Instant;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::api::state::AppState;

struct Bucket {
    tokens: f64,
    last: Instant,
}

/// Token bucket shared by every request; one bucket per client IP.
pub struct RateLimiter {
    buckets: Mutex<HashMap<IpAddr, Bucket>>,
    rate: f64,
    burst: f64,
}

impl RateLimiter {
    pub fn new(rate_per_second: u32, burst: u32) -> Self {
        let rate = rate_per_second as f64;
        Self {
            buckets: Mutex::new(HashMap::new()),
            rate,
            burst: (burst.max(rate_per_second)) as f64,
        }
    }

    pub fn enabled(&self) -> bool {
        self.rate > 0.0
    }

    /// Take one token for `ip`, refilling from elapsed time first.
    pub fn allow(&self, ip: IpAddr) -> bool {
        if !self.enabled() {
            return true;
        }
        let now = Instant::now();
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 10_000 {
            map.retain(|_, b| now.duration_since(b.last).as_secs() < 600);
        }
        let bucket = map.entry(ip).or_insert(Bucket {
            tokens: self.burst,
            last: now,
        });
        let elapsed = now.duration_since(bucket.last).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * self.rate).min(self.burst);
        bucket.last = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

fn client_ip(req: &Request) -> IpAddr {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
}

/// Axum middleware applying the token bucket to `/v1/*` (health & webhooks exempt).
pub async fn rate_limit_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    if !state.rate_limiter.enabled() {
        return next.run(req).await;
    }
    let path = req.uri().path().to_string();
    let is_api = path.starts_with("/v1/") || path.starts_with("/api/v1/");
    let exempt = !is_api
        || path.contains("/webhook/")
        || path.ends_with("/health")
        || path.ends_with("/healthz")
        || path.ends_with("/readyz");
    if exempt {
        return next.run(req).await;
    }
    if !state.rate_limiter.allow(client_ip(&req)) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(axum::http::header::RETRY_AFTER, "1")],
            axum::Json(serde_json::json!({
                "type": "about:blank",
                "title": "Too Many Requests",
                "status": 429,
                "detail": "Rate limit exceeded; retry in a second."
            })),
        )
            .into_response();
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn test_token_bucket_allows_burst_then_refills() {
        let limiter = RateLimiter::new(1, 2);
        let ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
        assert!(limiter.allow(ip));
        assert!(limiter.allow(ip));
        assert!(!limiter.allow(ip));
        std::thread::sleep(Duration::from_millis(1100));
        assert!(limiter.allow(ip));

        // Disabled limiter always allows.
        let off = RateLimiter::new(0, 0);
        for _ in 0..10 {
            assert!(off.allow(ip));
        }
    }
}
