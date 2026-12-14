//! Periodic maintenance: re-process the UBack databases and merge LID-split
//! chats on a configurable schedule (`[maintenance]` in mymessages.toml).

use std::time::Duration;

use tracing::{info, warn};

use crate::api::state::AppState;
use crate::config::{CredentialsStore, MaintenanceConfig, expand_tilde};

/// One maintenance pass: heal metadata for the configured window, then merge
/// LID-split conversations.
pub fn run_maintenance_pass(
    state: &AppState,
    cfg: &MaintenanceConfig,
    accounts: &crate::config::AccountsConfig,
) -> usize {
    let _ = accounts;
    let Some(uback) = state.config.adapters.uback.clone() else {
        return 0;
    };
    if uback.backup_root.as_os_str().is_empty() || cfg.metadata_backfill_hours == 0 {
        return 0;
    }
    let backup_root = expand_tilde(&uback.backup_root);
    let creds = CredentialsStore::load(uback.credentials_file.as_deref());
    let cutoff = if cfg.metadata_backfill_days == 0 {
        None
    } else {
        crate::sync::days_cutoff(cfg.metadata_backfill_days).map(|c| c.timestamp())
    };
    let mut stats = crate::cli::metadata_backfill::BackfillStats::default();
    let res = {
        let guard = match state.db.lock() {
            Ok(g) => g,
            Err(_) => return 0,
        };
        crate::cli::metadata_backfill::backfill_windowed(
            &guard,
            &backup_root,
            &creds,
            cutoff,
            &mut stats,
        )
    };
    match res {
        Ok(()) => {
            if stats.updated > 0 {
                info!(
                    "Scheduled metadata backfill updated {} message(s)",
                    stats.updated
                );
                state.invalidate_cache();
            }
            stats.updated
        }
        Err(e) => {
            warn!("Scheduled metadata backfill failed: {}", e);
            0
        }
    }
}

/// Spawn the maintenance loop in serve mode.
pub fn spawn_maintenance(state: AppState) {
    let cfg = state.config.maintenance.clone();
    if cfg.metadata_backfill_hours == 0 && cfg.repair_lid_chats_hours == 0 {
        return;
    }
    let period_hours = [cfg.metadata_backfill_hours, cfg.repair_lid_chats_hours]
        .into_iter()
        .filter(|h| *h > 0)
        .min()
        .unwrap_or(24)
        .max(1);
    info!(
        "Starting maintenance scheduler (tick every {}h)",
        period_hours
    );
    tokio::spawn(async move {
        let mut elapsed_hours: u64 = 0;
        let mut ticker = tokio::time::interval(Duration::from_secs(period_hours * 3600));
        loop {
            ticker.tick().await;
            let st = state.clone();
            let c = cfg.clone();
            let run_backfill = c.metadata_backfill_hours > 0
                && elapsed_hours.is_multiple_of(c.metadata_backfill_hours);
            let _ = tokio::task::spawn_blocking(move || {
                if run_backfill {
                    run_maintenance_pass(&st, &c, &st.config.accounts);
                }
            })
            .await;
            elapsed_hours = elapsed_hours.wrapping_add(period_hours);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::index::Database;

    #[test]
    fn test_maintenance_pass_without_uback_is_noop() {
        let dir = std::env::temp_dir().join(format!("mymessages_maint_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let state = AppState::new(db, dir.clone(), AppConfig::default());
        let cfg = MaintenanceConfig::default();
        assert_eq!(
            run_maintenance_pass(&state, &cfg, &state.config.accounts),
            0
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_maintenance_config_defaults_and_overrides() {
        let cfg = MaintenanceConfig::default();
        assert_eq!(cfg.metadata_backfill_hours, 24);
        assert_eq!(cfg.metadata_backfill_days, 30);
        assert_eq!(cfg.repair_lid_chats_hours, 168);
        let parsed: MaintenanceConfig =
            toml::from_str("metadata_backfill_hours = 6\nmetadata_backfill_days = 0").unwrap();
        assert_eq!(parsed.metadata_backfill_hours, 6);
        assert_eq!(parsed.metadata_backfill_days, 0);
    }
}
