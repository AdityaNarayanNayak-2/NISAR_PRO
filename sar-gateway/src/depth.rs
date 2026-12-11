//! Flood depth and 3D terrain for a finished flood run (dashboard "Depth" view).
//!
//! `POST /jobs/:id/depth` (login, not for public-demo visitors):
//!   1. the run's class map `results/jobs/<id>/*_flood_class.tif` and its lat/lon box;
//!   2. Copernicus DEM GLO-30 tiles (1° × 1°) for that box, from `results/dem/`, `NISAR_DEM_DIRS`
//!      or `<data dir>/dem`; missing tiles are downloaded from the public AWS Open Data bucket
//!      (no account) into `results/dem/` (sea-only tiles do not exist and are skipped);
//!   3. `nisar_hydro depth` -> `results/jobs/<id>/depth/` (depth_cm.png for the map, depth_summary.json);
//!   4. `nisar_hydro terrain` -> `results/terrain/{z}/{x}/{y}.png` + meta.json (zoom 6-11) for the 3D mesh.
//! `GET /jobs/:id/depth`: `{status: none|running|completed|failed, error?, summary?, files?}`.
//! The depth is an estimate (FwDET from the flood edge and a surface DEM), never a measurement.
use axum::{extract::Path as AxPath, http::StatusCode, Json};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const DEM_BASE: &str = "https://copernicus-dem-30m.s3.amazonaws.com";

fn running() -> &'static Mutex<HashSet<String>> {
    static R: std::sync::OnceLock<Mutex<HashSet<String>>> = std::sync::OnceLock::new();
    R.get_or_init(|| Mutex::new(HashSet::new()))
}

fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn run_dir(id: &str) -> PathBuf { PathBuf::from("results").join("jobs").join(id) }
fn out_dir(id: &str) -> PathBuf { run_dir(id).join("depth") }

/// Copernicus tile name for the 1° cell whose south-west corner is (lat, lon).
pub fn tile_name(lat: i32, lon: i32) -> String {
    let ns = if lat >= 0 { format!("N{:02}_00", lat) } else { format!("S{:02}_00", -lat) };
    let ew = if lon >= 0 { format!("E{:03}_00", lon) } else { format!("W{:03}_00", -lon) };
    format!("Copernicus_DSM_COG_10_{ns}_{ew}_DEM")
}

/// 1° cells (south-west corners) touching a box.
pub fn cells(s: f64, w: f64, n: f64, e: f64) -> Vec<(i32, i32)> {
    let mut v = Vec::new();
    for la in s.floor() as i32..n.ceil() as i32 {
        for lo in w.floor() as i32..e.ceil() as i32 {
            v.push((la, lo));
        }
    }
    v
}

fn dem_dirs() -> Vec<PathBuf> {
    let mut d = vec![PathBuf::from("results").join("dem")];
    if let Ok(v) = std::env::var("NISAR_DEM_DIRS") {
        let seps: &[char] = if cfg!(windows) { &[';'] } else { &[':', ';'] };
        d.extend(v.split(seps).map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from));
    }
    d.extend(crate::jobs::data_dirs().into_iter().map(|p| p.join("dem")));
    d
}

fn find_tile(name: &str) -> Option<PathBuf> {
    dem_dirs().into_iter().map(|d| d.join(format!("{name}.tif"))).find(|p| p.metadata().map(|m| m.len() > 0).unwrap_or(false))
}

/// Local path of each DEM tile for the box, downloading missing ones. Sea tiles (404) are skipped.
async fn dem_tiles(s: f64, w: f64, n: f64, e: f64, log: &mut Vec<String>) -> Result<Vec<PathBuf>, String> {
    let dst_dir = PathBuf::from("results").join("dem");
    let mut out = Vec::new();
    let client = reqwest::Client::builder().user_agent("NISAR-Pro").timeout(std::time::Duration::from_secs(600)).build().map_err(|e| e.to_string())?;
    for (la, lo) in cells(s, w, n, e) {
        let name = tile_name(la, lo);
        if let Some(p) = find_tile(&name) {
            out.push(p);
            continue;
        }
        let url = format!("{DEM_BASE}/{name}/{name}.tif");
        log.push(format!("downloading {name}"));
        let resp = client.get(&url).send().await.map_err(|e| format!("DEM download failed ({name}): {e}"))?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND || resp.status() == reqwest::StatusCode::FORBIDDEN {
            log.push(format!("{name}: no tile (sea)"));
            continue;
        }
        if !resp.status().is_success() {
            return Err(format!("DEM download failed ({name}): HTTP {}", resp.status()));
        }
        let bytes = resp.bytes().await.map_err(|e| format!("DEM download failed ({name}): {e}"))?;
        tokio::fs::create_dir_all(&dst_dir).await.map_err(|e| e.to_string())?;
        let part = dst_dir.join(format!("{name}.tif.part"));
        let dst = dst_dir.join(format!("{name}.tif"));
        tokio::fs::write(&part, &bytes).await.map_err(|e| e.to_string())?;
        tokio::fs::rename(&part, &dst).await.map_err(|e| e.to_string())?;
        out.push(dst);
    }
    if out.is_empty() {
        return Err("No terrain tiles cover this run (sea only?).".into());
    }
    Ok(out)
}

fn class_tif(id: &str) -> Option<PathBuf> {
    std::fs::read_dir(run_dir(id)).ok()?.filter_map(|e| e.ok()).map(|e| e.path())
        .find(|p| p.file_name().map(|n| n.to_string_lossy().ends_with("_flood_class.tif")).unwrap_or(false))
}

/// Lat/lon box of the run from its report (`georef_bbox`), as S, W, N, E.
fn run_bbox(id: &str) -> Option<[f64; 4]> {
    let dir = run_dir(id);
    let rep = std::fs::read_dir(&dir).ok()?.filter_map(|e| e.ok()).map(|e| e.path())
        .find(|p| p.file_name().map(|n| n.to_string_lossy().ends_with("_flood.json")).unwrap_or(false))?;
    let v: Value = serde_json::from_str(&std::fs::read_to_string(rep).ok()?).ok()?;
    let b = &v["georef_bbox"];
    Some([b["south"].as_f64()?, b["west"].as_f64()?, b["north"].as_f64()?, b["east"].as_f64()?])
}

fn write_status(id: &str, v: &Value) {
    let d = out_dir(id);
    let _ = std::fs::create_dir_all(&d);
    let _ = std::fs::write(d.join("status.json"), serde_json::to_vec_pretty(v).unwrap_or_default());
}

fn read_json(p: &Path) -> Option<Value> { serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok() }

pub async fn get(AxPath(id): AxPath<String>) -> Result<Json<Value>, StatusCode> {
    if !safe_id(&id) || !run_dir(&id).is_dir() { return Err(StatusCode::NOT_FOUND); }
    if running().lock().map(|r| r.contains(&id)).unwrap_or(false) {
        let st = read_json(&out_dir(&id).join("status.json")).unwrap_or(json!({}));
        return Ok(Json(json!({"status": "running", "step": st["step"]})));
    }
    let d = out_dir(&id);
    if let Some(mut summary) = read_json(&d.join("depth_summary.json")) {
        // File names only: full paths would show the machine's folders to anyone who opens the run.
        let short = |v: &Value| v.as_str().map(|s| Path::new(s).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default());
        if let Some(a) = summary["dem"].as_array() { summary["dem"] = json!(a.iter().filter_map(short).collect::<Vec<_>>()); }
        if let Some(w) = short(&summary["water_map"]) { summary["water_map"] = json!(w); }
        let st = read_json(&d.join("status.json")).unwrap_or(json!({}));
        if st["status"] == "completed" {
            return Ok(Json(json!({"status": "completed", "summary": summary, "seconds": st["seconds"], "terrain": st["terrain"],
                "files": {"value_png": format!("/results/jobs/{id}/depth/depth_cm.png"), "colour_png": format!("/results/jobs/{id}/depth/depth_m.png"),
                          "depth_tif": format!("/results/jobs/{id}/depth/depth_m.tif")}})));
        }
    }
    match read_json(&d.join("status.json")) {
        Some(st) if st["status"] == "failed" => Ok(Json(json!({"status": "failed", "error": st["error"]}))),
        _ => Ok(Json(json!({"status": "none", "class_map": class_tif(&id).is_some()}))),
    }
}

pub async fn start(axum::extract::State(state): axum::extract::State<crate::AppState>, AxPath(id): AxPath<String>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let bad = |c: StatusCode, m: &str| (c, Json(json!({"error": m})));
    if !safe_id(&id) || !run_dir(&id).is_dir() { return Err(bad(StatusCode::NOT_FOUND, "No such run.")); }
    let Some(class) = class_tif(&id) else { return Err(bad(StatusCode::CONFLICT, "This run has no class map (it may still be processing).")) };
    let Some(bbox) = run_bbox(&id) else { return Err(bad(StatusCode::CONFLICT, "This run's report has no map box.")) };
    if !crate::hydro::binary_found() { return Err(bad(StatusCode::SERVICE_UNAVAILABLE, "nisar_hydro was not found next to the engine.")); }
    {
        let mut r = running().lock().map_err(|_| bad(StatusCode::INTERNAL_SERVER_ERROR, "lock"))?;
        if !r.insert(id.clone()) { return Ok(Json(json!({"status": "running"}))); }
    }
    write_status(&id, &json!({"status": "running", "step": "terrain tiles"}));
    tokio::spawn(async move {
        let t0 = std::time::Instant::now();
        let res = run(&state, &id, &class, bbox).await;
        let secs = t0.elapsed().as_secs_f64();
        match res {
            Ok(terrain) => write_status(&id, &json!({"status": "completed", "seconds": secs, "terrain": terrain})),
            Err(e) => { log::warn!("depth {id}: {e}"); write_status(&id, &json!({"status": "failed", "error": e, "seconds": secs})) }
        }
        if let Ok(mut r) = running().lock() { r.remove(&id); }
    });
    Ok(Json(json!({"status": "running"})))
}

async fn tool(args: Vec<String>, log: &Path) -> Result<(), String> {
    let f = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(|e| e.to_string())?;
    let f2 = f.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = tokio::process::Command::new(crate::hydro::binary());
    cmd.args(&args).stdout(f).stderr(f2).stdin(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    { cmd.creation_flags(0x0800_0000); }
    let s = cmd.status().await.map_err(|e| format!("Could not start nisar_hydro: {e}"))?;
    if s.success() { return Ok(()); }
    let tail = std::fs::read_to_string(log).unwrap_or_default();
    Err(tail.lines().rev().find(|l| l.trim_start().starts_with("error")).map(|l| l.trim().to_string())
        .unwrap_or_else(|| format!("nisar_hydro stopped with exit code {}", s.code().unwrap_or(-1))))
}

async fn run(state: &crate::AppState, id: &str, class: &Path, b: [f64; 4]) -> Result<Value, String> {
    let out = out_dir(id);
    let log = out.join("run.log");
    let _ = std::fs::write(&log, "");
    let mut notes = Vec::new();
    write_status(id, &json!({"status": "running", "step": "terrain tiles (Copernicus DEM)"}));
    let tiles = dem_tiles(b[0], b[1], b[2], b[3], &mut notes).await;
    let _ = std::fs::write(&log, notes.join("\n") + "\n");
    let tiles = tiles?;
    // One heavy job at a time, shared with flood and hydro runs.
    let _permit = state.processor_semaphore.clone().acquire_owned().await.map_err(|e| e.to_string())?;
    let dem_args = || tiles.iter().flat_map(|p| ["--dem".to_string(), p.display().to_string()]).collect::<Vec<_>>();
    write_status(id, &json!({"status": "running", "step": "water depth"}));
    let mut a = vec!["depth".into(), class.display().to_string()];
    a.extend(dem_args());
    a.extend(["--out".into(), out.display().to_string()]);
    tool(a, &log).await?;
    write_status(id, &json!({"status": "running", "step": "3D terrain"}));
    let mut a = vec!["terrain".to_string()];
    a.extend(dem_args());
    a.extend(["--bbox".into(), format!("{},{},{},{}", b[0], b[1], b[2], b[3]), "--zoom".into(), "6-11".into(),
        "--out".into(), PathBuf::from("results").join("terrain").display().to_string()]);
    tool(a, &log).await?;
    Ok(json!({"meta": "/results/terrain/meta.json", "tiles": "/results/terrain/{z}/{x}/{y}.png"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copernicus_names_and_cells() {
        assert_eq!(tile_name(25, 86), "Copernicus_DSM_COG_10_N25_00_E086_00_DEM");
        assert_eq!(tile_name(-1, -60), "Copernicus_DSM_COG_10_S01_00_W060_00_DEM");
        // Bihar run box: 23.2–26.3 N, 84.4–87.9 E -> 4 × 4 cells.
        let c = cells(23.21, 84.44, 26.28, 87.88);
        assert_eq!(c.len(), 16);
        assert_eq!(c[0], (23, 84));
        assert_eq!(*c.last().unwrap(), (26, 87));
    }

    #[test]
    fn ids_are_checked() {
        assert!(safe_id("run-8fc6be56"));
        assert!(!safe_id("../x"));
        assert!(!safe_id(""));
    }
}
