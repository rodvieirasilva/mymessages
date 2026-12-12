//! Minimal MCP Streamable HTTP client for telegram-mcp.

use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::config::{CredentialsStore, TelegramAdapterConfig};

pub struct TelegramMcp {
    url: String,
    token: Option<String>,
    session_id: Mutex<Option<String>>,
    agent: ureq::Agent,
    next_id: Mutex<u64>,
}

impl TelegramMcp {
    pub fn from_config(cfg: &TelegramAdapterConfig) -> Self {
        let creds = CredentialsStore::load(None);
        Self {
            url: cfg.mcp_url.clone(),
            token: creds.get(&cfg.token_env).filter(|t| !t.trim().is_empty()),
            session_id: Mutex::new(None),
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(60))
                .build(),
            next_id: Mutex::new(1),
        }
    }

    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    #[cfg(test)]
    pub fn for_test(url: &str, token: Option<&str>) -> Self {
        Self {
            url: url.to_string(),
            token: token.map(str::to_string),
            session_id: Mutex::new(None),
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(5))
                .build(),
            next_id: Mutex::new(1),
        }
    }

    fn id(&self) -> u64 {
        let mut guard = self.next_id.lock().unwrap_or_else(|e| e.into_inner());
        let id = *guard;
        *guard += 1;
        id
    }

    fn post(&self, body: &Value) -> Result<Option<String>> {
        let mut req = self
            .agent
            .post(&self.url)
            .set("Content-Type", "application/json")
            .set("Accept", "application/json, text/event-stream");
        if let Some(token) = &self.token {
            req = req.set("Authorization", &format!("Bearer {}", token));
        }
        if let Some(sid) = self
            .session_id
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            req = req.set("Mcp-Session-Id", &sid);
        }
        let resp = req
            .send_json(body.clone())
            .context("telegram-mcp HTTP request failed")?;
        if let Some(sid) = resp.header("mcp-session-id").map(str::to_string) {
            *self.session_id.lock().unwrap_or_else(|e| e.into_inner()) = Some(sid);
        }
        let text = resp
            .into_string()
            .context("telegram-mcp response was not text")?;
        Ok(if text.trim().is_empty() {
            None
        } else {
            Some(text)
        })
    }

    fn rpc(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.id();
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let Some(text) = self.post(&body)? else {
            bail!("telegram-mcp returned an empty response for {}", method)
        };
        let mut last_error = None;
        for line in text.lines() {
            let line = line.trim();
            let json_part = line.strip_prefix("data:").map(str::trim).unwrap_or(line);
            let Ok(frame) = serde_json::from_str::<Value>(json_part) else {
                continue;
            };
            if frame.get("id") != Some(&json!(id)) {
                continue;
            }
            if let Some(err) = frame.get("error") {
                last_error = Some(err.to_string());
                continue;
            }
            if let Some(result) = frame.get("result") {
                return Ok(result.clone());
            }
        }
        bail!(
            "telegram-mcp returned no result for {}{}",
            method,
            last_error
                .map(|e| format!(" (error: {})", e))
                .unwrap_or_default()
        )
    }

    pub fn initialize(&self) -> Result<()> {
        self.rpc(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "mymessages", "version": env!("CARGO_PKG_VERSION") }
            }),
        )?;
        let _ = self.post(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        Ok(())
    }

    /// Call one MCP tool and return its text result (often JSON).
    pub fn call_tool(&self, name: &str, arguments: Value) -> Result<String> {
        let result = self.rpc(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )?;
        if result.get("isError").and_then(|e| e.as_bool()) == Some(true) {
            bail!("telegram-mcp tool {} failed: {}", name, result);
        }
        if let Some(text) = result
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .and_then(|c| c.get("text"))
            .and_then(|t| t.as_str())
        {
            return Ok(text.to_string());
        }
        if let Some(s) = result
            .get("structuredContent")
            .and_then(|s| s.get("result"))
            .and_then(|r| r.as_str())
        {
            return Ok(s.to_string());
        }
        Ok(result.to_string())
    }

    /// Subscribe our webhook to telegram-mcp's message events (requires a public HTTPS URL).
    pub fn subscribe_events(&self, url: &str, secret: &str, chat_ids: &[String]) -> Result<Value> {
        let mut arguments = json!({});
        if !chat_ids.is_empty() {
            arguments["chat_ids"] = json!(chat_ids);
        }
        self.rpc(
            "events/subscribe",
            json!({
                "name": "message",
                "arguments": arguments,
                "delivery": { "mode": "webhook", "url": url, "secret": secret }
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rpc_error_frame_is_propagated() {
        use crate::sync::test_http::TestHttpServer;
        let server = TestHttpServer::spawn(|method, _path, body| {
            if method != "POST" {
                return (404, String::new());
            }
            let req: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            let id = req.get("id").cloned().unwrap_or(Value::Null);
            if req.get("method").and_then(|m| m.as_str()) == Some("initialize") {
                (
                    200,
                    format!(
                        "event: message\ndata: {}\n\n",
                        json!({"jsonrpc":"2.0","id":id,"result":{}})
                    ),
                )
            } else if req.get("method").and_then(|m| m.as_str()) == Some("tools/call") {
                (
                    200,
                    format!(
                        "event: message\ndata: {}\n\n",
                        json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602,"message":"bad tool"}})
                    ),
                )
            } else {
                (200, String::new())
            }
        });
        let mcp = TelegramMcp::for_test(&format!("{}/mcp", server.base_url), Some("t"));
        mcp.initialize().unwrap();
        let err = mcp.call_tool("nope", json!({})).unwrap_err().to_string();
        assert!(err.contains("bad tool"), "{err}");
    }

    #[test]
    fn test_from_config_defaults() {
        let cfg = TelegramAdapterConfig::default();
        let mcp = TelegramMcp::from_config(&cfg);
        assert_eq!(mcp.url, cfg.mcp_url);
    }
}
