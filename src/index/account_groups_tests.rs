use super::*;
use crate::api::chats::{ChatsFilter, list_chats_handler};
use crate::api::global_search::{GlobalSearchQuery, global_search_handler};
use crate::api::people::{PeopleQuery, list_people_handler};
use crate::api::search::search_unified_handler;
use crate::api::search_facets::search_facets_handler;
use crate::api::state::AppState;
use crate::api::stats::{StatsQuery, stats_handler};
use crate::config::AppConfig;
use crate::index::account_tree::build_account_tree;
use crate::index::{ChatSummary, Database, SearchQuery, SearchResult};
use axum::body::to_bytes;
use axum::extract::{Query, State};
use axum::http::Method;
use axum::response::IntoResponse;

fn seed_account(db: &Database, acct: &str, count: i64) {
    db.conn()
        .execute(
            "INSERT OR IGNORE INTO sources (id, name) VALUES ('uback', 'uback')",
            [],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT OR IGNORE INTO accounts (id, name, source_id) VALUES (?1, ?1, 'uback')",
            [acct],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT OR IGNORE INTO contacts (id, source_id, account_id, remote_id, display_name)
             VALUES (?1, 'uback', ?2, ?1, 'Sender')",
            rusqlite::params![format!("c_{acct}"), acct],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT OR IGNORE INTO conversations (id, source_id, account_id, remote_id, name, is_group)
             VALUES (?1, 'uback', ?2, ?1, 'Hello Chat', 0)",
            rusqlite::params![format!("chat_{acct}"), acct],
        )
        .unwrap();
    for i in 0..count {
        let mid = format!("{acct}_m{i}");
        db.conn()
            .execute(
                "INSERT INTO messages (id, source_id, account_id, conversation_id, sender_id, timestamp, body, eml_path, content_hash)
                 VALUES (?1, 'uback', ?2, ?3, ?4, 1700000000, 'hello world', ?5, ?6)",
                rusqlite::params![
                    mid,
                    acct,
                    format!("chat_{acct}"),
                    format!("c_{acct}"),
                    format!("mail/{acct}_{i}.eml"),
                    format!("hash_{acct}_{i}"),
                ],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO messages_fts (message_id, conversation_name, sender_name, body, attachment_filenames, metadata_text)
                 VALUES (?1, 'Chat', 'Sender', 'hello world', '', '')",
                [&mid],
            )
            .unwrap();
    }
}

#[test]
fn test_sync_and_recursive_resolution_with_repeated_leaves() {
    let db = Database::in_memory().unwrap();
    seed_account(&db, "alex_phone", 3);
    seed_account(&db, "shared_tablet", 2);
    seed_account(&db, "carolina_phone", 5);
    seed_account(&db, "extra_acct", 1);

    let groups = vec![
        AccountGroupConfig {
            id: "family".into(),
            name: "Family".into(),
            parent_id: None,
            members: vec![],
        },
        AccountGroupConfig {
            id: "alex".into(),
            name: "Alex".into(),
            parent_id: Some("family".into()),
            members: vec!["alex_phone".into(), "shared_tablet".into()],
        },
        AccountGroupConfig {
            id: "carolina".into(),
            name: "Carolina".into(),
            parent_id: Some("family".into()),
            members: vec!["carolina_phone".into(), "shared_tablet".into()],
        },
    ];
    sync_account_groups(db.conn(), &groups).unwrap();

    assert_eq!(resolve_account_scope(db.conn(), &[], None).unwrap(), None);
    assert_eq!(
        resolve_account_scope(db.conn(), &[], Some("all")).unwrap(),
        None
    );

    assert_eq!(
        resolve_account_scope(db.conn(), &[], Some("alex_phone")).unwrap(),
        Some(vec!["alex_phone".into()])
    );

    assert_eq!(
        resolve_account_scope(db.conn(), &[], Some("alex")).unwrap(),
        Some(vec!["alex_phone".into(), "shared_tablet".into()])
    );

    assert_eq!(
        resolve_account_scope(db.conn(), &[], Some("family")).unwrap(),
        Some(vec![
            "alex_phone".into(),
            "carolina_phone".into(),
            "shared_tablet".into()
        ])
    );

    let tree = build_account_tree(db.conn(), &BTreeMap::new(), &[]).unwrap();
    assert_eq!(tree.len(), 2);
    assert_eq!(tree[0].id, "family");
    assert_eq!(tree[0].message_count, 10);
    assert_eq!(tree[0].chat_count, 3);
    assert_eq!(tree[0].children.len(), 2);
    assert_eq!(tree[0].children[0].message_count, 5);
    assert_eq!(tree[0].children[1].message_count, 7);
    assert_eq!(tree[1].id, "extra_acct");
}

#[test]
fn test_config_overlay_works_without_db_sync_and_cycle_safe() {
    let db = Database::in_memory().unwrap();
    seed_account(&db, "a1", 2);
    let groups = vec![
        AccountGroupConfig {
            id: "g1".into(),
            name: "G1".into(),
            parent_id: Some("g2".into()),
            members: vec!["a1".into()],
        },
        AccountGroupConfig {
            id: "g2".into(),
            name: "G2".into(),
            parent_id: Some("g1".into()),
            members: vec![],
        },
    ];
    let scope = resolve_account_scope(db.conn(), &groups, Some("g1")).unwrap();
    assert_eq!(scope, Some(vec!["a1".into()]));
}

#[tokio::test]
async fn test_recursive_group_queries_across_all_api_handlers() {
    let db = Database::in_memory().unwrap();
    seed_account(&db, "alex_phone", 3);
    seed_account(&db, "shared_tablet", 2);
    seed_account(&db, "carolina_phone", 5);

    let mut cfg = AppConfig::default();
    cfg.accounts.groups = vec![
        AccountGroupConfig {
            id: "alex".into(),
            name: "Alex".into(),
            parent_id: None,
            members: vec!["alex_phone".into(), "shared_tablet".into()],
        },
        AccountGroupConfig {
            id: "carolina".into(),
            name: "Carolina".into(),
            parent_id: None,
            members: vec!["carolina_phone".into(), "shared_tablet".into()],
        },
    ];
    let state = AppState::new(db, std::env::temp_dir(), cfg);

    // 1. /v1/stats?account=alex -> 3 + 2 = 5 messages across 2 chats
    let stats_resp = stats_handler(
        State(state.clone()),
        Query(StatsQuery {
            account: Some("alex".into()),
            ..Default::default()
        }),
    )
    .await
    .into_response();
    let stats: serde_json::Value =
        serde_json::from_slice(&to_bytes(stats_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(stats["total_messages"], 5);
    assert_eq!(stats["total_chats"], 2);

    // 2. /v1/chats?account=alex -> 2 chats
    let chats_resp = list_chats_handler(
        State(state.clone()),
        Query(ChatsFilter {
            account: Some("alex".into()),
            ..Default::default()
        }),
    )
    .await
    .unwrap()
    .into_response();
    let chats: Vec<ChatSummary> =
        serde_json::from_slice(&to_bytes(chats_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(chats.len(), 2);

    // 3. /v1/search?query=hello&account=carolina -> 5 + 2 = 7 messages
    let search_resp = search_unified_handler(
        Method::GET,
        State(state.clone()),
        Query(SearchQuery {
            query: "hello".into(),
            account: Some("carolina".into()),
            ..Default::default()
        }),
        axum::body::Bytes::new(),
    )
    .await
    .unwrap()
    .into_response();
    let msgs: Vec<SearchResult> =
        serde_json::from_slice(&to_bytes(search_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(msgs.len(), 7);

    // 4. /v1/search/facets?query=hello&account=alex -> 5 matches
    let facets_resp = search_facets_handler(
        State(state.clone()),
        Query(SearchQuery {
            query: "hello".into(),
            account: Some("alex".into()),
            ..Default::default()
        }),
    )
    .await
    .unwrap()
    .into_response();
    let facets: serde_json::Value =
        serde_json::from_slice(&to_bytes(facets_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(facets["total_matches"], 5);

    // 5. /v1/search/global?query=hello&account=alex -> 5 msgs, 2 chats
    let global_resp = global_search_handler(
        State(state.clone()),
        Query(GlobalSearchQuery {
            query: "hello".into(),
            account: Some("alex".into()),
            ..Default::default()
        }),
    )
    .await
    .unwrap()
    .into_response();
    let global: serde_json::Value =
        serde_json::from_slice(&to_bytes(global_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(global["messages"].as_array().unwrap().len(), 5);
    assert_eq!(global["chats"].as_array().unwrap().len(), 2);

    // 6. /v1/people?account=alex -> 2 contacts
    let people_resp = list_people_handler(
        State(state),
        Query(PeopleQuery {
            account: Some("alex".into()),
            ..Default::default()
        }),
    )
    .await
    .unwrap()
    .into_response();
    let people: serde_json::Value =
        serde_json::from_slice(&to_bytes(people_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(people.as_array().unwrap().len(), 2);
}
