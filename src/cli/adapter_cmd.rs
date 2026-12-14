use anyhow::Result;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::adapters::UbackAdapter;
use crate::cli::AdapterCommands;
use crate::config::{AppConfig, CredentialsStore, expand_tilde};
use crate::index::{Database, is_hash_indexed, reindex_from_folder};
use crate::storage::{MaildirStorage, StoragePipeline};

pub fn execute_adapter_command(command: AdapterCommands) -> Result<()> {
    match command {
        AdapterCommands::List { config } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            println!("=== Configured Ingestion Adapters ===");
            println!("1. Evolution API (WhatsApp):");
            println!("   - Enabled:      {}", cfg.adapters.evolution.enabled);
            println!("   - Webhook Path: {}", cfg.adapters.evolution.webhook_path);
            println!("2. WAHA (WhatsApp HTTP API):");
            println!("   - Enabled:      {}", cfg.adapters.waha.enabled);
            println!("   - Webhook Path: {}", cfg.adapters.waha.webhook_path);
            println!("   - API URL:      {}", cfg.adapters.waha.api_url);
            if let Some(folder_cfg) = &cfg.adapters.folder {
                println!("3. Folder Adapter:");
                println!("   - Enabled:      {}", folder_cfg.enabled);
                println!("   - Folder Path:  {:?}", folder_cfg.folder_path);
                println!("   - Pattern:      {}", folder_cfg.file_pattern);
            }
            if let Some(uback_cfg) = &cfg.adapters.uback {
                let creds = CredentialsStore::load(uback_cfg.credentials_file.as_deref());
                println!("4. UBack Adapter (WhatsApp Media & Crypt15 Backups):");
                println!("   - Enabled:            {}", uback_cfg.enabled);
                println!("   - Backup Root:        {:?}", uback_cfg.backup_root);
                println!("   - Accounts Filter:    {:?}", uback_cfg.accounts);
                println!("   - Keys Configured:    {:?}", creds.whatsapp_accounts());
            }
            if let Some(waxum_cfg) = &cfg.adapters.waxum {
                println!("5. Waxum Adapter (WhatsApp API gateway):");
                println!("   - Enabled:            {}", waxum_cfg.enabled);
                println!("   - API URL:            {}", waxum_cfg.api_url);
                println!("   - Webhook Path:       {}", waxum_cfg.webhook_path);
                println!(
                    "   - History Sync:       {} ({} days, batch {})",
                    waxum_cfg.history.enabled, waxum_cfg.history.days, waxum_cfg.history.batch_size
                );
                for (session, sc) in &waxum_cfg.sessions {
                    println!(
                        "   - Session '{}': account={:?} media_dir={:?} enabled={}",
                        session,
                        sc.account,
                        sc.media_dir,
                        sc.enabled.unwrap_or(true)
                    );
                }
            }
            if let Some(tg_cfg) = &cfg.adapters.telegram {
                println!("6. Telegram Adapter (telegram-mcp):");
                println!("   - Enabled:            {}", tg_cfg.enabled);
                println!("   - MCP URL:            {}", tg_cfg.mcp_url);
                println!("   - Webhook Path:       {}", tg_cfg.webhook_path);
                println!(
                    "   - History Sync:       {} ({} days, batch {})",
                    tg_cfg.history.enabled, tg_cfg.history.days, tg_cfg.history.batch_size
                );
                println!("   - Chats:              {:?}", tg_cfg.history.chats);
                println!("   - Media Dir:          {:?}", tg_cfg.media_dir);
            }
        }
        AdapterCommands::Run {
            name,
            config,
            path,
            credentials,
            account,
            index_media_without_db,
        } => {
            let cfg = AppConfig::load_or_default(config.as_deref());
            let base_data_dir = PathBuf::from("./data");
            fs::create_dir_all(&base_data_dir)?;
            let db_path = cfg
                .get_storage_path("sqlite")
                .unwrap_or_else(|| base_data_dir.join("messages.sqlite3"));
            let mail_path = cfg
                .get_storage_path("maildir")
                .unwrap_or_else(|| base_data_dir.join("mail"));

            let db = Database::open(&db_path)?;
            let db_arc = Arc::new(Mutex::new(db));
            let storage_arc = Arc::new(MaildirStorage::new(&mail_path));
            let pipeline = StoragePipeline::from_config(&cfg, db_arc.clone(), storage_arc);

            if name == "folder" {
                let folder_path = path
                    .or_else(|| cfg.adapters.folder.as_ref().map(|f| f.folder_path.clone()))
                    .unwrap_or_else(|| PathBuf::from("./tests/test_messages"));
                println!("Running folder adapter on {:?}...", folder_path);
                let report = reindex_from_folder(&pipeline, &folder_path)?;
                println!(
                    "Ingested {} messages ({} skipped).",
                    report.newly_indexed, report.duplicates_skipped
                );
            } else if name == "uback" {
                let uback_cfg = cfg.adapters.uback.clone().unwrap_or_default();
                let backup_root = path
                    .or_else(|| {
                        if !uback_cfg.backup_root.as_os_str().is_empty() {
                            Some(uback_cfg.backup_root.clone())
                        } else {
                            std::env::var_os("MYMESSAGES_UBACK_ROOT").map(PathBuf::from)
                        }
                    })
                    .map(|p| expand_tilde(&p))
                    .ok_or_else(|| anyhow::anyhow!("UBack backup_root not set (pass --path, set MYMESSAGES_UBACK_ROOT, or configure [adapters.uback])"))?;

                let creds_path = credentials.or(uback_cfg.credentials_file);
                let creds = CredentialsStore::load(creds_path.as_deref());
                let acct_filter = if let Some(a) = account {
                    vec![a]
                } else {
                    uback_cfg.accounts
                };
                let media_fallback = index_media_without_db || uback_cfg.index_media_without_db;

                println!(
                    "Running UBack adapter on {:?} (zero-duplication media mode)...",
                    backup_root
                );
                let adapter = UbackAdapter::new(backup_root, creds, acct_filter, media_fallback)
                    .with_accounts(cfg.accounts.clone())
                    .with_waxum_backups(true)
                    .with_rich_extras(true);
                let summary = adapter.scan_all()?;

                for w in &summary.warnings {
                    eprintln!("Warning: {}", w);
                }

                let mut newly_indexed = 0usize;
                let mut skipped = 0usize;
                for msg in &summary.messages {
                    let hash = msg.compute_content_hash();
                    let already = {
                        let guard = db_arc
                            .lock()
                            .map_err(|e| anyhow::anyhow!("DB lock error: {}", e))?;
                        is_hash_indexed(guard.conn(), &hash)?
                    };
                    if already {
                        skipped += 1;
                        continue;
                    }
                    pipeline.write_all(msg, &hash)?;
                    if !msg.id.starts_with("uback_media_") {
                        let guard = db_arc
                            .lock()
                            .map_err(|e| anyhow::anyhow!("DB lock error: {}", e))?;
                        for att in &msg.attachments {
                            if let Some(ref ext) = att.external_path {
                                let ext_str = ext.to_string_lossy();
                                let _ = guard.conn().execute(
                                    "DELETE FROM messages WHERE id LIKE '%:uback_media_%' AND id IN (SELECT message_id FROM attachments WHERE external_path = ?1)",
                                    [ext_str.as_ref()],
                                );
                            }
                        }
                    }
                    newly_indexed += 1;
                }

                println!(
                    "UBack sync complete: accounts={:?}, indexed={}, duplicates_skipped={}",
                    summary.accounts_scanned, newly_indexed, skipped
                );
            } else if name == "waxum" || name == "telegram" {
                let cli_db = Database::open(&db_path)?;
                let state =
                    crate::api::state::AppState::new(cli_db, base_data_dir.clone(), cfg.clone());
                let n = if name == "waxum" {
                    let mut waxum_cfg = cfg.adapters.waxum.clone().unwrap_or_default();
                    waxum_cfg.history.enabled = true;
                    crate::sync::waxum_sync::run_waxum_history_pass(
                        &state,
                        &waxum_cfg,
                        &cfg.accounts,
                    )?
                } else {
                    let mut tg_cfg = cfg.adapters.telegram.clone().unwrap_or_default();
                    tg_cfg.history.enabled = true;
                    crate::sync::telegram_mcp_sync::run_telegram_history_pass(
                        &state,
                        &tg_cfg,
                        &cfg.accounts,
                    )?
                };
                println!("{} history sync indexed {} messages.", name, n);
            } else {
                println!(
                    "Adapter '{}' is an event-driven webhook adapter. Start with 'serve' to receive webhooks.",
                    name
                );
            }
        }
    }
    Ok(())
}

#[path = "adapter_cmd_test.rs"]
#[cfg(test)]
mod tests;
