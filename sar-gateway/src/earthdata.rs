//! NASA Earthdata login for downloads from the NASA catalog (ASF).
//!
//! The token comes from, in this order:
//!   1. the token saved from the dashboard (Processing > NASA catalog > "Earthdata token"), kept in
//!      a file only this user can read: `%LOCALAPPDATA%\NISAR Pro\earthdata_token` on Windows,
//!      `~/.config/nisar-pro/earthdata_token` elsewhere (`NISAR_TOKEN_FILE` overrides the path);
//!   2. `EARTHDATA_TOKEN` (or `ASF_TOKEN`) in the environment or `sar-gateway/.env`.
//!
//! The token never leaves this server except to NASA (urs.earthdata.nasa.gov for the check,
//! ASF for downloads). No route ever returns it; `/asf/auth-status` returns only the user name
//! and expiry date written inside the token.
use axum::{http::StatusCode, response::IntoResponse, Json};
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;
use std::sync::RwLock;

static SAVED: RwLock<Option<String>> = RwLock::new(None);
/// Kept for this session only (dashboard "Save" with "Remember" off).
static SESSION: RwLock<Option<String>> = RwLock::new(None);

pub fn token_file() -> PathBuf {
    if let Ok(p) = std::env::var("NISAR_TOKEN_FILE") {
        return PathBuf::from(p);
    }
    if cfg!(windows) {
        if let Some(d) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(d).join("NISAR Pro").join("earthdata_token");
        }
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("nisar-pro").join("earthdata_token")
}

/// A pasted token as NASA wants it: no spaces or line breaks, no quotes, no "Bearer" in front.
fn clean(raw: &str) -> String {
    let t: String = raw.split_whitespace().collect();
    let t = t.trim_matches(|c| c == '"' || c == '\'' || c == '`');
    t.strip_prefix("Bearer").unwrap_or(t).trim_matches(|c| c == '"' || c == '\'').to_string()
}

/// Load the saved token at startup.
pub fn init() {
    if let Ok(t) = std::fs::read_to_string(token_file()) {
        let t = clean(&t);
        if !t.is_empty() {
            *SAVED.write().unwrap() = Some(t);
        }
    }
}

fn env_token() -> Option<String> {
    std::env::var("EARTHDATA_TOKEN")
        .or_else(|_| std::env::var("ASF_TOKEN"))
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// The token to use for NASA downloads, if any.
pub fn token() -> Option<String> {
    SESSION.read().unwrap().clone().or_else(|| SAVED.read().unwrap().clone()).or_else(env_token)
}

/// Where the active token came from: "session", "saved", "env" or "none".
pub fn source() -> &'static str {
    if SESSION.read().unwrap().is_some() {
        "session"
    } else if SAVED.read().unwrap().is_some() {
        "saved"
    } else if env_token().is_some() {
        "env"
    } else {
        "none"
    }
}

fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u32);
    for ch in s.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => return None,
        } as u32;
        buf = buf << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits & 0xff) as u8);
        }
    }
    Some(out)
}

/// User name and expiry (unix seconds) written inside an Earthdata token (a JWT). Not a check
/// of the signature; NASA checks that when the token is used.
pub fn token_info(token: &str) -> Option<(String, Option<i64>)> {
    let mut parts = token.split('.');
    let (_, payload, _) = (parts.next()?, parts.next()?, parts.next()?);
    let v: serde_json::Value = serde_json::from_slice(&b64url_decode(payload)?).ok()?;
    let uid = v.get("uid").and_then(|u| u.as_str())?.to_string();
    Some((uid, v.get("exp").and_then(|e| e.as_i64())))
}

fn expiry_text(exp: Option<i64>) -> Option<String> {
    exp.and_then(|e| chrono::DateTime::from_timestamp(e, 0)).map(|d| d.format("%Y-%m-%d").to_string())
}

pub fn status() -> serde_json::Value {
    let tok = token();
    let info = tok.as_deref().and_then(token_info);
    let now = chrono::Utc::now().timestamp();
    let expired = info.as_ref().and_then(|(_, e)| *e).is_some_and(|e| e < now);
    let has_user_pass = ["EARTHDATA_USERNAME", "ASF_USERNAME"].iter().any(|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()))
        && ["EARTHDATA_PASSWORD", "ASF_PASSWORD"].iter().any(|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()));
    json!({
        "authenticated": (tok.is_some() && !expired) || has_user_pass,
        "auth_type": if tok.is_some() { "token" } else if has_user_pass { "credentials" } else { "none" },
        "has_token": tok.is_some(),
        "has_credentials": has_user_pass,
        "source": source(),
        "username": info.as_ref().map(|(u, _)| u.clone()),
        "expires": info.as_ref().and_then(|(_, e)| expiry_text(*e)),
        "expired": expired,
        "token_file": token_file().display().to_string(),
    })
}

#[derive(Deserialize)]
pub struct SaveToken {
    pub token: String,
    /// Keep it after the app closes (written to the token file). Default true.
    #[serde(default = "yes")]
    pub remember: bool,
}
fn yes() -> bool {
    true
}

fn err(code: StatusCode, msg: &str) -> axum::response::Response {
    (code, Json(json!({ "error": msg }))).into_response()
}

/// POST /asf/token {token, remember}: check the token with NASA and keep it.
pub async fn save_token(Json(body): Json<SaveToken>) -> axum::response::Response {
    let t = clean(&body.token);
    let Some((uid, exp)) = token_info(&t) else {
        return err(StatusCode::BAD_REQUEST, "This does not look like an Earthdata token. It is a long text in three parts separated by dots (it starts with eyJ). Copy it again from urs.earthdata.nasa.gov > Generate Token.");
    };
    if exp.is_some_and(|e| e < chrono::Utc::now().timestamp()) {
        return err(StatusCode::BAD_REQUEST, "This token has expired. Generate a new one at urs.earthdata.nasa.gov > Generate Token.");
    }
    // Ask NASA whether the token works (your own profile). No internet: keep it, say not checked.
    let checked = match reqwest::Client::new()
        .get(format!("https://urs.earthdata.nasa.gov/api/users/{}", urlencoding::encode(&uid)))
        .bearer_auth(&t)
        .header("User-Agent", "NISAR-Pro")
        .timeout(std::time::Duration::from_secs(12))
        .send()
        .await
    {
        // 401 = NASA does not know this token. A 403 can come from the profile address itself (not from the
        // token), so it only means "not checked": the download is the real test.
        Ok(r) if r.status() == reqwest::StatusCode::UNAUTHORIZED => {
            return err(StatusCode::BAD_REQUEST, "NASA did not accept this token. Generate a new one at urs.earthdata.nasa.gov > Generate Token.");
        }
        Ok(r) => r.status().is_success(),
        Err(_) => false,
    };
    if body.remember {
        let path = token_file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = write_private(&path, &t) {
            return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("Could not save the token: {e}"));
        }
        *SAVED.write().unwrap() = Some(t);
        *SESSION.write().unwrap() = None;
    } else {
        *SESSION.write().unwrap() = Some(t);
    }
    log::info!("Earthdata token set for user {uid} (remember: {}, checked with NASA: {checked})", body.remember);
    let mut s = status();
    s["checked_with_nasa"] = json!(checked);
    Json(s).into_response()
}

/// DELETE /asf/token: forget the dashboard token (session and file). A token in `.env` stays.
pub async fn delete_token() -> impl IntoResponse {
    *SESSION.write().unwrap() = None;
    *SAVED.write().unwrap() = None;
    let _ = std::fs::remove_file(token_file());
    Json(status())
}

fn write_private(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(path)?;
        f.write_all(content.as_bytes())
    }
    #[cfg(not(unix))]
    {
        // %LOCALAPPDATA% is already private to the Windows user.
        std::fs::write(path, content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_user_and_expiry_from_a_token() {
        // header {"alg":"none"} . payload {"uid":"tester","exp":1893456000} . signature
        let t = "eyJhbGciOiJub25lIn0.eyJ1aWQiOiJ0ZXN0ZXIiLCJleHAiOjE4OTM0NTYwMDB9.c2ln";
        let (uid, exp) = token_info(t).unwrap();
        assert_eq!(clean(&format!(" \"Bearer {t}\"\n")), t);
        assert_eq!(clean(&format!("'{}\n{}'", &t[..10], &t[10..])), t);
        assert_eq!(uid, "tester");
        assert_eq!(exp, Some(1893456000));
        assert_eq!(expiry_text(exp).as_deref(), Some("2030-01-01"));
        assert!(token_info("not a token").is_none());
    }
}
