use std::time::Duration;

use tracing::{info, warn};

use crate::api::state::AppState;
use crate::sync::telegram_mcp_sync::{ensure_telegram_events, run_telegram_history_pass};
use crate::sync::waxum_sync::{ensure_waxum_webhooks, run_waxum_history_pass};

/// Spawn the pull-based history loops for waxum/telegram (serve mode).
pub fn spawn_history_sync_pollers(state: AppState) {
    if let Some(cfg) = state
        .config
        .adapters
        .waxum
        .clone()
        .filter(|c| c.enabled && c.history.enabled)
    {
        spawn_loop(
            state.clone(),
            "waxum",
            cfg.history.poll_interval_seconds,
            move |st| {
                run_waxum_history_pass(st, &cfg, &st.config.accounts)
                    .map_err(|e| warn!("waxum history sync error: {}", e))
                    .unwrap_or(0)
            },
        );
    }
    if let Some(cfg) = state
        .config
        .adapters
        .telegram
        .clone()
        .filter(|c| c.enabled && c.history.enabled)
    {
        spawn_loop(
            state.clone(),
            "telegram",
            cfg.history.poll_interval_seconds,
            move |st| {
                run_telegram_history_pass(st, &cfg, &st.config.accounts)
                    .map_err(|e| warn!("telegram history sync error: {}", e))
                    .unwrap_or(0)
            },
        );
    }
}

fn spawn_loop<F>(state: AppState, label: &'static str, interval_secs: u64, pass: F)
where
    F: Fn(&AppState) -> usize + Send + Sync + Clone + 'static,
{
    info!(
        "Starting {} history sync (every {}s)",
        label,
        interval_secs.max(1)
    );
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs.max(1)));
        loop {
            ticker.tick().await;
            let st = state.clone();
            let pass = pass.clone();
            let res = tokio::task::spawn_blocking(move || pass(&st)).await;
            match res {
                Ok(n) if n > 0 => {
                    state.invalidate_cache();
                    info!("{} history sync indexed {} messages", label, n);
                }
                Ok(_) => {}
                Err(e) => warn!("{} history sync task panicked: {}", label, e),
            }
            if interval_secs == 0 {
                break;
            }
        }
    });
}

/// Register webhooks / event subscriptions once at startup (serve mode).
pub fn spawn_webhook_registration(state: AppState) {
    let waxum = state.config.adapters.waxum.clone();
    let telegram = state.config.adapters.telegram.clone();
    tokio::task::spawn_blocking(move || {
        if let Some(cfg) = waxum.filter(|c| c.enabled) {
            match ensure_waxum_webhooks(&cfg) {
                Ok(n) if n > 0 => info!("Registered {} waxum webhook(s)", n),
                Ok(_) => {}
                Err(e) => warn!("waxum webhook registration failed: {}", e),
            }
        }
        if let Some(cfg) = telegram.filter(|c| c.enabled)
            && let Err(e) = ensure_telegram_events(&cfg)
        {
            warn!("telegram event subscription failed: {}", e);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{
        AppConfig, HistorySyncConfig, StorageEntry, TelegramAdapterConfig, WaxumAdapterConfig,
    };
    use crate::index::Database;

    #[tokio::test]
    async fn test_spawners_run_without_reachable_upstreams() {
        let dir =
            std::env::temp_dir().join(format!("mymessages_history_poller_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(dir.join("messages.sqlite3")).unwrap();
        let mut cfg = AppConfig::default();
        cfg.storages = vec![StorageEntry::new_sqlite(
            "sqlite",
            dir.join("messages.sqlite3"),
        )];
        cfg.adapters.waxum = Some(WaxumAdapterConfig {
            enabled: true,
            api_url: "http://127.0.0.1:1".into(),
            api_key_env: "MYMESSAGES_TEST_MISSING_TOKEN".into(),
            history: HistorySyncConfig {
                enabled: true,
                poll_interval_seconds: 0,
                ..Default::default()
            },
            ..Default::default()
        });
        cfg.adapters.telegram = Some(TelegramAdapterConfig {
            enabled: true,
            mcp_url: "http://127.0.0.1:1/mcp".into(),
            token_env: "MYMESSAGES_TEST_MISSING_TOKEN".into(),
            history: HistorySyncConfig {
                enabled: true,
                poll_interval_seconds: 0,
                ..Default::default()
            },
            ..Default::default()
        });
        let state = AppState::new(db, dir.clone(), cfg);

        spawn_history_sync_pollers(state.clone());
        spawn_webhook_registration(state);
        tokio::time::sleep(Duration::from_millis(300)).await;

        let _ = std::fs::remove_dir_all(&dir);
    }
}
