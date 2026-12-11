//! Sentinel-1 passes for Watch: search and download of radiometrically terrain corrected
//! backscatter (RTC) GeoTIFFs from Microsoft Planetary Computer, collection `sentinel-1-rtc`.
//! No account: Planetary Computer hands out an anonymous read token for each collection.
//! Files are saved as `<item id>_VV.tif`, the same name `scripts/fetch_sentinel1.py` uses, so a
//! file fetched by hand is found again and never downloaded twice.
use serde::Serialize;
use std::time::Duration;

const STAC: &str = "https://planetarycomputer.microsoft.com/api/stac/v1";
const TOKEN: &str = "https://planetarycomputer.microsoft.com/api/sas/v1/token/sentinel-1-rtc";

#[derive(Serialize, Clone, Debug)]
pub struct Pass {
    pub id: String,
    /// YYYY-MM-DD (UTC)
    pub date: String,
    /// Full UTC time, e.g. 2026-07-27T11:48:22Z.
    pub datetime: String,
    /// S1A, S1C, S1D …
    pub platform: String,
    pub relative_orbit: Option<u32>,
    /// "ascending" / "descending"
    pub orbit_state: String,
    pub epsg: Option<u32>,
    /// West, south, east, north of the scene.
    pub bbox: [f64; 4],
}

impl Pass {
    /// Share of `area` (w, s, e, n) inside the scene's box, 0..1.
    pub fn covers(&self, area: [f64; 4]) -> f64 {
        coverage(self.bbox, area)
    }
    pub fn file_name(&self, pol: &str) -> String {
        format!("{}_{}.tif", self.id, pol.to_uppercase())
    }
}

pub fn coverage(scene: [f64; 4], area: [f64; 4]) -> f64 {
    let ox = (scene[2].min(area[2]) - scene[0].max(area[0])).max(0.0);
    let oy = (scene[3].min(area[3]) - scene[1].max(area[1])).max(0.0);
    let a = (area[2] - area[0]) * (area[3] - area[1]);
    if a > 0.0 { ox * oy / a } else { 0.0 }
}

fn client(timeout_s: u64) -> reqwest::Client {
    reqwest::Client::builder().user_agent("NISAR-Pro").timeout(Duration::from_secs(timeout_s)).build().unwrap_or_default()
}

fn epsg_of(p: &serde_json::Value) -> Option<u32> {
    if let Some(n) = p.get("proj:epsg").and_then(|v| v.as_u64()) { return Some(n as u32) }
    let c = p.get("proj:code").and_then(|v| v.as_str())?;
    c.trim_start_matches("EPSG:").parse().ok()
}

fn parse(features: &[serde_json::Value]) -> Vec<Pass> {
    let mut out = Vec::new();
    for f in features {
        let p = &f["properties"];
        let (Some(id), Some(dt)) = (f["id"].as_str(), p["datetime"].as_str()) else { continue };
        let b: Vec<f64> = f["bbox"].as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
        if b.len() != 4 { continue }
        let platform = p.get("platform").and_then(|v| v.as_str()).map(|s| {
            // "SENTINEL-1D" / "sentinel-1d" -> S1D; else the id prefix.
            let l = s.to_ascii_uppercase();
            l.rsplit('-').next().map(|x| format!("S{x}")).unwrap_or(l)
        }).unwrap_or_else(|| id.chars().take(3).collect());
        out.push(Pass {
            id: id.to_string(),
            date: dt.chars().take(10).collect(),
            datetime: format!("{}Z", dt.chars().take(19).collect::<String>()),
            platform: if platform.len() == 3 { platform } else { id.chars().take(3).collect() },
            relative_orbit: p.get("sat:relative_orbit").and_then(|v| v.as_u64()).map(|v| v as u32),
            orbit_state: p.get("sat:orbit_state").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            epsg: epsg_of(p),
            bbox: [b[0], b[1], b[2], b[3]],
        });
    }
    out.sort_by(|a, b| a.datetime.cmp(&b.datetime));
    out
}

/// Sentinel-1 RTC scenes over `bbox` between two dates (YYYY-MM-DD, inclusive), oldest first.
pub async fn search(bbox: [f64; 4], start: &str, end: &str) -> Result<Vec<Pass>, String> {
    let mut body = serde_json::json!({
        "collections": ["sentinel-1-rtc"], "bbox": bbox,
        "datetime": format!("{start}T00:00:00Z/{end}T23:59:59Z"), "limit": 200,
    });
    let mut all = Vec::new();
    // Follow "next" links (POST body with a token) for long windows; 5 pages at most.
    for _ in 0..5 {
        let r = client(90).post(format!("{STAC}/search")).json(&body).send().await.map_err(|e| format!("Sentinel-1 search failed: {}", e.without_url()))?;
        if !r.status().is_success() {
            return Err(format!("Sentinel-1 search failed: HTTP {}", r.status()));
        }
        let v: serde_json::Value = r.json().await.map_err(|e| format!("Sentinel-1 search failed: {e}"))?;
        all.extend(v["features"].as_array().cloned().unwrap_or_default());
        let next = v["links"].as_array().and_then(|l| l.iter().find(|x| x["rel"] == "next")).and_then(|x| x.get("body").cloned());
        match next {
            Some(b) => body = b,
            None => break,
        }
    }
    Ok(parse(&all))
}

/// Download the `pol` band of a scene into data/ (written to .part first). Returns the path.
pub async fn download(pass: &Pass, pol: &str) -> Result<String, String> {
    let name = pass.file_name(pol);
    if name.contains('/') || name.contains("..") {
        return Err(format!("refusing to save {name}"));
    }
    let item: serde_json::Value = client(90).get(format!("{STAC}/collections/sentinel-1-rtc/items/{}", pass.id)).send().await
        .map_err(|e| format!("Sentinel-1 {}: {}", pass.date, e.without_url()))?.json().await.map_err(|e| e.to_string())?;
    let href = item["assets"][pol.to_ascii_lowercase()]["href"].as_str()
        .ok_or_else(|| format!("the {} Sentinel-1 pass has no {} band", pass.date, pol.to_uppercase()))?.to_string();
    let u = reqwest::Url::parse(&href).map_err(|e| e.to_string())?;
    if u.scheme() != "https" || !u.host_str().is_some_and(|h| h.ends_with(".blob.core.windows.net")) {
        return Err(format!("refusing to download {href}"));
    }
    let tok: serde_json::Value = client(60).get(TOKEN).send().await.map_err(|e| e.without_url().to_string())?.json().await.map_err(|e| e.to_string())?;
    let token = tok["token"].as_str().ok_or("Planetary Computer gave no read token")?;
    tokio::fs::create_dir_all("data").await.map_err(|e| e.to_string())?;
    let dest = format!("data/{name}");
    let part = format!("{dest}.part");
    let res = reqwest::Client::builder().user_agent("NISAR-Pro").build().map_err(|e| e.to_string())?
        .get(format!("{href}?{token}")).send().await.map_err(|e| format!("download of the {} Sentinel-1 pass failed: {}", pass.date, e.without_url()))?;
    if !res.status().is_success() {
        return Err(format!("download of the {} Sentinel-1 pass failed: HTTP {}", pass.date, res.status()));
    }
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;
    let mut f = tokio::fs::File::create(&part).await.map_err(|e| e.to_string())?;
    let mut s = res.bytes_stream();
    while let Some(c) = s.next().await {
        f.write_all(&c.map_err(|e| format!("download of the {} Sentinel-1 pass failed: {}", pass.date, e.without_url()))?).await.map_err(|e| e.to_string())?;
    }
    f.flush().await.map_err(|e| e.to_string())?;
    tokio::fs::rename(&part, &dest).await.map_err(|e| e.to_string())?;
    log::info!("Watch: downloaded {dest}");
    Ok(std::fs::canonicalize(&dest).map(|p| p.to_string_lossy().to_string()).unwrap_or(dest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stac_items_and_coverage() {
        let f = serde_json::json!([{
            "id": "S1D_IW_GRDH_1SDV_20260727T114810_20260727T114835_003859_006F53_rtc",
            "bbox": [92.54, 25.48, 95.34, 27.4],
            "properties": {"datetime": "2026-07-27T11:48:22.5Z", "platform": "SENTINEL-1D", "sat:relative_orbit": 143,
                           "sat:orbit_state": "ascending", "proj:code": "EPSG:32646"}
        }]);
        let p = &parse(f.as_array().unwrap())[0];
        assert_eq!((p.date.as_str(), p.platform.as_str(), p.relative_orbit, p.epsg), ("2026-07-27", "S1D", Some(143), Some(32646)));
        assert_eq!(p.datetime, "2026-07-27T11:48:22Z");
        assert!((p.covers([93.9, 26.5, 95.0, 27.1]) - 1.0).abs() < 1e-9);
        assert!((coverage([0.0, 0.0, 1.0, 1.0], [0.5, 0.0, 1.5, 1.0]) - 0.5).abs() < 1e-9);
        assert_eq!(p.file_name("vv"), "S1D_IW_GRDH_1SDV_20260727T114810_20260727T114835_003859_006F53_rtc_VV.tif");
    }
}
