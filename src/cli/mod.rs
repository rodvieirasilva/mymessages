pub mod adapter_cmd;
pub mod handlers;
pub mod history_poller;
pub mod maintenance;
pub mod metadata_backfill;
pub mod serve;
pub mod uback_poller;
pub mod update;
pub mod watchdog;

use clap::{Parser, Subcommand};
use std::path::PathBuf;

pub use handlers::execute_command;

#[derive(Parser, Debug)]
#[command(
    name = "mymessages",
    version = concat!(env!("CARGO_PKG_VERSION"), " (", env!("MYMESSAGES_BUILD_TIME"), " · ", env!("MYMESSAGES_GIT_SHA"), ")"),
    long_version = concat!(
        env!("CARGO_PKG_VERSION"), " (", env!("MYMESSAGES_BUILD_TIME"), " · ", env!("MYMESSAGES_GIT_SHA"), ")\n",
        "https://github.com/rodvieirasilva/mymessages"
    ),
    about = "Local-first personal messaging vault and search engine"
)]
pub struct Cli {
    /// Suppress non-error output.
    #[arg(short, long, global = true)]
    pub quiet: bool,

    /// Verbose (debug) logging to stderr.
    #[arg(short, long, global = true)]
    pub verbose: bool,

    /// Disable ANSI colors and interactive formatting.
    #[arg(long, global = true)]
    pub no_color: bool,

    /// Explicit log level (silent|error|warn|info|debug|trace); overrides -q/-v.
    #[arg(long, global = true, env = "MYMESSAGES_LOG_LEVEL")]
    pub log_level: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

impl Cli {
    /// Effective tracing filter from `--log-level` > `--quiet`/`--verbose` > `RUST_LOG` > `info`.
    pub fn log_filter(&self) -> String {
        if let Some(level) = &self.log_level {
            return level.clone();
        }
        if self.quiet {
            return "error".to_string();
        }
        if self.verbose {
            return "debug".to_string();
        }
        std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string())
    }
}

#[derive(Subcommand, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Commands {
    /// Start the background daemon, webhook receiver, and web server
    Serve {
        #[arg(short, long, env = "MYMESSAGES_CONFIG")]
        config: Option<PathBuf>,

        #[arg(short, long, env = "MYMESSAGES_PORT")]
        port: Option<u16>,

        #[arg(long, env = "MYMESSAGES_HOST")]
        host: Option<String>,

        #[arg(short, long, env = "MYMESSAGES_DATA_DIR")]
        data_dir: Option<PathBuf>,

        /// Run in strict read-only mode (disables all pollers, webhooks, and background embeddings)
        #[arg(long, env = "MYMESSAGES_READONLY")]
        readonly: bool,
    },

    /// Search indexed messages from the command line
    Search {
        query: String,

        #[arg(short, long)]
        config: Option<PathBuf>,

        #[arg(short, long)]
        source: Option<String>,

        /// Comma-separated list of sources (e.g. whatsapp,folder)
        #[arg(long)]
        sources: Option<String>,

        #[arg(short, long)]
        account: Option<String>,

        /// Comma-separated list of account or group IDs
        #[arg(long)]
        accounts: Option<String>,

        #[arg(long)]
        chat: Option<String>,

        /// Comma-separated list of conversation IDs or remote JIDs
        #[arg(long)]
        chat_ids: Option<String>,

        /// Comma-separated list of sender contact IDs
        #[arg(long)]
        sender_ids: Option<String>,

        #[arg(long)]
        has_media: Option<bool>,

        #[arg(long)]
        media_type: Option<String>,

        /// Comma-separated list of media types (e.g. image,document)
        #[arg(long)]
        media_types: Option<String>,

        #[arg(long)]
        from_date: Option<String>,

        #[arg(long)]
        to_date: Option<String>,

        /// Search mode: keyword (default), hybrid, or semantic
        #[arg(long)]
        mode: Option<String>,

        /// Override max FTS5 candidates before timestamp sort
        #[arg(long)]
        fts_candidate_limit: Option<usize>,

        /// Override top-K vector similarity results
        #[arg(long)]
        vector_top_k: Option<usize>,

        /// Override Pass 1 embedding scan cap (0 = unlimited)
        #[arg(long)]
        vector_scan_limit: Option<usize>,

        /// Override RRF hybrid vector weight (0.0-1.0)
        #[arg(long)]
        hybrid_weight: Option<f32>,

        /// Attach +/-N surrounding messages from the same chat inline (max 10)
        #[arg(long)]
        context_messages: Option<usize>,

        /// Output results as JSON
        #[arg(long, default_value_t = false)]
        json: bool,

        #[arg(short, long, default_value_t = 20)]
        limit: usize,

        #[arg(long, default_value_t = 0)]
        offset: usize,
    },

    /// Reindex vault from a designated source of truth
    Reindex {
        #[arg(short, long)]
        config: Option<PathBuf>,

        /// Source of truth to read from: 'maildir' or a folder path
        #[arg(long, default_value = "maildir")]
        from: String,

        /// Destination storage target
        #[arg(long, default_value = "db")]
        to: String,
    },

    /// Manage and inspect ingestion adapters
    Adapter {
        #[command(subcommand)]
        command: AdapterCommands,
    },

    /// Manage and inspect configured storage targets
    Storage {
        #[command(subcommand)]
        command: StorageCommands,
    },

    /// Run the Model Context Protocol (MCP) server over stdio for AI assistants
    Mcp {
        #[arg(short, long)]
        config: Option<PathBuf>,

        #[arg(short, long)]
        data_dir: Option<PathBuf>,
    },

    /// Show summary statistics of the vault
    Stats {
        #[arg(short, long)]
        config: Option<PathBuf>,
    },

    /// Check for updates or self-update the mymessages binary from GitHub Releases
    Update {
        /// Only check if a newer version is available without installing
        #[arg(long, default_value_t = false)]
        check: bool,

        /// GitHub repository in owner/name format (defaults to config or rodvieirasilva/mymessages)
        #[arg(long)]
        repo: Option<String>,

        /// Override GitHub API base URL (useful for testing or mirrors)
        #[arg(long, env = "MYMESSAGES_UPDATE_API_URL")]
        api_url: Option<String>,

        /// Optional config file path to load update_repo and timeout defaults
        #[arg(short, long)]
        config: Option<PathBuf>,

        /// Override HTTP download timeout in seconds
        #[arg(long)]
        timeout: Option<u64>,
    },

    /// Repair stored message timestamps that were captured in milliseconds
    RepairTimestamps {
        #[arg(short, long, env = "MYMESSAGES_CONFIG")]
        config: Option<PathBuf>,

        /// Only report how many rows would change
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },

    /// Delete messages that are only copies of WhatsApp reaction emojis
    PruneReactions {
        #[arg(short, long, env = "MYMESSAGES_CONFIG")]
        config: Option<PathBuf>,

        /// Only report how many messages would be deleted
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },

    /// Merge one conversation into another (moves messages, removes the empty chat)
    MergeChat {
        /// Conversation id to move messages from
        from: String,
        /// Conversation id to move messages into
        to: String,

        #[arg(short, long, env = "MYMESSAGES_CONFIG")]
        config: Option<PathBuf>,

        /// Only report how many messages would move
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },

    /// Heal waxum replies/reactions from waxum's chat store for recent messages
    HealWaxum {
        #[arg(short, long, env = "MYMESSAGES_CONFIG")]
        config: Option<PathBuf>,

        /// Window in days (default 30)
        #[arg(long)]
        days: Option<u64>,

        /// Only this chat JID (e.g. a group that is not in the recent window)
        #[arg(long)]
        chat: Option<String>,

        /// Only this message id
        #[arg(long)]
        message_id: Option<String>,
    },

    /// Print shell completions to stdout
    Completions {
        /// Shell to generate completions for
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },

    /// Print the man page to stdout
    Man,

    /// Backfill metadata (reactions, stars, edits, quotes...) for already indexed messages
    BackfillMetadata {
        #[arg(short, long, env = "MYMESSAGES_CONFIG")]
        config: Option<PathBuf>,

        /// Only report how many messages would be updated
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },

    /// Merge conversations split by WhatsApp LIDs into their phone-number chat
    RepairLidChats {
        #[arg(short, long, env = "MYMESSAGES_CONFIG")]
        config: Option<PathBuf>,

        /// Only report what would be merged
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum AdapterCommands {
    /// List all configured adapters and their status
    List {
        #[arg(short, long)]
        config: Option<PathBuf>,
    },

    /// Run an adapter to ingest messages
    Run {
        /// Adapter name: 'folder', 'uback', 'waxum' or 'telegram'
        name: String,

        #[arg(short, long)]
        config: Option<PathBuf>,

        /// Custom path for folder or uback adapter
        #[arg(long)]
        path: Option<PathBuf>,

        /// Credentials file with WHATSAPP_64DIGI_<account> keys (defaults to ~/.credentials)
        #[arg(long, env = "MYMESSAGES_CREDENTIALS_FILE")]
        credentials: Option<PathBuf>,

        /// Limit ingestion to a single account name
        #[arg(long)]
        account: Option<String>,

        /// Index UBack media files even when no msgstore database is present yet
        #[arg(long, default_value_t = false)]
        index_media_without_db: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum StorageCommands {
    /// List all configured storage targets
    List {
        #[arg(short, long)]
        config: Option<PathBuf>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_log_filter_precedence() {
        let parse = |args: &[&str]| Cli::parse_from(args);
        assert_eq!(
            parse(&["mymessages", "stats"]).log_filter(),
            std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into())
        );
        assert_eq!(parse(&["mymessages", "-q", "stats"]).log_filter(), "error");
        assert_eq!(
            parse(&["mymessages", "--verbose", "stats"]).log_filter(),
            "debug"
        );
        assert_eq!(
            parse(&["mymessages", "-q", "-v", "--log-level", "trace", "stats"]).log_filter(),
            "trace"
        );
        assert!(parse(&["mymessages", "--no-color", "stats"]).no_color);
    }

    #[test]
    fn test_cli_parsing() {
        let cli = Cli::parse_from(["mymessages", "serve", "--port", "9000"]);
        match cli.command {
            Commands::Serve { port, .. } => assert_eq!(port, Some(9000)),
            _ => panic!("Expected serve command"),
        }

        let cli = Cli::parse_from(["mymessages", "storage", "list"]);
        match cli.command {
            Commands::Storage {
                command: StorageCommands::List { .. },
            } => (),
            _ => panic!("Expected storage list command"),
        }

        let cli_search = Cli::parse_from([
            "mymessages",
            "search",
            "invoice",
            "--account",
            "phone_a",
            "--media-type",
            "document",
            "--from-date",
            "2024-01-01",
        ]);
        match cli_search.command {
            Commands::Search {
                query,
                account,
                media_type,
                from_date,
                ..
            } => {
                assert_eq!(query, "invoice");
                assert_eq!(account, Some("phone_a".to_string()));
                assert_eq!(media_type, Some("document".to_string()));
                assert_eq!(from_date, Some("2024-01-01".to_string()));
            }
            _ => panic!("Expected search command"),
        }

        let cli_uback = Cli::parse_from([
            "mymessages",
            "adapter",
            "run",
            "uback",
            "--path",
            "/tmp/backups",
            "--account",
            "phone_a",
        ]);
        match cli_uback.command {
            Commands::Adapter {
                command: AdapterCommands::Run { name, account, .. },
            } => {
                assert_eq!(name, "uback");
                assert_eq!(account.as_deref(), Some("phone_a"));
            }
            _ => panic!("Expected adapter run command"),
        }
    }
}
