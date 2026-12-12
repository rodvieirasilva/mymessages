use anyhow::Result;
use std::sync::{Arc, Mutex};

use crate::index::{Database, index_message, index_messages_batch};
use crate::models::CanonicalMessage;
use crate::storage::{MaildirStorage, build_eml};

pub trait StorageSink: Send + Sync {
    fn name(&self) -> &str;
    fn is_enabled(&self) -> bool;
    fn write_message_with_path(
        &self,
        msg: &CanonicalMessage,
        content_hash: &str,
        path: &str,
    ) -> Result<Option<String>>;

    fn expected_path(&self, _msg: &CanonicalMessage, _content_hash: &str) -> Option<String> {
        None
    }

    fn write_batch_with_paths(
        &self,
        items: &[(&CanonicalMessage, &str, &str)],
    ) -> Result<Vec<Option<String>>> {
        let mut out = Vec::with_capacity(items.len());
        for &(msg, hash, path) in items {
            out.push(self.write_message_with_path(msg, hash, path)?);
        }
        Ok(out)
    }
}

pub struct MaildirSink {
    name: String,
    enabled: bool,
    storage: Arc<MaildirStorage>,
    io_workers: usize,
    parallel_threshold: usize,
}

impl MaildirSink {
    pub fn new(name: &str, enabled: bool, storage: Arc<MaildirStorage>) -> Self {
        let default_workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        Self {
            name: name.to_string(),
            enabled,
            storage,
            io_workers: default_workers,
            parallel_threshold: 4,
        }
    }

    pub fn with_parallelism(mut self, io_workers: usize, parallel_threshold: usize) -> Self {
        self.io_workers = io_workers.max(1);
        self.parallel_threshold = parallel_threshold.max(1);
        self
    }
}

impl StorageSink for MaildirSink {
    fn name(&self) -> &str {
        &self.name
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn expected_path(&self, msg: &CanonicalMessage, content_hash: &str) -> Option<String> {
        if !self.enabled {
            return None;
        }
        Some(
            self.storage
                .expected_eml_rel_path(
                    &msg.source,
                    &msg.account,
                    &msg.conversation_id,
                    &msg.id,
                    msg.timestamp.timestamp(),
                    content_hash,
                )
                .to_string_lossy()
                .to_string(),
        )
    }

    fn write_message_with_path(
        &self,
        msg: &CanonicalMessage,
        content_hash: &str,
        _path: &str,
    ) -> Result<Option<String>> {
        if !self.enabled {
            return Ok(None);
        }
        let eml_content = build_eml(msg, content_hash);
        let rel_path = self.storage.write_message_for_account(
            &msg.source,
            &msg.account,
            &msg.conversation_id,
            &msg.id,
            msg.timestamp.timestamp(),
            content_hash,
            &eml_content,
        )?;
        Ok(Some(rel_path.to_string_lossy().to_string()))
    }

    fn write_batch_with_paths(
        &self,
        items: &[(&CanonicalMessage, &str, &str)],
    ) -> Result<Vec<Option<String>>> {
        if !self.enabled {
            return Ok(vec![None; items.len()]);
        }
        if items.len() <= self.parallel_threshold || self.io_workers <= 1 {
            let mut out = Vec::with_capacity(items.len());
            for &(msg, hash, path) in items {
                out.push(self.write_message_with_path(msg, hash, path)?);
            }
            return Ok(out);
        }
        // Pre-warm unique chat directories once before fanning out I/O
        for &(msg, _, _) in items {
            self.storage
                .init_chat_folders(&msg.source, &msg.account, &msg.conversation_id)?;
        }
        let workers = self.io_workers.min(items.len());
        let chunk_size = items.len().div_ceil(workers);
        let mut results: Vec<Result<Vec<Option<String>>>> = Vec::with_capacity(workers);
        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(workers);
            for chunk in items.chunks(chunk_size) {
                let storage = &self.storage;
                handles.push(s.spawn(move || {
                    let mut local = Vec::with_capacity(chunk.len());
                    for &(msg, hash, _) in chunk {
                        let eml_content = build_eml(msg, hash);
                        let rel_path = storage.write_message_for_account(
                            &msg.source,
                            &msg.account,
                            &msg.conversation_id,
                            &msg.id,
                            msg.timestamp.timestamp(),
                            hash,
                            &eml_content,
                        )?;
                        local.push(Some(rel_path.to_string_lossy().to_string()));
                    }
                    Ok::<Vec<Option<String>>, anyhow::Error>(local)
                }));
            }
            for h in handles {
                results.push(
                    h.join()
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("Maildir worker panicked"))),
                );
            }
        });
        let mut out = Vec::with_capacity(items.len());
        for res in results {
            out.extend(res?);
        }
        Ok(out)
    }
}

pub struct SqliteSink {
    name: String,
    enabled: bool,
    db: Arc<Mutex<Database>>,
}

impl SqliteSink {
    pub fn new(name: &str, enabled: bool, db: Arc<Mutex<Database>>) -> Self {
        Self {
            name: name.to_string(),
            enabled,
            db,
        }
    }
}

impl StorageSink for SqliteSink {
    fn name(&self) -> &str {
        &self.name
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn write_message_with_path(
        &self,
        msg: &CanonicalMessage,
        content_hash: &str,
        path: &str,
    ) -> Result<Option<String>> {
        if !self.enabled {
            return Ok(None);
        }
        let mut db = self
            .db
            .lock()
            .map_err(|e| anyhow::anyhow!("DB lock error: {}", e))?;
        index_message(db.conn_mut(), msg, content_hash, path)?;
        Ok(Some(msg.id.clone()))
    }

    fn write_batch_with_paths(
        &self,
        items: &[(&CanonicalMessage, &str, &str)],
    ) -> Result<Vec<Option<String>>> {
        if !self.enabled {
            return Ok(vec![None; items.len()]);
        }
        let mut db = self
            .db
            .lock()
            .map_err(|e| anyhow::anyhow!("DB lock error: {}", e))?;
        index_messages_batch(db.conn_mut(), items)?;
        Ok(items.iter().map(|(m, _, _)| Some(m.id.clone())).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::CanonicalParticipant;
    use chrono::Utc;

    #[test]
    fn test_maildir_and_sqlite_sinks() {
        let temp_dir = std::env::temp_dir().join(format!("test_sinks_{}", std::process::id()));
        let storage = Arc::new(MaildirStorage::new(&temp_dir));
        let maildir_sink = MaildirSink::new("my_maildir", true, storage);

        let db = Arc::new(Mutex::new(Database::in_memory().unwrap()));
        let sqlite_sink = SqliteSink::new("my_sqlite", true, db);

        let msg = CanonicalMessage {
            id: "sink_msg_1".into(),
            source: "whatsapp".into(),
            account: "default".into(),
            conversation_id: "chat_1".into(),
            conversation_name: None,
            is_group: false,
            sender: CanonicalParticipant {
                id: "u1".into(),
                name: None,
                phone_number: None,
            },
            recipients: vec![],
            timestamp: Utc::now(),
            body: Some("Testing sink".into()),
            attachments: vec![],
            reply_to_id: None,
            is_from_me: false,
            raw_payload: serde_json::json!({}),
        };

        assert_eq!(maildir_sink.name(), "my_maildir");
        assert!(maildir_sink.is_enabled());

        let res_mail = maildir_sink
            .write_message_with_path(&msg, "hash123", "")
            .unwrap();
        assert!(res_mail.is_some());

        let eml_path = res_mail.unwrap();
        let res_sql = sqlite_sink
            .write_message_with_path(&msg, "hash123", &eml_path)
            .unwrap();
        assert_eq!(res_sql, Some("sink_msg_1".into()));

        let _ = std::fs::remove_dir_all(temp_dir);
    }
}
