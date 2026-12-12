use crate::config::AccountGroupConfig;
use crate::index::account_groups::load_merged_groups;
use crate::index::accounts::{AccountSummary, list_accounts_with_aliases};
use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct AccountTreeNode {
    pub id: String,
    pub node_type: String,
    pub label: String,
    pub account_id: Option<String>,
    pub message_count: i64,
    pub chat_count: i64,
    #[schema(no_recursion)]
    pub children: Vec<AccountTreeNode>,
}

fn build_group_node(
    gid: &str,
    group_map: &BTreeMap<String, AccountGroupConfig>,
    children_map: &BTreeMap<String, Vec<String>>,
    acct_map: &BTreeMap<String, AccountSummary>,
    visited: &mut HashSet<String>,
    grouped_accounts: &mut HashSet<String>,
) -> Option<(AccountTreeNode, BTreeSet<String>)> {
    if !visited.insert(gid.to_string()) {
        return None;
    }
    let g = group_map.get(gid)?;
    let mut children = Vec::new();
    let mut subtree_accounts = BTreeSet::new();

    if let Some(sub_ids) = children_map.get(gid) {
        for sub_id in sub_ids {
            if let Some((child_node, sub_accts)) = build_group_node(
                sub_id,
                group_map,
                children_map,
                acct_map,
                visited,
                grouped_accounts,
            ) {
                subtree_accounts.extend(sub_accts);
                children.push(child_node);
            }
        }
    }

    for aid in &g.members {
        if let Some(summary) = acct_map.get(aid) {
            grouped_accounts.insert(aid.clone());
            subtree_accounts.insert(aid.clone());
            children.push(AccountTreeNode {
                id: summary.id.clone(),
                node_type: "account".into(),
                label: summary.display_name.clone(),
                account_id: Some(summary.id.clone()),
                message_count: summary.message_count,
                chat_count: summary.chat_count,
                children: Vec::new(),
            });
        }
    }
    visited.remove(gid);

    let (message_count, chat_count) = subtree_accounts.iter().fold((0i64, 0i64), |acc, aid| {
        if let Some(s) = acct_map.get(aid) {
            (acc.0 + s.message_count, acc.1 + s.chat_count)
        } else {
            acc
        }
    });

    Some((
        AccountTreeNode {
            id: g.id.clone(),
            node_type: "group".into(),
            label: g.name.clone(),
            account_id: None,
            message_count,
            chat_count,
            children,
        },
        subtree_accounts,
    ))
}

/// Build the hierarchical account TreeView (root groups + any ungrouped leaf accounts).
pub fn build_account_tree(
    conn: &Connection,
    config_aliases: &BTreeMap<String, String>,
    config_groups: &[AccountGroupConfig],
) -> Result<Vec<AccountTreeNode>> {
    let accounts = list_accounts_with_aliases(conn, config_aliases)?;
    let acct_map: BTreeMap<String, AccountSummary> = accounts
        .iter()
        .cloned()
        .map(|a| (a.id.clone(), a))
        .collect();
    let merged = load_merged_groups(conn, config_groups)?;
    let group_map: BTreeMap<String, AccountGroupConfig> =
        merged.iter().map(|g| (g.id.clone(), g.clone())).collect();

    let mut children_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut roots = Vec::new();
    for g in &merged {
        match g
            .parent_id
            .as_deref()
            .filter(|p| group_map.contains_key(*p) && *p != g.id)
        {
            Some(pid) => children_map
                .entry(pid.to_string())
                .or_default()
                .push(g.id.clone()),
            None => roots.push(g.id.clone()),
        }
    }

    let mut grouped = HashSet::new();
    let mut nodes = Vec::new();
    for root_id in roots {
        let mut visited = HashSet::new();
        if let Some((node, _)) = build_group_node(
            &root_id,
            &group_map,
            &children_map,
            &acct_map,
            &mut visited,
            &mut grouped,
        ) {
            nodes.push(node);
        }
    }

    for acct in accounts {
        if !grouped.contains(&acct.id) {
            nodes.push(AccountTreeNode {
                id: acct.id.clone(),
                node_type: "account".into(),
                label: acct.display_name,
                account_id: Some(acct.id),
                message_count: acct.message_count,
                chat_count: acct.chat_count,
                children: Vec::new(),
            });
        }
    }

    Ok(nodes)
}
