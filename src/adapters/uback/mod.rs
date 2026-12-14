pub mod crypt15;
pub mod db_loader;
pub mod media_index;
pub mod msgstore;
pub mod sms;
pub mod telegram;
pub mod wa_contacts;
pub mod waxum_db;

use anyhow::Result;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use crate::config::CredentialsStore;
use crate::index::hash_to_u64_prefix;
use crate::models::CanonicalMessage;
use db_loader::{
    find_all_delta_dbs, find_latest_db, media_entries_to_messages, open_or_decrypt_db,
};
use media_index::UbackMediaIndex;

#[derive(Debug, Clone)]
pub struct UbackAccountTarget {
    pub account: String,
    pub source: String,
    pub wa_dir: PathBuf,
}

#[derive(Debug, Default)]
pub struct UbackScanSummary {
    pub accounts_scanned: Vec<String>,
    pub messages: Vec<CanonicalMessage>,
    pub warnings: Vec<String>,
    pub total_scanned: usize,
}

pub struct UbackAdapter {
    backup_root: PathBuf,
    credentials: CredentialsStore,
    account_filter: Vec<String>,
    index_media_without_db: bool,
    chat_names: std::sync::Mutex<std::collections::HashMap<String, String>>,
    lid_pairs: std::sync::Mutex<std::collections::HashMap<String, String>>,
    message_extras: std::sync::Mutex<msgstore::MessageExtras>,
    accounts: crate::config::AccountsConfig,
    read_waxum_backups: bool,
    rich_extras: bool,
}

impl UbackAdapter {
    pub fn new(
        backup_root: PathBuf,
        credentials: CredentialsStore,
        account_filter: Vec<String>,
        index_media_without_db: bool,
    ) -> Self {
        Self {
            backup_root,
            credentials,
            account_filter,
            index_media_without_db,
            chat_names: std::sync::Mutex::new(std::collections::HashMap::new()),
            lid_pairs: std::sync::Mutex::new(std::collections::HashMap::new()),
            message_extras: std::sync::Mutex::new(msgstore::MessageExtras::default()),
            accounts: crate::config::AccountsConfig::default(),
            read_waxum_backups: false,
            rich_extras: false,
        }
    }

    /// Identity mapping used to resolve service-database sessions to vault accounts.
    pub fn with_accounts(mut self, accounts: crate::config::AccountsConfig) -> Self {
        self.accounts = accounts;
        self
    }

    /// Read the rich optional tables (quotes, reactions, receipts...) from every
    /// delta. Off for the frequent poller pass (it only needs new messages);
    /// the daily backfill does the rich reading.
    pub fn with_rich_extras(mut self, enabled: bool) -> Self {
        self.rich_extras = enabled;
        self
    }

    /// Also read UBack backups of the waxum gateway database as a message source.
    pub fn with_waxum_backups(mut self, enabled: bool) -> Self {
        self.read_waxum_backups = enabled;
        self
    }

    /// Chat subjects (remote JID -> subject) discovered during the last scan,
    /// for refreshing friendly conversation names without re-indexing.
    pub fn take_chat_names(&self) -> std::collections::HashMap<String, String> {
        self.chat_names
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    /// Rich message extras (quotes, reactions, flags...) seen in the last scan.
    pub fn take_message_extras(&self) -> msgstore::MessageExtras {
        self.message_extras
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    /// LID -> phone JID pairs discovered during the last scan (from the
    /// WhatsApp `jid_map`), persisted so LID chats resolve to real contacts.
    pub fn take_lid_map(&self) -> std::collections::HashMap<String, String> {
        self.lid_pairs
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    /// Discover all UBack WhatsApp & WhatsApp Business folders under `backup_root`.
    pub fn discover_targets(&self) -> Result<Vec<UbackAccountTarget>> {
        let mut targets = Vec::new();
        if !self.backup_root.is_dir() {
            return Ok(targets);
        }

        let direct_name = self
            .backup_root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("default")
            .to_string();
        let mut found_direct = false;
        for (folder, source) in [
            ("snapshots/sms", "sms"),
            ("whatsapp", "whatsapp"),
            ("whatsapp-business", "whatsapp_business"),
            ("telegram", "telegram"),
        ] {
            let wa_dir = self.backup_root.join(folder);
            if wa_dir.is_dir() && self.allows_account(&direct_name) {
                targets.push(UbackAccountTarget {
                    account: direct_name.clone(),
                    source: source.to_string(),
                    wa_dir,
                });
                found_direct = true;
            }
        }
        if found_direct {
            return Ok(targets);
        }

        let mut entries: Vec<_> = fs::read_dir(&self.backup_root)?.flatten().collect();
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            let acct_path = entry.path();
            if !acct_path.is_dir() {
                continue;
            }
            let account = entry.file_name().to_string_lossy().to_string();
            if account.starts_with('.') || !self.allows_account(&account) {
                continue;
            }
            for (folder, source) in [
                ("snapshots/sms", "sms"),
                ("whatsapp", "whatsapp"),
                ("whatsapp-business", "whatsapp_business"),
                ("telegram", "telegram"),
            ] {
                let wa_dir = acct_path.join(folder);
                if wa_dir.is_dir() {
                    targets.push(UbackAccountTarget {
                        account: account.clone(),
                        source: source.to_string(),
                        wa_dir,
                    });
                }
            }
        }

        Ok(targets)
    }

    pub fn scan_all(&self) -> Result<UbackScanSummary> {
        self.scan_all_inner(None)
    }

    /// Low-memory streaming scan: filters out messages whose content-hash prefix is already in
    /// `known_hashes` immediately after each delta/snapshot read so steady-state polls never
    /// accumulate millions of `CanonicalMessage`s in RAM.
    pub fn scan_all_filtered(&self, known_hashes: &HashSet<u64>) -> Result<UbackScanSummary> {
        self.scan_all_inner(Some(known_hashes))
    }

    fn scan_all_inner(&self, known_hashes: Option<&HashSet<u64>>) -> Result<UbackScanSummary> {
        let targets = self.discover_targets()?;
        let mut summary = UbackScanSummary::default();

        for target in targets {
            if !summary.accounts_scanned.contains(&target.account) {
                summary.accounts_scanned.push(target.account.clone());
            }
            match self.scan_target(&target, known_hashes) {
                Ok((msgs, warns, scanned)) => {
                    summary.total_scanned += scanned;
                    summary.messages.extend(msgs);
                    summary.warnings.extend(warns);
                }
                Err(e) => {
                    summary.warnings.push(format!(
                        "Account '{}' ({}): {}",
                        target.account, target.source, e
                    ));
                }
            }
        }

        summary.messages.sort_by_key(|m| {
            let is_unlinked = m.id.starts_with("uback_media_") || m.id.starts_with("tg_media_");
            let tier = if is_unlinked {
                2u8
            } else if !m.attachments.is_empty()
                || m.body
                    .as_deref()
                    .map(|b| b.trim().is_empty())
                    .unwrap_or(true)
            {
                1u8
            } else {
                0u8
            };
            (tier, std::cmp::Reverse(m.timestamp))
        });

        if self.read_waxum_backups {
            let account_roots: Vec<PathBuf> = if self.backup_root.join("whatsapp").is_dir() {
                vec![self.backup_root.clone()]
            } else {
                fs::read_dir(&self.backup_root)?
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect()
            };
            for root in account_roots {
                let waxum_root = root.join("services/waxum");
                if !waxum_root.is_dir() {
                    continue;
                }
                let Some(db_path) = waxum_db::find_latest_waxum_db(&waxum_root) else {
                    continue;
                };
                match waxum_db::read_waxum_db(&db_path, &self.accounts) {
                    Ok(scan) => {
                        if let Ok(mut pairs) = self.lid_pairs.lock() {
                            pairs.extend(scan.lid_pairs);
                        }
                        summary.warnings.extend(scan.warnings);
                        summary.messages.extend(scan.messages);
                    }
                    Err(e) => summary
                        .warnings
                        .push(format!("waxum backup {:?}: {}", db_path, e)),
                }
            }
        }

        let mut seen_ids = HashSet::new();
        summary
            .messages
            .retain(|m| seen_ids.insert((m.source.clone(), m.account.clone(), m.id.clone())));
        for m in summary.messages.iter_mut() {
            m.set_capture("backup");
        }

        Ok(summary)
    }

    fn allows_account(&self, account: &str) -> bool {
        self.account_filter.is_empty()
            || self
                .account_filter
                .iter()
                .any(|f| f.eq_ignore_ascii_case(account))
    }

    fn retain_unseen(
        mut msgs: Vec<CanonicalMessage>,
        known_hashes: Option<&HashSet<u64>>,
    ) -> (Vec<CanonicalMessage>, usize) {
        let scanned = msgs.len();
        if let Some(known) = known_hashes {
            msgs.retain(|m| !known.contains(&hash_to_u64_prefix(&m.compute_content_hash())));
        }
        (msgs, scanned)
    }

    fn scan_target(
        &self,
        target: &UbackAccountTarget,
        known_hashes: Option<&HashSet<u64>>,
    ) -> Result<(Vec<CanonicalMessage>, Vec<String>, usize)> {
        let mut warnings = Vec::new();
        let account_root = if target.source == "sms" {
            target.wa_dir.parent().and_then(|p| p.parent())
        } else {
            target.wa_dir.parent()
        };
        let vcf_contacts = account_root
            .map(|r| wa_contacts::read_vcf_contacts(&r.join("snapshots/contacts")))
            .unwrap_or_default();

        if target.source == "sms" {
            let (msgs, scanned) = Self::retain_unseen(
                sms::read_sms_snapshots(&target.wa_dir, &target.account, &vcf_contacts)?,
                known_hashes,
            );
            return Ok((msgs, warnings, scanned));
        }
        if target.source == "telegram" {
            let (msgs, scanned) = Self::retain_unseen(
                telegram::read_telegram_dir(&target.wa_dir, &target.account)?,
                known_hashes,
            );
            return Ok((msgs, warnings, scanned));
        }

        let media_index = UbackMediaIndex::scan(&target.wa_dir)?;

        let delta_dbs = find_all_delta_dbs(&target.wa_dir.join("deltas"));
        let msgstore_file = find_latest_db(&target.wa_dir.join("databases"), "msgstore")
            .or_else(|| find_latest_db(&target.wa_dir.join("Databases"), "msgstore"));
        let wa_db_file = find_latest_db(&target.wa_dir.join("backups"), "wa")
            .or_else(|| find_latest_db(&target.wa_dir.join("Backups"), "wa"));

        if delta_dbs.is_empty() && msgstore_file.is_none() {
            if self.index_media_without_db && !media_index.is_empty() {
                let (msgs, scanned) = Self::retain_unseen(
                    media_entries_to_messages(&target.account, &target.source, &media_index),
                    known_hashes,
                );
                return Ok((msgs, warnings, scanned));
            }
            warnings.push(format!(
                "No msgstore deltas or databases found in {:?} ({} media files indexed ready to link)",
                target.wa_dir,
                media_index.len()
            ));
            return Ok((Vec::new(), warnings, 0));
        }

        let mut contacts = vcf_contacts;
        if let Some(ref wa_path) = wa_db_file {
            match open_or_decrypt_db(wa_path, &target.account, &self.credentials) {
                Ok(temp_wa) => {
                    if let Ok(wa_map) = wa_contacts::read_wa_contacts(temp_wa.path()) {
                        contacts.extend(wa_map);
                    }
                }
                Err(e) => {
                    warnings.push(format!(
                        "Could not read wa.db for '{}': {}",
                        target.account, e
                    ));
                }
            }
        }

        // Open full msgstore first (if available) to extract `@lid` -> phone JID mappings
        // so delta DBs (which omit `jid_map`) also resolve LID senders to real numbers / VCF names.
        let mut opened_msgstore = None;
        let mut msgstore_open_err = None;
        let mut lid_map = std::collections::HashMap::new();
        if let Some(ref db_file) = msgstore_file {
            match open_or_decrypt_db(db_file, &target.account, &self.credentials) {
                Ok(temp_msgstore) => {
                    lid_map = msgstore::read_lid_map(temp_msgstore.path());
                    if let Ok(mut pairs) = self.lid_pairs.lock() {
                        pairs.extend(lid_map.iter().map(|(k, v)| (k.clone(), v.clone())));
                    }
                    if let Ok(mut names) = self.chat_names.lock() {
                        names.extend(msgstore::read_chat_subjects(temp_msgstore.path()));
                    }
                    opened_msgstore = Some(temp_msgstore);
                }
                Err(e) => {
                    msgstore_open_err = Some((db_file.clone(), e));
                }
            }
        }

        // Rich per-message data (quoted links, reactions, polls, calls, flags)
        // only exists in the full msgstore; deltas omit those tables.
        let full_extras = opened_msgstore
            .as_ref()
            .and_then(|h| {
                rusqlite::Connection::open_with_flags(
                    h.path(),
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .ok()
            })
            .filter(|_| self.rich_extras)
            .map(|conn| msgstore::read_message_extras_light(&conn))
            .unwrap_or_default();
        let mut extras = msgstore::MessageExtras::default();
        let reaction_keys = opened_msgstore
            .as_ref()
            .and_then(|h| {
                rusqlite::Connection::open_with_flags(
                    h.path(),
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .ok()
            })
            .map(|conn| msgstore::read_reaction_key_ids(&conn))
            .unwrap_or_default();

        let mut all_messages = Vec::new();
        let mut total_scanned = 0usize;
        for delta_path in &delta_dbs {
            // Deltas now carry every table: collect names, LID pairs and rich
            // message extras from them as well (the full DB, when present, wins).
            if self.rich_extras {
                let delta_ctx = msgstore::read_delta_context(delta_path);
                if let Ok(mut names) = self.chat_names.lock() {
                    names.extend(delta_ctx.chat_names);
                }
                if let Ok(mut pairs) = self.lid_pairs.lock() {
                    pairs.extend(delta_ctx.lid_map);
                }
                extras.merge(delta_ctx.extras);
            }

            match msgstore::read_msgstore_with_lids(
                delta_path,
                &target.account,
                &target.source,
                &contacts,
                &media_index,
                &lid_map,
            ) {
                Ok(msgs) => {
                    let (kept, scanned) = Self::retain_unseen(msgs, known_hashes);
                    total_scanned += scanned;
                    all_messages.extend(kept);
                }
                Err(e) => warnings.push(format!("Failed reading delta {:?}: {}", delta_path, e)),
            }
        }

        if let Some(temp_msgstore) = opened_msgstore {
            let msgs = msgstore::read_msgstore_with_lids(
                temp_msgstore.path(),
                &target.account,
                &target.source,
                &contacts,
                &media_index,
                &lid_map,
            )?;
            let (kept, scanned) = Self::retain_unseen(msgs, known_hashes);
            total_scanned += scanned;
            all_messages.extend(kept);
        } else if let Some((db_file, e)) = msgstore_open_err {
            if total_scanned > 0 {
                warnings.push(format!(
                    "Skipped encrypted DB {:?} (already scanned {} delta msgs): {}",
                    db_file, total_scanned, e
                ));
            } else {
                return Err(e);
            }
        }

        // Reaction copies live in the message table; the real reaction is metadata.
        all_messages.retain(|m| !reaction_keys.contains(&m.id));
        extras.merge(full_extras);
        if let Ok(mut stored) = self.message_extras.lock() {
            stored.merge(extras.clone());
        }
        if !extras.is_empty() {
            for m in all_messages.iter_mut() {
                extras.apply(m);
            }
        }

        Ok((all_messages, warnings, total_scanned))
    }
}

#[path = "uback_test.rs"]
#[cfg(test)]
mod tests;
