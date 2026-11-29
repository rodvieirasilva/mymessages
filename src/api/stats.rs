use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

use crate::api::state::{AppState, IngestionStatus};
use crate::index::{get_vault_stats, SourceStats};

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
}

#[utoipa::path(
    get,
    path = "/v1/stats",
    tag = "stats",
    responses(
        (status = 200, description = "Vault statistics and database size", body = StatsResponse)
    )
)]
pub async fn stats_handler(State(state): State<AppState>) -> impl IntoResponse {
    let guard = match state.reader_db().lock() {
        Ok(g) => g,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "DB lock failed").into_response(),
    };

    let ingestion = state
        .ingestion
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    match get_vault_stats(guard.conn(), &state.db_path) {
        Ok(stats) => {
            let embedded_messages: i64 = guard
                .conn()
                .query_row("SELECT COUNT(*) FROM message_embeddings", [], |r| r.get(0))
                .unwrap_or(0);
            let (
                sent_messages,
                received_messages,
                messages_with_media,
                oldest_timestamp,
                newest_timestamp,
            ): (i64, i64, i64, Option<i64>, Option<i64>) = guard
                .conn()
                .query_row(
                    "SELECT COALESCE(SUM(CASE WHEN is_from_me = 1 THEN 1 ELSE 0 END), 0),
                            COALESCE(SUM(CASE WHEN is_from_me = 0 THEN 1 ELSE 0 END), 0),
                            COALESCE(SUM(CASE WHEN has_attachments = 1 THEN 1 ELSE 0 END), 0),
                            MIN(timestamp),
                            MAX(timestamp)
                     FROM messages",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .unwrap_or((0, 0, 0, None, None));
            let mut accounts = Vec::new();
            if let Ok(mut stmt) = guard.conn().prepare(
                "SELECT m.account_id, m.source_id,
                        COUNT(DISTINCT m.conversation_id) as chats,
                        COALESCE(SUM(CASE WHEN m.is_from_me = 1 THEN 1 ELSE 0 END), 0) as sent,
                        COALESCE(SUM(CASE WHEN m.is_from_me = 0 THEN 1 ELSE 0 END), 0) as received,
                        COUNT(*) as total
                 FROM messages m
                 GROUP BY m.account_id, m.source_id
                 ORDER BY total DESC",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok(AccountStats {
                        account: r.get(0)?,
                        source: r.get(1)?,
                        chat_count: r.get(2)?,
                        sent_count: r.get(3)?,
                        received_count: r.get(4)?,
                        total_count: r.get(5)?,
                    })
                }) {
                    for row in rows.flatten() {
                        accounts.push(row);
                    }
                }
            }
            let (group_chats, direct_chats): (i64, i64) = guard
                .conn()
                .query_row(
                    "SELECT COALESCE(SUM(CASE WHEN is_group = 1 THEN 1 ELSE 0 END), 0),
                            COALESCE(SUM(CASE WHEN is_group = 0 THEN 1 ELSE 0 END), 0)
                     FROM conversations",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap_or((0, 0));
            let mut media_types = Vec::new();
            if let Ok(mut stmt) = guard.conn().prepare(
                "SELECT COALESCE(NULLIF(media_type, ''), 'unknown') as mt, COUNT(*) as cnt
                 FROM attachments
                 GROUP BY mt
                 ORDER BY cnt DESC",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok(MediaTypeStat {
                        media_type: r.get(0)?,
                        count: r.get(1)?,
                    })
                }) {
                    for row in rows.flatten() {
                        media_types.push(row);
                    }
                }
            }
            let mut recent_chats = Vec::new();
            if let Ok(mut stmt) = guard.conn().prepare(
                "SELECT c.id, c.name, c.source_id, MAX(m.timestamp) as last_ts, COUNT(m.id) as cnt
                 FROM messages m
                 JOIN conversations c ON c.id = m.conversation_id
                 GROUP BY m.conversation_id
                 ORDER BY last_ts DESC
                 LIMIT 5",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok(RecentChatStat {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        source: r.get(2)?,
                        last_message_at: r.get(3)?,
                        message_count: r.get(4)?,
                    })
                }) {
                    for row in rows.flatten() {
                        recent_chats.push(row);
                    }
                }
            }
            let total_attachments: i64 = guard
                .conn()
                .query_row("SELECT COUNT(*) FROM attachments", [], |r| r.get(0))
                .unwrap_or(0);
            let mut top_chats = Vec::new();
            if let Ok(mut stmt) = guard.conn().prepare(
                "SELECT c.id, c.name, c.source_id, COUNT(m.id) as cnt
                 FROM messages m
                 JOIN conversations c ON c.id = m.conversation_id
                 GROUP BY m.conversation_id
                 ORDER BY cnt DESC
                 LIMIT 5",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok(TopChatStat {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        source: r.get(2)?,
                        message_count: r.get(3)?,
                    })
                }) {
                    top_chats = rows.flatten().collect();
                }
            }
            let db_size_bytes = if stats.db_size_bytes > 0 {
                stats.db_size_bytes
            } else {
                let page_count: i64 = guard
                    .conn()
                    .query_row("PRAGMA page_count", [], |r| r.get(0))
                    .unwrap_or(0);
                let page_size: i64 = guard
                    .conn()
                    .query_row("PRAGMA page_size", [], |r| r.get(0))
                    .unwrap_or(0);
                (page_count.max(0) as u64) * (page_size.max(0) as u64)
            };
            let vec_cfg = &state.config.search.vector;
            Json(StatsResponse {
                version: env!("CARGO_PKG_VERSION"),
                build_time: option_env!("MYMESSAGES_BUILD_TIME").unwrap_or("unknown"),
                commit: option_env!("MYMESSAGES_GIT_SHA").unwrap_or("unknown"),
                db_path: stats.db_path,
                db_size_bytes,
                total_messages: stats.total_messages,
                sent_messages,
                received_messages,
                messages_with_media,
                total_chats: stats.total_chats,
                group_chats,
                direct_chats,
                total_attachments,
                oldest_timestamp,
                newest_timestamp,
                top_chats,
                recent_chats,
                media_types,
                accounts,
                sources: stats.sources,
                ingestion,
                embeddings: EmbeddingStats {
                    enabled: vec_cfg.enabled,
                    provider: vec_cfg.provider.clone(),
                    model: vec_cfg.model.clone(),
                    dimensions: vec_cfg.dimensions,
                    embedded_messages,
                },
            })
            .into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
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
    let guard = match state.reader_db().lock() {
        Ok(g) => g,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "DB lock failed").into_response(),
    };
    let limit = params.limit.unwrap_or(12).min(60) as i64;
    let mut stmt = match guard.conn().prepare(
        "SELECT strftime('%Y-%m', timestamp, 'unixepoch') as month,
                COALESCE(SUM(CASE WHEN is_from_me = 1 THEN 1 ELSE 0 END), 0) as sent,
                COALESCE(SUM(CASE WHEN is_from_me = 0 THEN 1 ELSE 0 END), 0) as received,
                COUNT(*) as total
         FROM messages
         WHERE (?1 IS NULL OR account_id = ?1)
           AND (?2 IS NULL OR source_id = ?2)
         GROUP BY month
         ORDER BY month DESC
         LIMIT ?3",
    ) {
        Ok(s) => s,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, format!("Query error: {}", e)).into_response(),
    };

    let mut points: Vec<MonthlyActivityPoint> = stmt
        .query_map(rusqlite::params![params.account, params.source, limit], |r| {
            Ok(MonthlyActivityPoint {
                month: r.get(0)?,
                sent: r.get(1)?,
                received: r.get(2)?,
                total: r.get(3)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    points.reverse();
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

        let resp = stats_handler(State(state.clone())).await.into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let resp_act = stats_activity_handler(
            State(state),
            axum::extract::Query(ActivityQuery { account: None, source: None, limit: Some(12) }),
        )
        .await
        .into_response();
        assert_eq!(resp_act.status(), StatusCode::OK);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
