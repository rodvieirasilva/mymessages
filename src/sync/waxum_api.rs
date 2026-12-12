//! Thin waxum REST client (WhatsApp API gateway).

use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::config::{CredentialsStore, WaxumAdapterConfig};

pub struct WaxumApi {
    base_url: String,
    token: Option<String>,
    agent: ureq::Agent,
}

impl WaxumApi {
    pub fn from_config(cfg: &WaxumAdapterConfig) -> Self {
        let creds = CredentialsStore::load(None);
        let token = creds.get(&cfg.api_key_env).filter(|t| !t.trim().is_empty());
        Self {
            base_url: cfg.api_url.trim_end_matches('/').to_string(),
            token,
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(60))
                .build(),
        }
    }

    #[cfg(test)]
    pub fn new(base_url: &str, token: Option<&str>) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            token: token.map(str::to_string),
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(5))
                .build(),
        }
    }

    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let url = format!("{}/api/v1{}", self.base_url, path);
        let mut req = match method {
            "POST" => self.agent.post(&url),
            "DELETE" => self.agent.delete(&url),
            _ => self.agent.get(&url),
        };
        req = req.set("Accept", "application/json");
        if let Some(token) = &self.token {
            req = req.set("Authorization", &format!("Bearer {}", token));
        }
        let resp = match body {
            Some(b) => req.send_json(b),
            None => req.call(),
        }
        .with_context(|| format!("waxum {} {} failed", method, url))?;
        if resp.status() == 204 {
            return Ok(Value::Null);
        }
        resp.into_json::<Value>()
            .with_context(|| format!("waxum {} {} returned invalid JSON", method, url))
    }

    pub fn list_sessions(&self) -> Result<Vec<Value>> {
        let v = self.request("GET", "/sessions", None)?;
        Ok(v.get("sessions")
            .and_then(|s| s.as_array())
            .cloned()
            .unwrap_or_default())
    }

    /// One page of a session's stored history, newest first.
    pub fn list_messages(
        &self,
        session: &str,
        after: Option<i64>,
        limit: usize,
    ) -> Result<(Vec<Value>, Option<i64>)> {
        let mut path = format!(
            "/sessions/{}/messages?limit={}",
            urlencode(session),
            limit.clamp(1, 200)
        );
        if let Some(cursor) = after {
            path.push_str(&format!("&after={}", cursor));
        }
        let v = self.request("GET", &path, None)?;
        let messages = v
            .get("messages")
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default();
        let next = v.get("next_cursor").and_then(|n| n.as_i64());
        Ok((messages, next))
    }

    /// Download the decrypted bytes of a media pointer (`MessageHit.media`).
    pub fn download_media(&self, session: &str, media: &Value) -> Result<Vec<u8>> {
        use base64::Engine;
        let mut req_body = media.clone();
        if let Some(obj) = req_body.as_object_mut() {
            obj.remove("mimetype");
            obj.remove("filename");
        }
        let v = self.request(
            "POST",
            &format!("/sessions/{}/media/download", urlencode(session)),
            Some(req_body),
        )?;
        let data = v
            .get("data")
            .and_then(|d| d.as_str())
            .context("waxum media download returned no data")?;
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .context("waxum media download returned invalid base64")
    }

    pub fn list_webhooks(&self, session: &str) -> Result<Vec<Value>> {
        let v = self.request(
            "GET",
            &format!("/sessions/{}/webhooks", urlencode(session)),
            None,
        )?;
        Ok(v.get("webhooks")
            .and_then(|w| w.as_array())
            .cloned()
            .unwrap_or_default())
    }

    /// LID <-> phone mapping for a JID (`{lid, phone_number, learning_source}`).
    pub fn get_contact_lid(&self, session: &str, jid: &str) -> Result<Value> {
        self.request(
            "GET",
            &format!(
                "/sessions/{}/contacts/{}/lid",
                urlencode(session),
                urlencode(jid)
            ),
            None,
        )
    }

    /// Chat metadata from waxum's chat store (name/subject, unread, archive...).
    pub fn get_store_chat(&self, session: &str, chat_jid: &str) -> Result<Value> {
        self.request(
            "GET",
            &format!(
                "/sessions/{}/store/chats/{}",
                urlencode(session),
                urlencode(chat_jid)
            ),
            None,
        )
    }

    pub fn register_webhook(
        &self,
        session: &str,
        url: &str,
        secret: Option<&str>,
    ) -> Result<Value> {
        let mut body = json!({ "url": url, "events": ["all"] });
        if let Some(secret) = secret {
            body["secret"] = json!(secret);
        }
        self.request(
            "POST",
            &format!("/sessions/{}/webhooks", urlencode(session)),
            Some(body),
        )
    }
}

fn urlencode(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            other => format!("%{:02X}", other as u32 & 0xFF),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_http_error_is_propagated() {
        use crate::sync::test_http::TestHttpServer;
        let server = TestHttpServer::spawn(|_method, _path, _body| (404, "{}".to_string()));
        let api = WaxumApi::new(&server.base_url, Some("t"));
        assert!(api.list_sessions().is_err());
        assert!(api.list_messages("s", None, 10).is_err());
        assert!(api.download_media("s", &serde_json::json!({})).is_err());
        assert!(api.get_store_chat("s", "1@g.us").is_err());
    }

    #[test]
    fn test_urlencode_and_token() {
        assert_eq!(urlencode("bob"), "bob");
        assert_eq!(urlencode("a b/c"), "a%20b%2Fc");
        let api = WaxumApi::new("http://127.0.0.1:1", Some("t"));
        assert!(api.has_token());
    }
}
