use anyhow::Result;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::cli::adapter_cmd::execute_adapter_command;
use crate::cli::{Commands, StorageCommands};
use crate::config::AppConfig;
use crate::index::fts::attach_context_windows;
use crate::index::search_models::effective_search_config;
use crate::index::vector::{execute_hybrid_search, resolve_search_mode};
use crate::index::{
    Database, SearchQuery, list_accounts, reindex_from_folder, reindex_from_maildir,
};
use crate::mcp::run_mcp_server;
use crate::storage::{MaildirStorage, StoragePipeline};

/// `true` for a real file or a SQLite URI (`file:...`, `sqlite://...`), which
/// `Database::open` understands but `Path::exists` does not.
fn db_path_exists(path: &std::path::Path) -> bool {
    let raw = path.to_string_lossy();
    path.exists() || raw.starts_with("file:") || raw.starts_with("sqlite://")
}

pub async fn execute_command(command: Commands) -> Result<()> {
    match command {
        Commands::Serve {
            config,
            port,
            host,
            data_dir,
            readonly,
        } => {
            crate::cli::serve::run_serve_command(config, port, host, data_dir, readonly).await?;
        }

        Commands::Search {
            query,
            config,
            source,
            sources,
            account,
            accounts,
            chat,
            chat_ids,
            sender_ids,
            has_media,
            media_type,
            media_types,
            from_date,
            to_date,
            mode,
            fts_candidate_limit,
            vector_top_k,
            vector_scan_limit,
            hybrid_weight,
            context_messages,
            json,
            limit,
            offset,
        } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| PathBuf::from("./data/messages.sqlite3"));
            if !db_path_exists(&db_path) {
                println!("No database found at {:?}", db_path);
                return Ok(());
            }

            let db = Database::open(&db_path)?;
            let mut compiled = SearchQuery {
                query: query.clone(),
                source,
                sources,
                account,
                accounts,
                chat_id: chat,
                chat_ids,
                sender_ids,
                has_media,
                media_type,
                media_types,
                limit: Some(limit),
                offset: Some(offset),
                ..Default::default()
            }
            .to_compiled();

            if let Some(fd) = from_date {
                compiled.from_timestamp = crate::index::lucene::parse_flexible_date(&fd);
            }
            if let Some(td) = to_date {
                compiled.to_timestamp = crate::index::lucene::parse_flexible_date(&td);
            }
            crate::index::apply_account_scope_to_query(
                db.conn(),
                &cfg.accounts.groups,
                &mut compiled,
            )?;

            let search_cfg = effective_search_config(
                &cfg.search,
                fts_candidate_limit,
                vector_top_k,
                vector_scan_limit,
                hybrid_weight,
            );
            let (eff_fts, eff_vec) = resolve_search_mode(mode.as_deref(), None, None);
            let mut results = execute_hybrid_search(
                db.conn(),
                &search_cfg,
                &compiled,
                &query,
                eff_fts,
                eff_vec,
                None,
            )
            .map_err(|e| anyhow::anyhow!("{:?}", e))?;

            if let Some(ctx) = context_messages.filter(|&n| n > 0) {
                attach_context_windows(db.conn(), &mut results, ctx)?;
            }

            if json {
                println!("{}", serde_json::to_string_pretty(&results)?);
                return Ok(());
            }

            println!("Found {} results:", results.len());
            for r in results {
                let ts = chrono::DateTime::from_timestamp(r.timestamp, 0)
                    .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
                    .unwrap_or_default();
                let sender = r.sender_name.as_deref().unwrap_or("Unknown");
                let chat_name = r.conversation_name.as_deref().unwrap_or("Chat");
                println!(
                    "[{}][{}] {} in {}: {}",
                    ts,
                    r.account,
                    sender,
                    chat_name,
                    r.body.as_deref().unwrap_or("")
                );
                if let Some(snip) = r.snippet {
                    println!("   Match: {}", snip);
                }
                for att in &r.attachments {
                    println!(
                        "   [Attachment: {} ({})]",
                        att.filename.as_deref().unwrap_or("file"),
                        att.media_type
                    );
                }
            }
        }

        Commands::Reindex { config, from, to } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let base_data_dir = PathBuf::from("./data");
            fs::create_dir_all(&base_data_dir)?;

            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| base_data_dir.join("messages.sqlite3"));
            let mail_path = cfg
                .get_storage_path("maildir")
                .unwrap_or_else(|| base_data_dir.join("mail"));

            let mut db = Database::open(&db_path)?;
            println!("Starting reindex from '{}' to '{}'...", from, to);

            let report = if from == "maildir" {
                reindex_from_maildir(db.conn_mut(), &mail_path)?
            } else {
                let path = PathBuf::from(&from);
                let db_arc = Arc::new(Mutex::new(db));
                let storage_arc = Arc::new(MaildirStorage::new(&mail_path));
                let pipeline = StoragePipeline::from_config(&cfg, db_arc, storage_arc);
                reindex_from_folder(&pipeline, &path)?
            };

            println!("=== Reindex Complete ===");
            println!("Total found:          {}", report.total_found);
            println!("Newly indexed:        {}", report.newly_indexed);
            println!("Duplicates skipped:   {}", report.duplicates_skipped);
        }

        Commands::Adapter { command } => {
            execute_adapter_command(command)?;
        }

        Commands::Storage { command } => match command {
            StorageCommands::List { config } => {
                let cfg = AppConfig::load_or_default(config.as_deref());
                println!("=== Configured Storage Sinks ===");
                for (idx, entry) in cfg.storages.iter().enumerate() {
                    println!(
                        "{}. Name: '{}' (Type: {:?})",
                        idx + 1,
                        entry.name,
                        entry.storage_type
                    );
                    println!("   - Enabled: {}", entry.enabled);
                    println!("   - Path:    {:?}", entry.path);
                }
            }
        },

        Commands::Stats { config } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| PathBuf::from("./data/messages.sqlite3"));
            if !db_path_exists(&db_path) {
                println!("No database found at {:?}", db_path);
                return Ok(());
            }
            let db = Database::open(&db_path)?;
            let total_msgs: i64 =
                db.conn()
                    .query_row("SELECT count(*) FROM messages", [], |r| r.get(0))?;
            let total_chats: i64 =
                db.conn()
                    .query_row("SELECT count(*) FROM conversations", [], |r| r.get(0))?;
            let total_atts: i64 =
                db.conn()
                    .query_row("SELECT count(*) FROM attachments", [], |r| r.get(0))?;
            let accounts = list_accounts(db.conn())?;

            println!("=== mymessages Vault Statistics ===");
            println!("Total Messages:    {}", total_msgs);
            println!("Total Chats:       {}", total_chats);
            println!("Total Attachments: {}", total_atts);
            println!("Accounts ({}):", accounts.len());
            for a in accounts {
                println!(
                    "  - {} ({} msgs, {} chats, sources: {:?})",
                    a.id, a.message_count, a.chat_count, a.sources
                );
            }
        }

        Commands::Mcp { config, data_dir } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let base_data_dir = data_dir.unwrap_or_else(|| PathBuf::from("./data"));
            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| base_data_dir.join("messages.sqlite3"));
            let db = Database::open(&db_path)?;
            run_mcp_server(db).await?;
        }

        Commands::Update {
            check,
            repo,
            api_url,
            config,
            timeout,
        } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let effective_repo = repo.or_else(|| Some(cfg.server.update_repo.clone()));
            let check_timeout = cfg.server.update_check_timeout_seconds;
            let download_timeout = timeout.unwrap_or(cfg.server.update_download_timeout_seconds);
            crate::cli::update::run_update_command_with_timeouts(
                check,
                effective_repo,
                api_url,
                None,
                check_timeout,
                download_timeout,
            )?;
        }

        Commands::RepairTimestamps { config, dry_run } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| PathBuf::from("./data/messages.sqlite3"));
            if !db_path_exists(&db_path) {
                println!("No database found at {:?}", db_path);
                return Ok(());
            }
            let db = Database::open(&db_path)?;
            let bad: i64 = db.conn().query_row(
                "SELECT count(*) FROM messages WHERE timestamp >= ?1",
                [crate::models::message::TIMESTAMP_MS_THRESHOLD],
                |r| r.get(0),
            )?;
            if dry_run {
                println!("{} message(s) have millisecond/microsecond timestamps", bad);
                return Ok(());
            }
            let micros = db.conn().execute(
                "UPDATE messages SET timestamp = timestamp / 1000000 WHERE timestamp >= 100000000000000",
                [],
            )?;
            let millis = db.conn().execute(
                "UPDATE messages SET timestamp = timestamp / 1000 WHERE timestamp >= ?1 AND timestamp < 100000000000000",
                [crate::models::message::TIMESTAMP_MS_THRESHOLD],
            )?;
            crate::index::materialized::backfill_materialized_stats(db.conn())?;
            println!(
                "Repaired {} message timestamp(s) ({} ms, {} us); stats rebuilt",
                millis + micros,
                millis,
                micros
            );
        }

        Commands::PruneReactions { config, dry_run } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| PathBuf::from("./data/messages.sqlite3"));
            if !db_path_exists(&db_path) {
                println!("No database found at {:?}", db_path);
                return Ok(());
            }
            let Some(uback) = cfg.adapters.uback.clone() else {
                println!("No [adapters.uback] configured");
                return Ok(());
            };
            let backup_root = crate::config::expand_tilde(&uback.backup_root);
            if backup_root.as_os_str().is_empty() {
                println!("[adapters.uback] backup_root is not set");
                return Ok(());
            }
            let creds = crate::config::CredentialsStore::load(uback.credentials_file.as_deref());
            let keys = crate::cli::metadata_backfill::reaction_key_ids(&backup_root, &creds)?;
            let db = Database::open(&db_path)?;
            // One pass over the message ids (O(messages)); per-key LIKE queries
            // would be O(keys x messages) and take hours on a real vault.
            let mut ids: Vec<String> = Vec::new();
            {
                let mut stmt = db.conn().prepare("SELECT id FROM messages")?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                for id in rows.flatten() {
                    if let Some((_, key)) = id.rsplit_once(':')
                        && keys.contains(key)
                    {
                        ids.push(id);
                    }
                }
            }
            // Webhook reaction events were imported as messages before the
            // adapter filtered them; their own payload proves what they are.
            {
                let mut stmt = db.conn().prepare(
                    "SELECT id FROM messages WHERE raw_json LIKE '%\"message_type\":\"reaction\"%'",
                )?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                for id in rows.flatten() {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
            let found = ids.len();
            if !dry_run {
                let tx = db.conn().unchecked_transaction()?;
                for id in &ids {
                    tx.execute("DELETE FROM messages_fts WHERE message_id = ?1", [id])?;
                    tx.execute("DELETE FROM attachments WHERE message_id = ?1", [id])?;
                    tx.execute("DELETE FROM message_metadata WHERE message_id = ?1", [id])?;
                    tx.execute("DELETE FROM message_embeddings WHERE message_id = ?1", [id])?;
                    tx.execute("DELETE FROM messages WHERE id = ?1", [id])?;
                }
                tx.commit()?;
            }
            println!(
                "{} reaction-copy message(s) {}",
                found,
                if dry_run {
                    "would be deleted"
                } else {
                    "deleted"
                }
            );
        }

        Commands::MergeChat {
            from,
            to,
            config,
            dry_run,
        } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| PathBuf::from("./data/messages.sqlite3"));
            if !db_path_exists(&db_path) {
                println!("No database found at {:?}", db_path);
                return Ok(());
            }
            let db = Database::open(&db_path)?;
            let count: i64 = db.conn().query_row(
                "SELECT count(*) FROM messages WHERE conversation_id = ?1",
                [&from],
                |r| r.get(0),
            )?;
            if dry_run {
                ensure_merge_target(db.conn(), &to)?;
                println!("{} message(s) would move from {} to {}", count, from, to);
                return Ok(());
            }
            let moved = merge_conversation(db.conn(), &from, &to)?;
            crate::index::materialized::backfill_materialized_stats(db.conn())?;
            println!(
                "Moved {} message(s) from {} to {}; stats rebuilt",
                moved, from, to
            );
        }

        Commands::BackfillMetadata { config, dry_run } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| PathBuf::from("./data/messages.sqlite3"));
            if !db_path_exists(&db_path) {
                println!("No database found at {:?}", db_path);
                return Ok(());
            }
            let Some(uback) = cfg.adapters.uback.clone() else {
                println!("No [adapters.uback] configured");
                return Ok(());
            };
            let backup_root = crate::config::expand_tilde(&uback.backup_root);
            if backup_root.as_os_str().is_empty() {
                println!("[adapters.uback] backup_root is not set");
                return Ok(());
            }
            let creds = crate::config::CredentialsStore::load(uback.credentials_file.as_deref());
            let db = Database::open(&db_path)?;
            let stats =
                crate::cli::metadata_backfill::backfill(&db, &backup_root, &creds, dry_run)?;
            println!(
                "{} message(s) {} (msgstore rows read: {})",
                stats.updated,
                if dry_run {
                    "would be updated"
                } else {
                    "updated"
                },
                stats.extras_read
            );
        }

        Commands::RepairLidChats { config, dry_run } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| PathBuf::from("./data/messages.sqlite3"));
            if !db_path_exists(&db_path) {
                println!("No database found at {:?}", db_path);
                return Ok(());
            }
            let db = Database::open(&db_path)?;
            let pairs: Vec<(String, String)> = {
                let mut stmt = db.conn().prepare(
                    "SELECT lid_conv.id, pn.id
                     FROM conversations lid_conv
                     JOIN lid_map l ON l.lid = lid_conv.remote_id
                     JOIN conversations pn
                       ON pn.account_id = lid_conv.account_id
                      AND (pn.remote_id = l.phone || '@s.whatsapp.net' OR pn.remote_id = l.phone)
                     WHERE lid_conv.id != pn.id",
                )?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.flatten().collect()
            };
            let mut merged = 0usize;
            for (from, to) in &pairs {
                if dry_run {
                    println!("would merge {} into {}", from, to);
                } else {
                    let moved = merge_conversation(db.conn(), from, to)?;
                    println!("merged {} message(s) from {} into {}", moved, from, to);
                }
                merged += 1;
            }
            if !dry_run && merged > 0 {
                crate::index::materialized::backfill_materialized_stats(db.conn())?;
            }
            println!(
                "{} conversation(s) {}",
                merged,
                if dry_run { "would be merged" } else { "merged" }
            );
        }

        Commands::HealWaxum {
            config,
            days,
            chat,
            message_id,
        } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| PathBuf::from("./data/messages.sqlite3"));
            if !db_path_exists(&db_path) {
                println!("No database found at {:?}", db_path);
                return Ok(());
            }
            let Some(waxum) = cfg.adapters.waxum.clone() else {
                println!("No [adapters.waxum] configured");
                return Ok(());
            };
            let days = days.unwrap_or(crate::config::UBACK_HEAL_DAYS);
            let data_dir = std::env::var("MYMESSAGES_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("./data"));
            let session_id = waxum
                .sessions
                .keys()
                .next()
                .cloned()
                .or_else(|| waxum.history.accounts.first().cloned())
                .unwrap_or_else(|| "default".to_string());
            let db = Database::open(&db_path)?;
            let state = crate::api::state::AppState::new(db, data_dir, cfg.clone());
            let api = crate::sync::waxum_api::WaxumApi::from_config(&waxum);
            let chats = match chat {
                Some(chat) => [chat].into_iter().collect(),
                None => crate::sync::waxum_heal::recent_whatsapp_chats(&state, days, 30),
            };
            println!(
                "Healing {} chat(s) of session '{}' from the last {} day(s)...",
                chats.len(),
                session_id,
                days
            );
            crate::sync::waxum_heal::heal_recent_chats_filtered(
                &state,
                &api,
                &session_id,
                &chats,
                100,
                message_id.as_deref(),
            );
        }

        Commands::Completions { shell } => {
            use clap::CommandFactory;
            let mut cmd = crate::cli::Cli::command();
            clap_complete::generate(shell, &mut cmd, "mymessages", &mut std::io::stdout());
        }

        Commands::Man => {
            use clap::CommandFactory;
            let cmd = crate::cli::Cli::command();
            clap_mangen::Man::new(cmd).render(&mut std::io::stdout())?;
        }
    }

    Ok(())
}

fn ensure_merge_target(conn: &rusqlite::Connection, to: &str) -> Result<()> {
    let target_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM conversations WHERE id = ?1)",
        [to],
        |r| r.get(0),
    )?;
    if !target_exists {
        anyhow::bail!("target conversation {:?} does not exist", to);
    }
    Ok(())
}

/// Move every message of `from` into `to` and drop the now-empty conversation.
fn merge_conversation(conn: &rusqlite::Connection, from: &str, to: &str) -> Result<usize> {
    ensure_merge_target(conn, to)?;
    let moved = conn.execute(
        "UPDATE messages SET conversation_id = ?2 WHERE conversation_id = ?1",
        [from, to],
    )?;
    conn.execute("DELETE FROM conversations WHERE id = ?1", [from])?;
    Ok(moved)
}

#[path = "handlers_test.rs"]
#[cfg(test)]
mod tests;
