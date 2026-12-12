use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::state::{AppState, IngestionStatus};
use crate::index::SourceStats;

#[derive(Debug, Deserialize, Default)]
pub struct StatsQuery {
    pub account: Option<String>,
    pub include_activity: Option<bool>,
    pub activity_limit: Option<usize>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EmbeddingStats {
    pub enabled: bool,
    pub provider: String,
    pub model: String,
    pub dimensions: usize,
    pub embedded_messages: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TopChatStat {
    pub id: String,
    pub name: Option<String>,
    pub source: String,
    pub message_count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AccountStats {
    pub account: String,
    pub account_alias: Option<String>,
    pub source: String,
    pub chat_count: i64,
    pub sent_count: i64,
    pub received_count: i64,
    pub total_count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MediaTypeStat {
    pub media_type: String,
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecentChatStat {
    pub id: String,
    pub name: Option<String>,
    pub source: String,
    pub last_message_at: i64,
    pub message_count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StatsResponse {
    pub version: &'static str,
    pub build_time: &'static str,
    pub commit: &'static str,
    pub db_path: String,
    pub db_size_bytes: u64,
    pub total_messages: i64,
    pub sent_messages: i64,
    pub received_messages: i64,
    pub messages_with_media: i64,
    pub total_chats: i64,
    pub group_chats: i64,
    pub direct_chats: i64,
    pub total_attachments: i64,
    pub oldest_timestamp: Option<i64>,
    pub newest_timestamp: Option<i64>,
    pub top_chats: Vec<TopChatStat>,
    pub recent_chats: Vec<RecentChatStat>,
    pub media_types: Vec<MediaTypeStat>,
    pub accounts: Vec<AccountStats>,
    pub sources: Vec<SourceStats>,
    pub ingestion: IngestionStatus,
    pub embeddings: EmbeddingStats,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monthly_activity: Option<Vec<MonthlyActivityPoint>>,
}

#[utoipa::path(
    get,
    path = "/v1/ingestion/status",
    tag = "stats",
    responses(
        (status = 200, description = "Lightweight O(1) ingestion status", body = IngestionStatus)
    )
)]
pub async fn ingestion_status_handler(State(state): State<AppState>) -> impl IntoResponse {
    let ingestion = state
        .ingestion
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    Json(ingestion)
}

/// One-shot background helper to pre-warm the default Dashboard `/v1/stats?include_activity=true&activity_limit=12`
/// cache right after server startup so the first Dashboard visit is an instant cache hit.
pub fn warm_dashboard_stats_cache(state: &AppState) {
    let q = StatsQuery {
        account: None,
        include_activity: Some(true),
        activity_limit: Some(12),
    };
    let _ = compute_stats_blocking(state, &q, true, 12, "stats::true:12");
}

#[utoipa::path(
    get,
    path = "/v1/stats",
    tag = "stats",
    params(
        ("account" = Option<String>, Query, description = "Scope statistics to a specific account ID")
    ),
    responses(
        (status = 200, description = "Vault statistics and database size", body = StatsResponse)
    )
)]
pub async fn stats_handler(
    State(state): State<AppState>,
    Query(query): Query<StatsQuery>,
) -> impl IntoResponse {
    let include_activity = query.include_activity.unwrap_or(false);
    let activity_limit = query.activity_limit.unwrap_or(12).min(60) as i64;
    let cache_key = format!(
        "stats:{}:{}:{}",
        query.account.as_deref().unwrap_or(""),
        include_activity,
        activity_limit
    );
    if let Some((body, _)) = state.cache_get(&cache_key) {
        return (
            [
                (axum::http::header::CONTENT_TYPE, "application/json"),
                (
                    axum::http::header::HeaderName::from_static("server-timing"),
                    "cache;dur=0",
                ),
            ],
            body,
        )
            .into_response();
    }

    let state_bg = state.clone();
    let cache_key_bg = cache_key.clone();
    let res = tokio::task::spawn_blocking(move || {
        compute_stats_blocking(
            &state_bg,
            &query,
            include_activity,
            activity_limit,
            &cache_key_bg,
        )
    })
    .await;

    match res {
        Ok(Ok((body, server_timing))) => (
            [
                (
                    axum::http::header::CONTENT_TYPE,
                    "application/json".to_string(),
                ),
                (
                    axum::http::header::HeaderName::from_static("server-timing"),
                    server_timing,
                ),
            ],
            body,
        )
            .into_response(),
        Ok(Err(msg)) => (StatusCode::INTERNAL_SERVER_ERROR, msg).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Stats task failed: {}", e),
        )
            .into_response(),
    }
}

fn compute_stats_blocking(
    state: &AppState,
    query: &StatsQuery,
    include_activity: bool,
    activity_limit: i64,
    cache_key: &str,
) -> Result<(String, String), String> {
    let t_total = std::time::Instant::now();
    let guard = state
        .reader_db()
        .lock()
        .map_err(|_| "DB lock failed".to_string())?;
    let conn = guard.conn();

    let scope_ids = crate::index::resolve_account_scope(
        conn,
        &state.config.accounts.groups,
        query.account.as_deref(),
    )
    .unwrap_or(None);
    let acct_json = crate::index::account_ids_json(scope_ids.as_deref());
    let acct = acct_json.as_deref();

    let ingestion = state
        .ingestion
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    // 1. Single-pass per-(account, source) scan -> derives accounts, sources, totals, sent/received, media msgs, min/max ts
    let t_acct = std::time::Instant::now();
    let mut accounts = Vec::new();
    let mut src_map: std::collections::BTreeMap<String, (i64, i64)> =
        std::collections::BTreeMap::new();
    let mut total_messages: i64 = 0;
    let mut total_chats: i64 = 0;
    let mut sent_messages: i64 = 0;
    let mut received_messages: i64 = 0;
    let mut messages_with_media: i64 = 0;
    let mut oldest_timestamp: Option<i64> = None;
    let mut newest_timestamp: Option<i64> = None;

    if let Ok(mut stmt) = conn.prepare(
        "SELECT cs.account_id, aa.alias, cs.source_id,
                COUNT(*) as chats,
                COALESCE(SUM(cs.sent_count), 0) as sent,
                COALESCE(SUM(cs.received_count), 0) as received,
                COALESCE(SUM(cs.media_msg_count), 0) as with_media,
                MIN(cs.first_ts),
                MAX(cs.last_ts),
                COALESCE(SUM(cs.msg_count), 0) as total
         FROM conversation_stats cs
         LEFT JOIN account_aliases aa ON aa.account_id = cs.account_id
         WHERE (?1 IS NULL OR cs.account_id IN (SELECT value FROM json_each(?1)))
         GROUP BY cs.account_id, cs.source_id
         ORDER BY total DESC",
    ) && let Ok(rows) = stmt.query_map(rusqlite::params![acct], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, Option<i64>>(7)?,
            r.get::<_, Option<i64>>(8)?,
            r.get::<_, i64>(9)?,
        ))
    }) {
        for (
            account_id,
            db_alias,
            source,
            chat_count,
            sent,
            received,
            with_media,
            min_ts,
            max_ts,
            total,
        ) in rows.flatten()
        {
            total_messages += total;
            total_chats += chat_count;
            sent_messages += sent;
            received_messages += received;
            messages_with_media += with_media;
            if let Some(ts) = min_ts {
                oldest_timestamp = Some(oldest_timestamp.map_or(ts, |cur| cur.min(ts)));
            }
            if let Some(ts) = max_ts {
                newest_timestamp = Some(newest_timestamp.map_or(ts, |cur| cur.max(ts)));
            }
            let entry = src_map.entry(source.clone()).or_insert((0, 0));
            entry.0 += total;
            entry.1 += chat_count;
            let cfg_alias = state
                .config
                .accounts
                .aliases
                .get(&account_id)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            accounts.push(AccountStats {
                account: account_id,
                account_alias: cfg_alias.or_else(|| db_alias.filter(|s| !s.trim().is_empty())),
                source,
                chat_count,
                sent_count: sent,
                received_count: received,
                total_count: total,
            });
        }
    }
    let mut sources: Vec<SourceStats> = src_map
        .into_iter()
        .map(|(source, (message_count, chat_count))| SourceStats {
            source,
            message_count,
            chat_count,
        })
        .collect();
    sources.sort_by_key(|a| std::cmp::Reverse(a.message_count));
    let acct_ms = t_acct.elapsed().as_millis();

    // 2. Group vs Direct chat counts (conversations table is tiny)
    let t_conv = std::time::Instant::now();
    let (group_chats, direct_chats): (i64, i64) = conn
        .query_row(
            "SELECT COALESCE(SUM(CASE WHEN is_group = 1 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN is_group = 0 THEN 1 ELSE 0 END), 0)
             FROM conversations
             WHERE (?1 IS NULL OR account_id IN (SELECT value FROM json_each(?1)))",
            rusqlite::params![acct],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));
    let conv_ms = t_conv.elapsed().as_millis();

    // 3. Single-pass chat rankings from materialized conversation_stats (~3k rows!)
    let t_chats = std::time::Instant::now();
    let mut chat_rows: Vec<(String, Option<String>, String, i64, i64)> = conn
        .prepare(
            "SELECT c.id, c.name, c.source_id, COALESCE(cs.last_ts, 0) as last_ts, cs.msg_count as cnt
             FROM conversation_stats cs
             JOIN conversations c ON c.id = cs.conversation_id
             WHERE (?1 IS NULL OR cs.account_id IN (SELECT value FROM json_each(?1)))",
        )
        .and_then(|mut stmt| {
            let rows = stmt.query_map(rusqlite::params![acct], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();
    chat_rows.sort_by_key(|a| std::cmp::Reverse(a.3));
    let recent_chats: Vec<RecentChatStat> = chat_rows
        .iter()
        .take(5)
        .map(
            |(id, name, source, last_message_at, message_count)| RecentChatStat {
                id: id.clone(),
                name: name.clone(),
                source: source.clone(),
                last_message_at: *last_message_at,
                message_count: *message_count,
            },
        )
        .collect();
    chat_rows.sort_by_key(|a| std::cmp::Reverse(a.4));
    let top_chats: Vec<TopChatStat> = chat_rows
        .into_iter()
        .take(5)
        .map(|(id, name, source, _, message_count)| TopChatStat {
            id,
            name,
            source,
            message_count,
        })
        .collect();
    let chats_ms = t_chats.elapsed().as_millis();

    // 4. Attachments media_types (skip JOIN messages when unscoped; sum for total_attachments)
    let t_att = std::time::Instant::now();
    let media_types: Vec<MediaTypeStat> = if acct.is_none() {
        conn.prepare(
            "SELECT COALESCE(NULLIF(media_type, ''), 'unknown') as mt, COUNT(*) as cnt
             FROM attachments GROUP BY mt ORDER BY cnt DESC",
        )
        .and_then(|mut s| {
            let rows = s.query_map([], |r| {
                Ok(MediaTypeStat {
                    media_type: r.get(0)?,
                    count: r.get(1)?,
                })
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default()
    } else {
        conn.prepare(
            "SELECT COALESCE(NULLIF(a.media_type, ''), 'unknown') as mt, COUNT(*) as cnt
             FROM attachments a JOIN messages m ON m.id = a.message_id
             WHERE m.account_id IN (SELECT value FROM json_each(?1))
             GROUP BY mt ORDER BY cnt DESC",
        )
        .and_then(|mut s| {
            let rows = s.query_map(rusqlite::params![acct], |r| {
                Ok(MediaTypeStat {
                    media_type: r.get(0)?,
                    count: r.get(1)?,
                })
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default()
    };
    let total_attachments: i64 = media_types.iter().map(|m| m.count).sum();
    let att_ms = t_att.elapsed().as_millis();

    // 5. Embedded messages count (skip JOIN messages when unscoped)
    let t_emb = std::time::Instant::now();
    let embedded_messages: i64 = if acct.is_none() {
        conn.query_row("SELECT COUNT(*) FROM message_embeddings", [], |r| r.get(0))
            .unwrap_or(0)
    } else {
        conn.query_row(
            "SELECT COUNT(*) FROM message_embeddings e
             JOIN messages m ON m.id = e.message_id
             WHERE m.account_id IN (SELECT value FROM json_each(?1))",
            rusqlite::params![acct],
            |r| r.get(0),
        )
        .unwrap_or(0)
    };
    let emb_ms = t_emb.elapsed().as_millis();

    // 6. Optional monthly activity from materialized monthly_stats (~1k rows!)
    let t_act = std::time::Instant::now();
    let monthly_activity = if include_activity {
        let mut pts: Vec<MonthlyActivityPoint> = conn
            .prepare(
                "SELECT month,
                        COALESCE(SUM(sent), 0) as sent,
                        COALESCE(SUM(received), 0) as received,
                        COALESCE(SUM(total), 0) as total
                 FROM monthly_stats
                 WHERE (?1 IS NULL OR account_id IN (SELECT value FROM json_each(?1)))
                 GROUP BY month
                 ORDER BY month DESC
                 LIMIT ?2",
            )
            .and_then(|mut s| {
                let rows = s.query_map(rusqlite::params![acct, activity_limit], |r| {
                    Ok(MonthlyActivityPoint {
                        month: r.get(0)?,
                        sent: r.get(1)?,
                        received: r.get(2)?,
                        total: r.get(3)?,
                    })
                })?;
                Ok(rows.flatten().collect())
            })
            .unwrap_or_default();
        pts.reverse();
        Some(pts)
    } else {
        None
    };
    let act_ms = t_act.elapsed().as_millis();

    let raw_path = state.db_path.to_string_lossy();
    let fs_path_str = raw_path
        .strip_prefix("file://")
        .or_else(|| raw_path.strip_prefix("sqlite://"))
        .unwrap_or(&raw_path);
    let fs_path_str = fs_path_str.split('?').next().unwrap_or(fs_path_str);
    let mut db_size_bytes = std::fs::metadata(fs_path_str).map(|m| m.len()).unwrap_or(0);
    if db_size_bytes == 0 {
        let page_count: i64 = conn
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap_or(0);
        let page_size: i64 = conn
            .query_row("PRAGMA page_size", [], |r| r.get(0))
            .unwrap_or(0);
        db_size_bytes = (page_count.max(0) as u64) * (page_size.max(0) as u64);
    }

    let total_ms = t_total.elapsed().as_millis();
    state
        .metrics
        .observe_db_query("stats_acct_scan", acct_ms as u64);
    state
        .metrics
        .observe_db_query("stats_conv_types", conv_ms as u64);
    state
        .metrics
        .observe_db_query("stats_chat_ranks", chats_ms as u64);
    state
        .metrics
        .observe_db_query("stats_attachments", att_ms as u64);
    state
        .metrics
        .observe_db_query("stats_embeddings", emb_ms as u64);
    if include_activity {
        state
            .metrics
            .observe_db_query("stats_activity", act_ms as u64);
    }
    tracing::info!(
        "GET /v1/stats breakdown (account={:?}, activity={}): acct_scan={}ms conv={}ms chat_ranks={}ms att={}ms emb={}ms activity={}ms total={}ms",
        query.account,
        include_activity,
        acct_ms,
        conv_ms,
        chats_ms,
        att_ms,
        emb_ms,
        act_ms,
        total_ms
    );
    let server_timing = format!(
        "acct_scan;dur={}, conv;dur={}, chat_ranks;dur={}, att;dur={}, emb;dur={}, activity;dur={}",
        acct_ms, conv_ms, chats_ms, att_ms, emb_ms, act_ms
    );

    let vec_cfg = &state.config.search.vector;
    let resp_payload = StatsResponse {
        version: env!("CARGO_PKG_VERSION"),
        build_time: option_env!("MYMESSAGES_BUILD_TIME").unwrap_or("unknown"),
        commit: option_env!("MYMESSAGES_GIT_SHA").unwrap_or("unknown"),
        db_path: state.db_path.display().to_string(),
        db_size_bytes,
        total_messages,
        sent_messages,
        received_messages,
        messages_with_media,
        total_chats,
        group_chats,
        direct_chats,
        total_attachments,
        oldest_timestamp,
        newest_timestamp,
        top_chats,
        recent_chats,
        media_types,
        accounts,
        sources,
        ingestion,
        embeddings: EmbeddingStats {
            enabled: vec_cfg.enabled,
            provider: vec_cfg.provider.clone(),
            model: vec_cfg.model.clone(),
            dimensions: vec_cfg.dimensions,
            embedded_messages,
        },
        monthly_activity,
    };
    let body = serde_json::to_string(&resp_payload).map_err(|e| e.to_string())?;
    state.cache_put(cache_key.to_string(), body.clone(), None);
    Ok((body, server_timing))
}

#[derive(Debug, serde::Deserialize)]
pub struct ActivityQuery {
    pub account: Option<String>,
    pub source: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MonthlyActivityPoint {
    pub month: String,
    pub sent: i64,
    pub received: i64,
    pub total: i64,
}

#[utoipa::path(
    get,
    path = "/v1/stats/activity",
    tag = "stats",
    params(
        ("account" = Option<String>, Query, description = "Filter by account ID"),
        ("source" = Option<String>, Query, description = "Filter by source ID"),
        ("limit" = Option<usize>, Query, description = "Max months to return (default 12)"),
    ),
    responses(
        (status = 200, description = "Monthly sent/received message counts", body = Vec<MonthlyActivityPoint>),
        (status = 500, description = "Database error")
    )
)]
pub async fn stats_activity_handler(
    State(state): State<AppState>,
    axum::extract::Query(params): axum::extract::Query<ActivityQuery>,
) -> impl IntoResponse {
    let limit = params.limit.unwrap_or(12).min(60) as i64;
    let cache_key = format!(
        "stats_activity:{}:{}:{}",
        params.account.as_deref().unwrap_or(""),
        params.source.as_deref().unwrap_or(""),
        limit
    );
    if let Some((body, _)) = state.cache_get(&cache_key) {
        return (
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            body,
        )
            .into_response();
    }

    let guard = match state.reader_db().lock() {
        Ok(g) => g,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "DB lock failed").into_response(),
    };
    let scope_ids = crate::index::resolve_account_scope(
        guard.conn(),
        &state.config.accounts.groups,
        params.account.as_deref(),
    )
    .unwrap_or(None);
    let acct_json = crate::index::account_ids_json(scope_ids.as_deref());
    let mut stmt = match guard.conn().prepare(
        "SELECT strftime('%Y-%m', timestamp, 'unixepoch') as month,
                COALESCE(SUM(CASE WHEN is_from_me = 1 THEN 1 ELSE 0 END), 0) as sent,
                COALESCE(SUM(CASE WHEN is_from_me = 0 THEN 1 ELSE 0 END), 0) as received,
                COUNT(*) as total
         FROM messages
         WHERE (?1 IS NULL OR account_id IN (SELECT value FROM json_each(?1)))
           AND (?2 IS NULL OR source_id = ?2)
         GROUP BY month
         ORDER BY month DESC
         LIMIT ?3",
    ) {
        Ok(s) => s,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Query error: {}", e),
            )
                .into_response();
        }
    };

    let mut points: Vec<MonthlyActivityPoint> = stmt
        .query_map(
            rusqlite::params![acct_json.as_deref(), params.source, limit],
            |r| {
                Ok(MonthlyActivityPoint {
                    month: r.get(0)?,
                    sent: r.get(1)?,
                    received: r.get(2)?,
                    total: r.get(3)?,
                })
            },
        )
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    points.reverse();
    if let Ok(body) = serde_json::to_string(&points) {
        state.cache_put(cache_key, body.clone(), None);
        return (
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            body,
        )
            .into_response();
    }
    Json(points).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::Database;

    #[tokio::test]
    async fn test_stats_handler() {
        let dir = std::env::temp_dir().join("mymessages_test_api_stats");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("messages.sqlite3");
        let db = Database::open(&db_path).unwrap();
        let state = AppState::new(db, dir.clone(), AppConfig::default());

        let resp = stats_handler(State(state.clone()), Query(StatsQuery::default()))
            .await
            .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let resp_ing = ingestion_status_handler(State(state.clone()))
            .await
            .into_response();
        assert_eq!(resp_ing.status(), StatusCode::OK);
        let resp_act = stats_activity_handler(
            State(state),
            axum::extract::Query(ActivityQuery {
                account: None,
                source: None,
                limit: Some(12),
            }),
        )
        .await
        .into_response();
        assert_eq!(resp_act.status(), StatusCode::OK);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
