use anyhow::Result;
use std::sync::{Arc, Mutex};

use crate::config::{AppConfig, StorageType};
use crate::index::Database;
use crate::models::CanonicalMessage;
use crate::storage::MaildirStorage;
use crate::storage::sink::{MaildirSink, SqliteSink, StorageSink};

#[derive(Default)]
pub struct StorageReport {
    pub eml_path: Option<String>,
    pub db_indexed: bool,
}

#[derive(Default, Debug, Clone, Copy)]
pub struct BatchTiming {
    pub count: usize,
    pub maildir_ms: u128,
    pub sqlite_ms: u128,
}

pub struct StoragePipeline {
    sinks: Vec<Arc<dyn StorageSink>>,
}

impl StoragePipeline {
    pub fn new() -> Self {
        Self { sinks: Vec::new() }
    }

    pub fn add_sink(&mut self, sink: Arc<dyn StorageSink>) {
        self.sinks.push(sink);
    }

    pub fn from_config(
        config: &AppConfig,
        db: Arc<Mutex<Database>>,
        default_storage: Arc<MaildirStorage>,
    ) -> Self {
        let mut pipeline = Self::new();
        for entry in &config.storages {
            match entry.storage_type {
                StorageType::Maildir => {
                    let storage = if entry.path == default_storage.root_dir {
                        default_storage.clone()
                    } else {
                        Arc::new(MaildirStorage::new(&entry.path))
                    };
                    let sink = MaildirSink::new(&entry.name, entry.enabled, storage)
                        .with_parallelism(
                            config.ingestion.effective_io_workers(),
                            config.ingestion.parallel_threshold,
                        );
                    pipeline.add_sink(Arc::new(sink));
                }
                StorageType::Sqlite => {
                    pipeline.add_sink(Arc::new(SqliteSink::new(
                        &entry.name,
                        entry.enabled,
                        db.clone(),
                    )));
                }
            }
        }
        pipeline
    }

    pub fn write_all(&self, msg: &CanonicalMessage, content_hash: &str) -> Result<StorageReport> {
        let mut report = StorageReport::default();

        // 1. Run file sinks first (Maildir) to obtain file reference path
        for sink in &self.sinks {
            if sink.is_enabled()
                && (sink.name().contains("maildir") || sink.name().contains("mail"))
                && let Some(res) = sink.write_message_with_path(msg, content_hash, "")?
            {
                report.eml_path = Some(res);
            }
        }

        // 2. Run index sinks (SQLite) providing the relative file path
        let file_path = report.eml_path.as_deref().unwrap_or("");
        for sink in &self.sinks {
            if sink.is_enabled()
                && !sink.name().contains("maildir")
                && !sink.name().contains("mail")
                && let Some(_res) = sink.write_message_with_path(msg, content_hash, file_path)?
            {
                report.db_indexed = true;
            }
        }

        Ok(report)
    }

    pub fn write_batch(&self, items: &[(&CanonicalMessage, &str)]) -> Result<BatchTiming> {
        if items.is_empty() {
            return Ok(BatchTiming::default());
        }
        let mut eml_paths: Vec<String> = vec![String::new(); items.len()];

        // 1. Run file sinks (Maildir) in parallel batches
        let t_mail = std::time::Instant::now();
        let empty_items: Vec<(&CanonicalMessage, &str, &str)> =
            items.iter().map(|&(m, h)| (m, h, "")).collect();
        for sink in &self.sinks {
            if sink.is_enabled()
                && (sink.name().contains("maildir") || sink.name().contains("mail"))
            {
                let paths = sink.write_batch_with_paths(&empty_items)?;
                for (slot, res) in eml_paths.iter_mut().zip(paths) {
                    if let Some(p) = res {
                        *slot = p;
                    }
                }
            }
        }
        let maildir_ms = t_mail.elapsed().as_millis();

        // 2. Run index sinks (SQLite) in a single transaction per batch
        let t_sql = std::time::Instant::now();
        let indexed_items: Vec<(&CanonicalMessage, &str, &str)> = items
            .iter()
            .zip(eml_paths.iter())
            .map(|(&(m, h), p)| (m, h, p.as_str()))
            .collect();
        for sink in &self.sinks {
            if sink.is_enabled()
                && !sink.name().contains("maildir")
                && !sink.name().contains("mail")
            {
                sink.write_batch_with_paths(&indexed_items)?;
            }
        }
        let sqlite_ms = t_sql.elapsed().as_millis();

        Ok(BatchTiming {
            count: items.len(),
            maildir_ms,
            sqlite_ms,
        })
    }

    /// Compute the deterministic relative EML path for a message without performing any disk I/O.
    pub fn expected_eml_path(&self, msg: &CanonicalMessage, content_hash: &str) -> String {
        for sink in &self.sinks {
            if sink.is_enabled()
                && (sink.name().contains("maildir") || sink.name().contains("mail"))
                && let Some(p) = sink.expected_path(msg, content_hash)
            {
                return p;
            }
        }
        String::new()
    }

    pub fn has_enabled_file_sink(&self) -> bool {
        self.sinks
            .iter()
            .any(|s| s.is_enabled() && (s.name().contains("maildir") || s.name().contains("mail")))
    }

    /// Write a batch strictly to index sinks (SQLite) using precomputed EML paths.
    pub fn write_index_batch(&self, items: &[(&CanonicalMessage, &str, &str)]) -> Result<u128> {
        if items.is_empty() {
            return Ok(0);
        }
        let t_sql = std::time::Instant::now();
        for sink in &self.sinks {
            if sink.is_enabled()
                && !sink.name().contains("maildir")
                && !sink.name().contains("mail")
            {
                sink.write_batch_with_paths(items)?;
            }
        }
        Ok(t_sql.elapsed().as_millis())
    }

    /// Write a batch strictly to file sinks (Maildir), independent of SQLite indexing.
    pub fn write_file_batch(&self, items: &[(&CanonicalMessage, &str)]) -> Result<u128> {
        if items.is_empty() {
            return Ok(0);
        }
        let t_mail = std::time::Instant::now();
        let empty_items: Vec<(&CanonicalMessage, &str, &str)> =
            items.iter().map(|&(m, h)| (m, h, "")).collect();
        for sink in &self.sinks {
            if sink.is_enabled()
                && (sink.name().contains("maildir") || sink.name().contains("mail"))
            {
                sink.write_batch_with_paths(&empty_items)?;
            }
        }
        Ok(t_mail.elapsed().as_millis())
    }

    pub fn list_sinks(&self) -> Vec<(&str, bool)> {
        self.sinks
            .iter()
            .map(|s| (sink_name(s.as_ref()), s.is_enabled()))
            .collect()
    }
}

impl Default for StoragePipeline {
    fn default() -> Self {
        Self::new()
    }
}

fn sink_name(s: &dyn StorageSink) -> &str {
    s.name()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::StorageEntry;
    use crate::models::CanonicalParticipant;
    use chrono::Utc;

    #[test]
    fn test_storage_pipeline() {
        let temp_dir = std::env::temp_dir().join(format!("test_pipeline_{}", std::process::id()));
        let storage = Arc::new(MaildirStorage::new(&temp_dir));
        let db = Arc::new(Mutex::new(Database::in_memory().unwrap()));

        let mut cfg = AppConfig::default();
        cfg.storages = vec![
            StorageEntry::new_maildir("maildir", &temp_dir),
            StorageEntry::new_sqlite("sqlite", ":memory:"),
        ];
        let pipeline = StoragePipeline::from_config(&cfg, db, storage);

        assert_eq!(pipeline.list_sinks().len(), 2);

        let msg = CanonicalMessage {
            id: "pipe_1".into(),
            source: "whatsapp".into(),
            account: "default".into(),
            conversation_id: "c1".into(),
            conversation_name: None,
            is_group: false,
            sender: CanonicalParticipant {
                id: "u1".into(),
                name: None,
                phone_number: None,
            },
            recipients: vec![],
            timestamp: Utc::now(),
            body: Some("Pipeline test".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };

        let report = pipeline.write_all(&msg, "hash999").unwrap();
        assert!(report.eml_path.is_some());
        assert!(report.db_indexed);

        let _ = std::fs::remove_dir_all(temp_dir);
    }
}
