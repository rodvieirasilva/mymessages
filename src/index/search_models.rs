use crate::config::SearchConfig;
use crate::index::query_dsl::{CompiledQuery, parse_csv_list};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct SearchQuery {
    #[serde(default)]
    pub query: String,
    pub source: Option<String>,
    /// Comma-separated list of source IDs (e.g. `whatsapp,folder`).
    pub sources: Option<String>,
    pub account: Option<String>,
    /// Comma-separated list of account or group IDs.
    pub accounts: Option<String>,
    pub chat_id: Option<String>,
    /// Comma-separated list of conversation IDs or remote JIDs.
    pub chat_ids: Option<String>,
    pub sender_id: Option<String>,
    /// Comma-separated list of sender contact IDs.
    pub sender_ids: Option<String>,
    pub has_media: Option<bool>,
    pub media_type: Option<String>,
    /// Comma-separated list of media types (e.g. `image,document`).
    pub media_types: Option<String>,
    pub is_from_me: Option<bool>,
    /// Messages at or after this date (`YYYY-MM-DD`, RFC 3339, or unix seconds).
    pub from_date: Option<String>,
    /// Messages up to this date; a plain `YYYY-MM-DD` includes the whole day.
    pub to_date: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    /// Search mode: `keyword` (default), `hybrid`, or `semantic`.
    pub mode: Option<String>,
    pub use_fts5: Option<bool>,
    pub use_vector: Option<bool>,
    pub merge_results: Option<bool>,
    /// Per-request RAG override for max FTS5 candidates before timestamp sort.
    pub fts_candidate_limit: Option<usize>,
    /// Per-request RAG override for vector top-K results.
    pub vector_top_k: Option<usize>,
    /// Per-request RAG override for Pass 1 embedding scan cap (`0` = unlimited).
    pub vector_scan_limit: Option<usize>,
    /// Per-request RAG override for RRF vector weight (`0.0`–`1.0`).
    pub hybrid_weight: Option<f32>,
    /// Per-request override for max rows sampled when computing search facets.
    pub facets_sample_limit: Option<usize>,
    /// Optional ±N surrounding messages from the same chat attached inline per result (max 10).
    pub context_messages: Option<usize>,
}

/// Apply optional per-request RAG overrides on top of the server's `[search]` config defaults.
pub fn effective_search_config(
    base: &SearchConfig,
    fts_candidate_limit: Option<usize>,
    vector_top_k: Option<usize>,
    vector_scan_limit: Option<usize>,
    hybrid_weight: Option<f32>,
) -> SearchConfig {
    let mut cfg = base.clone();
    if let Some(v) = fts_candidate_limit {
        cfg.fts_candidate_limit = v.min(10_000);
    }
    if let Some(v) = vector_top_k {
        cfg.vector_top_k = v.clamp(1, 500);
    }
    if let Some(v) = vector_scan_limit {
        cfg.vector_scan_limit = v;
    }
    if let Some(w) = hybrid_weight {
        cfg.vector.hybrid_weight = w.clamp(0.0, 1.0);
    }
    cfg
}

impl SearchQuery {
    pub fn to_compiled(&self) -> CompiledQuery {
        let mut compiled = CompiledQuery {
            source: self.source.clone(),
            sources: parse_csv_list(self.sources.as_deref()),
            account: self.account.clone(),
            account_ids: parse_csv_list(self.accounts.as_deref()),
            chat_id: self.chat_id.clone(),
            chat_ids: parse_csv_list(self.chat_ids.as_deref()),
            sender_id: self.sender_id.clone(),
            sender_ids: parse_csv_list(self.sender_ids.as_deref()),
            has_media: self.has_media,
            media_type: self.media_type.clone(),
            media_types: parse_csv_list(self.media_types.as_deref()),
            is_from_me: self.is_from_me,
            from_timestamp: self
                .from_date
                .as_deref()
                .and_then(crate::index::lucene::parse_flexible_date),
            to_timestamp: self
                .to_date
                .as_deref()
                .and_then(crate::index::lucene::parse_end_date),
            limit: self.limit.unwrap_or(50).clamp(1, 100),
            offset: self.offset.unwrap_or(0),
            ..Default::default()
        };
        crate::index::lucene::parse_lucene_string(&self.query, &mut compiled);
        compiled
    }
}

/// One reaction on a message (emoji plus who reacted).
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ReactionInfo {
    pub reaction: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AttachmentInfo {
    pub id: String,
    pub filename: Option<String>,
    pub mimetype: String,
    pub file_size: i64,
    pub media_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<i64>,
}

/// Quoted message a reply points at (WhatsApp-style preview).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReplyPreview {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SearchResult {
    pub id: String,
    pub source: String,
    pub account: String,
    pub conversation_id: String,
    pub conversation_name: Option<String>,
    #[serde(default)]
    pub sender_id: Option<String>,
    pub sender_name: Option<String>,
    pub timestamp: i64,
    pub body: Option<String>,
    pub eml_path: String,
    pub has_attachments: bool,
    pub is_from_me: bool,
    pub snippet: Option<String>,
    pub attachments: Vec<AttachmentInfo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<ReactionInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<ReplyPreview>,
    /// The message was a view-once message whose media is no longer available.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view_once: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(no_recursion)]
    pub context: Option<Vec<SearchResult>>,
}
