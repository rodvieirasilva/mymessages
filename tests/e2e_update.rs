use std::io::Write;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use flate2::Compression;
use flate2::write::GzEncoder;
use http_body_util::BodyExt;
use mymessages::api::{create_router, state::AppState};
use mymessages::cli::update::{
    UpdateStatus, check_for_update, is_newer_version, parse_checksum_for_asset, parse_semver,
    replace_binary_from_tar_gz, run_update_command, sha256_hex,
};
use mymessages::config::AppConfig;
use mymessages::index::Database;
use tower::ServiceExt;

/// Build a valid POSIX ustar `.tar.gz` archive containing a single file.
fn build_tar_gz(filename: &str, content: &[u8]) -> Vec<u8> {
    let mut tar = Vec::new();
    let mut hdr = [0u8; 512];
    hdr[..filename.len()].copy_from_slice(filename.as_bytes());
    hdr[100..108].copy_from_slice(b"0000755\0");
    hdr[108..116].copy_from_slice(b"0000000\0");
    hdr[116..124].copy_from_slice(b"0000000\0");
    let size_oct = format!("{:011o}\0", content.len());
    hdr[124..136].copy_from_slice(size_oct.as_bytes());
    hdr[136..148].copy_from_slice(b"00000000000\0");
    hdr[148..156].copy_from_slice(b"        ");
    hdr[156] = b'0';
    hdr[257..263].copy_from_slice(b"ustar\0");
    hdr[263..265].copy_from_slice(b"00");
    let cksum: u32 = hdr.iter().map(|&b| b as u32).sum();
    let cksum_str = format!("{:06o}\0 ", cksum);
    hdr[148..156].copy_from_slice(cksum_str.as_bytes());

    tar.extend_from_slice(&hdr);
    tar.extend_from_slice(content);
    let rem = content.len() % 512;
    if rem != 0 {
        tar.extend(std::iter::repeat_n(0u8, 512 - rem));
    }
    tar.extend(std::iter::repeat_n(0u8, 1024));

    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&tar).unwrap();
    enc.finish().unwrap()
}

#[test]
fn test_semver_and_checksum_helpers() {
    assert_eq!(parse_semver("v0.5.0"), Some((0, 5, 0)));
    assert_eq!(parse_semver("1.2.3-beta"), Some((1, 2, 3)));
    assert!(is_newer_version("0.5.0", "0.5.1"));
    assert!(is_newer_version("0.5.0", "1.0.0"));
    assert!(!is_newer_version("0.5.0", "0.5.0"));
    assert!(!is_newer_version("0.5.0", "0.4.9"));

    let txt = "deadbeef  mymessages-v9.9.9-linux-x86_64.tar.gz\n";
    assert_eq!(
        parse_checksum_for_asset(txt, "mymessages-v9.9.9-linux-x86_64.tar.gz").as_deref(),
        Some("deadbeef")
    );
}

#[tokio::test]
async fn test_e2e_mock_github_release_self_update_and_sha_check() {
    let new_bin = b"#!/bin/sh\necho mymessages-v9.9.9\n";
    let archive = Arc::new(build_tar_gz("mymessages", new_bin));
    let expected_sha = sha256_hex(&archive);
    let asset_name = "mymessages-v9.9.9-linux-x86_64.tar.gz";
    let checksum_body = format!("{}  {}\n", expected_sha, asset_name);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{}", addr);

    let archive_dl = archive.clone();
    let release_json = serde_json::json!({
        "tag_name": "v9.9.9",
        "html_url": "https://github.com/test/mymessages/releases/tag/v9.9.9",
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": format!("{}/download/{}", base_url, asset_name)
            },
            {
                "name": "checksums-linux.txt",
                "browser_download_url": format!("{}/download/checksums-linux.txt", base_url)
            }
        ]
    });

    let app = Router::new()
        .route(
            "/repos/test/mymessages/releases/latest",
            get(move || {
                let body = release_json.clone();
                async move { axum::Json(body) }
            }),
        )
        .route(
            &format!("/download/{}", asset_name),
            get(move || {
                let bytes = (*archive_dl).clone();
                async move { bytes }
            }),
        )
        .route(
            "/download/checksums-linux.txt",
            get(move || {
                let txt = checksum_body.clone();
                async move { txt }
            }),
        );

    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    // 1. Check for update against local mock server (run in blocking thread since ureq is sync)
    let base_clone = base_url.clone();
    let status = tokio::task::spawn_blocking(move || {
        check_for_update("test/mymessages", Some(&base_clone), Some("0.5.0"))
    })
    .await
    .unwrap()
    .unwrap();
    assert!(status.update_available);
    assert_eq!(status.latest_version.as_deref(), Some("9.9.9"));

    // 2. Verify SHA-256 mismatch is rejected before modifying binary
    let dir = std::env::temp_dir().join(format!("mymessages_e2e_upd_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let fake_exe = dir.join("mymessages");
    std::fs::write(&fake_exe, b"old-binary-v0.5.0").unwrap();

    let bad_err =
        replace_binary_from_tar_gz(&archive, "mymessages", &fake_exe, Some("0000badhash"));
    assert!(bad_err.is_err());
    assert_eq!(std::fs::read(&fake_exe).unwrap(), b"old-binary-v0.5.0");

    // 3. Full self-update flow against mock server replaces fake_exe atomically
    let base_clone2 = base_url.clone();
    let exe_clone = fake_exe.clone();
    tokio::task::spawn_blocking(move || {
        run_update_command(
            false,
            Some("test/mymessages".into()),
            Some(base_clone2),
            Some(&exe_clone),
        )
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(std::fs::read(&fake_exe).unwrap(), new_bin);

    // 4. Verify /v1/bootstrap exposes update_available = true to the Web UI
    let db = Database::in_memory().unwrap();
    let state = AppState::new(db, dir.clone(), AppConfig::default());
    *state.update_status.lock().unwrap() = UpdateStatus {
        current_version: "0.5.0".into(),
        latest_version: Some("9.9.9".into()),
        update_available: true,
        release_url: "https://github.com/test/mymessages/releases/tag/v9.9.9".into(),
        repo_url: "https://github.com/test/mymessages".into(),
    };
    let router = create_router(state, None);
    let resp = router
        .oneshot(
            Request::builder()
                .uri("/v1/bootstrap")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body_bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let v: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(v["update"]["update_available"], true);
    assert_eq!(v["update"]["latest_version"], "9.9.9");

    server_handle.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
