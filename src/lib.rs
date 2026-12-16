pub mod adapters;
pub mod api;
pub mod cli;
pub mod config;
pub mod index;
pub mod mcp;
pub mod models;
pub mod storage;
pub mod sync;

use crate::cli::{Cli, execute_command};
use anyhow::Result;
use clap::Parser;

pub async fn run_app() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(tracing_subscriber::EnvFilter::new(cli.log_filter()))
        .init();
    // Earliest possible log line: if startup hangs, this shows the process really
    // began (and with which arguments) before any config/DB work happens.
    tracing::info!(
        "mymessages v{} starting (pid={}, args={:?})",
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
        std::env::args_os().skip(1).collect::<Vec<_>>()
    );
    let command = cli.command;
    tracing::debug!("CLI parsed; dispatching command");
    execute_command(command).await
}
