//! In-app updates for the Windows app (no uninstall, no reinstall by hand).
//!
//! `GET /update/check` asks GitHub for the latest release and compares it with this build
//! (`NISAR_VERSION`, set by the release workflow from the tag).
//! `POST /update/download` (installed Windows app only) saves `NISAR-Pro-Setup.exe` of that
//! release in `%LOCALAPPDATA%\NISAR Pro\update\` and writes `pending.json`. The launcher
//! ("NISAR Pro.exe") installs it quietly the next time NISAR Pro is closed or opened, then starts
//! the app again. The installer writes over the old version in place, so results
//! (`sar-gateway\results`), the saved Earthdata token and window settings are kept.
//! Other systems only get the check and a link to the release page.
use axum::{http::StatusCode, response::IntoResponse, Json};
use serde_json::json;
use std::path::PathBuf;

const REPO: &str = "AdityaNarayanNayak-2/NISAR_PRO";
const ASSET: &str = "NISAR-Pro-Setup.exe";

pub fn current_version() -> &'static str {
    option_env!("NISAR_VERSION").unwrap_or("dev")
}

/// "v1.2.3" / "1.2.3" -> (1, 2, 3); None for "dev" and anything else.
pub fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let v = v.trim().trim_start_matches('v');
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u32>());
    let (a, b, c) = (it.next()?.ok()?, it.next().unwrap_or(Ok(0)).ok()?, it.next().unwrap_or(Ok(0)).ok()?);
    Some((a, b, c))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Folder of the installed app ({app}): sar-gateway\target\release\sar-gateway.exe -> {app}.
fn app_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.parent()?.parent()?.parent()?.to_path_buf())
}

/// True for the Windows app installed by NISAR-Pro-Setup.exe (the portable zip has no uninstaller).
fn installed_windows_app() -> bool {
    cfg!(windows) && app_root().is_some_and(|r| r.join("unins000.exe").exists())
}

fn update_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("NISAR Pro").join("update"))
}

fn pending() -> Option<serde_json::Value> {
    let p = update_dir()?.join("pending.json");
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

/// Last GitHub answer, kept 30 minutes so opening the dashboard does not ask GitHub every time
/// (GitHub allows 60 unauthenticated requests an hour), yet a new release shows up the same hour.
static LAST: std::sync::Mutex<Option<(std::time::Instant, serde_json::Value)>> = std::sync::Mutex::new(None);

async fn latest_release() -> Result<serde_json::Value, String> {
    if let Some((t, v)) = LAST.lock().unwrap().as_ref() {
        if t.elapsed() < std::time::Duration::from_secs(30 * 60) {
            return Ok(v.clone());
        }
    }
    let v = fetch_latest_release().await?;
    *LAST.lock().unwrap() = Some((std::time::Instant::now(), v.clone()));
    Ok(v)
}

async fn fetch_latest_release() -> Result<serde_json::Value, String> {
    let r = reqwest::Client::new()
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("User-Agent", "NISAR-Pro")
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "Could not reach GitHub. Check the internet connection.".to_string())?;
    if !r.status().is_success() {
        return Err(format!("GitHub answered {}.", r.status()));
    }
    r.json().await.map_err(|e| e.to_string())
}

fn setup_asset(rel: &serde_json::Value) -> Option<(String, u64)> {
    rel["assets"].as_array()?.iter().find(|a| a["name"] == ASSET).and_then(|a| {
        Some((a["browser_download_url"].as_str()?.to_string(), a["size"].as_u64().unwrap_or(0)))
    })
}

/// GET /update/check
pub async fn check() -> impl IntoResponse {
    let current = current_version();
    let base = json!({
        "current": current,
        "can_install": installed_windows_app(),
        "pending": pending().and_then(|p| p["version"].as_str().map(String::from)),
        "releases_url": format!("https://github.com/{REPO}/releases"),
    });
    if crate::public::enabled() {
        return Json(base);
    }
    let mut out = base;
    match latest_release().await {
        Ok(rel) => {
            let latest = rel["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
            out["latest"] = json!(latest);
            out["newer"] = json!(is_newer(&latest, current));
            out["notes_url"] = rel["html_url"].clone();
            out["published"] = rel["published_at"].clone();
            out["setup_size"] = json!(setup_asset(&rel).map(|a| a.1));
        }
        Err(e) => out["error"] = json!(e),
    }
    Json(out)
}

fn err(code: StatusCode, msg: impl Into<String>) -> axum::response::Response {
    (code, Json(json!({ "error": msg.into() }))).into_response()
}

/// POST /update/download: save the installer of the latest release for the launcher to install.
pub async fn download() -> axum::response::Response {
    if !installed_windows_app() {
        return err(StatusCode::BAD_REQUEST, "Updating from inside the app works only in the installed Windows app. Download the new version from the releases page.");
    }
    let rel = match latest_release().await {
        Ok(r) => r,
        Err(e) => return err(StatusCode::BAD_GATEWAY, e),
    };
    let latest = rel["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    if !is_newer(&latest, current_version()) {
        return err(StatusCode::BAD_REQUEST, format!("NISAR Pro {} is already the newest version.", current_version()));
    }
    let Some((url, size)) = setup_asset(&rel) else {
        return err(StatusCode::BAD_GATEWAY, format!("Release {latest} has no {ASSET}."));
    };
    // Only files GitHub serves for this repository's releases.
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
        return err(StatusCode::BAD_GATEWAY, "Unexpected download address; not downloading.");
    }
    let Some(dir) = update_dir() else { return err(StatusCode::INTERNAL_SERVER_ERROR, "LOCALAPPDATA is not set.") };
    let _ = std::fs::create_dir_all(&dir);
    // Keep only the newest installer: the launcher installs the newest .exe here.
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.path().extension().is_some_and(|x| x == "exe" || x == "part") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let file = dir.join(format!("NISAR-Pro-Setup-{latest}.exe"));
    let part = file.with_extension("exe.part");
    let bytes = match reqwest::Client::new()
        .get(&url)
        .header("User-Agent", "NISAR-Pro")
        .timeout(std::time::Duration::from_secs(900))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => match r.bytes().await {
            Ok(b) => b,
            Err(e) => return err(StatusCode::BAD_GATEWAY, format!("Download stopped: {e}")),
        },
        Ok(r) => return err(StatusCode::BAD_GATEWAY, format!("GitHub answered {}.", r.status())),
        Err(e) => return err(StatusCode::BAD_GATEWAY, format!("Download failed: {e}")),
    };
    // A Windows program starts with "MZ"; a short or HTML answer is not the installer.
    if bytes.len() < 1_000_000 || !bytes.starts_with(b"MZ") || (size > 0 && bytes.len() as u64 != size) {
        return err(StatusCode::BAD_GATEWAY, "The downloaded file is not a complete installer. Try again.");
    }
    if let Err(e) = std::fs::write(&part, &bytes).and_then(|_| std::fs::rename(&part, &file)) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("Could not save the installer: {e}"));
    }
    let info = json!({ "version": latest, "file": file.display().to_string(), "downloaded": chrono::Utc::now().to_rfc3339() });
    if let Err(e) = std::fs::write(dir.join("pending.json"), info.to_string()) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("Could not save the update note: {e}"));
    }
    log::info!("Update {latest} downloaded to {}; installs when NISAR Pro closes or starts", file.display());
    Json(json!({ "pending": latest, "file": file.display().to_string() })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert_eq!(parse_version("v1.1.2"), Some((1, 1, 2)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("0.0.0-dev"), Some((0, 0, 0)));
        assert_eq!(parse_version("dev"), None);
        assert!(is_newer("1.1.10", "1.1.2"));
        assert!(!is_newer("1.1.2", "1.1.2"));
        assert!(!is_newer("1.1.1", "1.1.2"));
        assert!(!is_newer("1.2.0", "dev"), "a dev build never offers updates");
    }
}
