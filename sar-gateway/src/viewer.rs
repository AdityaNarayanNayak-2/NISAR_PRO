//! NISAR data viewer (dashboard module "Viewer"): browse any 2-D layer of any NISAR HDF5 file at
//! native pixels, and export a window as GeoTIFF / PNG / JPEG. The work is done by `nisar_hydro`
//! (`view-layers`, `view-prep`, `view-tile`, `view-export`, see `hydro/view.rs`); this file runs it
//! and only ever passes files found in the data folders (or uploaded into `data/`).
//!
//! GET  /viewer/files                         NISAR .h5 files in the data folders
//! POST /viewer/upload                        multipart `file`, streamed to `data/`
//! GET  /viewer/layers?file=                  2-D layers of a file
//! POST /viewer/prep   {file, dataset, part}  overview + statistics (built once, cached)
//! GET  /viewer/tile?file&dataset&part&level&tx&ty   256 x 256 raw f32 (little-endian)
//! POST /viewer/export {file, dataset, part, level, window, format, db, lo, hi, cmap}
//! GET  /viewer/download/:name                an exported file
use axum::{
    body::Body,
    extract::{Multipart, Path as AxPath, Query},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tokio::process::Command;
use tokio::sync::{Mutex, Semaphore};

const CACHE: &str = "results/viewer/cache";
const EXPORTS: &str = "results/viewer/exports";

fn tile_slots() -> &'static Semaphore {
    static S: OnceLock<Semaphore> = OnceLock::new();
    S.get_or_init(|| Semaphore::new(4))
}
fn prep_lock() -> &'static Mutex<()> {
    static M: OnceLock<Mutex<()>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(()))
}

fn err(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, Json(json!({ "error": msg.into() }))).into_response()
}

/// Any NISAR HDF5 product: `NISAR_*.h5` (or any `.h5` / `.he5` in an upload).
fn is_nisar(p: &Path) -> bool {
    let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    n.ends_with(".h5") || n.ends_with(".he5") || n.ends_with(".hdf5")
}

/// GeoTIFF (published rasters, Sentinel-1 RTC, InSAR outputs).
fn is_tif(p: &Path) -> bool {
    let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    n.ends_with(".tif") || n.ends_with(".tiff")
}

/// Files the viewer may open: .h5 and .tif in the data folders (one level of subfolders) and the
/// GeoTIFFs of finished InSAR jobs, newest first.
pub fn files() -> Vec<Value> {
    let mut v = data_files();
    for p in crate::insar::output_tifs() {
        let md = p.metadata().ok();
        let canon = p.canonicalize().unwrap_or(p.clone());
        let job = p.parent().and_then(|o| o.parent()).and_then(|j| j.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        v.push(json!({ "path": canon.to_string_lossy(), "name": format!("{job}/{name}"), "size_bytes": md.map(|m| m.len()).unwrap_or(0),
                       "product": "GeoTIFF", "band": Value::Null, "date": Value::Null, "insar_job": job }));
    }
    v
}

/// .h5 and .tif files in the data folders.
pub fn data_files() -> Vec<Value> {
    let mut out: Vec<(std::time::SystemTime, Value)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in crate::jobs::data_dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            let cands: Vec<PathBuf> = if p.is_dir() {
                std::fs::read_dir(&p).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
            } else {
                vec![p]
            };
            for c in cands {
                if !c.is_file() || !(is_nisar(&c) || is_tif(&c)) {
                    continue;
                }
                let canon = c.canonicalize().unwrap_or(c.clone());
                let key = canon.to_string_lossy().to_string();
                if !seen.insert(key.clone()) {
                    continue;
                }
                let md = c.metadata().ok();
                let name = c.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                // The same granule copied into two folders: list it once.
                if !seen.insert(format!("{name}|{}", md.as_ref().map(|m| m.len()).unwrap_or(0))) {
                    continue;
                }
                let product = ["GCOV", "GSLC", "RSLC", "GUNW", "RIFG", "RUNW", "ROFF", "GOFF", "SME2"].into_iter().find(|p| name.contains(p)).or(is_tif(&c).then_some("GeoTIFF"));
                let band = if name.starts_with("NISAR_L") { Some("L") } else if name.starts_with("NISAR_S") { Some("S") } else { None };
                out.push((
                    md.as_ref().and_then(|m| m.modified().ok()).unwrap_or(std::time::UNIX_EPOCH),
                    json!({ "path": key, "name": name, "size_bytes": md.map(|m| m.len()).unwrap_or(0), "product": product, "band": band,
                            "date": crate::jobs::granule_date(&name) }),
                ));
            }
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().map(|x| x.1).collect()
}

/// `file` only if it is one of `files()` (never an arbitrary path from the browser).
fn allowed(file: &str) -> Option<String> {
    let canon = Path::new(file).canonicalize().ok()?.to_string_lossy().to_string();
    files().into_iter().any(|f| f["path"].as_str() == Some(canon.as_str())).then_some(canon)
}

fn part_ok(p: &str) -> bool {
    matches!(p, "power" | "abs" | "re" | "im" | "phase")
}

async fn run(args: Vec<String>) -> Result<Vec<u8>, String> {
    let bin = crate::hydro::binary();
    let mut cmd = Command::new(&bin);
    cmd.args(&args).env("RAYON_NUM_THREADS", std::thread::available_parallelism().map(|n| n.get().min(4)).unwrap_or(2).to_string());
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashing up per tile
    }
    let out = cmd
        .output()
        .await
        .map_err(|e| format!("cannot start {bin}: {e}"))?;
    if !out.status.success() {
        let e = String::from_utf8_lossy(&out.stderr);
        let line = e.lines().rev().find(|l| l.starts_with("error:")).unwrap_or(e.lines().last().unwrap_or("failed"));
        return Err(line.trim_start_matches("error:").trim().to_string());
    }
    Ok(out.stdout)
}

fn json_of(bytes: &[u8]) -> Result<Value, String> {
    let s = String::from_utf8_lossy(bytes);
    let line = s.lines().rev().find(|l| l.trim_start().starts_with('{')).ok_or("no JSON from nisar_hydro")?;
    serde_json::from_str(line).map_err(|e| e.to_string())
}

pub async fn list() -> Json<Value> {
    Json(json!({ "files": files(), "hydro": crate::hydro::binary_found() }))
}

#[derive(Deserialize)]
pub struct FileQ {
    file: String,
}

pub async fn layers(Query(q): Query<FileQ>) -> Response {
    let Some(f) = allowed(&q.file) else { return err(StatusCode::NOT_FOUND, "file not in the data folders") };
    match run(vec!["view-layers".into(), f]).await.and_then(|b| json_of(&b)) {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(StatusCode::UNPROCESSABLE_ENTITY, e),
    }
}

#[derive(Deserialize)]
pub struct LayerQ {
    file: String,
    dataset: String,
    #[serde(default = "power")]
    part: String,
}
fn power() -> String {
    "power".into()
}

fn layer_args(cmd: &str, f: String, dataset: &str, part: &str) -> Vec<String> {
    vec![cmd.into(), f, "--dataset".into(), dataset.into(), "--part".into(), part.into(), "--cache".into(), CACHE.into()]
}

pub async fn prep(Json(q): Json<LayerQ>) -> Response {
    let Some(f) = allowed(&q.file) else { return err(StatusCode::NOT_FOUND, "file not in the data folders") };
    if !part_ok(&q.part) {
        return err(StatusCode::BAD_REQUEST, "bad part");
    }
    // One overview build at a time (each streams a whole layer; two at once would double memory).
    let _g = prep_lock().lock().await;
    match run(layer_args("view-prep", f, &q.dataset, &q.part)).await.and_then(|b| json_of(&b)) {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(StatusCode::UNPROCESSABLE_ENTITY, e),
    }
}

#[derive(Deserialize)]
pub struct TileQ {
    file: String,
    dataset: String,
    #[serde(default = "power")]
    part: String,
    level: u32,
    tx: usize,
    ty: usize,
}

pub async fn tile(Query(q): Query<TileQ>) -> Response {
    let Some(f) = allowed(&q.file) else { return err(StatusCode::NOT_FOUND, "file not in the data folders") };
    if !part_ok(&q.part) || q.level > 20 {
        return err(StatusCode::BAD_REQUEST, "bad part or level");
    }
    let _slot = tile_slots().acquire().await;
    let mut a = layer_args("view-tile", f, &q.dataset, &q.part);
    a.extend(["--level".into(), q.level.to_string(), "--tx".into(), q.tx.to_string(), "--ty".into(), q.ty.to_string()]);
    match run(a).await {
        Ok(b) if b.len() == 256 * 256 * 4 => (
            [(header::CONTENT_TYPE, "application/octet-stream"), (header::CACHE_CONTROL, "private, max-age=86400")],
            b,
        )
            .into_response(),
        Ok(_) => err(StatusCode::INTERNAL_SERVER_ERROR, "short tile"),
        Err(e) => err(StatusCode::UNPROCESSABLE_ENTITY, e),
    }
}

#[derive(Deserialize)]
pub struct ExportQ {
    file: String,
    dataset: String,
    #[serde(default = "power")]
    part: String,
    level: u32,
    window: Option<[usize; 4]>,
    format: String,
    #[serde(default)]
    db: bool,
    lo: Option<f32>,
    hi: Option<f32>,
    cmap: Option<String>,
}

pub async fn export(Json(q): Json<ExportQ>) -> Response {
    let Some(f) = allowed(&q.file) else { return err(StatusCode::NOT_FOUND, "file not in the data folders") };
    let ext = match q.format.as_str() {
        "png" => "png",
        "jpg" | "jpeg" => "jpg",
        "tif" | "tiff" | "geotiff" => "tif",
        _ => return err(StatusCode::BAD_REQUEST, "format must be png, jpg or tif"),
    };
    let cmap = q.cmap.clone().unwrap_or_else(|| "grey".into());
    if !part_ok(&q.part) || q.level > 20 || !matches!(cmap.as_str(), "grey" | "heat" | "viridis" | "phase" | "diverging") {
        return err(StatusCode::BAD_REQUEST, "bad part, level or colour map");
    }
    let stem = Path::new(&f).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let short: String = stem.chars().take(60).collect();
    let layer = q.dataset.rsplit('/').next().unwrap_or("layer").replace(|c: char| !c.is_ascii_alphanumeric(), "");
    let name = format!("{short}_{layer}_L{}_{}.{ext}", q.level, &uuid::Uuid::new_v4().to_string()[..8]);
    let out = Path::new(EXPORTS).join(&name);
    let mut a = layer_args("view-export", f, &q.dataset, &q.part);
    a.extend(["--level".into(), q.level.to_string(), "--format".into(), ext.into(), "--out".into(), out.to_string_lossy().into_owned(), "--cmap".into(), cmap]);
    if let Some(w) = q.window {
        a.extend(["--window".into(), format!("{},{},{},{}", w[0], w[1], w[2], w[3])]);
    }
    if q.db {
        a.push("--db".into());
    }
    if let (Some(lo), Some(hi)) = (q.lo, q.hi) {
        a.extend(["--lo".into(), lo.to_string(), "--hi".into(), hi.to_string()]);
    }
    let _g = prep_lock().lock().await;
    match run(a).await.and_then(|b| json_of(&b)) {
        Ok(mut v) => {
            v["name"] = json!(name);
            v["url"] = json!(format!("/viewer/download/{name}"));
            v["size_bytes"] = json!(std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0));
            let world = out.with_extension(if ext == "png" { "pgw" } else { "jgw" });
            if ext != "tif" && world.exists() {
                v["world_file"] = json!(format!("/viewer/download/{}", world.file_name().unwrap().to_string_lossy()));
            }
            Json(v).into_response()
        }
        Err(e) => err(StatusCode::UNPROCESSABLE_ENTITY, e),
    }
}

pub async fn download(AxPath(name): AxPath<String>) -> Response {
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return err(StatusCode::BAD_REQUEST, "bad name");
    }
    let p = Path::new(EXPORTS).join(&name);
    let Ok(file) = tokio::fs::File::open(&p).await else { return err(StatusCode::NOT_FOUND, "not found") };
    let len = file.metadata().await.map(|m| m.len()).unwrap_or(0);
    let ctype = match p.extension().and_then(|e| e.to_str()) {
        Some("png") => "image/png",
        Some("jpg") => "image/jpeg",
        Some("tif") => "image/tiff",
        _ => "text/plain",
    };
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(file));
    (
        [
            (header::CONTENT_TYPE, ctype.to_string()),
            (header::CONTENT_LENGTH, len.to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        body,
    )
        .into_response()
}

/// Stream an uploaded NISAR file into `data/` (first data folder), so it shows up in the list.
pub async fn upload(mut mp: Multipart) -> Response {
    let dir = PathBuf::from("data");
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    while let Ok(Some(mut field)) = mp.next_field().await {
        if field.name() != Some("file") {
            continue;
        }
        let raw = field.file_name().unwrap_or("upload.h5").to_string();
        let base: String = Path::new(&raw).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if base.is_empty() || !(is_nisar(Path::new(&base)) || is_tif(Path::new(&base))) {
            return err(StatusCode::BAD_REQUEST, "only NISAR HDF5 (.h5) or GeoTIFF (.tif) files");
        }
        let dest = dir.join(&base);
        let tmp = dir.join(format!("{base}.part"));
        let Ok(mut fh) = tokio::fs::File::create(&tmp).await else { return err(StatusCode::INTERNAL_SERVER_ERROR, "cannot write to data/") };
        use tokio::io::AsyncWriteExt;
        loop {
            match field.chunk().await {
                Ok(Some(c)) => {
                    if let Err(e) = fh.write_all(&c).await {
                        let _ = tokio::fs::remove_file(&tmp).await;
                        return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    let _ = tokio::fs::remove_file(&tmp).await;
                    return err(StatusCode::BAD_REQUEST, format!("upload stopped: {e}"));
                }
            }
        }
        let _ = fh.flush().await;
        drop(fh);
        if let Err(e) = tokio::fs::rename(&tmp, &dest).await {
            return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
        }
        let path = dest.canonicalize().unwrap_or(dest).to_string_lossy().into_owned();
        return Json(json!({ "path": path, "name": base })).into_response();
    }
    err(StatusCode::BAD_REQUEST, "no file")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_hdf5_files() {
        assert!(is_nisar(Path::new("NISAR_L2_PR_GCOV_x.h5")));
        assert!(!is_nisar(Path::new("/etc/passwd")));
        assert!(!is_nisar(Path::new("a.tif")) && is_tif(Path::new("x/los_mm.TIF")) && !is_tif(Path::new("a.tiffany")));
        assert!(allowed("/etc/passwd").is_none());
        assert!(part_ok("power") && !part_ok("rm -rf"));
    }
}
