//! Early-warning outlook for a Watch area (`GET /watch/areas/:id/outlook`):
//!
//! * River: GloFAS v4 river discharge (Open-Meteo Flood API, CC BY 4.0, no key) at the area's river
//!   points (or auto-picked large river cells). Flood levels per point from the GloFAS history
//!   1984 to last year: the 2-, 5- and 20-year levels are the 50th, 80th and 95th percentiles of the
//!   yearly maxima (empirical, no fitted distribution). Live areas get the 30-day ensemble forecast
//!   (median and maximum of the members); areas replaying a past season get the model history
//!   around their end date, which is after the fact, not a forecast. GloFAS is a model on a 5 km
//!   grid, not a gauge.
//! * Radar: NISAR GCOV (ASF search) and Sentinel-1 RTC (Planetary Computer) passes over the area in
//!   the look-back window, and the next passes predicted from the 12-day repeat of each orbit
//!   (a satellite can skip a pass; predictions are labelled as such).
//!
//! Status: "warning" when the forecast median reaches the area's river level, "watch" when the
//! ensemble maximum does or the median reaches the 2-year level, else "quiet".
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use crate::watch::Area;

const FLOOD: &str = "https://flood-api.open-meteo.com/v1/flood";
const CACHE: &str = "results/watch/river_levels.json";
pub const REPEAT_DAYS: i64 = 12;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RiverPoint {
    #[serde(default)]
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Levels {
    pub y2: f64,
    pub y5: f64,
    pub y20: f64,
    pub years: usize,
    pub first_year: i32,
    pub last_year: i32,
}

impl Levels {
    pub fn get(&self, years: u32) -> f64 {
        match years { 2 => self.y2, 20 => self.y20, _ => self.y5 }
    }
}

fn http(timeout: u64) -> reqwest::Client {
    reqwest::Client::builder().user_agent("NISAR-Pro").timeout(Duration::from_secs(timeout)).build().unwrap_or_default()
}

async fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let r = http(60).get(url).send().await.map_err(|e| format!("Open-Meteo: {}", e.without_url()))?;
    if !r.status().is_success() {
        return Err(format!("Open-Meteo: HTTP {}", r.status()));
    }
    r.json().await.map_err(|e| format!("Open-Meteo: {e}"))
}

/// Percentile (0..1) of a sorted slice, linear between ranks.
fn pct(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() { return f64::NAN }
    let x = p * (sorted.len() - 1) as f64;
    let (i, f) = (x.floor() as usize, x - x.floor());
    if i + 1 < sorted.len() { sorted[i] * (1.0 - f) + sorted[i + 1] * f } else { sorted[i] }
}

/// 2/5/20-year levels from daily values: percentiles of the yearly maxima of complete years.
pub fn levels_from(dates: &[String], values: &[Option<f64>]) -> Option<Levels> {
    let mut by_year: BTreeMap<i32, (f64, usize)> = BTreeMap::new();
    for (d, v) in dates.iter().zip(values) {
        let (Some(y), Some(v)) = (d.get(0..4).and_then(|s| s.parse::<i32>().ok()), v) else { continue };
        let e = by_year.entry(y).or_insert((f64::MIN, 0));
        e.0 = e.0.max(*v);
        e.1 += 1;
    }
    let mut maxima: Vec<(i32, f64)> = by_year.into_iter().filter(|(_, (_, n))| *n >= 330).map(|(y, (m, _))| (y, m)).collect();
    if maxima.len() < 10 { return None }
    let (first_year, last_year) = (maxima[0].0, maxima[maxima.len() - 1].0);
    let mut m: Vec<f64> = maxima.drain(..).map(|(_, m)| m).collect();
    m.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Some(Levels { y2: pct(&m, 0.5), y5: pct(&m, 0.8), y20: pct(&m, 0.95), years: m.len(), first_year, last_year })
}

fn cell_key(lat: f64, lon: f64) -> String { format!("{lat:.3},{lon:.3}") }

/// Flood levels of a GloFAS cell, cached on disk (the history does not change).
async fn levels(lat: f64, lon: f64) -> Result<Levels, String> {
    let mut cache: HashMap<String, Levels> = std::fs::read(CACHE).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if let Some(l) = cache.get(&cell_key(lat, lon)) { return Ok(l.clone()) }
    let last = chrono::Utc::now().date_naive().format("%Y").to_string().parse::<i32>().unwrap_or(2026) - 1;
    let d = get_json(&format!("{FLOOD}?latitude={lat}&longitude={lon}&daily=river_discharge&start_date=1984-01-01&end_date={last}-12-31")).await?;
    let dates: Vec<String> = serde_json::from_value(d["daily"]["time"].clone()).unwrap_or_default();
    let vals: Vec<Option<f64>> = serde_json::from_value(d["daily"]["river_discharge"].clone()).unwrap_or_default();
    let l = levels_from(&dates, &vals).ok_or("too little GloFAS history at this point")?;
    cache.insert(cell_key(lat, lon), l.clone());
    let _ = std::fs::create_dir_all("results/watch");
    let _ = std::fs::write(CACHE, serde_json::to_vec(&cache).unwrap_or_default());
    Ok(l)
}

/// The GloFAS cell with the largest mean flow among the 3 x 3 cells around a point (a named
/// river point a few km off the model's river line still lands on it).
async fn snap(p: &RiverPoint, until: &str) -> RiverPoint {
    let (mut la, mut lo) = (Vec::new(), Vec::new());
    for i in -1..=1 { for j in -1..=1 {
        la.push(format!("{:.3}", p.lat + i as f64 * 0.05));
        lo.push(format!("{:.3}", p.lon + j as f64 * 0.05));
    } }
    let Ok(end) = chrono::NaiveDate::parse_from_str(until, "%Y-%m-%d") else { return p.clone() };
    let url = format!("{FLOOD}?latitude={}&longitude={}&daily=river_discharge&start_date={}&end_date={end}", la.join(","), lo.join(","), end - chrono::Duration::days(30));
    let Ok(d) = get_json(&url).await else { return p.clone() };
    let best = d.as_array().into_iter().flatten().filter_map(|c| {
        let v: Vec<f64> = c["daily"]["river_discharge"].as_array()?.iter().filter_map(|x| x.as_f64()).collect();
        if v.is_empty() { return None }
        Some((c["latitude"].as_f64()?, c["longitude"].as_f64()?, v.iter().sum::<f64>() / v.len() as f64))
    }).max_by(|a, b| a.2.partial_cmp(&b.2).unwrap());
    match best {
        Some((lat, lon, _)) => RiverPoint { name: p.name.clone(), lat, lon },
        None => p.clone(),
    }
}

/// Large river cells inside the box when the area has no river points: a grid of at most
/// 20 x 20 points, ranked by mean flow over the last 30 days; a cell is skipped when it is within
/// 0.5° of a chosen cell and its flow is within a factor 2 of it (likely the same river).
async fn auto_points(b: [f64; 4], until: &str) -> Result<Vec<RiverPoint>, String> {
    let n = 16usize;
    let step_lon = ((b[2] - b[0]) / n as f64).max(0.05);
    let step_lat = ((b[3] - b[1]) / n as f64).max(0.05);
    let (mut lats, mut lons) = (Vec::new(), Vec::new());
    let mut y = b[1] + step_lat / 2.0;
    while y < b[3] {
        let mut x = b[0] + step_lon / 2.0;
        while x < b[2] {
            lats.push(format!("{y:.3}"));
            lons.push(format!("{x:.3}"));
            x += step_lon;
        }
        y += step_lat;
    }
    let end = chrono::NaiveDate::parse_from_str(until, "%Y-%m-%d").map_err(|e| e.to_string())?;
    let start = end - chrono::Duration::days(30);
    let d = get_json(&format!("{FLOOD}?latitude={}&longitude={}&daily=river_discharge&start_date={start}&end_date={end}", lats.join(","), lons.join(","))).await?;
    let list = if d.is_array() { d.as_array().cloned().unwrap_or_default() } else { vec![d] };
    let mut cells: Vec<(f64, f64, f64)> = list.iter().filter_map(|c| {
        let v: Vec<f64> = c["daily"]["river_discharge"].as_array()?.iter().filter_map(|x| x.as_f64()).collect();
        if v.is_empty() { return None }
        Some((c["latitude"].as_f64()?, c["longitude"].as_f64()?, v.iter().sum::<f64>() / v.len() as f64))
    }).collect();
    cells.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap());
    let mut chosen: Vec<(f64, f64, f64)> = Vec::new();
    for c in cells {
        if chosen.len() >= 3 || c.2 < 10.0 { break }
        let same = chosen.iter().any(|k| (k.0 - c.0).hypot(k.1 - c.1) < 0.5 && c.2 > k.2 / 2.0)
            || chosen.iter().any(|k| (k.0 - c.0).hypot(k.1 - c.1) < 0.1);
        if !same { chosen.push(c) }
    }
    Ok(chosen.into_iter().enumerate().map(|(i, (lat, lon, _))| RiverPoint {
        name: format!("River cell {} (auto)", i + 1), lat, lon,
    }).collect())
}

#[derive(Serialize, Clone, Debug)]
pub struct Day {
    pub t: String,
    /// GloFAS discharge (history, or the control forecast for future days), m³/s.
    pub v: Option<f64>,
    /// Ensemble median and maximum (forecast days of live areas only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub med: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

#[derive(Serialize, Clone, Debug)]
pub struct RiverOut {
    pub name: String,
    /// The GloFAS cell actually used.
    pub lat: f64,
    pub lon: f64,
    pub levels: Option<Levels>,
    pub days: Vec<Day>,
    /// First day at or above the area's level: by the forecast median ("likely"), by the ensemble
    /// maximum ("possible") or, for replayed seasons, by the model history ("happened").
    pub first_above: Option<serde_json::Value>,
    pub peak: Option<serde_json::Value>,
    pub status: String,
    pub error: Option<String>,
}

fn above(days: &[Day], from: &str, lvl: f64, pick: impl Fn(&Day) -> Option<f64>) -> Option<(String, f64)> {
    days.iter().filter(|d| d.t.as_str() >= from).find_map(|d| pick(d).filter(|v| *v >= lvl).map(|v| (d.t.clone(), v)))
}

async fn river(p: &RiverPoint, live: bool, until: chrono::NaiveDate, level_years: u32) -> RiverOut {
    let mut out = RiverOut { name: p.name.clone(), lat: p.lat, lon: p.lon, levels: None, days: vec![], first_above: None, peak: None, status: "quiet".into(), error: None };
    let url = if live {
        format!("{FLOOD}?latitude={}&longitude={}&daily=river_discharge,river_discharge_median,river_discharge_max&past_days=30&forecast_days=30", p.lat, p.lon)
    } else {
        format!("{FLOOD}?latitude={}&longitude={}&daily=river_discharge&start_date={}&end_date={}", p.lat, p.lon,
            until - chrono::Duration::days(45), until + chrono::Duration::days(15))
    };
    let d = match get_json(&url).await { Ok(d) => d, Err(e) => { out.error = Some(e); return out } };
    out.lat = d["latitude"].as_f64().unwrap_or(p.lat);
    out.lon = d["longitude"].as_f64().unwrap_or(p.lon);
    let t: Vec<String> = serde_json::from_value(d["daily"]["time"].clone()).unwrap_or_default();
    let col = |k: &str| -> Vec<Option<f64>> { serde_json::from_value(d["daily"][k].clone()).unwrap_or_default() };
    let (v, med, max) = (col("river_discharge"), col("river_discharge_median"), col("river_discharge_max"));
    out.days = t.iter().enumerate().map(|(i, t)| Day {
        t: t.clone(), v: v.get(i).copied().flatten(), med: med.get(i).copied().flatten(), max: max.get(i).copied().flatten(),
    }).collect();
    match levels(out.lat, out.lon).await {
        Ok(l) => out.levels = Some(l),
        Err(e) => out.error = Some(e),
    }
    let today = chrono::Utc::now().date_naive().format("%Y-%m-%d").to_string();
    let start = (until - chrono::Duration::days(45)).format("%Y-%m-%d").to_string();
    if let Some(l) = &out.levels {
        let lvl = l.get(level_years);
        if live {
            if let Some((t, v)) = above(&out.days, &today, lvl, |d| d.med.or(d.v)) {
                out.status = "warning".into();
                out.first_above = Some(json!({ "date": t, "value": v, "by": "forecast median", "level_years": level_years }));
            } else if let Some((t, v)) = above(&out.days, &today, lvl, |d| d.max) {
                out.status = "watch".into();
                out.first_above = Some(json!({ "date": t, "value": v, "by": "ensemble maximum", "level_years": level_years }));
            } else if above(&out.days, &today, l.y2, |d| d.med.or(d.v)).is_some() {
                out.status = "watch".into();
            }
        } else if let Some((t, v)) = above(&out.days, &start, lvl, |d| d.v) {
            out.status = "happened".into();
            out.first_above = Some(json!({ "date": t, "value": v, "by": "model history", "level_years": level_years }));
        } else if let Some((t, v)) = above(&out.days, &start, l.y2, |d| d.v) {
            out.status = "watch".into();
            out.first_above = Some(json!({ "date": t, "value": v, "by": "model history", "level_years": 2 }));
        }
    }
    let from = if live { today } else { start };
    out.peak = out.days.iter().filter(|d| d.t >= from).filter_map(|d| d.med.or(d.v).map(|v| (d.t.clone(), v)))
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|(t, v)| json!({ "date": t, "value": v }));
    out
}

/// Daily rain over the area: mean and wettest of a 4 x 4 grid of points in the box. Live areas:
/// the last 30 days and 14 days of forecast (Open-Meteo forecast API, best model for the place);
/// replays: ERA5 reanalysis (Open-Meteo archive API) around the end date.
async fn rain(b: [f64; 4], live: bool, until: chrono::NaiveDate) -> serde_json::Value {
    let (mut la, mut lo) = (Vec::new(), Vec::new());
    for i in 0..4 { for j in 0..4 {
        la.push(format!("{:.3}", b[1] + (i as f64 + 0.5) * (b[3] - b[1]) / 4.0));
        lo.push(format!("{:.3}", b[0] + (j as f64 + 0.5) * (b[2] - b[0]) / 4.0));
    } }
    let (url, source) = if live {
        (format!("https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&daily=precipitation_sum&past_days=30&forecast_days=14&timezone=GMT", la.join(","), lo.join(",")),
         "Open-Meteo forecast API (best weather model for the place); past days are model analysis, not rain gauges.")
    } else {
        (format!("https://archive-api.open-meteo.com/v1/archive?latitude={}&longitude={}&daily=precipitation_sum&start_date={}&end_date={}&timezone=GMT",
            la.join(","), lo.join(","), until - chrono::Duration::days(45), until + chrono::Duration::days(15)),
         "ERA5 reanalysis (Copernicus) via Open-Meteo archive API; model, not rain gauges.")
    };
    let d = match get_json(&url).await { Ok(d) => d, Err(e) => return json!({ "error": e }) };
    let cells: Vec<serde_json::Value> = if d.is_array() { d.as_array().cloned().unwrap_or_default() } else { vec![d] };
    let t: Vec<String> = cells.first().and_then(|c| serde_json::from_value(c["daily"]["time"].clone()).ok()).unwrap_or_default();
    let days: Vec<serde_json::Value> = t.iter().enumerate().map(|(i, t)| {
        let v: Vec<f64> = cells.iter().filter_map(|c| c["daily"]["precipitation_sum"].get(i).and_then(|x| x.as_f64())).collect();
        if v.is_empty() { return json!({ "t": t }) }
        json!({ "t": t, "mean": v.iter().sum::<f64>() / v.len() as f64, "max": v.iter().cloned().fold(f64::MIN, f64::max) })
    }).collect();
    json!({ "days": days, "points": cells.len(), "source": source })
}

fn geom_bbox(g: &serde_json::Value) -> Option<[f64; 4]> {
    fn walk(v: &serde_json::Value, b: &mut [f64; 4]) {
        if let Some(a) = v.as_array() {
            if a.len() >= 2 && a[0].is_number() && a[1].is_number() {
                let (x, y) = (a[0].as_f64().unwrap(), a[1].as_f64().unwrap());
                b[0] = b[0].min(x); b[1] = b[1].min(y); b[2] = b[2].max(x); b[3] = b[3].max(y);
            } else {
                for x in a { walk(x, b) }
            }
        }
    }
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    walk(&g["coordinates"], &mut b);
    (b[0] <= b[2]).then_some(b)
}

#[derive(Serialize, Clone, Debug)]
pub struct RadarPass {
    /// "NISAR" or "Sentinel-1"
    pub mission: String,
    /// "L", "S" or "C"
    pub band: String,
    /// S1A/S1C/S1D, or NISAR
    pub platform: String,
    pub date: String,
    pub datetime: String,
    /// Relative orbit (Sentinel-1) or track (NISAR)
    pub orbit: Option<u32>,
    pub frame: Option<u32>,
    pub direction: String,
    /// Share of the area inside the scene box, 0..1.
    pub coverage: f64,
    pub id: String,
    pub predicted: bool,
}

/// Passes in the look-back window and the next ones predicted from each orbit's 12-day repeat.
pub async fn passes(area: &Area, start: chrono::NaiveDate, until: chrono::NaiveDate) -> (Vec<RadarPass>, Vec<String>) {
    let mut out = Vec::new();
    let mut errors = Vec::new();
    let [w, s, e, n] = area.bbox;
    let use_nisar = area.sources.iter().any(|x| x == "nisar");
    let use_s1 = area.sources.iter().any(|x| x == "sentinel1");
    if use_nisar {
        let q = crate::models::NisarSearchQuery {
            bbox: format!("{w},{s},{e},{n}"), start_date: Some(start.to_string()), end_date: Some(format!("{until}T23:59:59Z")),
            platform: None, processing_level: Some("GCOV".into()), relative_orbit: None, asfframe: None, joint_observation: None,
        };
        let found = crate::nasa_client::NasaClient::new().search_nisar(q).await.map_err(|e| e.to_string());
        match found {
            Ok(found) => for sc in found {
                let name = sc.download_url.rsplit('/').next().unwrap_or(&sc.id).to_string();
                let Some(info) = crate::jobs::granule_info(&name) else { continue };
                // NISAR_L2_PR_GCOV_<cycle>_<track>_<A|D>_<frame>_...
                let dir = match name.split('_').nth(6) { Some("A") => "ascending", Some("D") => "descending", _ => "" };
                out.push(RadarPass {
                    mission: "NISAR".into(), band: info.band.clone().unwrap_or_default().to_uppercase(), platform: "NISAR".into(),
                    date: info.date.clone().unwrap_or_default(), datetime: sc.date.clone(), orbit: info.track, frame: info.frame,
                    direction: dir.into(), coverage: geom_bbox(&sc.footprint).map(|b| crate::sentinel1::coverage(b, area.bbox)).unwrap_or(0.0),
                    id: name, predicted: false,
                });
            },
            Err(e) => errors.push(format!("NISAR search: {e}")),
        }
    }
    if use_s1 {
        match crate::sentinel1::search(area.bbox, &start.to_string(), &until.to_string()).await {
            Ok(found) => for p in found {
                out.push(RadarPass {
                    mission: "Sentinel-1".into(), band: "C".into(), platform: p.platform.clone(), date: p.date.clone(), datetime: p.datetime.clone(),
                    orbit: p.relative_orbit, frame: None, direction: p.orbit_state.clone(), coverage: p.covers(area.bbox), id: p.id.clone(), predicted: false,
                });
            },
            Err(e) => errors.push(e),
        }
    }
    // One entry per date and orbit (Sentinel-1 slices of one pass share a date): keep the best coverage.
    let mut best: BTreeMap<(String, String, Option<u32>, Option<u32>, String), RadarPass> = BTreeMap::new();
    for p in out {
        let k = (p.date.clone(), p.platform.clone(), p.orbit, p.frame, p.band.clone());
        match best.get_mut(&k) {
            Some(b) => { b.coverage = (b.coverage + p.coverage).min(1.0); }
            None => { best.insert(k, p); }
        }
    }
    let mut seen: Vec<RadarPass> = best.into_values().collect();
    // Predicted: last pass of each platform + orbit (+ frame, band) + 12 days, up to 24 days ahead.
    let mut last: BTreeMap<(String, Option<u32>, Option<u32>, String), RadarPass> = BTreeMap::new();
    for p in &seen {
        let k = (p.platform.clone(), p.orbit, p.frame, p.band.clone());
        if last.get(&k).is_none_or(|q| q.datetime < p.datetime) { last.insert(k, p.clone()); }
    }
    for p in last.into_values() {
        let Ok(d) = chrono::NaiveDate::parse_from_str(&p.date, "%Y-%m-%d") else { continue };
        // Only orbits still flown: a pass in the last repeat cycle (a satellite that stopped
        // observing here, or a skipped pass, gives no prediction).
        if (until - d).num_days() > REPEAT_DAYS { continue }
        let mut k = 1;
        loop {
            let nd = d + chrono::Duration::days(REPEAT_DAYS * k);
            if nd > until + chrono::Duration::days(24) { break }
            if nd > until {
                let mut q = p.clone();
                q.date = nd.to_string();
                q.datetime = format!("{}{}", nd, p.datetime.get(10..).unwrap_or(""));
                q.predicted = true;
                q.id = String::new();
                seen.push(q);
            }
            k += 1;
        }
    }
    seen.sort_by(|a, b| a.datetime.cmp(&b.datetime));
    (seen, errors)
}

/// The whole outlook. `until` is today for live areas, the end date for replays.
pub async fn outlook(area: &Area) -> serde_json::Value {
    let live = area.end_date.as_deref().is_none_or(|d| d.is_empty());
    let until = area.end_date.as_deref().and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .unwrap_or_else(|| chrono::Utc::now().date_naive());
    let lookback = std::env::var("NISAR_WATCH_LOOKBACK_DAYS").ok().and_then(|v| v.parse().ok()).unwrap_or(40i64);
    let start = until - chrono::Duration::days(lookback);
    let mut errors = Vec::new();
    let points = if area.rivers.is_empty() {
        match auto_points(area.bbox, &until.to_string()).await {
            Ok(p) => p,
            Err(e) => { errors.push(format!("river cells: {e}")); vec![] }
        }
    } else {
        let mut v = Vec::new();
        for p in &area.rivers { v.push(snap(p, &until.to_string()).await) }
        v
    };
    let level_years = area.river_level_years.unwrap_or(5);
    let mut rivers = Vec::new();
    if level_years > 0 {
        for p in &points { rivers.push(river(p, live, until, level_years).await) }
    }
    let rain = rain(area.bbox, live, until).await;
    let (radar, perr) = passes(area, start, until).await;
    errors.extend(perr);
    let rank = |s: &str| match s { "warning" => 3, "happened" => 2, "watch" => 1, _ => 0 };
    let status = rivers.iter().map(|r| r.status.as_str()).max_by_key(|s| rank(s)).unwrap_or("quiet").to_string();
    json!({
        "area_id": area.id, "live": live, "until": until.to_string(), "start": start.to_string(),
        "status": status, "level_years": level_years, "rivers": rivers, "rain": rain, "passes": radar, "errors": errors,
        "made_at": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        "sources": {
            "river": "GloFAS v4 river discharge (Copernicus EMS) via Open-Meteo Flood API, CC BY 4.0. Model on a 5 km grid, not a gauge.",
            "levels": "2-, 5- and 20-year levels: 50th, 80th and 95th percentiles of yearly maxima of the GloFAS history (complete years).",
            "nisar": "NASA/ISRO NISAR L2 GCOV, ASF search.",
            "sentinel1": "Copernicus Sentinel-1 RTC, Microsoft Planetary Computer.",
            "predicted": "Next passes = last pass of each orbit + 12-day repeat. A satellite can skip a pass.",
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_percentiles_of_yearly_maxima() {
        // 20 complete years; year i has a maximum of 100 + i.
        let mut dates = Vec::new();
        let mut vals = Vec::new();
        for i in 0..20 {
            let y = 1990 + i;
            for d in 0..365 {
                let day = chrono::NaiveDate::from_ymd_opt(y, 1, 1).unwrap() + chrono::Duration::days(d);
                dates.push(day.to_string());
                vals.push(Some(if d == 200 { 100.0 + i as f64 } else { 1.0 }));
            }
        }
        // a short final year is ignored
        dates.push("2010-01-01".into());
        vals.push(Some(1e6));
        let l = levels_from(&dates, &vals).unwrap();
        assert_eq!((l.years, l.first_year, l.last_year), (20, 1990, 2009));
        assert!((l.y2 - 109.5).abs() < 1e-9);
        assert!((l.y5 - 115.2).abs() < 1e-9);
        assert!((l.y20 - 118.05).abs() < 1e-9);
    }

    #[test]
    fn footprint_box() {
        let g = json!({"type": "Polygon", "coordinates": [[[94.0, 26.0], [95.5, 26.2], [95.2, 27.5], [93.8, 27.1], [94.0, 26.0]]]});
        assert_eq!(geom_bbox(&g), Some([93.8, 26.0, 95.5, 27.5]));
    }

    #[test]
    fn first_day_above() {
        let d = |t: &str, v: f64| Day { t: t.into(), v: Some(v), med: None, max: None };
        let days = vec![d("2026-07-18", 400.0), d("2026-07-19", 420.0), d("2026-07-20", 766.0), d("2026-07-21", 665.0)];
        assert_eq!(above(&days, "2026-07-01", 600.0, |x| x.v), Some(("2026-07-20".into(), 766.0)));
        assert_eq!(above(&days, "2026-07-21", 700.0, |x| x.v), None);
    }
}
