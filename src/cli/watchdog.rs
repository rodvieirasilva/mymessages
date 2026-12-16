//! Self-watchdog for the SQLite database.
//!
//! A process that deadlocks or stalls on the database goes silent: no logs,
//! no requests, just a mutex nobody releases. When `[watchdog] enabled = true`,
//! this task probes a read connection (same probe as `/healthz`) every
//! `interval_seconds`, and after `max_failures` consecutive failed probes it
//! exits with code 70 so a supervisor (process-compose, herdr, Task Scheduler)
//! can restart the process.
//!
//! The probe deliberately never waits on the write lock: a long ingestion
//! batch or metadata backfill holds it legitimately for minutes, and treating
//! that as a hang would restart a working service.

use crate::api::state::AppState;
use std::sync::TryLockError;
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

/// Exit code used when the watchdog trips (sysexits `EX_SOFTWARE`).
pub const WATCHDOG_EXIT_CODE: i32 = 70;

/// Counts consecutive failed probes and decides when to trip.
#[derive(Default)]
struct TripCounter {
    failures: u32,
    max: u32,
    since: Option<Instant>,
}

impl TripCounter {
    fn new(max: u32) -> Self {
        Self {
            failures: 0,
            max: max.max(1),
            since: None,
        }
    }

    /// Feed one probe result. Returns how long the DB has been failing when
    /// the failure limit is reached, `Some` only on the trip.
    fn record(&mut self, healthy: bool, now: Instant) -> Option<Duration> {
        if healthy {
            self.failures = 0;
            self.since = None;
            return None;
        }
        let since = *self.since.get_or_insert(now);
        self.failures += 1;
        if self.failures >= self.max {
            Some(now.saturating_duration_since(since))
        } else {
            None
        }
    }
}

/// One probe: can a read connection be locked, and does a trivial query run?
fn probe(state: &AppState) -> Result<(), String> {
    let db = state.reader_db().clone();
    match db.try_lock() {
        Ok(guard) => match guard
            .conn()
            .query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
        {
            Ok(_) => Ok(()),
            Err(e) => Err(format!("query failed: {e}")),
        },
        Err(TryLockError::WouldBlock) => Err("read connection busy".to_string()),
        Err(TryLockError::Poisoned(_)) => Err("database lock poisoned".to_string()),
    }
}

pub fn spawn_watchdog(state: AppState) {
    let cfg = state.config.watchdog.clone();
    if !cfg.enabled {
        info!("DB watchdog disabled ([watchdog] enabled=false)");
        return;
    }
    let interval = Duration::from_secs(cfg.interval_seconds.max(5));
    let max_failures = cfg.max_failures.max(1);
    info!(
        "Starting DB watchdog (interval={}s, max_failures={})",
        interval.as_secs(),
        max_failures
    );
    tokio::spawn(async move {
        let mut counter = TripCounter::new(max_failures);
        let mut ticker = tokio::time::interval(interval);
        ticker.tick().await; // skip the immediate tick
        loop {
            ticker.tick().await;
            let result = probe(&state);
            if let Err(reason) = &result {
                let phase = state
                    .ingestion
                    .try_lock()
                    .map(|g| g.phase.clone())
                    .unwrap_or_default();
                warn!(
                    "DB watchdog: probe failed ({}/{}) - {} (ingestion phase={:?})",
                    counter.failures + 1,
                    max_failures,
                    reason,
                    phase
                );
            }
            if let Some(held) = counter.record(result.is_ok(), Instant::now()) {
                let ingestion = state
                    .ingestion
                    .try_lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                error!(
                    "DB watchdog: database unresponsive for {}s ({} consecutive failed probes, ingestion active={}, phase={:?}) - exiting with code {} for a supervisor restart",
                    held.as_secs(),
                    max_failures,
                    ingestion.active,
                    ingestion.phase,
                    WATCHDOG_EXIT_CODE
                );
                std::process::exit(WATCHDOG_EXIT_CODE);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trips_after_max_consecutive_failures() {
        let mut c = TripCounter::new(3);
        let t0 = Instant::now();
        assert_eq!(c.record(false, t0), None);
        assert_eq!(c.record(false, t0 + Duration::from_secs(60)), None);
        assert_eq!(
            c.record(false, t0 + Duration::from_secs(120)),
            Some(Duration::from_secs(120))
        );
    }

    #[test]
    fn a_healthy_probe_resets_the_counter() {
        let mut c = TripCounter::new(3);
        let t0 = Instant::now();
        assert_eq!(c.record(false, t0), None);
        assert_eq!(c.record(false, t0 + Duration::from_secs(60)), None);
        assert_eq!(c.record(true, t0 + Duration::from_secs(90)), None);
        assert_eq!(c.record(false, t0 + Duration::from_secs(120)), None);
        assert_eq!(c.record(false, t0 + Duration::from_secs(180)), None);
        assert_eq!(
            c.record(false, t0 + Duration::from_secs(240)),
            Some(Duration::from_secs(120))
        );
    }

    #[test]
    fn max_failures_is_at_least_one() {
        let mut c = TripCounter::new(0);
        assert!(c.record(false, Instant::now()).is_some());
    }
}
