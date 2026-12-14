use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::attachment::CanonicalAttachment;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalParticipant {
    pub id: String,
    pub name: Option<String>,
    pub phone_number: Option<String>,
}

pub fn default_account() -> String {
    "default".to_string()
}

/// Normalize an upstream timestamp to unix seconds: some payloads send
/// milliseconds (or microseconds), which otherwise land in the year 58915.
pub fn timestamp_secs(raw: i64) -> i64 {
    if raw.abs() >= 100_000_000_000_000 {
        raw / 1_000_000
    } else if raw.abs() > 10_000_000_000 {
        raw / 1_000
    } else {
        raw
    }
}

/// Threshold above which a stored timestamp is really milliseconds.
pub const TIMESTAMP_MS_THRESHOLD: i64 = 10_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalMessage {
    pub id: String,
    pub source: String,
    #[serde(default = "default_account")]
    pub account: String,
    pub conversation_id: String,
    pub conversation_name: Option<String>,
    pub is_group: bool,
    pub sender: CanonicalParticipant,
    pub recipients: Vec<CanonicalParticipant>,
    pub timestamp: DateTime<Utc>,
    pub body: Option<String>,
    pub attachments: Vec<CanonicalAttachment>,
    pub reply_to_id: Option<String>,
    pub is_from_me: bool,
    pub raw_payload: serde_json::Value,
}

impl CanonicalMessage {
    /// Record which ingestion adapter produced this message. The value is
    /// indexed as `adapter` metadata (`meta.adapter:<name>` in search).
    pub fn tag_adapter(mut self, adapter: &str) -> Self {
        if let Some(obj) = self.raw_payload.as_object_mut() {
            obj.entry("adapter")
                .or_insert_with(|| serde_json::json!(adapter));
        }
        self
    }

    /// Mark a view-once message whose media is no longer available.
    pub fn with_view_once(mut self, view_once: bool) -> Self {
        if view_once && let Some(obj) = self.raw_payload.as_object_mut() {
            obj.insert("view_once".into(), serde_json::json!(true));
        }
        self
    }

    /// Record how the message was captured (`webhook`, `polling`, `backup`,
    /// `import`), indexed as `capture` metadata (`meta.capture:webhook`).
    pub fn set_capture(&mut self, capture: &str) {
        if let Some(obj) = self.raw_payload.as_object_mut() {
            obj.entry("capture")
                .or_insert_with(|| serde_json::json!(capture));
        }
    }

    pub fn compute_content_hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.source.as_bytes());
        hasher.update(b":");
        if self.account != "default" && !self.account.is_empty() {
            hasher.update(self.account.as_bytes());
            hasher.update(b":");
        }
        hasher.update(self.conversation_id.as_bytes());
        hasher.update(b":");
        hasher.update(self.id.as_bytes());
        hasher.update(b":");
        hasher.update(self.timestamp.timestamp().to_string().as_bytes());
        hasher.update(b":");
        if let Some(ref body) = self.body {
            hasher.update(body.as_bytes());
        }
        for att in &self.attachments {
            hasher.update(b":att:");
            hasher.update(att.sha256.as_bytes());
        }
        hex::encode(hasher.finalize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_canonical_message_hash_deterministic() {
        let msg1 = CanonicalMessage {
            id: "msg_123".into(),
            source: "whatsapp".into(),
            account: "default".into(),
            conversation_id: "conv_456".into(),
            conversation_name: Some("Chat".into()),
            is_group: false,
            sender: CanonicalParticipant {
                id: "sender_1".into(),
                name: Some("Alice".into()),
                phone_number: None,
            },
            recipients: vec![],
            timestamp: DateTime::from_timestamp(1700000000, 0).unwrap(),
            body: Some("Hello world".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };

        let msg2 = msg1.clone();
        assert_eq!(msg1.compute_content_hash(), msg2.compute_content_hash());

        let mut msg3 = msg1.clone();
        msg3.body = Some("Different body".into());
        assert_ne!(msg1.compute_content_hash(), msg3.compute_content_hash());

        let mut msg4 = msg1.clone();
        msg4.account = "acct_b".into();
        assert_ne!(msg1.compute_content_hash(), msg4.compute_content_hash());
    }

    #[test]
    fn test_timestamp_secs_normalizes_units() {
        assert_eq!(timestamp_secs(1_797_038_803), 1_797_038_803);
        assert_eq!(timestamp_secs(1_797_038_803_000), 1_797_038_803);
        assert_eq!(timestamp_secs(1_797_038_803_000_000), 1_797_038_803);
    }
}
