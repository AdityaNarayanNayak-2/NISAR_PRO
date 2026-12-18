//! InSAR section (dashboard module "InSAR"): NISAR InSAR products on this computer, the NASA catalog
//! for them, and InSAR jobs run by `nisar_hydro` (`insar-deform`, `insar-ifg`, `insar-compare`, `insar-qaoa`;
//! `src/hydro/{gunw,ifg,product,qunwrap}.rs` in the engine). Jobs share the processor slot with flood runs
//! (one heavy job at a time) and only ever get files found in the data folders.
//!
//! GET    /insar/files                          InSAR-relevant NISAR files on disk, parsed from the name
//! GET    /insar/catalog?lat&lon&products&start&end   ASF search (no login), newest first
//! POST   /insar/jobs   {workflow: deform|ifg|compare|quantum, ...}
//! GET    /insar/jobs                           all jobs, newest first
//! GET    /insar/jobs/:id                       job + report + outputs
//! POST   /insar/jobs/:id/cancel
//! DELETE /insar/jobs/:id
use axum::{
    extract::{Path as AxPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tokio::io::AsyncWriteExt;

pub fn root() -> PathBuf {
    PathBuf::from("results").join("insar")
}

fn err(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, Json(json!({ "error": msg.into() }))).into_response()
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

// ───────────────────────────── granule names ─────────────────────────────

/// Facts in a NISAR granule name (same rules as the engine's `hydro/product.rs`).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Granule {
    pub level: String,
    pub product: String,
    pub cycle: Option<u32>,
    pub track: Option<u32>,
    pub direction: Option<String>,
    pub frame: Option<String>,
    pub ref_date: Option<String>,
    pub sec_date: Option<String>,
    pub pair: bool,
}

fn is_time(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() == 15 && b[8] == b'T' && b[..8].iter().chain(&b[9..]).all(u8::is_ascii_digit)
}

pub fn parse_name(name: &str) -> Option<Granule> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = base.strip_suffix(".h5").unwrap_or(base);
    let t: Vec<&str> = stem.split('_').collect();
    if t.len() < 5 || t[0] != "NISAR" || !t[1].starts_with('L') {
        return None;
    }
    let product = t[3].to_string();
    let pair = ["GUNW", "RUNW", "RIFG", "GOFF", "ROFF"].contains(&product.as_str());
    let times: Vec<&str> = t.iter().copied().filter(|s| is_time(s)).collect();
    Some(Granule {
        level: t[1].into(),
        cycle: t.get(4).and_then(|s| s.parse().ok()),
        track: t.get(5).and_then(|s| s.parse().ok()),
        direction: t.get(6).filter(|s| **s == "A" || **s == "D").map(|s| s.to_string()),
        frame: t.get(7).filter(|s| s.chars().next().is_some_and(|c| c.is_ascii_digit())).map(|s| s.to_string()),
        ref_date: times.first().map(|s| s[..8].to_string()),
        sec_date: if pair { times.get(2).map(|s| s[..8].to_string()) } else { None },
        product,
        pair,
    })
}

/// Products the InSAR section works with.
const INSAR_PRODUCTS: [&str; 7] = ["GUNW", "GOFF", "GSLC", "RSLC", "RUNW", "RIFG", "ROFF"];

/// NISAR InSAR files in the data folders (from the viewer's list), with parsed names.
pub fn files() -> Vec<Value> {
    crate::viewer::data_files()
        .into_iter()
        .filter_map(|mut f| {
            let g = parse_name(f["name"].as_str()?)?;
            if !INSAR_PRODUCTS.contains(&g.product.as_str()) {
                return None;
            }
            f["granule"] = serde_json::to_value(&g).ok()?;
            Some(f)
        })
        .collect()
}

fn listed(file: &str, product: &[&str]) -> Result<String, String> {
    let canon = Path::new(file).canonicalize().map_err(|_| format!("{file} was not found"))?.to_string_lossy().to_string();
    let f = files().into_iter().find(|f| f["path"].as_str() == Some(canon.as_str())).ok_or("that file is not in the data folders")?;
    let p = f["granule"]["product"].as_str().unwrap_or("");
    if !product.contains(&p) {
        return Err(format!("this step needs a {} file, got {p}", product.join(" or ")));
    }
    Ok(canon)
}

pub async fn list() -> Json<Value> {
    let files = tokio::task::spawn_blocking(files).await.unwrap_or_default();
    Json(json!({ "files": files, "hydro": crate::hydro::binary_found() }))
}

// ───────────────────────────── NASA catalog ─────────────────────────────

/// Split one CSV line (ASF output: every field quoted, commas inside quotes).
fn csv_fields(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if q && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => q = !q,
            ',' if !q => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

#[derive(Deserialize)]
pub struct CatalogQ {
    lat: f64,
    lon: f64,
    /// Comma list, e.g. GUNW,GOFF,GSLC
    #[serde(default = "default_products")]
    products: String,
    /// YYYY-MM-DD
    start: Option<String>,
    end: Option<String>,
}
fn default_products() -> String {
    "GUNW,GOFF,GSLC".into()
}

fn date_ok(s: &str) -> bool {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

pub async fn catalog(Query(q): Query<CatalogQ>) -> Response {
    if !(q.lat.abs() <= 90.0 && q.lon.abs() <= 180.0) {
        return err(StatusCode::BAD_REQUEST, "lat/lon out of range");
    }
    let prods: Vec<String> = q.products.split(',').map(|s| s.trim().to_ascii_uppercase()).filter(|s| INSAR_PRODUCTS.contains(&s.as_str()) || s == "GCOV").collect();
    if prods.is_empty() {
        return err(StatusCode::BAD_REQUEST, "products: GUNW, GOFF, GSLC, RSLC, RUNW, RIFG, ROFF or GCOV");
    }
    let mut params: Vec<(&str, String)> = vec![
        ("platform", "NISAR".into()),
        ("intersectsWith", format!("POINT({:.5} {:.5})", q.lon, q.lat)),
        ("processingLevel", prods.join(",")),
        ("output", "csv".into()),
        ("maxResults", "500".into()),
    ];
    for (k, v) in [("start", &q.start), ("end", &q.end)] {
        if let Some(d) = v {
            if !date_ok(d) {
                return err(StatusCode::BAD_REQUEST, format!("{k} must be YYYY-MM-DD"));
            }
            params.push((k, format!("{d}T{}Z", if k == "start" { "00:00:00" } else { "23:59:59" })));
        }
    }
    let resp = reqwest::Client::new()
        .get("https://api.daac.asf.alaska.edu/services/search/param")
        .query(&params)
        .header("User-Agent", "NISAR-Pro")
        .timeout(std::time::Duration::from_secs(40))
        .send()
        .await;
    let text = match resp {
        Ok(r) if r.status().is_success() => r.text().await.unwrap_or_default(),
        Ok(r) => return err(StatusCode::BAD_GATEWAY, format!("ASF search answered {}", r.status())),
        Err(_) => return err(StatusCode::BAD_GATEWAY, "Could not reach the ASF search. Check the internet connection."),
    };
    let mut lines = text.lines();
    let Some(head) = lines.next() else { return Json(json!({"items": []})).into_response() };
    let cols = csv_fields(head);
    let idx = |name: &str| cols.iter().position(|c| c == name);
    let (i_name, i_url, i_size) = (idx("Granule Name"), idx("URL"), idx("Size (MB)"));
    let on_disk: std::collections::HashSet<String> = tokio::task::spawn_blocking(crate::viewer::data_files)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|f| f["name"].as_str().map(|n| n.trim_end_matches(".h5").to_string()))
        .collect();
    let mut items: Vec<Value> = lines
        .filter_map(|l| {
            let f = csv_fields(l);
            let name = f.get(i_name?)?.clone();
            let g = parse_name(&name)?;
            let url = f.get(i_url?).cloned().unwrap_or_default();
            let mb: f64 = f.get(i_size?).and_then(|s| s.trim().parse().ok()).unwrap_or(0.0);
            // A download that is still being written (the gateway keeps going when the page closes).
            let part = Path::new("data").join(format!("{name}.h5.part"));
            let partial_bytes = std::fs::metadata(&part)
                .ok()
                .filter(|m| m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < 120))
                .map(|m| m.len());
            Some(json!({"name": name, "granule": g, "url": url, "size_mb": mb, "on_disk": on_disk.contains(&name), "downloading_bytes": partial_bytes}))
        })
        .collect();
    items.sort_by(|a, b| b["granule"]["ref_date"].as_str().cmp(&a["granule"]["ref_date"].as_str()));
    Json(json!({"items": items, "lat": q.lat, "lon": q.lon, "products": prods, "source": "ASF search API (Alaska Satellite Facility), no login"})).into_response()
}

// ───────────────────────────── jobs ─────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InsarRequest {
    pub workflow: String,
    pub gunw: Option<String>,
    pub reference: Option<String>,
    pub secondary: Option<String>,
    /// For compare: the id of a finished ifg job.
    pub ifg_job: Option<String>,
    pub pol: Option<String>,
    pub min_coherence: Option<f32>,
    #[serde(default = "yes")]
    pub iono: bool,
    pub ref_lat: Option<f64>,
    pub ref_lon: Option<f64>,
    #[serde(default)]
    pub all_components: bool,
    pub looks: Option<String>,
    /// south, west, north, east
    pub bbox: Option<[f64; 4]>,
    /// quantum: patch side (2 or 3) and QAOA depth (1-6); near point in ref_lat/ref_lon
    pub q_size: Option<usize>,
    pub q_p: Option<usize>,
    /// deform: report the change at this point (e.g. a dam)
    pub probe_lat: Option<f64>,
    pub probe_lon: Option<f64>,
    /// Free label carried with the job (e.g. the monitored asset id); not passed to the tool.
    pub asset: Option<String>,
}
fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InsarJob {
    pub id: String,
    pub workflow: String,
    pub status: String,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub seconds: Option<f64>,
    pub error: Option<String>,
    pub command_line: String,
    pub request: InsarRequest,
}

fn safe_id(id: &str) -> bool {
    id.starts_with("in_") && id.len() < 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn running() -> &'static Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>> {
    static R: OnceLock<Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(HashMap::new()))
}

fn pol_ok(p: &str) -> bool {
    matches!(p, "HH" | "HV" | "VV" | "VH")
}

/// Arguments for `nisar_hydro`, from a request whose files are checked against the data folders.
pub fn build_args(req: &InsarRequest, out: &Path, check: &dyn Fn(&str, &[&str]) -> Result<String, String>) -> Result<Vec<String>, String> {
    let mut a: Vec<String> = Vec::new();
    let pol = req.pol.as_deref().map(|p| p.to_ascii_uppercase());
    if let Some(p) = &pol {
        if !pol_ok(p) {
            return Err("pol must be HH, HV, VV or VH".into());
        }
    }
    match req.workflow.as_str() {
        "deform" => {
            let g = check(req.gunw.as_deref().ok_or("choose a GUNW file")?, &["GUNW"])?;
            a.extend(["insar-deform".into(), g, "--out".into(), out.to_string_lossy().into()]);
            if let Some(p) = pol {
                a.extend(["--pol".into(), p]);
            }
            if let Some(c) = req.min_coherence {
                if !(0.0..=0.99).contains(&c) {
                    return Err("min_coherence must be between 0 and 0.99".into());
                }
                a.extend(["--min-coherence".into(), c.to_string()]);
            }
            if !req.iono {
                a.push("--no-iono".into());
            }
            match (req.ref_lat, req.ref_lon) {
                (Some(la), Some(lo)) if la.abs() <= 90.0 && lo.abs() <= 180.0 => a.extend(["--ref".into(), format!("{la},{lo}")]),
                (None, None) => {}
                _ => return Err("reference point needs both lat and lon".into()),
            }
            if req.all_components {
                a.push("--all-components".into());
            }
            match (req.probe_lat, req.probe_lon) {
                (Some(la), Some(lo)) if la.abs() <= 90.0 && lo.abs() <= 180.0 => a.extend(["--probe".into(), format!("{la},{lo}")]),
                (None, None) => {}
                _ => return Err("the asset point needs both lat and lon".into()),
            }
        }
        "ifg" => {
            let r = check(req.reference.as_deref().ok_or("choose the earlier GSLC")?, &["GSLC"])?;
            let s = check(req.secondary.as_deref().ok_or("choose the later GSLC")?, &["GSLC"])?;
            if r == s {
                return Err("choose two different dates".into());
            }
            a.extend(["insar-ifg".into(), r, s, "--out".into(), out.to_string_lossy().into()]);
            a.extend(["--pol".into(), pol.unwrap_or_else(|| "HH".into())]);
            let looks = req.looks.clone().unwrap_or_else(|| "4x4".into());
            let ok = looks.split_once('x').and_then(|(y, x)| Some((y.parse::<u32>().ok()?, x.parse::<u32>().ok()?))).is_some_and(|(y, x)| (1..=64).contains(&y) && (1..=64).contains(&x));
            if !ok {
                return Err("looks must be like 4x4 (1 to 64 each)".into());
            }
            a.extend(["--looks".into(), looks]);
            if let Some([s0, w, n, e]) = req.bbox {
                if !(s0 < n && w < e && s0.abs() <= 90.0 && n.abs() <= 90.0 && w.abs() <= 180.0 && e.abs() <= 180.0) {
                    return Err("bbox must be south, west, north, east".into());
                }
                a.extend(["--bbox".into(), format!("{s0},{w},{n},{e}")]);
            }
        }
        "compare" => {
            let id = req.ifg_job.as_deref().ok_or("choose a finished interferogram job")?;
            if !safe_id(id) {
                return Err("bad job id".into());
            }
            let dir = root().join(id).join("out");
            if !dir.join("phase.tif").exists() {
                return Err("that interferogram job has no phase.tif (not finished?)".into());
            }
            let g = check(req.gunw.as_deref().ok_or("choose the GUNW of the same pair")?, &["GUNW"])?;
            a.extend(["insar-compare".into(), dir.to_string_lossy().into(), g]);
            if let Some(p) = pol {
                a.extend(["--pol".into(), p]);
            }
        }
        "quantum" => {
            let g = check(req.gunw.as_deref().ok_or("choose a GUNW file")?, &["GUNW"])?;
            a.extend(["insar-qaoa".into(), g, "--out".into(), out.to_string_lossy().into()]);
            if let Some(p) = pol {
                a.extend(["--pol".into(), p]);
            }
            let size = req.q_size.unwrap_or(3);
            if !(2..=3).contains(&size) {
                return Err("patch size must be 2 or 3 pixels".into());
            }
            let p = req.q_p.unwrap_or(3);
            if !(1..=6).contains(&p) {
                return Err("QAOA depth must be 1 to 6".into());
            }
            a.extend(["--size".into(), size.to_string(), "--p".into(), p.to_string()]);
            if let Some(c) = req.min_coherence {
                if !(0.0..=0.99).contains(&c) {
                    return Err("min_coherence must be between 0 and 0.99".into());
                }
                a.extend(["--min-coherence".into(), c.to_string()]);
            }
            match (req.ref_lat, req.ref_lon) {
                (Some(la), Some(lo)) if la.abs() <= 90.0 && lo.abs() <= 180.0 => a.extend(["--near".into(), format!("{la},{lo}")]),
                (None, None) => {}
                _ => return Err("the point needs both lat and lon".into()),
            }
        }
        w => return Err(format!("unknown workflow '{w}': deform, ifg, compare or quantum")),
    }
    Ok(a)
}

fn write_meta(j: &InsarJob) {
    let dir = root().join(&j.id);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("job.json"), serde_json::to_vec_pretty(j).unwrap_or_default());
}

fn read_meta(id: &str) -> Option<InsarJob> {
    let mut j: InsarJob = serde_json::from_slice(&std::fs::read(root().join(id).join("job.json")).ok()?).ok()?;
    // A run left "running" by a gateway that was closed is not running any more.
    if j.status == "running" && !running().lock().unwrap().contains_key(id) {
        j.status = "failed".into();
        j.error = Some("Stopped: NISAR Pro was closed while this ran. Run it again.".into());
    }
    Some(j)
}

pub async fn start(State(state): State<crate::AppState>, Json(req): Json<InsarRequest>) -> Response {
    if !crate::hydro::binary_found() {
        return err(StatusCode::SERVICE_UNAVAILABLE, "nisar_hydro was not found next to the engine (build it: cargo build --release --bin nisar_hydro)");
    }
    let id = format!("in_{}_{}", chrono::Utc::now().format("%Y%m%d_%H%M%S"), &uuid::Uuid::new_v4().simple().to_string()[..6]);
    let dir = root().join(&id);
    let out = dir.join("out");
    let req2 = req.clone();
    let out2 = out.clone();
    let args = match tokio::task::spawn_blocking(move || build_args(&req2, &out2, &listed)).await {
        Ok(Ok(a)) => a,
        Ok(Err(e)) => return err(StatusCode::BAD_REQUEST, e),
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("cannot create {}: {e}", dir.display()));
    }
    let shown: Vec<String> = args
        .iter()
        .map(|a| if Path::new(a) == out { "out".into() } else { Path::new(a).file_name().filter(|_| a.contains('/') || a.contains('\\')).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| a.clone()) })
        .collect();
    let job = InsarJob {
        id: id.clone(),
        workflow: req.workflow.clone(),
        status: "running".into(),
        created_at: now(),
        finished_at: None,
        seconds: None,
        error: None,
        command_line: format!("nisar_hydro {}", shown.join(" ")),
        request: req,
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    running().lock().unwrap().insert(id.clone(), tx);
    write_meta(&job);
    tokio::spawn(execute(state, job.clone(), args, rx));
    Json(serde_json::to_value(&job).unwrap_or_default()).into_response()
}

fn finish(j: &mut InsarJob, status: &str, error: Option<String>, secs: f64) {
    j.status = status.into();
    j.error = error;
    j.finished_at = Some(now());
    j.seconds = Some((secs * 10.0).round() / 10.0);
    write_meta(j);
    running().lock().unwrap().remove(&j.id);
}

async fn execute(state: crate::AppState, mut job: InsarJob, args: Vec<String>, mut cancel: tokio::sync::oneshot::Receiver<()>) {
    let dir = root().join(&job.id);
    let log_path = dir.join("run.log");
    let mut log = match tokio::fs::File::create(&log_path).await {
        Ok(f) => f,
        Err(e) => {
            finish(&mut job, "failed", Some(format!("cannot write the log: {e}")), 0.0);
            return;
        }
    };
    let _ = log.write_all(format!("$ {}\nwaiting for a free processor slot...\n", job.command_line).as_bytes()).await;
    let permit = tokio::select! {
        p = state.processor_semaphore.clone().acquire_owned() => p.ok(),
        _ = &mut cancel => None,
    };
    let Some(_permit) = permit else {
        finish(&mut job, "cancelled", Some("Cancelled before it started.".into()), 0.0);
        return;
    };
    let _ = log.write_all(b"started\n").await;
    let t0 = std::time::Instant::now();
    let (Ok(o), Ok(e)) = (log.try_clone().await, log.try_clone().await) else {
        finish(&mut job, "failed", Some("cannot open the log".into()), 0.0);
        return;
    };
    let mut cmd = tokio::process::Command::new(crate::hydro::binary());
    cmd.args(&args)
        .stdout(o.into_std().await)
        .stderr(e.into_std().await)
        .stdin(std::process::Stdio::null())
        .env("RAYON_NUM_THREADS", std::thread::available_parallelism().map(|n| n.get().min(4)).unwrap_or(2).to_string())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            finish(&mut job, "failed", Some(format!("could not start nisar_hydro: {e}")), 0.0);
            return;
        }
    };
    let outcome = tokio::select! {
        s = child.wait() => Some(s),
        _ = &mut cancel => { let _ = child.kill().await; None }
    };
    let secs = t0.elapsed().as_secs_f64();
    match outcome {
        None => finish(&mut job, "cancelled", Some("Cancelled.".into()), secs),
        Some(Ok(s)) if s.success() => finish(&mut job, "completed", None, secs),
        Some(Ok(s)) => {
            let tail = std::fs::read_to_string(&log_path).unwrap_or_default();
            let msg = tail
                .lines()
                .rev()
                .find(|l| l.trim_start().starts_with("error"))
                .map(|l| l.trim().trim_start_matches("error:").trim().to_string())
                .unwrap_or_else(|| format!("nisar_hydro stopped with exit code {}", s.code().unwrap_or(-1)));
            finish(&mut job, "failed", Some(msg), secs)
        }
        Some(Err(e)) => finish(&mut job, "failed", Some(e.to_string()), secs),
    }
}

/// Job with its report, comparison and output files (URLs under /results and viewer paths).
fn detail(id: &str) -> Option<Value> {
    let job = read_meta(id)?;
    let dir = root().join(id);
    let out = dir.join("out");
    let read = |p: PathBuf| std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    // compare writes into the ifg job's folder
    let report = read(out.join("report.json"));
    let compare = if job.workflow == "compare" {
        job.request.ifg_job.as_ref().and_then(|j| read(root().join(j).join("out").join("compare_gunw.json")))
    } else {
        read(out.join("compare_gunw.json"))
    };
    let mut outputs = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&out) {
        for e in rd.flatten() {
            let p = e.path();
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if name.ends_with(".part") {
                continue;
            }
            outputs.push(json!({
                "name": name,
                "size_bytes": e.metadata().map(|m| m.len()).unwrap_or(0),
                "url": format!("/results/insar/{id}/out/{name}"),
                "path": p.canonicalize().unwrap_or(p.clone()).to_string_lossy(),
            }));
        }
    }
    outputs.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    let log: Vec<String> = std::fs::read_to_string(dir.join("run.log")).unwrap_or_default().lines().rev().take(12).map(String::from).collect::<Vec<_>>().into_iter().rev().collect();
    let mut v = serde_json::to_value(&job).ok()?;
    v["report"] = report.unwrap_or(Value::Null);
    v["compare"] = compare.unwrap_or(Value::Null);
    v["quantum"] = read(out.join("unwrap_quantum.json")).unwrap_or(Value::Null);
    v["outputs"] = json!(outputs);
    v["log_tail"] = json!(log);
    Some(v)
}

pub async fn jobs() -> Json<Vec<Value>> {
    let list = tokio::task::spawn_blocking(|| {
        let mut v: Vec<Value> = std::fs::read_dir(root())
            .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_str().filter(|n| safe_id(n)).and_then(|n| read_meta(n)).and_then(|j| serde_json::to_value(j).ok())).collect())
            .unwrap_or_default();
        v.sort_by(|a, b| b["created_at"].as_i64().cmp(&a["created_at"].as_i64()));
        v
    })
    .await
    .unwrap_or_default();
    Json(list)
}

pub async fn get(AxPath(id): AxPath<String>) -> Response {
    if !safe_id(&id) {
        return err(StatusCode::BAD_REQUEST, "bad id");
    }
    match tokio::task::spawn_blocking(move || detail(&id)).await.ok().flatten() {
        Some(v) => Json(v).into_response(),
        None => err(StatusCode::NOT_FOUND, "no such job"),
    }
}

pub async fn cancel(AxPath(id): AxPath<String>) -> StatusCode {
    match running().lock().unwrap().remove(&id) {
        Some(tx) => {
            let _ = tx.send(());
            StatusCode::NO_CONTENT
        }
        None => StatusCode::NOT_FOUND,
    }
}

pub async fn delete(AxPath(id): AxPath<String>) -> StatusCode {
    if !safe_id(&id) || running().lock().unwrap().contains_key(&id) {
        return StatusCode::CONFLICT;
    }
    match std::fs::remove_dir_all(root().join(&id)) {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(_) => StatusCode::NOT_FOUND,
    }
}

/// InSAR outputs the viewer may open (GeoTIFFs of finished jobs).
pub fn output_tifs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root()) {
        for e in rd.flatten() {
            if let Ok(o) = std::fs::read_dir(e.path().join("out")) {
                for f in o.flatten() {
                    let p = f.path();
                    if p.extension().is_some_and(|x| x == "tif") {
                        v.push(p);
                    }
                }
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_parse() {
        let g = parse_name("NISAR_L2_PR_GUNW_033_106_D_073_034_2000_SH_20261019T133100_20261019T133134_20261031T133059_20261031T133134_P05036_N_F_J_001.h5").unwrap();
        assert_eq!((g.product.as_str(), g.track, g.direction.as_deref(), g.ref_date.as_deref(), g.sec_date.as_deref()), ("GUNW", Some(106), Some("D"), Some("20261019"), Some("20261031")));
        let s = parse_name("NISAR_L2_PR_GSLC_037_055_A_017_4005_DHDH_A_20261203T000452_20261203T000526_P05036_N_F_J_001").unwrap();
        assert_eq!((s.product.as_str(), s.frame.as_deref(), s.sec_date), ("GSLC", Some("017"), None));
        assert!(parse_name("readme.txt").is_none());
    }

    #[test]
    fn csv_quotes() {
        assert_eq!(csv_fields(r#""a","b,c","d""e""#), vec!["a", "b,c", "d\"e"]);
    }

    #[test]
    fn args_only_for_listed_files_and_valid_options() {
        let ok = |f: &str, p: &[&str]| -> Result<String, String> {
            let prod = if f.contains("GUNW") { "GUNW" } else if f.contains("GSLC") { "GSLC" } else { "X" };
            if f.starts_with("/data/") && p.contains(&prod) { Ok(f.to_string()) } else { Err("not listed".into()) }
        };
        let out = Path::new("results/insar/x/out");
        let mut r = InsarRequest { workflow: "deform".into(), gunw: Some("/etc/passwd".into()), iono: true, ..Default::default() };
        assert!(build_args(&r, out, &ok).is_err());
        r.gunw = Some("/data/G_GUNW.h5".into());
        r.min_coherence = Some(0.4);
        r.ref_lat = Some(30.9);
        assert!(build_args(&r, out, &ok).is_err(), "lat without lon");
        r.ref_lon = Some(79.1);
        let a = build_args(&r, out, &ok).unwrap();
        assert_eq!(a, ["insar-deform", "/data/G_GUNW.h5", "--out", "results/insar/x/out", "--min-coherence", "0.4", "--ref", "30.9,79.1"]);
        let i = InsarRequest { workflow: "ifg".into(), reference: Some("/data/a_GSLC.h5".into()), secondary: Some("/data/b_GSLC.h5".into()), looks: Some("4x99".into()), ..Default::default() };
        assert!(build_args(&i, out, &ok).is_err(), "looks too big");
        let i = InsarRequest { looks: Some("4x4".into()), pol: Some("hv".into()), ..i };
        assert_eq!(build_args(&i, out, &ok).unwrap()[5..], ["--pol", "HV", "--looks", "4x4"]);
        let bad = InsarRequest { workflow: "ifg".into(), reference: Some("/data/a_GUNW.h5".into()), secondary: Some("/data/b_GSLC.h5".into()), ..Default::default() };
        assert!(build_args(&bad, out, &ok).is_err(), "GUNW is not a GSLC");
        assert!(safe_id("in_20261217_081500_abc123") && !safe_id("../x") && !safe_id("hy_1"));
        let q = InsarRequest { workflow: "quantum".into(), gunw: Some("/data/G_GUNW.h5".into()), q_p: Some(9), ..Default::default() };
        assert!(build_args(&q, out, &ok).is_err(), "depth too deep");
        let q = InsarRequest { q_p: Some(2), q_size: Some(4), ..q };
        assert!(build_args(&q, out, &ok).is_err(), "patch too big");
        let q = InsarRequest { q_size: None, ref_lat: Some(21.53), ref_lon: Some(83.87), ..q };
        assert_eq!(build_args(&q, out, &ok).unwrap(), ["insar-qaoa", "/data/G_GUNW.h5", "--out", "results/insar/x/out", "--size", "3", "--p", "2", "--near", "21.53,83.87"]);
    }
}
