use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

pub const DEFAULT_GITHUB_REPO: &str = "rodvieirasilva/mymessages";
pub const DEFAULT_GITHUB_API: &str = "https://api.github.com";

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct UpdateStatus {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub release_url: String,
    pub repo_url: String,
}

impl UpdateStatus {
    pub fn current_only(repo: &str) -> Self {
        let cur = env!("CARGO_PKG_VERSION").to_string();
        let repo_url = format!("https://github.com/{}", repo);
        let release_url = format!("{}/releases/tag/v{}", repo_url, cur);
        Self {
            current_version: cur,
            latest_version: None,
            update_available: false,
            release_url,
            repo_url,
        }
    }
}

pub fn parse_semver(v: &str) -> Option<(u64, u64, u64)> {
    let clean = v.trim().trim_start_matches('v').split('-').next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

/// Optional debug-only override (`MYMESSAGES_DEBUG_FORCE_LATEST_VERSION`) for E2E testing.
#[cfg(any(debug_assertions, feature = "debug-tools"))]
pub fn debug_forced_latest_version() -> Option<String> {
    std::env::var("MYMESSAGES_DEBUG_FORCE_LATEST_VERSION")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(not(any(debug_assertions, feature = "debug-tools")))]
pub fn debug_forced_latest_version() -> Option<String> {
    None
}

pub fn is_running_in_docker() -> bool {
    std::env::var("MYMESSAGES_IN_DOCKER")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
        || Path::new("/.dockerenv").exists()
}

fn fetch_latest_release(repo: &str, api_base: &str, timeout_secs: u64) -> Result<GitHubRelease> {
    let url = format!(
        "{}/repos/{}/releases/latest",
        api_base.trim_end_matches('/'),
        repo
    );
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout_secs.max(1)))
        .build();
    let resp = agent
        .get(&url)
        .set(
            "User-Agent",
            concat!("mymessages/", env!("CARGO_PKG_VERSION")),
        )
        .set("Accept", "application/vnd.github+json")
        .call()
        .with_context(|| format!("Failed to fetch latest release from {}", url))?;
    let rel: GitHubRelease = resp.into_json().context("Invalid GitHub release JSON")?;
    Ok(rel)
}

/// Check GitHub Releases (or debug override) and return an `UpdateStatus` (default 5s timeout).
pub fn check_for_update(
    repo: &str,
    api_base: Option<&str>,
    current_override: Option<&str>,
) -> Result<UpdateStatus> {
    check_for_update_with_timeout(repo, api_base, current_override, 5)
}

/// Check GitHub Releases (or debug override) with a configurable HTTP timeout.
pub fn check_for_update_with_timeout(
    repo: &str,
    api_base: Option<&str>,
    current_override: Option<&str>,
    timeout_secs: u64,
) -> Result<UpdateStatus> {
    let cur = current_override.unwrap_or(env!("CARGO_PKG_VERSION"));
    let repo_url = format!("https://github.com/{}", repo);

    if let Some(forced) = debug_forced_latest_version() {
        let latest = forced.trim_start_matches('v').to_string();
        let avail = is_newer_version(cur, &latest);
        return Ok(UpdateStatus {
            current_version: cur.to_string(),
            latest_version: Some(latest.clone()),
            update_available: avail,
            release_url: format!("{}/releases/tag/v{}", repo_url, latest),
            repo_url,
        });
    }

    let base = api_base
        .map(|s| s.to_string())
        .or_else(|| std::env::var("MYMESSAGES_UPDATE_API_URL").ok())
        .unwrap_or_else(|| DEFAULT_GITHUB_API.to_string());
    let rel = fetch_latest_release(repo, &base, timeout_secs)?;
    let latest = rel.tag_name.trim_start_matches('v').to_string();
    let avail = is_newer_version(cur, &latest);
    let release_url = rel
        .html_url
        .unwrap_or_else(|| format!("{}/releases/tag/v{}", repo_url, latest));
    Ok(UpdateStatus {
        current_version: cur.to_string(),
        latest_version: Some(latest),
        update_available: avail,
        release_url,
        repo_url,
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn parse_checksum_for_asset(checksums_text: &str, asset_name: &str) -> Option<String> {
    for line in checksums_text.lines() {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        if file == asset_name || file.ends_with(&format!("/{}", asset_name)) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Extract a named file from a `.tar.gz` archive in pure Rust (POSIX ustar).
pub fn extract_file_from_tar_gz(archive_bytes: &[u8], target_name: &str) -> Result<Vec<u8>> {
    let mut gz = GzDecoder::new(archive_bytes);
    let mut tar_data = Vec::new();
    gz.read_to_end(&mut tar_data)
        .context("Failed to decompress .tar.gz archive")?;

    let mut pos = 0usize;
    while pos + 512 <= tar_data.len() {
        let hdr = &tar_data[pos..pos + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = hdr[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = std::str::from_utf8(&hdr[..name_end]).unwrap_or("").trim();
        let size_str = std::str::from_utf8(&hdr[124..136])
            .unwrap_or("")
            .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
        let size = usize::from_str_radix(size_str, 8).unwrap_or(0);
        pos += 512;
        if pos + size > tar_data.len() {
            break;
        }
        let fname = Path::new(name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(name);
        if fname == target_name {
            return Ok(tar_data[pos..pos + size].to_vec());
        }
        let blocks = size.div_ceil(512);
        pos += blocks * 512;
    }
    bail!("Binary '{}' not found inside release archive", target_name)
}

/// Atomically replace `target_exe` with `new_binary_bytes`, verifying optional SHA-256 first.
pub fn replace_binary_from_tar_gz(
    archive_bytes: &[u8],
    binary_name: &str,
    target_exe: &Path,
    expected_sha256: Option<&str>,
) -> Result<()> {
    if let Some(expected) = expected_sha256 {
        let actual = sha256_hex(archive_bytes);
        if !actual.eq_ignore_ascii_case(expected) {
            bail!(
                "SHA-256 mismatch for release archive (expected {}, got {})",
                expected,
                actual
            );
        }
    }
    let bin_bytes = extract_file_from_tar_gz(archive_bytes, binary_name)?;
    let tmp_path = target_exe.with_extension("new");
    fs::write(&tmp_path, &bin_bytes)
        .with_context(|| format!("Failed to write staged binary {:?}", tmp_path))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o755))?;
    }

    #[cfg(windows)]
    {
        let old_path = target_exe.with_extension("exe.old");
        let _ = fs::remove_file(&old_path);
        if target_exe.exists() {
            fs::rename(target_exe, &old_path)?;
        }
    }

    fs::rename(&tmp_path, target_exe)
        .with_context(|| format!("Failed to replace binary {:?}", target_exe))?;
    Ok(())
}

pub fn run_update_command(
    check_only: bool,
    repo: Option<String>,
    api_url: Option<String>,
    target_exe_override: Option<&Path>,
) -> Result<()> {
    run_update_command_with_timeouts(check_only, repo, api_url, target_exe_override, 5, 60)
}

pub fn run_update_command_with_timeouts(
    check_only: bool,
    repo: Option<String>,
    api_url: Option<String>,
    target_exe_override: Option<&Path>,
    check_timeout_secs: u64,
    download_timeout_secs: u64,
) -> Result<()> {
    let repo_str = repo.unwrap_or_else(|| DEFAULT_GITHUB_REPO.to_string());
    let status =
        check_for_update_with_timeout(&repo_str, api_url.as_deref(), None, check_timeout_secs)?;

    if !status.update_available {
        println!(
            "mymessages v{} is already up to date ({}).",
            status.current_version, status.release_url
        );
        return Ok(());
    }

    let latest = status.latest_version.as_deref().unwrap_or("unknown");
    println!(
        "Update available: v{} -> v{} ({})",
        status.current_version, latest, status.release_url
    );
    if check_only {
        return Ok(());
    }
    if is_running_in_docker() {
        println!(
            "Running inside Docker — update with: docker pull ghcr.io/{}:latest",
            repo_str
        );
        return Ok(());
    }

    let base = api_url
        .or_else(|| std::env::var("MYMESSAGES_UPDATE_API_URL").ok())
        .unwrap_or_else(|| DEFAULT_GITHUB_API.to_string());
    let rel = fetch_latest_release(&repo_str, &base, check_timeout_secs)?;
    let (asset_suffix, bin_name) = if cfg!(windows) {
        ("windows-x86_64.zip", "mymessages.exe")
    } else {
        ("linux-x86_64.tar.gz", "mymessages")
    };
    let asset = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with(asset_suffix))
        .with_context(|| format!("No release asset matching *{} found", asset_suffix))?;

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(download_timeout_secs.max(1)))
        .build();
    let mut archive_bytes = Vec::new();
    agent
        .get(&asset.browser_download_url)
        .set(
            "User-Agent",
            concat!("mymessages/", env!("CARGO_PKG_VERSION")),
        )
        .call()?
        .into_reader()
        .read_to_end(&mut archive_bytes)?;

    let expected_sha = rel
        .assets
        .iter()
        .find(|a| a.name.contains("checksums") && a.name.ends_with(".txt"))
        .and_then(|cs| agent.get(&cs.browser_download_url).call().ok())
        .and_then(|r| r.into_string().ok())
        .and_then(|txt| parse_checksum_for_asset(&txt, &asset.name));

    let current_exe = match target_exe_override {
        Some(p) => p.to_path_buf(),
        None => std::env::current_exe().context("Cannot locate current executable")?,
    };
    replace_binary_from_tar_gz(
        &archive_bytes,
        bin_name,
        &current_exe,
        expected_sha.as_deref(),
    )?;
    println!("Successfully updated mymessages to v{}!", latest);
    Ok(())
}
