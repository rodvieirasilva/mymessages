use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Serialize;
use utoipa::ToSchema;

use crate::api::state::AppState;
use crate::api::stats::{MediaTypeStat, MonthlyActivityPoint};

#[derive(Debug, Serialize, ToSchema)]
pub struct BusiestDay {
    pub date: String,
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ChatInfoParticipant {
    pub id: String,
    pub display_name: Option<String>,
    pub remote_id: String,
    pub message_count: i64,
    pub percentage: f64,
    pub first_message_at: Option<i64>,
    pub last_message_at: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HourBucket {
    pub hour: i64,
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WeekdayBucket {
    pub weekday: i64,
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ChatInfoResponse {
    pub id: String,
    pub source_id: String,
    pub account_id: String,
    pub account_alias: Option<String>,
    pub remote_id: String,
    pub name: Option<String>,
    pub is_group: bool,
    pub created_at: Option<String>,
    pub first_message_at: Option<i64>,
    pub last_message_at: Option<i64>,
    pub active_days: i64,
    pub span_days: i64,
    pub total_messages: i64,
    pub sent_messages: i64,
    pub received_messages: i64,
    pub messages_with_media: i64,
    pub total_attachments: i64,
    pub avg_messages_per_active_day: f64,
    pub busiest_day: Option<BusiestDay>,
    pub participants: Vec<ChatInfoParticipant>,
    pub media_types: Vec<MediaTypeStat>,
    pub by_hour: Vec<HourBucket>,
    pub by_weekday: Vec<WeekdayBucket>,
    pub monthly_activity: Vec<MonthlyActivityPoint>,
}

#[utoipa::path(
    get,
    path = "/v1/chats/{id}/info",
    tag = "chats",
    params(
        ("id" = String, Path, description = "Conversation unique ID"),
    ),
    responses(
        (status = 200, description = "Detailed chat properties, participant breakdown, and activity statistics", body = ChatInfoResponse),
        (status = 404, description = "Conversation not found"),
        (status = 500, description = "Database error")
    )
)]
pub async fn get_chat_info_handler(
    State(state): State<AppState>,
    Path(chat_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let cache_key = format!("chat_info:{}", chat_id);
    if let Some((body, _)) = state.cache_get(&cache_key) {
        return Ok((
            [
                (
                    axum::http::header::CONTENT_TYPE,
                    "application/json".to_string(),
                ),
                (
                    axum::http::header::HeaderName::from_static("server-timing"),
                    "cache;dur=0".to_string(),
                ),
            ],
            body,
        ));
    }
    let state_bg = state.clone();
    let cache_key_bg = cache_key.clone();
    let body = tokio::task::spawn_blocking(move || {
        let db = state_bg.reader_db().lock().map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("DB lock error: {}", e),
            )
        })?;
        let info = query_chat_info(db.conn(), &state_bg.config.accounts.aliases, &chat_id)?;
        let json = serde_json::to_string(&info).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Serialize error: {}", e),
            )
        })?;
        state_bg.cache_put(cache_key_bg, json.clone(), None);
        Ok::<String, (StatusCode, String)>(json)
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Chat info task error: {}", e),
        )
    })??;
    Ok((
        [
            (
                axum::http::header::CONTENT_TYPE,
                "application/json".to_string(),
            ),
            (
                axum::http::header::HeaderName::from_static("server-timing"),
                "chat_info;dur=1".to_string(),
            ),
        ],
        body,
    ))
}

pub fn query_chat_info(
    conn: &rusqlite::Connection,
    config_aliases: &std::collections::BTreeMap<String, String>,
    chat_id: &str,
) -> Result<ChatInfoResponse, (StatusCode, String)> {
    #[allow(clippy::type_complexity)]
    let (id, source_id, account_id, remote_id, name, is_group, created_at, db_alias): (
        String,
        String,
        String,
        String,
        Option<String>,
        bool,
        Option<String>,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT c.id, c.source_id, c.account_id, c.remote_id, c.name, c.is_group,
                    CAST(c.created_at AS TEXT), aa.alias
             FROM conversations c
             LEFT JOIN account_aliases aa ON aa.account_id = c.account_id
             WHERE c.id = ?1",
            [chat_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            },
        )
        .map_err(|_| (StatusCode::NOT_FOUND, "Conversation not found".into()))?;

    let account_alias = config_aliases
        .get(&account_id)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| db_alias.filter(|s| !s.trim().is_empty()));

    let (
        total_messages,
        sent_messages,
        received_messages,
        messages_with_media,
        first_message_at,
        last_message_at,
        active_days,
    ): (i64, i64, i64, i64, Option<i64>, Option<i64>, i64) = conn
        .query_row(
            "SELECT COUNT(*),
                    COALESCE(SUM(CASE WHEN is_from_me = 1 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN is_from_me = 0 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN has_attachments = 1 THEN 1 ELSE 0 END), 0),
                    MIN(timestamp), MAX(timestamp),
                    COUNT(DISTINCT strftime('%Y-%m-%d', timestamp, 'unixepoch'))
             FROM messages WHERE conversation_id = ?1",
            [&chat_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .unwrap_or((0, 0, 0, 0, None, None, 0));

    let total_attachments: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM attachments a JOIN messages m ON m.id = a.message_id WHERE m.conversation_id = ?1",
            [&chat_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let span_days = match (first_message_at, last_message_at) {
        (Some(f), Some(l)) if l >= f => ((l - f) / 86_400) + 1,
        _ => 0,
    };
    let avg_messages_per_active_day = if active_days > 0 {
        ((total_messages as f64 / active_days as f64) * 10.0).round() / 10.0
    } else {
        0.0
    };

    let busiest_day = conn
        .query_row(
            "SELECT strftime('%Y-%m-%d', timestamp, 'unixepoch') AS d, COUNT(*) AS cnt
             FROM messages WHERE conversation_id = ?1
             GROUP BY d ORDER BY cnt DESC LIMIT 1",
            [&chat_id],
            |r| {
                Ok(BusiestDay {
                    date: r.get(0)?,
                    count: r.get(1)?,
                })
            },
        )
        .ok();

    let participants: Vec<ChatInfoParticipant> = conn
        .prepare(
            "SELECT ct.id, ct.display_name, ct.remote_id, COUNT(m.id) AS cnt,
                    MIN(m.timestamp), MAX(m.timestamp)
             FROM messages m
             JOIN contacts ct ON ct.id = m.sender_id
             WHERE m.conversation_id = ?1
             GROUP BY ct.id ORDER BY cnt DESC LIMIT 50",
        )
        .and_then(|mut s| {
            let rows = s.query_map([&chat_id], |r| {
                let cnt: i64 = r.get(3)?;
                let pct = if total_messages > 0 {
                    ((cnt as f64 / total_messages as f64) * 1000.0).round() / 10.0
                } else {
                    0.0
                };
                Ok(ChatInfoParticipant {
                    id: r.get(0)?,
                    display_name: r.get(1)?,
                    remote_id: r.get(2)?,
                    message_count: cnt,
                    percentage: pct,
                    first_message_at: r.get(4)?,
                    last_message_at: r.get(5)?,
                })
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let media_types: Vec<MediaTypeStat> = conn
        .prepare(
            "SELECT COALESCE(NULLIF(a.media_type, ''), 'unknown') AS mt, COUNT(*) AS cnt
             FROM attachments a JOIN messages m ON m.id = a.message_id
             WHERE m.conversation_id = ?1 GROUP BY mt ORDER BY cnt DESC",
        )
        .and_then(|mut s| {
            let rows = s.query_map([&chat_id], |r| {
                Ok(MediaTypeStat {
                    media_type: r.get(0)?,
                    count: r.get(1)?,
                })
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let mut hour_counts = [0i64; 24];
    if let Ok(mut s) = conn.prepare(
        "SELECT CAST(strftime('%H', timestamp, 'unixepoch') AS INTEGER) AS h, COUNT(*)
         FROM messages WHERE conversation_id = ?1 GROUP BY h",
    ) && let Ok(rows) = s.query_map([&chat_id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
    }) {
        for (h, c) in rows.flatten() {
            if (0..24).contains(&h) {
                hour_counts[h as usize] = c;
            }
        }
    }
    let by_hour = (0..24)
        .map(|h| HourBucket {
            hour: h as i64,
            count: hour_counts[h],
        })
        .collect();

    let mut wd_counts = [0i64; 7];
    if let Ok(mut s) = conn.prepare(
        "SELECT CAST(strftime('%w', timestamp, 'unixepoch') AS INTEGER) AS w, COUNT(*)
         FROM messages WHERE conversation_id = ?1 GROUP BY w",
    ) && let Ok(rows) = s.query_map([&chat_id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
    }) {
        for (w, c) in rows.flatten() {
            if (0..7).contains(&w) {
                wd_counts[w as usize] = c;
            }
        }
    }
    let by_weekday = (0..7)
        .map(|w| WeekdayBucket {
            weekday: w as i64,
            count: wd_counts[w],
        })
        .collect();

    let mut monthly_activity: Vec<MonthlyActivityPoint> = conn
        .prepare(
            "SELECT strftime('%Y-%m', timestamp, 'unixepoch') AS month,
                    COALESCE(SUM(CASE WHEN is_from_me = 1 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN is_from_me = 0 THEN 1 ELSE 0 END), 0),
                    COUNT(*)
             FROM messages WHERE conversation_id = ?1
             GROUP BY month ORDER BY month DESC LIMIT 24",
        )
        .and_then(|mut s| {
            let rows = s.query_map([&chat_id], |r| {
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
    monthly_activity.reverse();

    Ok(ChatInfoResponse {
        id,
        source_id,
        account_id,
        account_alias,
        remote_id,
        name,
        is_group,
        created_at,
        first_message_at,
        last_message_at,
        active_days,
        span_days,
        total_messages,
        sent_messages,
        received_messages,
        messages_with_media,
        total_attachments,
        avg_messages_per_active_day,
        busiest_day,
        participants,
        media_types,
        by_hour,
        by_weekday,
        monthly_activity,
    })
}

#[cfg(test)]
#[path = "chat_info_tests.rs"]
mod tests;
