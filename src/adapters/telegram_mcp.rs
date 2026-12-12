use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;

use super::SourceAdapter;
use crate::models::{CanonicalAttachment, CanonicalMessage, CanonicalParticipant};

/// Telegram MCP adapter.
///
/// Telegram content arrives either pushed to `/v1/webhook/telegram`
/// (`{"account", "chat_id", "message_id", "timestamp", "text", "sender_id",
/// "sender_name", "media_label", ...}`) or pulled by the history poller from
/// `get_messages_after` JSON records. Both shapes share the same field names,
/// so one parser covers them.
pub struct TelegramAdapter;

impl TelegramAdapter {
    pub fn new() -> Self {
        Self
    }

    fn chat_kind(chat_id: &str) -> (bool, Option<String>) {
        // Telegram ids: negative = group/supergroup/channel; -100... = supergroup/channel.
        match chat_id.parse::<i64>() {
            Ok(id) if id < 0 => (true, None),
            _ => (false, None),
        }
    }

    /// Parse one Telegram record into a canonical message.
    pub fn parse_record(
        &self,
        record: &Value,
        raw_payload: Value,
    ) -> Result<Option<CanonicalMessage>> {
        let chat_id = record.get("chat_id").and_then(|c| {
            c.as_str()
                .map(str::to_string)
                .or_else(|| c.as_i64().map(|n| n.to_string()))
        });
        let Some(chat_id) = chat_id else {
            return Ok(None);
        };
        let message_id = record
            .get("message_id")
            .or_else(|| record.get("id"))
            .and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            });
        let Some(message_id) = message_id else {
            return Ok(None);
        };

        let (is_group, _) = Self::chat_kind(&chat_id);
        let timestamp = record
            .get("timestamp")
            .or_else(|| record.get("date"))
            .and_then(|t| {
                t.as_i64()
                    .and_then(|raw| {
                        DateTime::from_timestamp(crate::models::message::timestamp_secs(raw), 0)
                    })
                    .or_else(|| {
                        t.as_str().and_then(|s| {
                            DateTime::parse_from_rfc3339(s)
                                .ok()
                                .map(|dt| dt.with_timezone(&Utc))
                        })
                    })
            })
            .unwrap_or_else(Utc::now);

        let sender_id = record
            .get("sender_id")
            .or_else(|| record.get("sender"))
            .and_then(|s| {
                s.as_str()
                    .map(str::to_string)
                    .or_else(|| s.as_i64().map(|n| n.to_string()))
            })
            .unwrap_or_else(|| chat_id.clone());
        let sender_name = record
            .get("sender_name")
            .and_then(|s| s.as_str())
            .map(str::to_string);
        let out = record.get("out").and_then(|o| o.as_bool()).unwrap_or(false);

        let body = record
            .get("text")
            .and_then(|t| t.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut attachments = Vec::new();
        if let Some(label) = record.get("media").and_then(|m| m.as_str()) {
            let mimetype = record
                .get("media_mimetype")
                .and_then(|m| m.as_str())
                .unwrap_or_else(|| guess_mimetype(label));
            attachments.push(CanonicalAttachment::new(
                record
                    .get("file_name")
                    .and_then(|f| f.as_str())
                    .map(str::to_string),
                mimetype.to_string(),
                Vec::new(),
            ));
        }

        Ok(Some(
            CanonicalMessage {
                // Same id/chat conventions as the UBack Telegram import so live pulls
                // and historical imports merge into one conversation.
                id: format!("tg_{}_{}", chat_id, message_id),
                source: self.source_id().to_string(),
                account: record
                    .get("account")
                    .and_then(|a| a.as_str())
                    .unwrap_or("default")
                    .to_string(),
                conversation_id: format!("tg_{}", chat_id),
                conversation_name: record
                    .get("chat_name")
                    .or_else(|| record.get("chat_title"))
                    .and_then(|c| c.as_str())
                    .map(str::to_string)
                    .or_else(|| if is_group { None } else { sender_name.clone() }),
                is_group,
                sender: CanonicalParticipant {
                    id: sender_id,
                    name: sender_name,
                    phone_number: None,
                },
                recipients: Vec::new(),
                timestamp,
                body,
                attachments,
                reply_to_id: record.get("reply_to").and_then(|r| {
                    r.as_i64()
                        .map(|n| n.to_string())
                        .or_else(|| r.as_str().map(str::to_string))
                }),
                is_from_me: out,
                raw_payload,
            }
            .tag_adapter("telegram_mcp"),
        ))
    }
}

fn guess_mimetype(label: &str) -> &'static str {
    let lower = label.to_ascii_lowercase();
    if lower.contains("photo") || lower.contains("image") {
        "image/jpeg"
    } else if lower.contains("video") {
        "video/mp4"
    } else if lower.contains("voice") || lower.contains("audio") {
        "audio/ogg"
    } else if lower.contains("sticker") {
        "image/webp"
    } else if lower.contains("gif") {
        "video/mp4"
    } else {
        "application/octet-stream"
    }
}

impl Default for TelegramAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl SourceAdapter for TelegramAdapter {
    fn source_id(&self) -> &'static str {
        "telegram"
    }

    fn parse_webhook(&self, payload: &Value) -> Result<Option<CanonicalMessage>> {
        let event = payload
            .get("name")
            .or_else(|| payload.get("event"))
            .and_then(|e| e.as_str())
            .unwrap_or("message");
        if event != "message" {
            return Ok(None);
        }
        let data = payload.get("data").unwrap_or(payload);
        // Webhook event payloads only carry ids; the poller fetches the full message,
        // so a pushed id-only event still becomes a searchable stub.
        self.parse_record(data, payload.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_telegram_parse_webhook_and_pull_record() {
        let adapter = TelegramAdapter::new();
        let webhook = json!({
            "name": "message",
            "eventId": "evt_abc",
            "timestamp": "2026-12-11T20:45:12Z",
            "data": {
                "account": "sfvs",
                "chat_id": "8612105618",
                "message_id": "42",
                "timestamp": "2026-12-11T20:45:12Z",
                "text": "hello from telegram",
                "sender_id": "8612105618",
                "sender_name": "sfvs"
            }
        });
        let msg = adapter.parse_webhook(&webhook).unwrap().unwrap();
        assert_eq!(msg.id, "tg_8612105618_42");
        assert_eq!(msg.source, "telegram");
        assert_eq!(msg.conversation_id, "tg_8612105618");
        assert!(!msg.is_group);
        assert_eq!(msg.body.as_deref(), Some("hello from telegram"));
        assert_eq!(msg.raw_payload["adapter"], "telegram_mcp");

        let pulled = json!({
            "chat_id": -1001234567890i64,
            "message_id": 77,
            "date": 1797021906,
            "sender_id": 555,
            "sender_name": "Bob",
            "text": "group msg",
            "media": "photo",
            "out": true
        });
        let m2 = adapter
            .parse_record(&pulled, pulled.clone())
            .unwrap()
            .unwrap();
        assert!(m2.is_group);
        assert!(m2.is_from_me);
        assert_eq!(m2.attachments.len(), 1);
        assert_eq!(m2.attachments[0].mimetype, "image/jpeg");
    }
}
