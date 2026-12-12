use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::sync::Arc;

use crate::config::VectorSearchConfig;

/// Extensible trait for text embedding providers (local Rust models, Ollama, OpenAI, etc.).
pub trait EmbeddingProvider: Send + Sync {
    fn provider_name(&self) -> &str;
    fn model_name(&self) -> &str;
    fn dimensions(&self) -> usize;
    fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>>;
}

/// Native pure-Rust local embedding provider using normalized character n-gram & token
/// signed-hash projections. Works 100% offline with zero external dependencies.
pub struct LocalRustEmbeddingProvider {
    model: String,
    dims: usize,
}

impl LocalRustEmbeddingProvider {
    pub fn new(model: impl Into<String>, dims: usize) -> Self {
        Self {
            model: model.into(),
            dims: dims.max(32),
        }
    }

    fn embed_one(&self, text: &str) -> Vec<f32> {
        let mut vec = vec![0.0f32; self.dims];
        let lower = text.to_lowercase();
        for token in lower.split_whitespace() {
            Self::accumulate_feature(&mut vec, token.as_bytes(), 1.0);
            let chars: Vec<char> = token.chars().collect();
            for win in chars.windows(3) {
                let trigram: String = win.iter().collect();
                Self::accumulate_feature(&mut vec, trigram.as_bytes(), 0.5);
            }
        }
        l2_normalize(&mut vec);
        vec
    }

    fn accumulate_feature(vec: &mut [f32], bytes: &[u8], weight: f32) {
        let mut h = Sha256::new();
        h.update(bytes);
        let digest = h.finalize();
        let idx =
            u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]) as usize % vec.len();
        let sign = if digest[4] & 1 == 0 { 1.0 } else { -1.0 };
        vec[idx] += sign * weight;
    }
}

impl EmbeddingProvider for LocalRustEmbeddingProvider {
    fn provider_name(&self) -> &str {
        "local"
    }
    fn model_name(&self) -> &str {
        &self.model
    }
    fn dimensions(&self) -> usize {
        self.dims
    }

    fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        Ok(texts.iter().map(|t| self.embed_one(t)).collect())
    }
}

/// Ollama HTTP embedding provider (`POST /api/embed`).
pub struct OllamaEmbeddingProvider {
    endpoint: String,
    model: String,
    dims: usize,
}

impl OllamaEmbeddingProvider {
    pub fn new(endpoint: impl Into<String>, model: impl Into<String>, dims: usize) -> Self {
        Self {
            endpoint: endpoint.into().trim_end_matches('/').to_string(),
            model: model.into(),
            dims: dims.max(1),
        }
    }
}

impl EmbeddingProvider for OllamaEmbeddingProvider {
    fn provider_name(&self) -> &str {
        "ollama"
    }
    fn model_name(&self) -> &str {
        &self.model
    }
    fn dimensions(&self) -> usize {
        self.dims
    }

    fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{}/api/embed", self.endpoint);
        let resp: serde_json::Value = ureq::post(&url)
            .send_json(serde_json::json!({
                "model": self.model,
                "input": texts,
            }))
            .with_context(|| format!("Ollama embed request failed at {}", url))?
            .into_json()
            .context("Failed to parse Ollama embed JSON response")?;

        let arr = resp["embeddings"]
            .as_array()
            .context("Ollama response missing 'embeddings' array")?;
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let mut v: Vec<f32> = item
                .as_array()
                .context("Invalid embedding vector in Ollama response")?
                .iter()
                .filter_map(|x| x.as_f64().map(|f| f as f32))
                .collect();
            l2_normalize(&mut v);
            out.push(v);
        }
        Ok(out)
    }
}

/// OpenAI-compatible HTTP embedding provider (`POST /v1/embeddings`).
pub struct OpenAiEmbeddingProvider {
    endpoint: String,
    model: String,
    dims: usize,
    api_key_env: Option<String>,
}

impl OpenAiEmbeddingProvider {
    pub fn new(
        endpoint: impl Into<String>,
        model: impl Into<String>,
        dims: usize,
        api_key_env: Option<String>,
    ) -> Self {
        Self {
            endpoint: endpoint.into().trim_end_matches('/').to_string(),
            model: model.into(),
            dims: dims.max(1),
            api_key_env,
        }
    }
}

impl EmbeddingProvider for OpenAiEmbeddingProvider {
    fn provider_name(&self) -> &str {
        "openai"
    }
    fn model_name(&self) -> &str {
        &self.model
    }
    fn dimensions(&self) -> usize {
        self.dims
    }

    fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{}/v1/embeddings", self.endpoint);
        let mut req = ureq::post(&url);
        if let Some(ref env_name) = self.api_key_env
            && let Ok(key) = std::env::var(env_name)
            && !key.trim().is_empty()
        {
            req = req.set("Authorization", &format!("Bearer {}", key.trim()));
        }
        let resp: serde_json::Value = req
            .send_json(serde_json::json!({
                "model": self.model,
                "input": texts,
            }))
            .with_context(|| format!("OpenAI-compatible embed request failed at {}", url))?
            .into_json()
            .context("Failed to parse OpenAI-compatible embed JSON response")?;

        let data = resp["data"]
            .as_array()
            .context("OpenAI-compatible response missing 'data' array")?;
        let mut out = Vec::with_capacity(data.len());
        for item in data {
            let mut v: Vec<f32> = item["embedding"]
                .as_array()
                .context("Invalid embedding vector in OpenAI-compatible response")?
                .iter()
                .filter_map(|x| x.as_f64().map(|f| f as f32))
                .collect();
            l2_normalize(&mut v);
            out.push(v);
        }
        Ok(out)
    }
}

pub fn create_embedding_provider(
    cfg: &VectorSearchConfig,
) -> Result<Option<Arc<dyn EmbeddingProvider>>> {
    if !cfg.enabled {
        return Ok(None);
    }
    let provider: Arc<dyn EmbeddingProvider> =
        match cfg.provider.trim().to_ascii_lowercase().as_str() {
            "local" | "" => Arc::new(LocalRustEmbeddingProvider::new(&cfg.model, cfg.dimensions)),
            "ollama" => Arc::new(OllamaEmbeddingProvider::new(
                &cfg.endpoint,
                &cfg.model,
                cfg.dimensions,
            )),
            "openai" => Arc::new(OpenAiEmbeddingProvider::new(
                &cfg.endpoint,
                &cfg.model,
                cfg.dimensions,
                cfg.api_key_env.clone(),
            )),
            other => anyhow::bail!(
                "Unsupported embedding provider '{}'. Use 'local', 'ollama', or 'openai'.",
                other
            ),
        };
    Ok(Some(provider))
}

pub fn l2_normalize(v: &mut [f32]) {
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_local_rust_embedding_provider_similarity() {
        let p = LocalRustEmbeddingProvider::new("local-minilm-384", 128);
        let vecs = p
            .embed_batch(&[
                "contrato de aluguel",
                "contrato aluguel apartamento",
                "receita de bolo",
            ])
            .unwrap();
        assert_eq!(vecs.len(), 3);
        assert_eq!(vecs[0].len(), 128);
        let sim_close: f32 = vecs[0].iter().zip(&vecs[1]).map(|(a, b)| a * b).sum();
        let sim_far: f32 = vecs[0].iter().zip(&vecs[2]).map(|(a, b)| a * b).sum();
        assert!(sim_close > sim_far);
    }

    #[test]
    fn test_http_embedding_providers_ollama_and_openai() {
        use crate::sync::test_http::TestHttpServer;
        let server = TestHttpServer::spawn(|_method, path, body| {
            let req: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
            match path {
                "/api/embed" => {
                    assert_eq!(req["model"], "nomic");
                    (
                        200,
                        serde_json::json!({"embeddings": [[3.0, 4.0], [0.0, 2.0]]}).to_string(),
                    )
                }
                "/v1/embeddings" => (
                    200,
                    serde_json::json!({"data": [{"embedding": [1.0, 1.0]}]}).to_string(),
                ),
                _ => (404, "{}".to_string()),
            }
        });

        let ollama = OllamaEmbeddingProvider::new(&server.base_url, "nomic", 2);
        let vectors = ollama.embed_batch(&["a", "b"]).unwrap();
        assert_eq!(vectors.len(), 2);
        assert!((vectors[0][0] - 0.6).abs() < 1e-5 && (vectors[0][1] - 0.8).abs() < 1e-5);
        assert!(ollama.embed_batch(&[]).unwrap().is_empty());

        let openai = OpenAiEmbeddingProvider::new(&server.base_url, "text-embedding", 2, None);
        let v = openai.embed_batch(&["x"]).unwrap();
        assert_eq!(v.len(), 1);
        assert!((v[0][0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
        assert!(openai.embed_batch(&[]).unwrap().is_empty());

        let unreachable = OllamaEmbeddingProvider::new(format!("{}/nope", server.base_url), "m", 2);
        assert!(unreachable.embed_batch(&["x"]).is_err());
    }

    #[test]
    fn test_create_embedding_provider_factory() {
        let mut cfg = VectorSearchConfig::default();
        assert!(create_embedding_provider(&cfg).unwrap().is_none());
        cfg.enabled = true;
        assert_eq!(
            create_embedding_provider(&cfg)
                .unwrap()
                .unwrap()
                .provider_name(),
            "local"
        );
        cfg.provider = "ollama".into();
        assert_eq!(
            create_embedding_provider(&cfg)
                .unwrap()
                .unwrap()
                .provider_name(),
            "ollama"
        );
        cfg.provider = "openai".into();
        assert_eq!(
            create_embedding_provider(&cfg)
                .unwrap()
                .unwrap()
                .provider_name(),
            "openai"
        );
        cfg.provider = "unknown".into();
        assert!(create_embedding_provider(&cfg).is_err());
    }
}
