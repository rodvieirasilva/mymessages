use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Serialize;
use std::sync::TryLockError;
use std::time::Instant;

use crate::api::state::{AppState, IngestionStatus};

/// One dependency check in the health payload.
#[derive(Serialize)]
pub struct Check {
    pub ok: bool,
    pub latency_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub version: &'static str,
    pub build_time: &'static str,
    pub commit: &'static str,
    pub uptime_seconds: u64,
    pub database: Check,
    pub ingestion: IngestionStatus,
}

#[utoipa::path(
    get,
    path = "/v1/health",
    tag = "health",
    responses(
        (status = 200, description = "Service is healthy"),
        (status = 503, description = "A dependency is stuck or unavailable")
    )
)]
pub async fn health_handler(State(state): State<AppState>) -> impl IntoResponse {
    let database = probe_database(&state);
    // try_lock: a stuck holder must not make the health check itself hang.
    let ingestion = state
        .ingestion
        .try_lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let status = if database.ok { "ok" } else { "degraded" };
    let code = if database.ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        code,
        Json(HealthResponse {
            status,
            version: env!("CARGO_PKG_VERSION"),
            build_time: env!("MYMESSAGES_BUILD_TIME"),
            commit: env!("MYMESSAGES_GIT_SHA"),
            uptime_seconds: state.started_at.elapsed().as_secs(),
            database,
            ingestion,
        }),
    )
}

/// Probe the database without ever waiting on the write lock: a hung process
/// usually holds that lock, and readiness should fail fast instead of hanging
/// with it. `SELECT 1` also catches a connection that is open but unusable.
fn probe_database(state: &AppState) -> Check {
    let db = state.reader_db().clone();
    let started = Instant::now();
    let latency = |started: Instant| started.elapsed().as_millis() as u64;
    match db.try_lock() {
        Ok(guard) => match guard
            .conn()
            .query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
        {
            Ok(_) => Check {
                ok: true,
                latency_ms: latency(started),
                error: None,
            },
            Err(e) => Check {
                ok: false,
                latency_ms: latency(started),
                error: Some(format!("query failed: {e}")),
            },
        },
        Err(TryLockError::WouldBlock) => Check {
            ok: false,
            latency_ms: latency(started),
            error: Some("database busy: lock held by another operation".into()),
        },
        Err(TryLockError::Poisoned(_)) => Check {
            ok: false,
            latency_ms: latency(started),
            error: Some("database lock poisoned".into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::Database;
    use axum::body::to_bytes;

    fn test_state() -> AppState {
        let db = Database::in_memory().unwrap();
        AppState::new(db, std::env::temp_dir(), AppConfig::default())
    }

    #[tokio::test]
    async fn test_health_handler() {
        let resp = health_handler(State(test_state())).await.into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "ok");
        assert_eq!(json["database"]["ok"], true);
        assert!(!json["version"].as_str().unwrap_or("").is_empty());
        assert!(!json["build_time"].as_str().unwrap_or("").is_empty());
        assert!(!json["commit"].as_str().unwrap_or("").is_empty());
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the test deliberately holds the lock across the await
    async fn test_health_degrades_when_database_is_locked() {
        let state = test_state();
        let guard = state.db.lock().unwrap();
        let resp = health_handler(State(state.clone())).await.into_response();
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "degraded");
        assert_eq!(json["database"]["ok"], false);
        drop(guard);

        // Once the lock is released the probe is healthy again.
        assert!(probe_database(&state).ok);
    }
}
