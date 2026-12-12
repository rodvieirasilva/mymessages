use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::index::vector::decode_f32_blob;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EmbeddingPoint {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub source: String,
    pub conversation_id: String,
    pub conversation_name: Option<String>,
    pub sender_name: Option<String>,
    pub body_preview: String,
    pub timestamp: i64,
}

/// Project stored `message_embeddings` into 2D `(x, y)` coordinates using
/// pure-Rust Principal Component Analysis (power iteration on the covariance matrix).
pub fn project_embeddings_pca(
    conn: &Connection,
    model: &str,
    source: Option<&str>,
    limit: usize,
) -> Result<Vec<EmbeddingPoint>> {
    project_embeddings_pca_for_accounts(conn, model, source, None, limit)
}

pub fn project_embeddings_pca_for_accounts(
    conn: &Connection,
    model: &str,
    source: Option<&str>,
    account_ids: Option<&[String]>,
    limit: usize,
) -> Result<Vec<EmbeddingPoint>> {
    let lim = limit.clamp(1, 2000) as i64;
    let acct_json = crate::index::account_ids_json(account_ids);
    let sql = "SELECT m.id, m.source_id, m.conversation_id, c.name, ct.display_name, m.body, m.timestamp, e.vector
         FROM message_embeddings e
         JOIN messages m ON m.id = e.message_id
         JOIN conversations c ON c.id = m.conversation_id
         JOIN contacts ct ON ct.id = m.sender_id
         WHERE e.model = ?1
           AND (?2 IS NULL OR m.source_id = ?2)
           AND (?3 IS NULL OR m.account_id IN (SELECT value FROM json_each(?3)))
         ORDER BY m.timestamp DESC
         LIMIT ?4";

    let mut stmt = conn.prepare(sql)?;
    let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<(EmbeddingPoint, Vec<f32>)> {
        let body: Option<String> = row.get(5)?;
        let preview: String = body.unwrap_or_default().chars().take(120).collect();
        let blob: Vec<u8> = row.get(7)?;
        let vec = decode_f32_blob(&blob);
        Ok((
            EmbeddingPoint {
                id: row.get(0)?,
                x: 0.0,
                y: 0.0,
                source: row.get(1)?,
                conversation_id: row.get(2)?,
                conversation_name: row.get(3)?,
                sender_name: row.get(4)?,
                body_preview: preview,
                timestamp: row.get(6)?,
            },
            vec,
        ))
    };

    let raw: Vec<(EmbeddingPoint, Vec<f32>)> = stmt
        .query_map(
            rusqlite::params![model, source, acct_json.as_deref(), lim],
            map_row,
        )?
        .flatten()
        .collect();

    if raw.is_empty() {
        return Ok(Vec::new());
    }

    let dims = raw[0].1.len();
    if dims == 0 {
        return Ok(raw.into_iter().map(|(p, _)| p).collect());
    }

    let n = raw.len() as f32;
    let mut mean = vec![0.0f32; dims];
    for (_, v) in &raw {
        for (i, &val) in v.iter().take(dims).enumerate() {
            mean[i] += val;
        }
    }
    for m in &mut mean {
        *m /= n;
    }

    let centered: Vec<Vec<f32>> = raw
        .iter()
        .map(|(_, v)| {
            (0..dims)
                .map(|i| v.get(i).copied().unwrap_or(0.0) - mean[i])
                .collect()
        })
        .collect();

    let pc1 = power_iteration(&centered, dims, None);
    let pc2 = power_iteration(&centered, dims, Some(&pc1));

    let points = raw
        .into_iter()
        .zip(centered.iter())
        .map(|((mut pt, _), c)| {
            pt.x = dot(c, &pc1);
            pt.y = dot(c, &pc2);
            pt
        })
        .collect();

    Ok(points)
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

fn power_iteration(centered: &[Vec<f32>], dims: usize, orthogonal_to: Option<&[f32]>) -> Vec<f32> {
    let mut v: Vec<f32> = (0..dims).map(|i| ((i % 7) as f32 + 1.0) * 0.1).collect();
    normalize(&mut v);

    for _ in 0..16 {
        let mut next = vec![0.0f32; dims];
        for row in centered {
            let proj = dot(row, &v);
            for (i, &r) in row.iter().enumerate() {
                next[i] += proj * r;
            }
        }
        if let Some(orth) = orthogonal_to {
            let overlap = dot(&next, orth);
            for (i, &o) in orth.iter().enumerate() {
                next[i] -= overlap * o;
            }
        }
        if normalize(&mut next) == 0.0 {
            break;
        }
        v = next;
    }
    v
}

fn normalize(v: &mut [f32]) -> f32 {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
    norm
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::embeddings::LocalRustEmbeddingProvider;
    use crate::index::vector::backfill_embeddings_batch;
    use crate::index::{Database, index_message};
    use crate::models::{CanonicalMessage, CanonicalParticipant};
    use chrono::Utc;

    #[test]
    fn test_project_embeddings_pca_2d() {
        let mut db = Database::in_memory().unwrap();
        for (id, body) in [
            ("p1", "contrato aluguel"),
            ("p2", "contrato casa"),
            ("p3", "receita bolo"),
        ] {
            let msg = CanonicalMessage {
                id: id.into(),
                source: "whatsapp".into(),
                account: "default".into(),
                conversation_id: "c1".into(),
                conversation_name: Some("Chat".into()),
                is_group: false,
                sender: CanonicalParticipant {
                    id: "u1".into(),
                    name: Some("Alice".into()),
                    phone_number: None,
                },
                recipients: vec![],
                timestamp: Utc::now(),
                body: Some(body.into()),
                attachments: vec![],
                reply_to_id: None,
                is_from_me: false,
                raw_payload: serde_json::json!({}),
            };
            let h = msg.compute_content_hash();
            index_message(db.conn_mut(), &msg, &h, "").unwrap();
        }
        let prov = LocalRustEmbeddingProvider::new("local-minilm-384", 64);
        backfill_embeddings_batch(db.conn_mut(), &prov, 10).unwrap();

        let pts =
            project_embeddings_pca(db.conn(), "local-minilm-384", Some("whatsapp"), 10).unwrap();
        assert_eq!(pts.len(), 3);
        assert!(pts.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }
}
