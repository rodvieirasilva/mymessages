use anyhow::Result;
use crate::models::CanonicalMessage;

pub mod evolution;
pub mod folder;
pub mod telegram_mcp;
pub mod uback;
pub mod waha;
pub mod waxum;

pub use evolution::EvolutionApiAdapter;
pub use folder::FolderAdapter;
pub use telegram_mcp::TelegramAdapter;
pub use uback::UbackAdapter;
pub use waha::WahaAdapter;
pub use waxum::WaxumAdapter;

pub trait SourceAdapter: Send + Sync {
    fn source_id(&self) -> &'static str;
    fn parse_webhook(&self, payload: &serde_json::Value) -> Result<Option<CanonicalMessage>>;
}
