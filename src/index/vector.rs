use anyhow::Result;
use rusqlite::Connection;
use std::collections::HashMap;

use crate::index::embeddings::EmbeddingProvider;
use crate::index::fts::attach_message_attachments_batch;
use crate::index::search_models::SearchResult;

pub fn encode_f32_blob(vec: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vec.len() * 4);
    for &f in vec {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out
}

pub fn decode_f32_blob(blob: &[u8]) -> Vec<f32> {
    blob.as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Zero-allocation cosine similarity between a query vector and a little-endian f32 SQLite BLOB.
pub fn cosine_similarity_blob(query_vec: &[f32], blob: &[u8]) -> f32 {
    if query_vec.is_empty() || blob.len() != query_vec.len() * 4 {
        return 0.0;
    }
    let (chunks, _) = blob.as_chunks::<4>();
    query_vec
        .iter()
        .zip(chunks)
        .map(|(&q, c)| q * f32::from_le_bytes(*c))
        .sum()
}

pub fn upsert_embedding(
    conn: &Connection,
    message_id: &str,
    model: &str,
    vector: &[f32],
) -> Result<()> {
    let blob = encode_f32_blob(vector);
    conn.execute(
        "INSERT INTO message_embeddings (message_id, model, dimensions, vector, updated_at)
         VALUES (?1, ?2, ?3, ?4, unixepoch())
         ON CONFLICT(message_id) DO UPDATE SET
           model = excluded.model,
           dimensions = excluded.dimensions,
           vector = excluded.vector,
           updated_at = excluded.updated_at",
        rusqlite::params![message_id, model, vector.len() as i64, blob],
    )?;
    Ok(())
}

/// Fetch a batch of `(message_id, body)` pairs that do not yet have an embedding for `model`.
pub fn fetch_unembedded_messages(
    conn: &Connection,
    model: &str,
    batch_size: usize,
) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT m.id, COALESCE(m.body, '')
         FROM messages m
         LEFT JOIN message_embeddings e ON e.message_id = m.id AND e.model = ?1
         WHERE e.message_id IS NULL AND m.body IS NOT NULL AND length(trim(m.body)) > 0
         ORDER BY m.timestamp DESC
         LIMIT ?2",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(rusqlite::params![model, batch_size.max(1) as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .flatten()
        .collect();
    Ok(rows)
}

/// Insert precomputed embeddings in a single SQLite transaction.
pub fn insert_embeddings_batch(
    conn: &mut Connection,
    model: &str,
    rows: &[(String, String)],
    vectors: &[Vec<f32>],
) -> Result<usize> {
    if rows.is_empty() || vectors.is_empty() {
        return Ok(0);
    }
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for ((msg_id, _), vec) in rows.iter().zip(vectors.iter()) {
        let blob = encode_f32_blob(vec);
        tx.prepare_cached(
            "INSERT INTO message_embeddings (message_id, model, dimensions, vector, updated_at)
             VALUES (?1, ?2, ?3, ?4, unixepoch())
             ON CONFLICT(message_id) DO UPDATE SET
               model = excluded.model,
               dimensions = excluded.dimensions,
               vector = excluded.vector,
               updated_at = excluded.updated_at",
        )?
        .execute(rusqlite::params![msg_id, model, vec.len() as i64, blob])?;
    }
    tx.commit()?;
    Ok(rows.len())
}

/// Incrementally backfill embeddings for messages that do not yet have a vector for `provider.model_name()`.
pub fn backfill_embeddings_batch(
    conn: &mut Connection,
    provider: &dyn EmbeddingProvider,
    batch_size: usize,
) -> Result<usize> {
    let model = provider.model_name();
    let rows = fetch_unembedded_messages(conn, model, batch_size)?;
    if rows.is_empty() {
        return Ok(0);
    }
    let texts: Vec<&str> = rows.iter().map(|(_, b)| b.as_str()).collect();
    let vectors = provider.embed_batch(&texts)?;
    insert_embeddings_batch(conn, model, &rows, &vectors)
}

pub fn vector_search(
    conn: &Connection,
    query_vec: &[f32],
    model: &str,
    limit: usize,
) -> Result<Vec<SearchResult>> {
    vector_search_with_scan_limit(conn, query_vec, model, limit, 5000)
}

pub fn vector_search_with_scan_limit(
    conn: &Connection,
    query_vec: &[f32],
    model: &str,
    limit: usize,
    scan_limit: usize,
) -> Result<Vec<SearchResult>> {
    if limit == 0 || query_vec.is_empty() {
        return Ok(Vec::new());
    }

    // Pass 1: scan only (message_id, vector) without joining messages/conversations/contacts
    // or querying attachments, bounded by `scan_limit` to keep SMB I/O fast.
    let scan_sql = if scan_limit > 0 {
        format!(
            "SELECT message_id, vector FROM message_embeddings WHERE model = ?1 LIMIT {}",
            scan_limit.max(limit)
        )
    } else {
        "SELECT message_id, vector FROM message_embeddings WHERE model = ?1".to_string()
    };
    let mut scan_stmt = conn.prepare(&scan_sql)?;
    let mut scored_ids: Vec<(f32, String)> = Vec::new();
    let mut rows = scan_stmt.query([model])?;
    while let Some(row) = rows.next()? {
        let msg_id: String = row.get(0)?;
        let blob = row.get_ref(1)?.as_blob_or_null()?.unwrap_or(&[]);
        let score = cosine_similarity_blob(query_vec, blob);
        scored_ids.push((score, msg_id));
    }

    scored_ids.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored_ids.truncate(limit);
    if scored_ids.is_empty() {
        return Ok(Vec::new());
    }

    // Pass 2: hydrate full SearchResult + attachments ONLY for the top-K message IDs.
    let top_ids: Vec<&str> = scored_ids.iter().map(|(_, id)| id.as_str()).collect();
    let ids_json = serde_json::to_string(&top_ids)?;
    let mut hydrate_stmt = conn.prepare(
        "SELECT m.id, m.source_id, m.account_id, m.conversation_id, c.name, ct.display_name,
                m.timestamp, m.body, m.eml_path, m.has_attachments, m.is_from_me, m.sender_id
         FROM messages m
         JOIN conversations c ON c.id = m.conversation_id
         JOIN contacts ct ON ct.id = m.sender_id
         WHERE m.id IN (SELECT value FROM json_each(?1))",
    )?;
    let mut hydrated: HashMap<String, SearchResult> = HashMap::with_capacity(top_ids.len());
    let hydrated_rows = hydrate_stmt.query_map([&ids_json], |row| {
        Ok(SearchResult {
            id: row.get(0)?,
            source: row.get(1)?,
            account: row.get(2)?,
            conversation_id: row.get(3)?,
            conversation_name: row.get(4)?,
            sender_id: row.get(11)?,
            sender_name: row.get(5)?,
            timestamp: row.get(6)?,
            body: row.get(7)?,
            eml_path: row.get(8)?,
            has_attachments: row.get(9)?,
            is_from_me: row.get(10)?,
            snippet: None,
            attachments: Vec::new(),
            reactions: Vec::new(),
            reply_to: None,
            view_once: false,
            context: None,
        })
    })?;
    for res in hydrated_rows.flatten() {
        hydrated.insert(res.id.clone(), res);
    }

    let mut out = Vec::with_capacity(scored_ids.len());
    for (_, id) in scored_ids {
        if let Some(res) = hydrated.remove(&id) {
            out.push(res);
        }
    }
    attach_message_attachments_batch(conn, &mut out)?;
    Ok(out)
}

/// Merge FTS5 and Vector rankings using Reciprocal Rank Fusion (RRF).
pub fn merge_rrf(
    fts_results: Vec<SearchResult>,
    vec_results: Vec<SearchResult>,
    hybrid_weight: f32,
    limit: usize,
) -> Vec<SearchResult> {
    let w_vec = hybrid_weight.clamp(0.0, 1.0);
    let w_fts = 1.0 - w_vec;
    let k = 60.0f32;
    let mut scores: HashMap<String, (f32, SearchResult)> = HashMap::new();

    for (rank, res) in fts_results.into_iter().enumerate() {
        let s = w_fts / (k + rank as f32 + 1.0);
        scores.insert(res.id.clone(), (s, res));
    }
    for (rank, res) in vec_results.into_iter().enumerate() {
        let s = w_vec / (k + rank as f32 + 1.0);
        scores
            .entry(res.id.clone())
            .and_modify(|(existing, _)| *existing += s)
            .or_insert((s, res));
    }

    let mut merged: Vec<(f32, SearchResult)> = scores.into_values().collect();
    merged.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    merged.truncate(limit);
    merged.into_iter().map(|(_, r)| r).collect()
}

#[derive(Debug)]
pub enum SearchExecError {
    InvalidRequest(String),
    Internal(anyhow::Error),
}

/// Map user-facing search `mode` (`keyword` | `hybrid` | `semantic`) into `(use_fts5, use_vector)`.
pub fn resolve_search_mode(
    mode: Option<&str>,
    use_fts5: Option<bool>,
    use_vector: Option<bool>,
) -> (Option<bool>, Option<bool>) {
    match mode.map(|m| m.trim().to_ascii_lowercase()).as_deref() {
        Some("keyword") | Some("fts") | Some("fts5") => (Some(true), Some(false)),
        Some("hybrid") => (Some(true), Some(true)),
        Some("semantic") | Some("vector") => (Some(false), Some(true)),
        _ => (use_fts5, use_vector),
    }
}

/// Shared hybrid search execution & validation for both HTTP API and MCP tools.
pub fn execute_hybrid_search(
    conn: &Connection,
    cfg: &crate::config::SearchConfig,
    compiled: &crate::index::query_dsl::CompiledQuery,
    raw_query: &str,
    use_fts5: Option<bool>,
    use_vector: Option<bool>,
    merge_results: Option<bool>,
) -> std::result::Result<Vec<SearchResult>, SearchExecError> {
    let want_fts5 = use_fts5.unwrap_or(cfg.fts5_enabled);
    let want_vector = use_vector.unwrap_or(false);
    let should_merge = merge_results.unwrap_or(true);

    if want_fts5 && !cfg.fts5_enabled {
        return Err(SearchExecError::InvalidRequest(
            "FTS5 search is disabled in configuration (search.fts5_enabled = false)".into(),
        ));
    }
    if want_vector && !cfg.vector.enabled {
        return Err(SearchExecError::InvalidRequest(
            "Vector search is disabled in configuration (search.vector.enabled = false)".into(),
        ));
    }
    if !want_fts5 && !want_vector {
        return Err(SearchExecError::InvalidRequest(
            "At least one search backend (use_fts5 or use_vector) must be true".into(),
        ));
    }

    let fts_results = if want_fts5 {
        crate::index::fts::search_compiled_with_limit(conn, compiled, cfg.fts_candidate_limit)
            .map_err(SearchExecError::Internal)?
    } else {
        Vec::new()
    };

    let vec_results = if want_vector && !raw_query.trim().is_empty() {
        let provider = crate::index::embeddings::create_embedding_provider(&cfg.vector)
            .map_err(SearchExecError::Internal)?
            .ok_or_else(|| {
                SearchExecError::InvalidRequest("Vector provider not configured".into())
            })?;
        let qv = provider
            .embed_batch(&[raw_query])
            .map_err(SearchExecError::Internal)?
            .into_iter()
            .next()
            .unwrap_or_default();
        let top_k = compiled.limit.min(cfg.vector_top_k.max(1));
        vector_search_with_scan_limit(
            conn,
            &qv,
            provider.model_name(),
            top_k,
            cfg.vector_scan_limit,
        )
        .map_err(SearchExecError::Internal)?
    } else {
        Vec::new()
    };

    if want_fts5 && want_vector && should_merge {
        Ok(merge_rrf(
            fts_results,
            vec_results,
            cfg.vector.hybrid_weight,
            compiled.limit,
        ))
    } else if !want_fts5 {
        Ok(vec_results)
    } else {
        Ok(fts_results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::embeddings::LocalRustEmbeddingProvider;
    use crate::index::{Database, index_message};
    use crate::models::{CanonicalMessage, CanonicalParticipant};
    use chrono::Utc;

    #[test]
    fn test_vector_backfill_search_and_rrf() {
        let mut db = Database::in_memory().unwrap();
        let msg = CanonicalMessage {
            id: "v_1".into(),
            source: "whatsapp".into(),
            account: "default".into(),
            conversation_id: "c_1".into(),
            conversation_name: Some("Docs".into()),
            is_group: false,
            sender: CanonicalParticipant {
                id: "u1".into(),
                name: Some("Alice".into()),
                phone_number: None,
            },
            recipients: vec![],
            timestamp: Utc::now(),
            body: Some("Contrato de aluguel assinado".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };
        index_message(db.conn_mut(), &msg, "hash_v1", "").unwrap();

        let provider = LocalRustEmbeddingProvider::new("local-minilm-384", 64);
        let n = backfill_embeddings_batch(db.conn_mut(), &provider, 10).unwrap();
        assert_eq!(n, 1);

        let qv = provider
            .embed_batch(&["contrato aluguel"])
            .unwrap()
            .pop()
            .unwrap();
        let res = vector_search(db.conn(), &qv, "local-minilm-384", 5).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, "whatsapp:v_1");
    }
}
