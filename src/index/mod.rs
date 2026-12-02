pub mod account_groups;
pub mod account_tree;
pub mod accounts;
pub mod chats;
pub mod db;
pub mod embeddings;
pub mod fts;
pub mod hasher;
pub mod language_data;
pub mod lucene;
pub mod materialized;
pub mod metadata;
pub mod migrations;
pub mod pca;
pub mod phonetic;
pub mod query_dsl;
pub mod reindex;
pub mod search_models;
pub mod stats;
pub mod vector;
pub mod writer;

pub use account_groups::{
    account_ids_json, apply_account_scope_to_query, resolve_account_scope, sync_account_groups,
};
pub use account_tree::{build_account_tree, AccountTreeNode};
pub use accounts::{
    list_accounts, list_accounts_with_aliases, set_account_alias, sync_account_aliases, AccountSummary,
};
pub use chats::{
    get_chat_messages, get_chat_messages_window, list_chats, list_chats_for_accounts,
    list_chats_paginated, ChatSummary,
};
pub use db::Database;
pub use fts::{get_message_attachments, search_compiled, search_messages, AttachmentInfo, SearchQuery, SearchResult};
pub use hasher::{
    hash_to_u64_prefix, is_hash_indexed, load_indexed_hash_prefixes, load_indexed_hashes,
    record_hash,
};
pub use lucene::parse_lucene_string;
pub use query_dsl::{BoolQuery, CompiledQuery, QueryNode, QueryStringClause, RangeClause, SearchRequest};
pub use reindex::{reindex_from_folder, reindex_from_maildir, ReindexReport, ReindexSource, ReindexTarget};
pub use stats::{
    get_vault_stats, get_vault_stats_for_account, get_vault_stats_for_accounts, SourceStats,
    VaultStats,
};
pub use writer::{index_message, index_messages_batch};
