use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
#[cfg(any(debug_assertions, feature = "debug-tools"))]
use axum::Json;
#[cfg(any(debug_assertions, feature = "debug-tools"))]
use serde::Serialize;

#[cfg(any(debug_assertions, feature = "debug-tools"))]
use crate::api::metrics::SlowRequestSample;
use crate::api::state::AppState;

#[cfg(any(debug_assertions, feature = "debug-tools"))]
#[derive(Debug, Serialize)]
pub struct SqlPlanEntry {
    pub name: String,
    pub endpoint: String,
    pub sql: String,
    pub plan: Vec<String>,
    pub has_full_table_scan: bool,
}

#[cfg(any(debug_assertions, feature = "debug-tools"))]
#[derive(Debug, Serialize)]
pub struct DebugSqlPlansResponse {
    pub debug_sql_explain: bool,
    pub slow_query_ms: u64,
    pub plans: Vec<SqlPlanEntry>,
    pub slow_requests: Vec<SlowRequestSample>,
}

#[cfg(any(debug_assertions, feature = "debug-tools"))]
const HOT_QUERIES: &[(&str, &str, &str)] = &[
    (
        "accounts_summary",
        "GET /v1/bootstrap, /v1/accounts",
        "WITH msg_agg AS (SELECT account_id, COUNT(*) AS msg_cnt, COUNT(DISTINCT conversation_id) AS chat_cnt FROM messages GROUP BY account_id),
         src_agg AS (SELECT account_id, GROUP_CONCAT(DISTINCT source_id) AS sources FROM messages GROUP BY account_id)
         SELECT a.id, a.name, COALESCE(m.msg_cnt, 0), COALESCE(m.chat_cnt, 0), s.sources
         FROM accounts a LEFT JOIN msg_agg m ON m.account_id = a.id LEFT JOIN src_agg s ON s.account_id = a.id",
    ),
    (
        "chats_fast_paginated",
        "GET /v1/chats?limit=50&include_last_message=false",
        "SELECT c.id, c.source_id, c.account_id, c.name, COUNT(m.id) AS cnt, MAX(m.timestamp) AS last_ts, COUNT(*) OVER()
         FROM conversations c LEFT JOIN messages m ON m.conversation_id = c.id
         GROUP BY c.id ORDER BY last_ts DESC LIMIT 50 OFFSET 0",
    ),
    (
        "chats_scoped_paginated",
        "GET /v1/chats?account=x&limit=50&include_last_message=false",
        "SELECT c.id, c.source_id, c.account_id, c.name, COUNT(m.id) AS cnt, MAX(m.timestamp) AS last_ts, COUNT(*) OVER()
         FROM conversations c LEFT JOIN messages m ON m.conversation_id = c.id
         WHERE c.account_id IN (SELECT value FROM json_each('[\"acct\"]'))
         GROUP BY c.id ORDER BY last_ts DESC LIMIT 50 OFFSET 0",
    ),
    (
        "chat_messages_latest",
        "GET /v1/chats/:id/messages",
        "SELECT m.id, m.timestamp, m.body FROM messages m WHERE m.conversation_id = 'sample' ORDER BY m.timestamp DESC LIMIT 50",
    ),
    (
        "people_list_paginated",
        "GET /v1/people?limit=50&offset=0",
        "SELECT ct.id, ct.display_name, ct.remote_id, COUNT(m.id) AS total_messages, COUNT(DISTINCT m.conversation_id) AS chat_count, COUNT(*) OVER()
         FROM contacts ct JOIN messages m ON m.sender_id = ct.id
         GROUP BY ct.id ORDER BY total_messages DESC, ct.id ASC LIMIT 50 OFFSET 0",
    ),
    (
        "people_list_scoped",
        "GET /v1/people?account=x&limit=50",
        "SELECT ct.id, ct.display_name, ct.remote_id, COUNT(m.id) AS total_messages, COUNT(DISTINCT m.conversation_id) AS chat_count, COUNT(*) OVER()
         FROM contacts ct JOIN messages m ON m.sender_id = ct.id
         WHERE m.account_id IN (SELECT value FROM json_each('[\"acct\"]'))
         GROUP BY ct.id ORDER BY total_messages DESC, ct.id ASC LIMIT 50 OFFSET 0",
    ),
    (
        "stats_acct_scan",
        "GET /v1/stats",
        "SELECT m.account_id, m.source_id, COUNT(DISTINCT m.conversation_id),
                SUM(CASE WHEN m.is_from_me = 1 THEN 1 ELSE 0 END),
                SUM(CASE WHEN m.has_attachments = 1 THEN 1 ELSE 0 END),
                MIN(m.timestamp), MAX(m.timestamp), COUNT(*)
         FROM messages m GROUP BY m.account_id, m.source_id",
    ),
    (
        "stats_chat_ranks",
        "GET /v1/stats",
        "SELECT c.id, c.name, c.source_id, MAX(m.timestamp) AS last_ts, COUNT(*) AS cnt
         FROM messages m JOIN conversations c ON c.id = m.conversation_id
         GROUP BY m.conversation_id",
    ),
    (
        "stats_attachments_unscoped",
        "GET /v1/stats",
        "SELECT COALESCE(NULLIF(media_type, ''), 'unknown') AS mt, COUNT(*) AS cnt FROM attachments GROUP BY mt ORDER BY cnt DESC",
    ),
    (
        "stats_monthly_activity",
        "GET /v1/stats?include_activity=true",
        "SELECT strftime('%Y-%m', timestamp, 'unixepoch') AS month,
                SUM(CASE WHEN is_from_me = 1 THEN 1 ELSE 0 END),
                COUNT(*)
         FROM messages GROUP BY month ORDER BY month DESC LIMIT 12",
    ),
    (
        "chat_info_summary",
        "GET /v1/chats/:id/info",
        "SELECT COUNT(*), SUM(CASE WHEN is_from_me = 1 THEN 1 ELSE 0 END), MIN(timestamp), MAX(timestamp)
         FROM messages WHERE conversation_id = 'sample'",
    ),
    (
        "search_fts5",
        "GET /v1/search?query=test",
        "SELECT m.id, m.timestamp FROM messages m JOIN messages_fts f ON f.rowid = m.rowid WHERE messages_fts MATCH 'test' ORDER BY m.timestamp DESC LIMIT 50",
    ),
];

#[cfg(any(debug_assertions, feature = "debug-tools"))]
pub fn explain_query(conn: &rusqlite::Connection, sql: &str) -> Vec<String> {
    let explain_sql = format!("EXPLAIN QUERY PLAN {}", sql);
    conn.prepare(&explain_sql)
        .and_then(|mut s| {
            let rows = s.query_map([], |r| r.get::<_, String>(3))?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_else(|e| vec![format!("EXPLAIN error: {}", e)])
}

#[cfg(any(debug_assertions, feature = "debug-tools"))]
pub async fn debug_sql_plans_handler(State(state): State<AppState>) -> impl IntoResponse {
    if !state.config.observability.debug_sql_explain {
        return (
            StatusCode::NOT_FOUND,
            "Debug SQL EXPLAIN is disabled (set [observability] debug_sql_explain = true)",
        )
            .into_response();
    }
    let guard = match state.reader_db().lock() {
        Ok(g) => g,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "DB lock failed").into_response(),
    };
    let conn = guard.conn();
    let plans: Vec<SqlPlanEntry> = HOT_QUERIES
        .iter()
        .map(|(name, endpoint, sql)| {
            let plan = explain_query(conn, sql);
            let has_full_table_scan = plan.iter().any(|line| {
                let up = line.to_ascii_uppercase();
                up.contains("SCAN ") && !up.contains("USING COVERING INDEX") && !up.contains("VIRTUAL TABLE")
            });
            SqlPlanEntry {
                name: (*name).to_string(),
                endpoint: (*endpoint).to_string(),
                sql: sql.split_whitespace().collect::<Vec<_>>().join(" "),
                plan,
                has_full_table_scan,
            }
        })
        .collect();

    Json(DebugSqlPlansResponse {
        debug_sql_explain: true,
        slow_query_ms: state.config.observability.slow_query_ms,
        plans,
        slow_requests: state.metrics.slow_samples(),
    })
    .into_response()
}

#[cfg(not(any(debug_assertions, feature = "debug-tools")))]
pub async fn debug_sql_plans_handler(State(_state): State<AppState>) -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        "Debug SQL EXPLAIN is unavailable in release builds",
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::metrics::prometheus_metrics_handler;
    use crate::config::AppConfig;
    use crate::index::Database;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn test_debug_sql_plans_and_prometheus_toggle() {
        let db = Database::in_memory().unwrap();
        let mut cfg = AppConfig::default();
        cfg.observability.debug_sql_explain = false;
        cfg.observability.prometheus_enabled = false;
        let state_off = AppState::new(db, std::env::temp_dir(), cfg);
        assert_eq!(debug_sql_plans_handler(State(state_off.clone())).await.into_response().status(), StatusCode::NOT_FOUND);
        assert_eq!(prometheus_metrics_handler(State(state_off)).await.into_response().status(), StatusCode::NOT_FOUND);

        let db2 = Database::in_memory().unwrap();
        let mut cfg2 = AppConfig::default();
        cfg2.observability.debug_sql_explain = true;
        cfg2.observability.prometheus_enabled = true;
        let state_on = AppState::new(db2, std::env::temp_dir(), cfg2);
        state_on.metrics.observe_http("GET", "/v1/stats", 200, 120);
        state_on.metrics.observe_db_query("stats_acct_scan", 55);
        state_on.metrics.record_cache_hit();
        state_on.metrics.record_cache_miss();
        state_on.metrics.set_cache_entries(2);

        let resp_debug = debug_sql_plans_handler(State(state_on.clone())).await.into_response();
        assert_eq!(resp_debug.status(), StatusCode::OK);
        let body: serde_json::Value = serde_json::from_slice(&to_bytes(resp_debug.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert!(body["plans"].as_array().unwrap().len() >= 10);

        let resp_prom = prometheus_metrics_handler(State(state_on)).await.into_response();
        assert_eq!(resp_prom.status(), StatusCode::OK);
        let prom_text = String::from_utf8(to_bytes(resp_prom.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap();
        assert!(prom_text.contains("mymessages_http_requests_total"));
        assert!(prom_text.contains("mymessages_http_request_duration_seconds_bucket"));
        assert!(prom_text.contains("mymessages_db_query_duration_seconds_bucket"));
        assert!(prom_text.contains("mymessages_cache_hits_total 1"));
    }
}
