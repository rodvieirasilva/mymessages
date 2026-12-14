use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;

use super::SourceAdapter;
use crate::models::{CanonicalAttachment, CanonicalMessage, CanonicalParticipant, MediaType};

/// Waxum WhatsApp API gateway adapter.
///
/// Waxum delivers webhooks shaped as
/// `{"session_id", "event": "message", "timestamp", "offline", "data": {...}}`
/// where `data` is the same blob as the message-history rows
/// (`message_id`, `chat`, `sender`, `text`, `caption`, `media`, ...).
pub struct WaxumAdapter {
    ignored_chats: Vec<String>,
}

impl WaxumAdapter {
    pub fn new() -> Self {
        Self {
            ignored_chats: Vec::new(),
        }
    }

    pub fn with_ignored_chats(mut self, ignored: Vec<String>) -> Self {
        self.ignored_chats = ignored;
        self
    }

    pub fn is_ignored(&self, chat: &str) -> bool {
        self.ignored_chats.iter().any(|c| c == chat)
    }

    fn jid_phone(jid: &str) -> Option<String> {
        let user = jid.split('@').next().unwrap_or(jid);
        let user = user.split(':').next().unwrap_or(user);
        let digits: String = user.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            None
        } else {
            Some(digits)
        }
    }

    fn media_from_pointer(media: &Value) -> Option<CanonicalAttachment> {
        let mimetype = media
            .get("mimetype")
            .and_then(|m| m.as_str())
            .unwrap_or("application/octet-stream");
        let filename = media.get("filename").and_then(|f| f.as_str());
        let mut att = CanonicalAttachment::new(
            filename.map(str::to_string),
            mimetype.to_string(),
            Vec::new(),
        );
        att.media_type = match media.get("media_type").and_then(|m| m.as_str()) {
            Some("image") => MediaType::Image,
            Some("audio") | Some("ptt") => MediaType::Audio,
            Some("video") => MediaType::Video,
            Some("document") => MediaType::Document,
            Some("sticker") => MediaType::Sticker,
            _ => MediaType::from_mimetype(mimetype),
        };
        if let Some(size) = media.get("file_length").and_then(|s| s.as_u64()) {
            att.file_size = size;
        }
        if let Some(seconds) = media.get("seconds").and_then(|s| s.as_u64()) {
            att = att.with_duration(seconds as u32);
        }
        // Keep the download pointer for the history poller (never re-serialized to the vault).
        att.external_path = None;
        Some(att)
    }

    /// Parse a waxum message blob (webhook `data` or a history `MessageHit`).
    pub fn parse_message(
        &self,
        session_id: &str,
        data: &Value,
        raw_payload: Value,
    ) -> Result<Option<CanonicalMessage>> {
        // Reactions arrive as `message` events with message_type "reaction";
        // the reaction itself is stored as metadata on its target message.
        let kind = data
            .get("message_type")
            .or_else(|| data.get("type"))
            .and_then(|k| k.as_str())
            .unwrap_or("");
        if kind == "reaction" {
            return Ok(None);
        }

        let id = data
            .get("message_id")
            .or_else(|| data.get("id"))
            .and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            });
        let Some(id) = id else { return Ok(None) };

        let chat = data
            .get("chat")
            .or_else(|| data.get("chat_jid"))
            .and_then(|c| c.as_str())
            .unwrap_or("unknown")
            .to_string();
        if self.is_ignored(&chat) {
            return Ok(None);
        }

        let is_group = chat.ends_with("@g.us");
        let is_from_me = data
            .get("is_from_me")
            .and_then(|f| f.as_bool())
            .unwrap_or_else(|| data.get("direction").and_then(|d| d.as_str()) == Some("out"));

        let sender_jid = data
            .get("from")
            .or_else(|| data.get("sender_jid"))
            .and_then(|s| s.as_str())
            .unwrap_or(&chat)
            .to_string();
        let push_name = data
            .get("push_name")
            .and_then(|p| p.as_str())
            .map(str::to_string);
        let sender_phone = data
            .get("from_phone")
            .and_then(|p| p.as_str())
            .map(str::to_string)
            .or_else(|| Self::jid_phone(&sender_jid));

        let timestamp = data
            .get("timestamp")
            .and_then(|t| t.as_i64())
            .and_then(|raw| {
                DateTime::from_timestamp(crate::models::message::timestamp_secs(raw), 0)
            })
            .or_else(|| {
                data.get("msg_timestamp")
                    .and_then(|t| t.as_str())
                    .and_then(|s| {
                        chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok()
                    })
                    .map(|naive| DateTime::from_naive_utc_and_offset(naive, Utc))
            })
            .unwrap_or_else(Utc::now);

        let body = data
            .get("text")
            .and_then(|t| t.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| data.get("caption").and_then(|c| c.as_str()))
            .or_else(|| data.get("body").and_then(|b| b.as_str()))
            .map(str::to_string);

        let mut attachments = Vec::new();
        if let Some(media) = data.get("media").filter(|m| !m.is_null())
            && let Some(att) = Self::media_from_pointer(media)
        {
            attachments.push(att);
        }

        let conversation_name = if is_group {
            // Never invent a group name: the conversation upsert keeps the
            // existing (UBack/msgstore) subject when this is None.
            data.get("chat_name")
                .or_else(|| data.get("conversation_name"))
                .and_then(|c| c.as_str())
                .map(str::to_string)
        } else {
            push_name.clone()
        };

        Ok(Some(
            CanonicalMessage {
                id,
                source: self.source_id().to_string(),
                account: session_id.to_string(),
                conversation_id: chat,
                conversation_name,
                is_group,
                sender: CanonicalParticipant {
                    id: sender_jid,
                    name: push_name,
                    phone_number: sender_phone,
                },
                recipients: Vec::new(),
                timestamp,
                body,
                attachments,
                reply_to_id: data
                    .get("quoted_message_id")
                    .and_then(|q| q.as_str())
                    .map(str::to_string),
                is_from_me,
                raw_payload,
            }
            .tag_adapter("waxum"),
        ))
    }
}

impl Default for WaxumAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl SourceAdapter for WaxumAdapter {
    fn source_id(&self) -> &'static str {
        "whatsapp"
    }

    fn parse_webhook(&self, payload: &Value) -> Result<Option<CanonicalMessage>> {
        let event = payload.get("event").and_then(|e| e.as_str()).unwrap_or("");
        if !matches!(event, "message" | "scheduled_sent" | "") {
            return Ok(None);
        }
        let session = payload
            .get("session_id")
            .and_then(|s| s.as_str())
            .unwrap_or("default");
        let data = payload.get("data").unwrap_or(payload);
        self.parse_message(session, data, payload.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_waxum_parse_webhook_text() {
        let adapter = WaxumAdapter::new();
        let payload = json!({
            "session_id": "bob",
            "event": "message",
            "timestamp": 1797021913,
            "offline": false,
            "data": {
                "message_id": "AC4BA02B8B3E3F22D7B95FF42B3C3403",
                "chat": "5511777770000-1394025030@g.us",
                "from": "12167759814908@lid",
                "from_phone": "5511988887777",
                "push_name": "Gabriela Vieira",
                "is_from_me": false,
                "text": "Claro, o segundo me representa",
                "is_group": true,
                "timestamp": 1797021906
            }
        });
        let msg = adapter.parse_webhook(&payload).unwrap().unwrap();
        assert_eq!(msg.id, "AC4BA02B8B3E3F22D7B95FF42B3C3403");
        assert_eq!(msg.source, "whatsapp");
        assert_eq!(msg.account, "bob");
        assert!(msg.is_group);
        assert_eq!(msg.sender.name.as_deref(), Some("Gabriela Vieira"));
        assert_eq!(msg.sender.phone_number.as_deref(), Some("5511988887777"));
        assert_eq!(msg.body.as_deref(), Some("Claro, o segundo me representa"));
        assert_eq!(msg.raw_payload["adapter"], "waxum");
        // Millisecond payload timestamps are normalized to seconds.
        assert_eq!(msg.timestamp.timestamp(), 1797021906);
    }

    #[test]
    fn test_waxum_parse_media_and_ignore_events() {
        let adapter = WaxumAdapter::new().with_ignored_chats(vec!["status@broadcast".into()]);
        let status = json!({
            "session_id": "bob",
            "event": "message",
            "data": { "message_id": "s1", "chat": "status@broadcast", "text": "status" }
        });
        assert!(adapter.parse_webhook(&status).unwrap().is_none());

        let media = json!({
            "session_id": "bob",
            "event": "message",
            "data": {
                "message_id": "m1",
                "chat": "5511999999999@s.whatsapp.net",
                "sender_jid": "5511999999999@s.whatsapp.net",
                "msg_type": "image",
                "caption": "photo",
                "msg_timestamp": "2026-12-11 20:45:12",
                "media": {
                    "direct_path": "/v/x.enc",
                    "media_key": "k",
                    "file_sha256": "a",
                    "file_enc_sha256": "b",
                    "file_length": 42,
                    "media_type": "image",
                    "mimetype": "image/jpeg"
                }
            }
        });
        let msg = adapter.parse_webhook(&media).unwrap().unwrap();
        assert_eq!(msg.attachments.len(), 1);
        assert_eq!(msg.attachments[0].media_type, MediaType::Image);
        assert_eq!(msg.attachments[0].file_size, 42);
        assert_eq!(msg.body.as_deref(), Some("photo"));
        assert_eq!(msg.timestamp.to_rfc3339(), "2026-12-11T20:45:12+00:00");

        let receipt = json!({"session_id": "bob", "event": "receipt", "data": {}});
        assert!(adapter.parse_webhook(&receipt).unwrap().is_none());

        // Groups never get a synthesized "Group <number>" name that would clobber the
        // real subject stored by the UBack import.
        let group = json!({
            "session_id": "bob",
            "event": "message",
            "data": {"message_id": "g1", "chat": "123-456@g.us", "text": "hi group"}
        });
        let msg = adapter.parse_webhook(&group).unwrap().unwrap();
        assert!(msg.is_group);
        assert_eq!(msg.conversation_name, None);
    }
}
