//! Upstream GitHub Releases updater (zero-secret, works across Windows, macOS,
//! Ubuntu/Debian, and Arch Linux / CachyOS).
//!
//! Checks `https://api.github.com/repos/Zatch07/photon/releases/latest`,
//! compares semantic versions, selects the matching OS installer, verifies the
//! download origin is GitHub, and launches the native installer in one click.
//!
//! Note: For public production distribution, you can also layer Ed25519
//! signature verification via `tauri-plugin-updater`.

use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;

use crate::error::{AppError, AppResult};
use crate::models::{UpdateCheckResult, UpdateInstallResult};
use crate::sidecar::deps;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_API_URL: &str = "https://api.github.com/repos/Zatch07/photon/releases/latest";
pub const RELEASES_LATEST_URL: &str = "https://github.com/Zatch07/photon/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/Zatch07/photon/releases";
const ALLOWED_DOWNLOAD_PREFIXES: &[&str] = &[
    "https://github.com/Zatch07/photon/releases/download/",
    "https://objects.githubusercontent.com/",
];

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

/// Checks GitHub Releases for a newer semantic version than `CURRENT_VERSION`.
pub async fn check_for_updates() -> AppResult<UpdateCheckResult> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(format!("Photon/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| AppError::Internal(format!("Failed to build update client: {e}")))?;

    let release = match client
        .get(RELEASES_API_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => resp
            .json::<GithubRelease>()
            .await
            .map_err(|e| AppError::Internal(format!("Invalid release metadata from GitHub: {e}")))?,
        Ok(resp) => {
            let status = resp.status();
            tracing::warn!(%status, "GitHub REST API failed for update check; trying web redirect fallback");
            match fetch_latest_release_via_web().await {
                Ok(fallback) => fallback,
                Err(fallback_err) => {
                    let hint = if status.as_u16() == 403 || status.as_u16() == 429 {
                        "GitHub API rate limit hit (60 req/hr per shared IP)."
                    } else {
                        "Make sure a release is published."
                    };
                    return Err(AppError::Internal(format!(
                        "GitHub Releases returned HTTP {status} ({hint}) Web fallback also failed: {fallback_err}"
                    )));
                }
            }
        }
        Err(api_err) => {
            tracing::warn!(%api_err, "GitHub REST API unreachable; trying web redirect fallback");
            fetch_latest_release_via_web()
                .await
                .map_err(|_| AppError::Internal(format!("Could not reach GitHub Releases: {api_err}")))?
        }
    };

    let latest_clean = strip_v_prefix(&release.tag_name).to_owned();
    let update_available = is_newer_version(&latest_clean, CURRENT_VERSION);

    let platform_id = deps::check_dependencies().platform_id;
    let matched = select_asset_for_platform(&release.assets, &platform_id);

    let notes = release
        .body
        .unwrap_or_default()
        .lines()
        .take(12)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned();

    Ok(UpdateCheckResult {
        current_version: CURRENT_VERSION.to_owned(),
        latest_version: latest_clean,
        update_available,
        release_url: if release.html_url.is_empty() {
            RELEASES_PAGE_URL.to_owned()
        } else {
            release.html_url
        },
        release_notes: notes,
        asset_name: matched.map(|a| a.name.clone()),
        asset_url: matched.map(|a| a.browser_download_url.clone()),
        asset_size_bytes: matched.map(|a| a.size),
    })
}

/// Downloads the verified GitHub Release installer for this OS and launches it.
pub async fn download_and_install(
    asset_url: &str,
    asset_name: &str,
) -> AppResult<UpdateInstallResult> {
    if !ALLOWED_DOWNLOAD_PREFIXES
        .iter()
        .any(|prefix| asset_url.starts_with(prefix))
    {
        return Err(AppError::InvalidInput(
            "Refusing to download update from untrusted URL".into(),
        ));
    }

    // Reject path traversal inside asset filename.
    let safe_name = PathBuf::from(asset_name)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::InvalidInput("Invalid update asset filename".into()))?
        .to_owned();

    let dest = std::env::temp_dir().join(&safe_name);

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .user_agent(format!("Photon/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| AppError::Internal(format!("Failed to build download client: {e}")))?;

    let resp = client
        .get(asset_url)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Failed to download update: {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::Internal(format!(
            "Download failed with HTTP {}",
            resp.status()
        )));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::Internal(format!("Failed reading update payload: {e}")))?;

    std::fs::write(&dest, &bytes)
        .map_err(|e| AppError::Internal(format!("Failed saving installer to temp dir: {e}")))?;

    tracing::info!(path = %dest.display(), bytes = bytes.len(), "Downloaded Photon update");
    tokio::task::spawn_blocking(move || launch_downloaded_installer(&dest, &safe_name))
        .await
        .map_err(|e| AppError::Internal(format!("Updater task failed: {e}")))?
}

fn launch_downloaded_installer(path: &PathBuf, name: &str) -> AppResult<UpdateInstallResult> {
    let lower = name.to_lowercase();

    #[cfg(target_os = "windows")]
    {
        if lower.ends_with(".exe") {
            std::process::Command::new(path)
                .spawn()
                .map_err(|e| AppError::Internal(format!("Failed launching installer: {e}")))?;
            return Ok(UpdateInstallResult {
                message: "Update installer launched. Photon will close to finish updating.".into(),
                should_exit: true,
            });
        }
        if lower.ends_with(".msi") {
            std::process::Command::new("msiexec")
                .args(["/i", &path.to_string_lossy()])
                .spawn()
                .map_err(|e| AppError::Internal(format!("Failed launching MSI installer: {e}")))?;
            return Ok(UpdateInstallResult {
                message: "MSI installer launched. Photon will close to finish updating.".into(),
                should_exit: true,
            });
        }
        return Err(AppError::Internal(format!(
            "Downloaded {name} to {}",
            path.display()
        )));
    }

    #[cfg(target_os = "macos")]
    {
        let _ = lower;
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| AppError::Internal(format!("Failed opening DMG: {e}")))?;
        return Ok(UpdateInstallResult {
            message: format!("Opened {name}. Drag Photon into Applications to finish updating."),
            should_exit: false,
        });
    }

    #[cfg(target_os = "linux")]
    {
        let path_str = path.to_string_lossy().replace('\'', "'\\''");
        let (bin_args, sudo_cmd): (Vec<String>, String) = if lower.ends_with(".pkg.tar.zst") {
            (
                vec![
                    "pacman".to_owned(),
                    "-U".to_owned(),
                    "--noconfirm".to_owned(),
                    path.to_string_lossy().into_owned(),
                ],
                format!("sudo pacman -U --noconfirm '{path_str}'"),
            )
        } else if lower.ends_with(".deb") {
            (
                vec![
                    "apt".to_owned(),
                    "install".to_owned(),
                    "-y".to_owned(),
                    path.to_string_lossy().into_owned(),
                ],
                format!("sudo apt install -y '{path_str}' || sudo dpkg -i '{path_str}'"),
            )
        } else if lower.ends_with(".appimage") {
            let _ = std::process::Command::new("chmod")
                .args(["+x", &path.to_string_lossy()])
                .status();
            let _ = std::process::Command::new(path).spawn();
            return Ok(UpdateInstallResult {
                message: format!("Updated AppImage launched from {}.", path.display()),
                should_exit: true,
            });
        } else {
            return Ok(UpdateInstallResult {
                message: format!("Downloaded update to {}.", path.display()),
                should_exit: false,
            });
        };

        // Prefer native GUI polkit prompt (pkexec) — works across Hyprland/KDE/GNOME/Ubuntu
        // without needing to detect a terminal emulator, and relaunches Photon automatically.
        let pkexec_available = std::process::Command::new("which")
            .arg("pkexec")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if pkexec_available {
            let status = std::process::Command::new("pkexec")
                .args(&bin_args)
                .status();
            match status {
                Ok(s) if s.success() => {
                    let relaunch = std::env::current_exe().ok();
                    if let Some(exe) = relaunch {
                        let _ = std::process::Command::new(exe).spawn();
                    }
                    return Ok(UpdateInstallResult {
                        message: "Update installed! Relaunching Photon…".into(),
                        should_exit: true,
                    });
                }
                Ok(s) => {
                    return Err(AppError::Internal(format!(
                        "Update cancelled or failed (exit code {:?}). Installer saved at {}",
                        s.code(),
                        path.display()
                    )));
                }
                Err(err) => {
                    tracing::warn!(%err, "pkexec failed; falling back to terminal updater");
                }
            }
        }

        let shell_cmd = format!(
            "echo 'Installing Photon update...'; {sudo_cmd} && (nohup photon >/dev/null 2>&1 &); echo ''; echo 'Done! Press Enter to close.'; read -r _"
        );
        if deps::launch_shell_in_terminal(&shell_cmd) {
            return Ok(UpdateInstallResult {
                message: "Update installer opened in terminal. Enter your sudo password to finish updating."
                    .into(),
                should_exit: false,
            });
        }
        Ok(UpdateInstallResult {
            message: format!("Downloaded update to {}. Run manually: {sudo_cmd}", path.display()),
            should_exit: false,
        })
    }
}

/// Fallback when `api.github.com` returns 403/429 (unauthenticated 60 req/hr shared-IP limit):
/// resolves the latest release tag via `github.com/.../releases/latest` redirect and scrapes
/// direct download links from `releases/expanded_assets/<tag>`.
async fn fetch_latest_release_via_web() -> AppResult<GithubRelease> {
    let no_redirect = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("Photon/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| AppError::Internal(format!("Failed to build fallback client: {e}")))?;

    let resp = no_redirect
        .get(RELEASES_LATEST_URL)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Could not reach GitHub releases page: {e}")))?;

    let location = resp
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| AppError::Internal("Missing redirect Location header from GitHub".into()))?
        .to_owned();

    let tag = location
        .rsplit("/releases/tag/")
        .next()
        .map(|s| s.split(['?', '#']).next().unwrap_or(s).trim())
        .filter(|s| !s.is_empty() && !s.contains('/'))
        .ok_or_else(|| AppError::Internal(format!("Unexpected GitHub redirect: {location}")))?
        .to_owned();

    let web = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(format!("Photon/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| AppError::Internal(format!("Failed to build assets client: {e}")))?;

    let assets_url = format!("{RELEASES_PAGE_URL}/expanded_assets/{tag}");
    let html = web
        .get(&assets_url)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Failed fetching release assets: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::Internal(format!("GitHub assets page returned error: {e}")))?
        .text()
        .await
        .map_err(|e| AppError::Internal(format!("Failed reading release assets HTML: {e}")))?;

    let assets = parse_expanded_assets_html(&html, &tag);
    Ok(GithubRelease {
        tag_name: tag.clone(),
        html_url: format!("{RELEASES_PAGE_URL}/tag/{tag}"),
        body: None,
        assets,
    })
}

fn parse_expanded_assets_html(html: &str, tag: &str) -> Vec<GithubAsset> {
    let prefix = format!("/Zatch07/photon/releases/download/{tag}/");
    let mut seen = std::collections::HashSet::new();
    let mut assets = Vec::new();
    for segment in html.split("href=\"") {
        let Some(href) = segment.split('"').next() else {
            continue;
        };
        if let Some(filename) = href.strip_prefix(&prefix) {
            let clean = filename.split(['?', '#']).next().unwrap_or(filename).trim();
            if !clean.is_empty() && !clean.contains('/') && seen.insert(clean.to_owned()) {
                assets.push(GithubAsset {
                    name: clean.to_owned(),
                    browser_download_url: format!("https://github.com{prefix}{clean}"),
                    size: 0,
                });
            }
        }
    }
    assets
}

fn select_asset_for_platform<'a>(
    assets: &'a [GithubAsset],
    platform_id: &str,
) -> Option<&'a GithubAsset> {
    let preferred_suffixes: &[&str] = match platform_id {
        "windows" => &["-setup.exe", ".msi", ".exe"],
        "macos" => &[".dmg"],
        "cachyos" | "arch" => &[".pkg.tar.zst", ".appimage"],
        "ubuntu" | "debian" => &[".deb", ".appimage"],
        _ => &[".appimage", ".deb"],
    };

    for suffix in preferred_suffixes {
        if let Some(asset) = assets.iter().find(|a| {
            let lower = a.name.to_lowercase();
            lower.ends_with(suffix) && !lower.contains("-debug-")
        }) {
            return Some(asset);
        }
    }
    None
}

fn strip_v_prefix(version: &str) -> &str {
    version.trim().trim_start_matches(['v', 'V'])
}

/// Compares dotted numeric versions (`0.1.10` > `0.1.2`).
pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        strip_v_prefix(s)
            .split(['-', '+'])
            .next()
            .unwrap_or_default()
            .split('.')
            .filter_map(|part| part.parse::<u64>().ok())
            .collect()
    };

    let l = parse(latest);
    let c = parse(current);
    let max_len = l.len().max(c.len());
    for i in 0..max_len {
        let lv = l.get(i).copied().unwrap_or(0);
        let cv = c.get(i).copied().unwrap_or(0);
        if lv > cv {
            return true;
        }
        if lv < cv {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_expanded_assets_and_skips_debug_pkg() {
        let html = r#"
          <a href="/Zatch07/photon/releases/download/v0.4.15/photon-bin-debug-0.4.15-1-x86_64.pkg.tar.zst">debug</a>
          <a href="/Zatch07/photon/releases/download/v0.4.15/photon-bin-0.4.15-1-x86_64.pkg.tar.zst">arch</a>
          <a href="/Zatch07/photon/releases/download/v0.4.15/Photon_0.4.15_aarch64.dmg">mac</a>
        "#;
        let assets = parse_expanded_assets_html(html, "v0.4.15");
        assert_eq!(assets.len(), 3);
        let arch = select_asset_for_platform(&assets, "cachyos").unwrap();
        assert_eq!(arch.name, "photon-bin-0.4.15-1-x86_64.pkg.tar.zst");
        let mac = select_asset_for_platform(&assets, "macos").unwrap();
        assert_eq!(mac.name, "Photon_0.4.15_aarch64.dmg");
    }
}
