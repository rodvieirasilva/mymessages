use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use crate::api::state::AppState;

const LATENCY_BUCKETS: [f64; 13] = [
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0,
];
const DEFAULT_MAX_SLOW_SAMPLES: usize = 50;

#[derive(Debug, Clone, Default)]
struct Histogram {
    buckets: [u64; 13],
    count: u64,
    sum: f64,
}

impl Histogram {
    fn observe(&mut self, secs: f64) {
        self.count += 1;
        self.sum += secs;
        for (i, &le) in LATENCY_BUCKETS.iter().enumerate() {
            if secs <= le {
                self.buckets[i] += 1;
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SlowRequestSample {
    pub method: String,
    pub route: String,
    pub status: u16,
    pub duration_ms: u64,
    pub server_timing: Option<String>,
}

#[derive(Default)]
struct MetricsInner {
    http_requests: BTreeMap<(String, String, u16), u64>,
    http_duration: BTreeMap<(String, String), Histogram>,
    db_query_duration: BTreeMap<String, Histogram>,
    slow_samples: VecDeque<SlowRequestSample>,
}

pub struct MetricsRegistry {
    enabled: bool,
    max_slow_samples: usize,
    in_flight: AtomicI64,
    cache_hits: AtomicU64,
    cache_misses: AtomicU64,
    cache_entries: AtomicU64,
    inner: Mutex<MetricsInner>,
}

impl MetricsRegistry {
    pub fn new(enabled: bool) -> Self {
        Self::new_with_limits(enabled, DEFAULT_MAX_SLOW_SAMPLES)
    }

    pub fn new_with_limits(enabled: bool, max_slow_samples: usize) -> Self {
        Self {
            enabled,
            max_slow_samples,
            in_flight: AtomicI64::new(0),
            cache_hits: AtomicU64::new(0),
            cache_misses: AtomicU64::new(0),
            cache_entries: AtomicU64::new(0),
            inner: Mutex::new(MetricsInner::default()),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn inc_in_flight(&self) {
        if self.enabled {
            self.in_flight.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn dec_in_flight(&self) {
        if self.enabled {
            self.in_flight.fetch_sub(1, Ordering::Relaxed);
        }
    }

    pub fn record_cache_hit(&self) {
        if self.enabled {
            self.cache_hits.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn record_cache_miss(&self) {
        if self.enabled {
            self.cache_misses.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn set_cache_entries(&self, count: usize) {
        if self.enabled {
            self.cache_entries.store(count as u64, Ordering::Relaxed);
        }
    }

    pub fn observe_http(&self, method: &str, route: &str, status: u16, duration_ms: u64) {
        if !self.enabled {
            return;
        }
        if let Ok(mut g) = self.inner.lock() {
            *g.http_requests
                .entry((method.to_string(), route.to_string(), status))
                .or_insert(0) += 1;
            g.http_duration
                .entry((method.to_string(), route.to_string()))
                .or_default()
                .observe(duration_ms as f64 / 1000.0);
        }
    }

    pub fn observe_db_query(&self, query_name: &str, duration_ms: u64) {
        if !self.enabled {
            return;
        }
        if let Ok(mut g) = self.inner.lock() {
            g.db_query_duration
                .entry(query_name.to_string())
                .or_default()
                .observe(duration_ms as f64 / 1000.0);
        }
    }

    pub fn record_slow_sample(&self, sample: SlowRequestSample) {
        if self.max_slow_samples == 0 {
            return;
        }
        if let Ok(mut g) = self.inner.lock() {
            while g.slow_samples.len() >= self.max_slow_samples {
                g.slow_samples.pop_front();
            }
            g.slow_samples.push_back(sample);
        }
    }

    pub fn slow_samples(&self) -> Vec<SlowRequestSample> {
        self.inner
            .lock()
            .map(|g| g.slow_samples.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn render_prometheus(&self) -> String {
        let mut out = String::with_capacity(4096);
        out.push_str(
            "# HELP mymessages_http_requests_in_flight Current in-flight HTTP API requests.\n",
        );
        out.push_str("# TYPE mymessages_http_requests_in_flight gauge\n");
        out.push_str(&format!(
            "mymessages_http_requests_in_flight {}\n",
            self.in_flight.load(Ordering::Relaxed)
        ));
        out.push_str("# HELP mymessages_cache_hits_total Total response cache hits.\n");
        out.push_str("# TYPE mymessages_cache_hits_total counter\n");
        out.push_str(&format!(
            "mymessages_cache_hits_total {}\n",
            self.cache_hits.load(Ordering::Relaxed)
        ));
        out.push_str("# HELP mymessages_cache_misses_total Total response cache misses.\n");
        out.push_str("# TYPE mymessages_cache_misses_total counter\n");
        out.push_str(&format!(
            "mymessages_cache_misses_total {}\n",
            self.cache_misses.load(Ordering::Relaxed)
        ));
        out.push_str(
            "# HELP mymessages_cache_entries Current entries in bounded response cache.\n",
        );
        out.push_str("# TYPE mymessages_cache_entries gauge\n");
        out.push_str(&format!(
            "mymessages_cache_entries {}\n",
            self.cache_entries.load(Ordering::Relaxed)
        ));

        if let Ok(g) = self.inner.lock() {
            out.push_str("# HELP mymessages_http_requests_total Total HTTP API requests.\n");
            out.push_str("# TYPE mymessages_http_requests_total counter\n");
            for ((method, route, status), cnt) in &g.http_requests {
                out.push_str(&format!(
                    "mymessages_http_requests_total{{method=\"{}\",route=\"{}\",status=\"{}\"}} {}\n",
                    method, route, status, cnt
                ));
            }
            out.push_str("# HELP mymessages_http_request_duration_seconds HTTP API request duration in seconds.\n");
            out.push_str("# TYPE mymessages_http_request_duration_seconds histogram\n");
            for ((method, route), h) in &g.http_duration {
                for (i, &le) in LATENCY_BUCKETS.iter().enumerate() {
                    out.push_str(&format!(
                        "mymessages_http_request_duration_seconds_bucket{{method=\"{}\",route=\"{}\",le=\"{}\"}} {}\n",
                        method, route, le, h.buckets[i]
                    ));
                }
                out.push_str(&format!(
                    "mymessages_http_request_duration_seconds_bucket{{method=\"{}\",route=\"{}\",le=\"+Inf\"}} {}\n",
                    method, route, h.count
                ));
                out.push_str(&format!(
                    "mymessages_http_request_duration_seconds_sum{{method=\"{}\",route=\"{}\"}} {:.6}\n",
                    method, route, h.sum
                ));
                out.push_str(&format!(
                    "mymessages_http_request_duration_seconds_count{{method=\"{}\",route=\"{}\"}} {}\n",
                    method, route, h.count
                ));
            }
            out.push_str("# HELP mymessages_db_query_duration_seconds SQLite query phase duration in seconds.\n");
            out.push_str("# TYPE mymessages_db_query_duration_seconds histogram\n");
            for (qname, h) in &g.db_query_duration {
                for (i, &le) in LATENCY_BUCKETS.iter().enumerate() {
                    out.push_str(&format!(
                        "mymessages_db_query_duration_seconds_bucket{{query=\"{}\",le=\"{}\"}} {}\n",
                        qname, le, h.buckets[i]
                    ));
                }
                out.push_str(&format!(
                    "mymessages_db_query_duration_seconds_bucket{{query=\"{}\",le=\"+Inf\"}} {}\n",
                    qname, h.count
                ));
                out.push_str(&format!(
                    "mymessages_db_query_duration_seconds_sum{{query=\"{}\"}} {:.6}\n",
                    qname, h.sum
                ));
                out.push_str(&format!(
                    "mymessages_db_query_duration_seconds_count{{query=\"{}\"}} {}\n",
                    qname, h.count
                ));
            }
        }
        out
    }
}

/// Normalize dynamic path IDs so Prometheus route labels have low, bounded cardinality.
pub fn normalize_route_label(path: &str) -> String {
    let trimmed = path.strip_prefix("/api").unwrap_or(path);
    let segs: Vec<&str> = trimmed.split('/').collect();
    if segs.len() >= 4 && segs[1] == "v1" {
        match segs[2] {
            "chats" | "people" | "attachments" | "accounts" => {
                let tail = if segs.len() > 4 {
                    format!("/{}", segs[4..].join("/"))
                } else {
                    String::new()
                };
                return format!("/v1/{}/:id{}", segs[2], tail);
            }
            _ => {}
        }
    }
    trimmed.to_string()
}

pub async fn prometheus_metrics_handler(State(state): State<AppState>) -> impl IntoResponse {
    if !state.metrics.is_enabled() {
        return (StatusCode::NOT_FOUND, "Prometheus metrics disabled").into_response();
    }
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        state.metrics.render_prometheus(),
    )
        .into_response()
}
