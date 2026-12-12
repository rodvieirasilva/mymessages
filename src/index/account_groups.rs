use crate::config::AccountGroupConfig;
use anyhow::Result;
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Persist configured account groups and memberships into SQLite idempotently.
pub fn sync_account_groups(conn: &Connection, groups: &[AccountGroupConfig]) -> Result<()> {
    for (idx, g) in groups.iter().enumerate() {
        let id = g.id.trim();
        let name = g.name.trim();
        if id.is_empty() || name.is_empty() {
            continue;
        }
        conn.execute(
            "INSERT INTO account_groups (id, name, parent_id, sort_order)
             VALUES (?1, ?2, NULL, ?3)
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 sort_order = excluded.sort_order,
                 updated_at = CURRENT_TIMESTAMP",
            rusqlite::params![id, name, idx as i64],
        )?;
    }
    for g in groups {
        let id = g.id.trim();
        if id.is_empty() {
            continue;
        }
        let parent = g
            .parent_id
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty() && *p != id);
        conn.execute(
            "UPDATE account_groups SET parent_id = ?2, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
            rusqlite::params![id, parent],
        )?;
        conn.execute(
            "DELETE FROM account_group_members WHERE group_id = ?1",
            [id],
        )?;
        for (m_idx, acct) in g.members.iter().enumerate() {
            let acct = acct.trim();
            if acct.is_empty() {
                continue;
            }
            conn.execute(
                "INSERT INTO account_group_members (group_id, account_id, sort_order)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(group_id, account_id) DO UPDATE SET
                     sort_order = excluded.sort_order,
                     updated_at = CURRENT_TIMESTAMP",
                rusqlite::params![id, acct, m_idx as i64],
            )?;
        }
    }
    Ok(())
}

pub(crate) fn load_merged_groups(
    conn: &Connection,
    config_groups: &[AccountGroupConfig],
) -> Result<Vec<AccountGroupConfig>> {
    let mut order: Vec<String> = Vec::new();
    let mut map: BTreeMap<String, AccountGroupConfig> = BTreeMap::new();

    let mut stmt = conn.prepare(
        "SELECT id, name, parent_id FROM account_groups ORDER BY sort_order ASC, name ASC, id ASC",
    )?;
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (id, name, parent_id) = row?;
        order.push(id.clone());
        map.insert(
            id.clone(),
            AccountGroupConfig {
                id,
                name,
                parent_id,
                members: Vec::new(),
            },
        );
    }

    let mut m_stmt = conn.prepare(
        "SELECT group_id, account_id FROM account_group_members ORDER BY sort_order ASC, account_id ASC",
    )?;
    for row in m_stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (gid, aid) = row?;
        if let Some(g) = map.get_mut(&gid)
            && !g.members.contains(&aid)
        {
            g.members.push(aid);
        }
    }

    for cfg in config_groups {
        let id = cfg.id.trim().to_string();
        if id.is_empty() {
            continue;
        }
        if !map.contains_key(&id) {
            order.push(id.clone());
        }
        map.insert(
            id.clone(),
            AccountGroupConfig {
                id,
                name: cfg.name.trim().to_string(),
                parent_id: cfg
                    .parent_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                members: cfg
                    .members
                    .iter()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
            },
        );
    }

    Ok(order.into_iter().filter_map(|id| map.remove(&id)).collect())
}

fn resolve_db_group_members_sql(conn: &Connection, root_id: &str) -> Result<BTreeSet<String>> {
    let mut stmt = conn.prepare(
        "WITH RECURSIVE sub(id, depth) AS (
             SELECT id, 0 FROM account_groups WHERE id = ?1
             UNION ALL
             SELECT g.id, sub.depth + 1 FROM account_groups g
             JOIN sub ON g.parent_id = sub.id
             WHERE sub.depth < 32
         )
         SELECT DISTINCT m.account_id
         FROM account_group_members m
         JOIN sub ON m.group_id = sub.id
         ORDER BY m.account_id ASC",
    )?;
    let ids = stmt
        .query_map([root_id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<BTreeSet<String>>>()?;
    Ok(ids)
}

fn collect_group_descendants(
    group_id: &str,
    children_map: &BTreeMap<String, Vec<String>>,
    group_map: &BTreeMap<String, AccountGroupConfig>,
    visited: &mut HashSet<String>,
    out: &mut BTreeSet<String>,
) {
    if !visited.insert(group_id.to_string()) {
        return;
    }
    if let Some(g) = group_map.get(group_id) {
        for m in &g.members {
            out.insert(m.clone());
        }
    }
    if let Some(kids) = children_map.get(group_id) {
        for kid in kids {
            collect_group_descendants(kid, children_map, group_map, visited, out);
        }
    }
}

/// Resolve an optional account or group selector into leaf account IDs (`None` = all accounts).
pub fn resolve_account_scope(
    conn: &Connection,
    config_groups: &[AccountGroupConfig],
    selector: Option<&str>,
) -> Result<Option<Vec<String>>> {
    let Some(raw) = selector.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if raw.eq_ignore_ascii_case("all") {
        return Ok(None);
    }

    let merged = load_merged_groups(conn, config_groups)?;
    let group_map: BTreeMap<String, AccountGroupConfig> =
        merged.iter().map(|g| (g.id.clone(), g.clone())).collect();

    if group_map.contains_key(raw) {
        let mut children_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for g in &merged {
            if let Some(ref pid) = g.parent_id
                && pid != &g.id
            {
                children_map
                    .entry(pid.clone())
                    .or_default()
                    .push(g.id.clone());
            }
        }
        let mut resolved = resolve_db_group_members_sql(conn, raw).unwrap_or_default();
        if !config_groups.is_empty() {
            resolved.clear();
        }
        let mut visited = HashSet::new();
        collect_group_descendants(raw, &children_map, &group_map, &mut visited, &mut resolved);
        return Ok(Some(resolved.into_iter().collect()));
    }

    Ok(Some(vec![raw.to_string()]))
}

pub fn account_ids_json(ids: Option<&[String]>) -> Option<String> {
    ids.map(|list| serde_json::to_string(list).unwrap_or_else(|_| "[]".into()))
}

pub fn apply_account_scope_to_query(
    conn: &Connection,
    config_groups: &[AccountGroupConfig],
    compiled: &mut crate::index::query_dsl::CompiledQuery,
) -> Result<()> {
    let mut raw_scopes: Vec<String> = Vec::new();
    if let Some(ref acct) = compiled.account {
        raw_scopes.push(acct.clone());
    }
    if let Some(ref list) = compiled.account_ids {
        raw_scopes.extend(list.iter().cloned());
    }
    if raw_scopes.is_empty() {
        return Ok(());
    }
    let mut resolved: Vec<String> = Vec::new();
    for scope in &raw_scopes {
        if let Some(ids) = resolve_account_scope(conn, config_groups, Some(scope.as_str()))? {
            for id in ids {
                if !resolved.contains(&id) {
                    resolved.push(id);
                }
            }
        }
    }
    if resolved.is_empty() {
        compiled.account = None;
        compiled.account_ids = None;
    } else {
        compiled.account_ids = Some(resolved);
    }
    Ok(())
}

#[cfg(test)]
#[path = "account_groups_tests.rs"]
mod tests;
