//! Lifecycle tests for the serve command (startup, static serving, graceful shutdown).

use super::*;
use crate::config::{AccountGroupConfig, AppConfig, StorageEntry};
use std::io::Read;
use std::net::TcpListener;
use std::time::Duration;

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn write_cfg(dir: &std::path::Path, port: u16, mutate: impl FnOnce(&mut AppConfig)) -> PathBuf {
    let mut cfg = AppConfig::default();
    cfg.server.host = "127.0.0.1".into();
    cfg.server.port = port;
    cfg.server.check_for_updates = false;
    cfg.adapters.evolution.enabled = false;
    cfg.adapters.waha.enabled = false;
    cfg.adapters.folder = None;
    cfg.adapters.uback = None;
    cfg.adapters.waxum = None;
    cfg.adapters.telegram = None;
    cfg.storages = vec![
        StorageEntry::new_maildir("maildir", dir.join("mail")),
        StorageEntry::new_sqlite("sqlite", dir.join("messages.sqlite3")),
    ];
    mutate(&mut cfg);
    let path = dir.join("mymessages.toml");
    cfg.save_to_file(&path).unwrap();
    path
}

fn get(port: u16, path: &str) -> Option<(u16, String)> {
    let resp = ureq::get(&format!("http://127.0.0.1:{}{}", port, path)).call();
    match resp {
        Ok(r) => {
            let mut body = String::new();
            r.into_reader().read_to_string(&mut body).ok()?;
            Some((200, body))
        }
        Err(ureq::Error::Status(code, r)) => {
            let mut body = String::new();
            let _ = r.into_reader().read_to_string(&mut body);
            Some((code, body))
        }
        Err(_) => None,
    }
}

fn wait_ready(port: u16) -> bool {
    for _ in 0..200 {
        if let Some((200, _)) = get(port, "/v1/chats") {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_serve_lifecycle_static_files_and_graceful_shutdown() {
    let dir = std::env::temp_dir().join(format!("mymessages_serve_static_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("web")).unwrap();
    fs::write(dir.join("web/index.html"), "<html>embedded-spa</html>").unwrap();
    fs::write(dir.join("web/app.js"), "console.log('app')").unwrap();
    let port = free_port();
    let cfg_path = write_cfg(&dir, port, |cfg| {
        cfg.server.static_dir = Some(dir.join("web"));
        cfg.accounts
            .aliases
            .insert("acct_a".into(), "Account A".into());
        cfg.accounts.groups.push(AccountGroupConfig {
            id: "grp".into(),
            name: "Group".into(),
            parent_id: None,
            members: vec!["acct_a".into()],
        });
    });

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(run_serve_command_with_shutdown(
        Some(cfg_path),
        None,
        None,
        Some(dir.clone()),
        false,
        async move {
            let _ = rx.await;
        },
    ));

    assert!(wait_ready(port), "server did not become ready");
    let (status, body) = get(port, "/v1/accounts").unwrap();
    assert_eq!(status, 200, "{body}");
    // Unknown SPA route falls back to index.html from static_dir.
    let (status, body) = get(port, "/some/spa/route").unwrap();
    assert_eq!(status, 200);
    assert!(body.contains("embedded-spa"), "{body}");
    // Real static file is served as-is.
    let (status, body) = get(port, "/app.js").unwrap();
    assert_eq!(status, 200);
    assert!(body.contains("console.log"), "{body}");

    tx.send(()).unwrap();
    handle.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_serve_readonly_memory_mode_embedded_assets() {
    let dir = std::env::temp_dir().join(format!("mymessages_serve_mem_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let port = free_port();
    let cfg_path = write_cfg(&dir, port, |cfg| {
        cfg.server.readonly = true;
        cfg.ingestion.memory_mode = true;
        cfg.ingestion.disk_sync_interval_seconds = 5;
        cfg.search.vector.enabled = false;
    });

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(run_serve_command_with_shutdown(
        Some(cfg_path),
        Some(port),
        Some("127.0.0.1".into()),
        Some(dir.clone()),
        true,
        async move {
            let _ = rx.await;
        },
    ));

    assert!(wait_ready(port), "server did not become ready");
    let (status, body) = get(port, "/health").unwrap();
    assert_eq!(status, 200);
    assert!(body.contains("\"status\""), "{body}");
    // No static_dir -> embedded UI assets serve index.html for unknown paths.
    let (status, _) = get(port, "/").unwrap();
    assert_eq!(status, 200);

    tx.send(()).unwrap();
    handle.await.unwrap().unwrap();
    // memory_mode flushes the RAM DB to disk on shutdown.
    assert!(dir.join("messages.sqlite3").exists());

    let _ = fs::remove_dir_all(&dir);
}
