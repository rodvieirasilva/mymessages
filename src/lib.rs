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
    execute_command(cli.command).await
}
