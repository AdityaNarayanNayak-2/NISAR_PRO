//! Hydro tools: run the `nisar_hydro` binary (sar_science_processor/src/bin/nisar_hydro.rs) from
//! the dashboard. It is separate from the flood engine and never changes engine runs.
//!
//! - `POST /hydro` starts one command (`water`, `change`, `stack`, `pol`, `inspect`) on scenes
//!   from `/scenes` only (no other file paths). It waits for the engine slot, so a hydro run and a
//!   flood run never use the memory at the same time.
//! - `GET /hydro` lists hydro runs, newest first; `GET /hydro/:id` gives one run with its summary
//!   JSON, output files and the end of the log; `POST /hydro/:id/cancel`, `DELETE /hydro/:id`.
//! - Each run lives in `results/hydro/<id>/`: `hydro.json` (request, command line, status),
//!   `run.log` (everything the tool printed), `out/` (GeoTIFF, PNG, CSV, JSON written by the tool).
//!
//! In public demo mode visitors can only look (POST needs the admin login, see public.rs).
use axum::{extract::{Path as AxPath, State}, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct HydroRequest {
    pub command: String,
    pub files: Vec<String>,
    #[serde(default)] pub pol: Option<String>,
    #[serde(default)] pub pol2: Option<String>,
    #[serde(default)] pub freq: Option<String>,
    /// auto, otsu, ki or a dB value
    #[serde(default)] pub thr: Option<String>,
    /// LAT,LON (with km)
    #[serde(default)] pub center: Option<[f64; 2]>,
    #[serde(default)] pub km: Option<f64>,
    /// S,W,N,E
    #[serde(default)] pub bbox: Option<[f64; 4]>,
    #[serde(default)] pub edge: Option<u32>,
    #[serde(default)] pub min_px: Option<u32>,
    #[serde(default)] pub nisar_mask: bool,
    #[serde(default)] pub common_thr: bool,
    #[serde(default)] pub change_db: Option<f64>,
    #[serde(default)] pub k: Option<u32>,
    // forest
    /// reference class map: one of `/hydro/references`
    #[serde(default)] pub labels: Option<String>,
    /// e.g. "5,14,16"
    #[serde(default)] pub classes: Option<String>,
    /// feature window sizes, e.g. "1,3,7,15,31"
    #[serde(default)] pub scales: Option<String>,
    #[serde(default)] pub square_km: Option<f64>,
    #[serde(default)] pub per_class: Option<u32>,
    #[serde(default)] pub trees: Option<u32>,
    #[serde(default)] pub smooth: Option<u32>,
    #[serde(default)] pub map_all: bool,
    // qaoa (quantum demo on a tiny patch)
    #[serde(default)] pub q_rows: Option<u32>,
    #[serde(default)] pub q_cols: Option<u32>,
    #[serde(default)] pub q_p: Option<u32>,
    #[serde(default)] pub coupling: Option<f64>,
    /// qaoa: pixel block (1 = native 10 m ... 8 = 80 m) and where the fields come from (engine | otsu)
    #[serde(default)] pub q_looks: Option<u32>,
    #[serde(default)] pub q_model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HydroRun {
    pub id: String,
    pub command: String,
    pub status: String, // running | completed | failed | cancelled | interrupted
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub seconds: Option<f64>,
    pub error: Option<String>,
    /// The command line as it would be typed (`nisar_hydro water A.h5 --out ...`), for the log and for learning.
    pub command_line: String,
    pub request: HydroRequest,
}

const COMMANDS: &[&str] = &["water", "change", "stack", "pol", "inspect", "forest", "qaoa"];

fn root() -> PathBuf { PathBuf::from("results").join("hydro") }

fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Kill switches of runs in progress (id -> sender).
fn running() -> &'static Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>> {
    static R: OnceLock<Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(HashMap::new()))
}

/// NISAR_HYDRO if set, else next to the engine (dev tree, or the Windows app where the gateway
/// runs in `sar-gateway/`), else `nisar_hydro` on PATH.
pub fn binary() -> String {
    if let Ok(p) = std::env::var("NISAR_HYDRO") {
        if !p.trim().is_empty() { return p; }
    }
    let mut c: Vec<PathBuf> = vec![
        PathBuf::from("../sar_science_processor/target/release/nisar_hydro"),
        PathBuf::from("../sar_science_processor/target/debug/nisar_hydro"),
        PathBuf::from("./nisar_hydro"),
    ];
    // Same folder as the engine named in NISAR_PROCESSOR (containers).
    if let Ok(p) = std::env::var("NISAR_PROCESSOR") {
        if let Some(d) = Path::new(&p).parent() { c.insert(0, d.join("nisar_hydro")); }
    }
    for p in c {
        if p.exists() { return p.to_string_lossy().into_owned(); }
        let exe = p.with_extension("exe");
        if exe.exists() { return exe.to_string_lossy().into_owned(); }
    }
    "nisar_hydro".to_string()
}

pub fn binary_found() -> bool {
    let b = binary();
    Path::new(&b).exists() || std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(&b).exists() || d.join(format!("{b}.exe")).exists())).unwrap_or(false)
}

fn pol_ok(p: &str) -> bool { matches!(p, "HH" | "HV" | "VV" | "VH") }

/// Check the request and build the argument list (without the binary). Files must be scenes
/// listed by `/scenes`, so the dashboard cannot be used to read any other file on the computer.
pub fn build_args(req: &HydroRequest, scenes: &[String], refs: &[crate::jobs::RefMap], out: &Path) -> Result<Vec<String>, String> {
    let cmd = req.command.as_str();
    if !COMMANDS.contains(&cmd) {
        return Err(format!("Unknown command '{cmd}'. Use one of: {}.", COMMANDS.join(", ")));
    }
    let n = req.files.len();
    let need = match cmd {
        "change" => (n == 2).then_some(()).ok_or("Change needs exactly two scenes: before, then after."),
        "qaoa" => (n == 2).then_some(()).ok_or("The quantum check needs exactly two scenes: before, then after."),
        "pol" => (n == 1).then_some(()).ok_or("Polarimetry needs exactly one scene."),
        "stack" => (n >= 2).then_some(()).ok_or("Time series needs two or more scenes."),
        "forest" => (1..=4).contains(&n).then_some(()).ok_or("Forest types need one to four scenes of the same grid (e.g. L-band and S-band of one date)."),
        _ => (n >= 1).then_some(()).ok_or("Pick at least one scene."),
    };
    need.map_err(str::to_string)?;
    if n > 12 { return Err("At most 12 scenes per run.".into()); }
    for f in &req.files {
        if !scenes.iter().any(|s| s == f) {
            return Err("A scene is not one of the scenes on this computer. Pick it from the list.".into());
        }
    }
    let mut a: Vec<String> = vec![cmd.to_string()];
    a.extend(req.files.iter().cloned());
    if cmd == "inspect" { return Ok(a); }

    let push = |a: &mut Vec<String>, k: &str, v: String| { a.push(k.to_string()); a.push(v); };
    if let Some(p) = req.pol.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let p = p.to_ascii_uppercase();
        if !pol_ok(&p) { return Err("Polarisation must be HH, HV, VV or VH.".into()); }
        push(&mut a, "--pol", p);
    }
    if let Some(f) = req.freq.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let f = f.to_ascii_uppercase();
        if f != "A" && f != "B" { return Err("Frequency must be A or B.".into()); }
        push(&mut a, "--freq", f);
    }
    match (req.center, req.bbox) {
        (Some(_), Some(_)) => return Err("Give a centre or a box, not both.".into()),
        (Some([lat, lon]), None) => {
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) { return Err("Centre is not a valid latitude, longitude.".into()); }
            let km = req.km.unwrap_or(if cmd == "qaoa" { 4.0 } else { 20.0 });
            if !(0.5..=400.0).contains(&km) { return Err("Square side must be 0.5 to 400 km.".into()); }
            push(&mut a, "--center", format!("{lat},{lon}"));
            push(&mut a, "--km", format!("{km}"));
        }
        (None, Some([s, w, nn, e])) => {
            if !(s < nn && w < e && s >= -90.0 && nn <= 90.0 && w >= -180.0 && e <= 180.0) { return Err("Box must be south < north and west < east.".into()); }
            push(&mut a, "--bbox", format!("{s},{w},{nn},{e}"));
        }
        (None, None) => {}
    }
    if let Some(e) = req.edge {
        if e > 400 { return Err("Edge cut must be 0 to 400 pixels.".into()); }
        push(&mut a, "--edge", e.to_string());
    }
    if req.nisar_mask { a.push("--nisar-mask".into()); }
    push(&mut a, "--out", out.to_string_lossy().into_owned());

    if cmd == "qaoa" {
        if req.center.is_none() { return Err("The quantum check needs a centre (latitude, longitude).".into()); }
        if req.km.is_some_and(|k| !(1.0..=10.0).contains(&k)) { return Err("For the quantum check the area must be 1 to 10 km.".into()); }
        let (r, c) = (req.q_rows.unwrap_or(3), req.q_cols.unwrap_or(4));
        if !(1..=4).contains(&r) || !(1..=4).contains(&c) || r * c < 2 { return Err("Patch must be 1 to 4 by 1 to 4 pixels (at most 16 qubits).".into()); }
        let p = req.q_p.unwrap_or(4);
        if !(1..=6).contains(&p) { return Err("QAOA depth must be 1 to 6.".into()); }
        push(&mut a, "--rows", r.to_string());
        push(&mut a, "--cols", c.to_string());
        push(&mut a, "--p", p.to_string());
        if let Some(j) = req.coupling {
            if !(0.0..=3.0).contains(&j) { return Err("Coupling must be 0 to 3.".into()); }
            push(&mut a, "--coupling", format!("{j}"));
        }
        let looks = req.q_looks.unwrap_or(8);
        if ![1, 2, 4, 8].contains(&looks) { return Err("Pixel block must be 1, 2, 4 or 8.".into()); }
        // keep the whole-area map small: at most about 400 x 400 pixels
        let km = req.km.unwrap_or(4.0);
        if km * 100.0 / looks as f64 > 400.0 { return Err("This area is too many pixels at that size: use a smaller area or bigger pixels.".into()); }
        push(&mut a, "--looks", looks.to_string());
        match req.q_model.as_deref().unwrap_or("engine") {
            m @ ("engine" | "otsu") => push(&mut a, "--model", m.to_string()),
            _ => return Err("Model must be engine or otsu.".into()),
        }
        return Ok(a);
    }
    if !matches!(cmd, "pol" | "forest") {
        if let Some(t) = req.thr.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let t = t.to_ascii_lowercase();
            let ok = matches!(t.as_str(), "auto" | "otsu" | "ki") || t.parse::<f64>().is_ok_and(|v| (-40.0..=10.0).contains(&v));
            if !ok { return Err("Threshold must be auto, otsu, ki or a dB value between -40 and 10.".into()); }
            push(&mut a, "--thr", t);
        }
        if let Some(m) = req.min_px {
            if m > 100_000 { return Err("Smallest region must be at most 100000 pixels.".into()); }
            push(&mut a, "--min-px", m.to_string());
        }
    }
    if cmd == "water" && req.common_thr { a.push("--common-thr".into()); }
    if cmd == "change" {
        if let Some(c) = req.change_db {
            if !(0.5..=20.0).contains(&c) { return Err("Land change must be 0.5 to 20 dB.".into()); }
            push(&mut a, "--change-db", format!("{c}"));
        }
    }
    if cmd == "stack" {
        if let Some(p) = req.pol2.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let p = p.to_ascii_uppercase();
            if !pol_ok(&p) { return Err("Second polarisation must be HH, HV, VV or VH.".into()); }
            push(&mut a, "--pol2", p);
        }
    }
    if cmd == "forest" {
        let lab = req.labels.as_deref().ok_or("Pick a reference map (the class map the model learns from).")?;
        let r = refs.iter().find(|r| r.path == lab).ok_or("The reference map is not one of the maps on this computer. Pick it from the list.")?;
        push(&mut a, "--labels", r.path.clone());
        if let Some(nm) = &r.names { push(&mut a, "--names", nm.clone()); }
        let list_ok = |s: &str, max: u32| !s.is_empty() && s.split(',').all(|x| x.trim().parse::<u32>().is_ok_and(|v| v <= max));
        if let Some(c) = req.classes.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if !list_ok(c, 254) || c.split(',').count() > 20 { return Err("Classes must be up to 20 codes 0-254, separated by commas.".into()); }
            push(&mut a, "--classes", c.replace(' ', ""));
        }
        if let Some(sc) = req.scales.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if !list_ok(sc, 121) || sc.split(',').count() > 8 { return Err("Windows must be up to 8 sizes from 1 to 121 pixels, e.g. 1,3,7,15,31.".into()); }
            push(&mut a, "--scales", sc.replace(' ', ""));
        }
        if let Some(q) = req.square_km {
            if !(1.0..=50.0).contains(&q) { return Err("Check squares must be 1 to 50 km.".into()); }
            push(&mut a, "--square-km", format!("{q}"));
        }
        if let Some(p) = req.per_class {
            if !(50..=50_000).contains(&p) { return Err("Training pixels per class must be 50 to 50000.".into()); }
            push(&mut a, "--per-class", p.to_string());
        }
        if let Some(t) = req.trees {
            if !(10..=1000).contains(&t) { return Err("Trees must be 10 to 1000.".into()); }
            push(&mut a, "--trees", t.to_string());
        }
        if let Some(sm) = req.smooth {
            if sm > 121 { return Err("Smoothing must be 0 to 121 pixels.".into()); }
            push(&mut a, "--smooth", sm.to_string());
        }
        if req.map_all { a.push("--map-all".into()); }
    }
    if matches!(cmd, "stack" | "pol") {
        if let Some(k) = req.k {
            if k > 12 { return Err("Classes must be 0 to 12.".into()); }
            push(&mut a, "--k", k.to_string());
        }
    }
    Ok(a)
}

/// Quote an argument for the displayed command line (PowerShell and bash both accept "...").
fn shown(a: &str) -> String {
    if a.chars().any(|c| c.is_whitespace()) { format!("\"{a}\"") } else { a.to_string() }
}

fn now() -> i64 { chrono::Utc::now().timestamp() }

fn write_meta(run: &HydroRun) {
    let p = root().join(&run.id).join("hydro.json");
    if let Ok(s) = serde_json::to_string_pretty(run) { let _ = std::fs::write(p, s); }
}

fn read_meta(id: &str) -> Option<HydroRun> {
    let s = std::fs::read_to_string(root().join(id).join("hydro.json")).ok()?;
    let mut r: HydroRun = serde_json::from_str(&s).ok()?;
    // A run marked running whose process is gone (gateway restarted) did not finish.
    if r.status == "running" && !running().lock().unwrap().contains_key(id) {
        r.status = "interrupted".into();
        r.error = Some("The app was closed while this ran.".into());
    }
    Some(r)
}

fn err(code: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<Value>) {
    (code, Json(json!({ "error": msg.into() })))
}

pub async fn start(State(state): State<crate::AppState>, Json(req): Json<HydroRequest>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if !binary_found() {
        return Err(err(StatusCode::SERVICE_UNAVAILABLE, "nisar_hydro was not found next to the engine. Install NISAR Pro 1.1.4 or newer, or build it: cargo build --release --bin nisar_hydro"));
    }
    let scenes: Vec<String> = tokio::task::spawn_blocking(crate::jobs::list_scenes).await.unwrap_or_default().into_iter().map(|s| s.path).collect();
    let refs = if req.command == "forest" { tokio::task::spawn_blocking(crate::jobs::list_reference_maps).await.unwrap_or_default() } else { Vec::new() };
    let id = format!("hy_{}_{}", chrono::Utc::now().format("%Y%m%d_%H%M%S"), &uuid::Uuid::new_v4().simple().to_string()[..6]);
    let dir = root().join(&id);
    let out = dir.join("out");
    let args = build_args(&req, &scenes, &refs, &out).map_err(|e| err(StatusCode::BAD_REQUEST, e))?;
    std::fs::create_dir_all(&dir).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("Cannot create {}: {e}", dir.display())))?;

    // The displayed line uses `--out <id>` so it reads like the guide; the real run writes into results/hydro/<id>/out.
    let display: Vec<String> = args.iter().map(|a| if Path::new(a) == out { "out".to_string() } else { shown(a) }).collect();
    let run = HydroRun {
        id: id.clone(), command: req.command.clone(), status: "running".into(), created_at: now(),
        finished_at: None, seconds: None, error: None,
        command_line: format!("nisar_hydro {}", display.join(" ")), request: req,
    };
    write_meta(&run);
    let (tx, rx) = tokio::sync::oneshot::channel();
    running().lock().unwrap().insert(id.clone(), tx);
    tokio::spawn(execute(state, run.clone(), args, rx));
    Ok(Json(serde_json::to_value(&run).unwrap_or_default()))
}

async fn execute(state: crate::AppState, mut run: HydroRun, args: Vec<String>, mut cancel: tokio::sync::oneshot::Receiver<()>) {
    let dir = root().join(&run.id);
    let log_path = dir.join("run.log");
    let mut log = match tokio::fs::File::create(&log_path).await {
        Ok(f) => f,
        Err(e) => { finish(&mut run, "failed", Some(format!("Cannot write the log: {e}")), 0.0); return; }
    };
    let _ = log.write_all(format!("$ {}\n", run.command_line).as_bytes()).await;
    // Wait for the engine slot (one heavy job at a time by default).
    let _ = log.write_all(b"waiting for a free processor slot...\n").await;
    let permit = tokio::select! {
        p = state.processor_semaphore.clone().acquire_owned() => p.ok(),
        _ = &mut cancel => None,
    };
    let Some(_permit) = permit else {
        finish(&mut run, "cancelled", Some("Cancelled before it started.".into()), 0.0);
        return;
    };
    // The dashboard reads this line to tell "waiting" from "working".
    let _ = log.write_all(b"started\n").await;
    let t0 = std::time::Instant::now();
    let stdout = match log.try_clone().await { Ok(f) => f.into_std().await, Err(e) => { finish(&mut run, "failed", Some(e.to_string()), 0.0); return; } };
    let stderr = match log.try_clone().await { Ok(f) => f.into_std().await, Err(e) => { finish(&mut run, "failed", Some(e.to_string()), 0.0); return; } };
    let mut cmd = tokio::process::Command::new(binary());
    cmd.args(&args).stdout(stdout).stderr(stderr).stdin(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    { cmd.creation_flags(0x0800_0000); } // CREATE_NO_WINDOW: no console flashing up
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => { finish(&mut run, "failed", Some(format!("Could not start nisar_hydro: {e}")), 0.0); return; }
    };
    let outcome = tokio::select! {
        s = child.wait() => Some(s),
        _ = &mut cancel => { let _ = child.kill().await; None }
    };
    let secs = t0.elapsed().as_secs_f64();
    match outcome {
        None => finish(&mut run, "cancelled", Some("Cancelled.".into()), secs),
        Some(Ok(s)) if s.success() => finish(&mut run, "completed", None, secs),
        Some(Ok(s)) => {
            // The tool prints `error: <reason>` as its last line; show that.
            let tail = std::fs::read_to_string(&log_path).unwrap_or_default();
            let msg = tail.lines().rev().find(|l| l.trim_start().starts_with("error")).map(|l| l.trim().to_string())
                .unwrap_or_else(|| format!("nisar_hydro stopped with exit code {}", s.code().unwrap_or(-1)));
            finish(&mut run, "failed", Some(msg), secs)
        }
        Some(Err(e)) => finish(&mut run, "failed", Some(e.to_string()), secs),
    }
}

fn finish(run: &mut HydroRun, status: &str, error: Option<String>, secs: f64) {
    run.status = status.into();
    run.error = error;
    run.finished_at = Some(now());
    run.seconds = Some((secs * 10.0).round() / 10.0);
    write_meta(run);
    running().lock().unwrap().remove(&run.id);
}

/// The one number shown for a run in the list: water (one date), largest extent (several dates)
/// or new water (change), straight from the tool's summary JSON.
fn headline(id: &str, command: &str) -> Option<Value> {
    let out = root().join(id).join("out");
    let s: Value = serde_json::from_str(&std::fs::read_to_string(out.join(format!("{command}_summary.json"))).ok()?).ok()?;
    let v = match command {
        "water" if s["dates"].as_array().is_some_and(|d| d.len() == 1) => s["dates"][0]["water"].clone(),
        "water" => s["largest_extent"].clone(),
        "change" => s["areas"]["new water"].clone(),
        "forest" => s["mapped"].clone(),
        _ => return None,
    };
    (!v.is_null()).then_some(v)
}

pub async fn list() -> Json<Vec<Value>> {
    let runs = tokio::task::spawn_blocking(|| {
        let mut v: Vec<HydroRun> = std::fs::read_dir(root()).map(|d| d.flatten().filter_map(|e| read_meta(&e.file_name().to_string_lossy())).collect()).unwrap_or_default();
        v.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
        v.into_iter().map(|r| {
            let h = if r.status == "completed" { headline(&r.id, &r.command) } else { None };
            let mut j = serde_json::to_value(&r).unwrap_or_default();
            j["headline"] = h.unwrap_or(Value::Null);
            j
        }).collect::<Vec<Value>>()
    }).await.unwrap_or_default();
    Json(runs)
}

pub async fn get(AxPath(id): AxPath<String>) -> Result<Json<Value>, StatusCode> {
    if !safe_id(&id) { return Err(StatusCode::BAD_REQUEST); }
    let run = read_meta(&id).ok_or(StatusCode::NOT_FOUND)?;
    let dir = root().join(&id);
    let out = dir.join("out");
    let mut files: Vec<Value> = std::fs::read_dir(&out).map(|d| d.flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let size = e.metadata().ok()?.len();
        Some(json!({ "name": name, "size": size, "url": format!("/results/hydro/{id}/out/{name}") }))
    }).collect()).unwrap_or_default();
    files.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    let summary = std::fs::read_dir(&out).ok().and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with("_summary.json"))))
        .and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str::<Value>(&s).ok());
    let log = std::fs::read_to_string(dir.join("run.log")).unwrap_or_default();
    let lines: Vec<&str> = log.lines().collect();
    let tail = lines[lines.len().saturating_sub(200)..].join("\n");
    let mut v = serde_json::to_value(&run).unwrap_or_default();
    v["files"] = Value::Array(files);
    v["summary"] = summary.unwrap_or(Value::Null);
    v["log"] = Value::String(tail);
    Ok(Json(v))
}

pub async fn cancel(AxPath(id): AxPath<String>) -> StatusCode {
    match running().lock().unwrap().remove(&id) {
        Some(tx) => { let _ = tx.send(()); StatusCode::OK }
        None => StatusCode::CONFLICT,
    }
}

pub async fn delete(AxPath(id): AxPath<String>) -> StatusCode {
    if !safe_id(&id) { return StatusCode::BAD_REQUEST; }
    if let Some(tx) = running().lock().unwrap().remove(&id) { let _ = tx.send(()); }
    let dir = root().join(&id);
    if !dir.is_dir() { return StatusCode::NOT_FOUND; }
    // Give a cancelled process a moment to let go of its files (Windows).
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    match tokio::fs::remove_dir_all(&dir).await { Ok(_) => StatusCode::NO_CONTENT, Err(_) => StatusCode::INTERNAL_SERVER_ERROR }
}

/// `GET /hydro/status`: is the tool there (the dashboard hides the tab's run button if not).
/// Reference class maps on this computer, for the forest command.
pub async fn references() -> Json<Value> {
    Json(serde_json::to_value(tokio::task::spawn_blocking(crate::jobs::list_reference_maps).await.unwrap_or_default()).unwrap_or_default())
}

pub async fn status() -> Json<Value> {
    Json(json!({ "found": binary_found(), "binary": binary() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(cmd: &str, files: &[&str]) -> HydroRequest {
        HydroRequest { command: cmd.into(), files: files.iter().map(|s| s.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn only_listed_scenes_and_valid_options() {
        let scenes = vec!["/d/a.h5".to_string(), "/d/b.h5".to_string()];
        let out = Path::new("results/hydro/x/out");
        assert!(build_args(&req("water", &["/etc/passwd"]), &scenes, &[], out).is_err());
        assert!(build_args(&req("rm", &["/d/a.h5"]), &scenes, &[], out).is_err());
        assert!(build_args(&req("change", &["/d/a.h5"]), &scenes, &[], out).is_err());
        assert!(build_args(&req("stack", &["/d/a.h5"]), &scenes, &[], out).is_err());
        let mut r = req("water", &["/d/a.h5", "/d/b.h5"]);
        r.pol = Some("hv".into());
        r.center = Some([25.6, 86.6]);
        r.km = Some(20.0);
        r.thr = Some("-15".into());
        r.common_thr = true;
        let a = build_args(&r, &scenes, &[], out).unwrap();
        assert_eq!(a, ["water", "/d/a.h5", "/d/b.h5", "--pol", "HV", "--center", "25.6,86.6", "--km", "20", "--out", "results/hydro/x/out", "--thr", "-15", "--common-thr"]);
        r.thr = Some("; rm -rf /".into());
        assert!(build_args(&r, &scenes, &[], out).is_err());
        r.thr = None;
        r.bbox = Some([25.0, 86.0, 26.0, 87.0]);
        assert!(build_args(&r, &scenes, &[], out).is_err(), "centre and box together");
        assert_eq!(build_args(&req("inspect", &["/d/a.h5"]), &scenes, &[], out).unwrap(), ["inspect", "/d/a.h5"]);
    }

    #[test]
    fn forest_needs_a_listed_reference_map() {
        let scenes = vec!["/d/l.h5".to_string(), "/d/s.h5".to_string()];
        let refs = vec![crate::jobs::RefMap { path: "/d/ref/map.tif".into(), name: "map.tif".into(), names: Some("/d/ref/map_lookup.csv".into()), size_bytes: 1 }];
        let out = Path::new("o");
        let mut r = req("forest", &["/d/l.h5", "/d/s.h5"]);
        assert!(build_args(&r, &scenes, &refs, out).is_err(), "no reference map");
        r.labels = Some("/etc/shadow".into());
        assert!(build_args(&r, &scenes, &refs, out).is_err(), "map not in the list");
        r.labels = Some("/d/ref/map.tif".into());
        r.classes = Some("5, 14,16".into());
        r.scales = Some("1,7,31".into());
        r.smooth = Some(25);
        let a = build_args(&r, &scenes, &refs, out).unwrap();
        assert_eq!(a, ["forest", "/d/l.h5", "/d/s.h5", "--out", "o", "--labels", "/d/ref/map.tif", "--names", "/d/ref/map_lookup.csv",
                       "--classes", "5,14,16", "--scales", "1,7,31", "--smooth", "25"]);
        r.classes = Some("5;rm".into());
        assert!(build_args(&r, &scenes, &refs, out).is_err());
    }

    #[test]
    fn qaoa_needs_two_scenes_a_centre_and_small_limits() {
        let scenes = vec!["/d/a.h5".to_string(), "/d/b.h5".to_string()];
        let out = Path::new("/tmp/o");
        let mut r = req("qaoa", &["/d/a.h5", "/d/b.h5"]);
        assert!(build_args(&r, &scenes, &[], out).is_err(), "centre required");
        r.center = Some([25.24, 85.96]);
        let a = build_args(&r, &scenes, &[], out).unwrap();
        assert!(a.windows(2).any(|w| w[0] == "--km" && w[1] == "4"));
        assert!(a.windows(2).any(|w| w[0] == "--rows" && w[1] == "3") && a.windows(2).any(|w| w[0] == "--p" && w[1] == "4"));
        r.q_rows = Some(5);
        assert!(build_args(&r, &scenes, &[], out).is_err(), "at most 16 qubits");
        r.q_rows = Some(4);
        r.q_p = Some(9);
        assert!(build_args(&r, &scenes, &[], out).is_err(), "depth limit");
        assert!(build_args(&req("qaoa", &["/d/a.h5"]), &scenes, &[], out).is_err());
        r.q_p = Some(3);
        r.km = Some(1.0);
        r.q_looks = Some(1);
        r.q_model = Some("otsu".into());
        let a = build_args(&r, &scenes, &[], out).unwrap();
        assert!(a.windows(2).any(|w| w[0] == "--looks" && w[1] == "1") && a.windows(2).any(|w| w[0] == "--model" && w[1] == "otsu"));
        r.km = Some(10.0);
        assert!(build_args(&r, &scenes, &[], out).is_err(), "10 km at 10 m is too many pixels");
        r.q_model = Some("cplex".into());
        r.km = Some(1.0);
        assert!(build_args(&r, &scenes, &[], out).is_err());
    }

    #[test]
    fn ids_are_safe() {
        assert!(safe_id("hy_20261202_101010_ab12cd"));
        assert!(!safe_id("../x"));
        assert!(!safe_id(""));
    }
}
