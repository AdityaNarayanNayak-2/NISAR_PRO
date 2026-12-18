//! InSAR products: inspect any NISAR InSAR granule, and the deformation workflow on NASA's GUNW.
//!
//! GUNW layout (ISCE3 `GUNW_writer.py`, checked 2026-12-17):
//! `/science/LSAR/GUNW/grids/frequencyA/`
//!   `centerFrequency` (Hz)
//!   `unwrappedInterferogram/<POL>/{unwrappedPhase, coherenceMagnitude, connectedComponents,
//!       ionospherePhaseScreen, ionospherePhaseScreenUncertainty, validDataMask}` (80 m)
//!   `wrappedInterferogram/<POL>/{wrappedInterferogram (complex), coherenceMagnitude, validDataMask}` (20 m)
//!   `pixelOffsets/<POL>/{alongTrackOffset, slantRangeOffset, correlationSurfacePeak, ...}`
//! `/science/LSAR/GUNW/metadata/radarGrid/` 3-D cubes (height x y x x): solid Earth tide and
//! troposphere phase screens. NASA ships these corrections but does not apply them.
//!
//! Sign: ISCE3 forms reference x conj(secondary), so positive unwrapped phase is a longer path at
//! the later date (motion away from the radar). We write line-of-sight change in mm with
//! positive = toward the satellite: d = -phase * wavelength / (4 pi).
use super::h5::{self, attr_to_string, Part, H5};
use super::product::{parse_name, Granule};
use super::raster::{h5_grid, png_ramp, write_tif_f32, write_tif_u8, M2_PER_ACRE};

/// Diverging colours of `los_mm.png` (t = 0 at -limit, away from the satellite; t = 1 at +limit, toward it).
/// The dashboard key (`lib/infra.js` LOS_STOPS) copies these: change both together.
/// Dark neutral at zero so the map stays readable under it; brighter toward both ends.
pub const LOS_STOPS: [(f32, [u8; 3]); 5] = [(0.0, [244, 96, 78]), (0.25, [168, 72, 66]), (0.5, [86, 88, 94]), (0.75, [62, 108, 168]), (1.0, [104, 160, 240])];
use anyhow::{bail, Context, Result};
use ndarray::Array2;
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const C_LIGHT: f64 = 299_792_458.0;
const POL_ORDER: [&str; 4] = ["HH", "VV", "HV", "VH"];

/// Paths of one GUNW frequency / polarisation.
#[derive(Debug, Clone)]
pub struct GunwPaths {
    pub instrument: String,
    pub base: String,
    pub pol: String,
    pub pols: Vec<String>,
    pub unwrapped: String,
    pub wrapped: String,
    pub offsets: String,
    pub center_frequency_hz: Option<f64>,
}

pub fn gunw_paths(h: &H5, freq: &str, pol: Option<&str>) -> Result<GunwPaths> {
    let info = h5::product_info(h).context("not a NISAR product")?;
    if info.product != "GUNW" {
        bail!("this is a NISAR {} file; the deformation workflow needs a GUNW", info.product);
    }
    let f = format!("frequency{}", freq.to_ascii_uppercase());
    let base = format!("/science/{}/GUNW/grids/{f}", info.instrument);
    if !h.group_exists(&base) {
        bail!("GUNW has no {f} (it has {})", info.frequencies.join(", "));
    }
    let unw_root = format!("{base}/unwrappedInterferogram");
    let pols: Vec<String> = h.groups(&unw_root).into_iter().filter(|p| p.len() == 2).collect();
    let pick = match pol {
        Some(p) => {
            let p = p.to_ascii_uppercase();
            if !pols.contains(&p) {
                bail!("GUNW {f} has no {p} layer (it has {})", pols.join(", "));
            }
            p
        }
        None => POL_ORDER.iter().map(|s| s.to_string()).find(|p| pols.contains(p)).or_else(|| pols.first().cloned()).context("GUNW has no polarisation groups")?,
    };
    let cf = h.read_f64_vec(&format!("{base}/centerFrequency")).and_then(|v| v.first().copied()).filter(|v| *v > 1e8);
    Ok(GunwPaths {
        instrument: info.instrument,
        unwrapped: format!("{unw_root}/{pick}"),
        wrapped: format!("{base}/wrappedInterferogram/{pick}"),
        offsets: format!("{base}/pixelOffsets/{pick}"),
        base,
        pol: pick,
        pols,
        center_frequency_hz: cf,
    })
}

fn units_and_description(h: &H5, path: &str) -> (Option<String>, Option<String>) {
    let a = h.attrs(path);
    (a.get("units").map(attr_to_string), a.get("description").map(attr_to_string))
}

/// Datasets directly in `group` with shape, units and description.
fn describe_group(h: &H5, group: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for name in h.datasets(group) {
        let p = format!("{group}/{name}");
        let shape = h.dataset2d(&p).map(|d| vec![d.rows, d.cols]).unwrap_or_default();
        let (units, descr) = units_and_description(h, &p);
        out.push(json!({"name": name, "path": p, "shape": shape, "units": units, "description": descr}));
    }
    out
}

/// "flatten" value from any run configuration text stored in the file (GSLC phase flattening).
fn find_flatten(h: &H5) -> Option<String> {
    for n in h.tree() {
        let low = n.path.to_ascii_lowercase();
        if !(low.contains("runconfig") || low.ends_with("/parameters/runconfigurationcontents")) {
            continue;
        }
        if let Some(t) = h.read_text(&n.path) {
            for line in t.lines() {
                let l = line.trim();
                if l.starts_with("flatten:") || l.starts_with("flatten :") {
                    return Some(format!("{} ({})", l.split(':').nth(1).unwrap_or("").trim(), n.path));
                }
            }
        }
    }
    None
}

/// Describe any NISAR file for InSAR use: granule facts from the name, then layers and corrections.
pub fn inspect(file: &Path) -> Result<Value> {
    let name = file.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let granule = parse_name(&name);
    let h = H5::open(file)?;
    let info = h5::product_info(&h);
    let product = info.as_ref().map(|i| i.product.clone()).or_else(|| granule.as_ref().map(|g| g.product.clone()));
    let mut out = json!({
        "file": file.to_string_lossy(),
        "name": name,
        "size_bytes": std::fs::metadata(file).map(|m| m.len()).unwrap_or(0),
        "granule": granule,
        "product": product,
        "instrument": info.as_ref().map(|i| i.instrument.clone()),
        "frequencies": info.as_ref().map(|i| i.frequencies.clone()),
    });
    let Some(info) = info else { return Ok(out) };
    match info.product.as_str() {
        "GUNW" => {
            let mut freqs = Vec::new();
            for f in &info.frequencies {
                let letter = f.trim_start_matches("frequency");
                let Ok(p) = gunw_paths(&h, letter, None) else { continue };
                let mut per_pol = Vec::new();
                for pol in &p.pols {
                    let pp = gunw_paths(&h, letter, Some(pol))?;
                    per_pol.push(json!({
                        "pol": pol,
                        "unwrapped": describe_group(&h, &pp.unwrapped),
                        "wrapped": describe_group(&h, &pp.wrapped),
                        "pixel_offsets": describe_group(&h, &pp.offsets),
                    }));
                }
                freqs.push(json!({
                    "frequency": letter,
                    "center_frequency_hz": p.center_frequency_hz,
                    "wavelength_m": p.center_frequency_hz.map(|c| C_LIGHT / c),
                    "pols": per_pol,
                }));
            }
            let rg = format!("/science/{}/GUNW/metadata/radarGrid", info.instrument);
            let cubes: Vec<String> = h.datasets(&rg);
            let has_iono = gunw_paths(&h, "A", None).map(|p| h.exists(&format!("{}/ionospherePhaseScreen", p.unwrapped))).unwrap_or(false);
            out["gunw"] = json!({
                "frequencies": freqs,
                "radar_grid_cubes": cubes,
                "corrections_in_file": {
                    "ionosphere": has_iono,
                    "troposphere": cubes.iter().any(|c| c.contains("Tropospheric")),
                    "solid_earth_tides": cubes.iter().any(|c| c.contains("SolidEarthTides")),
                    "note": "NASA ships these layers but does not subtract them from the phase.",
                },
            });
        }
        "GSLC" | "RSLC" => {
            let mut layers = Vec::new();
            for f in &info.frequencies {
                let root = if info.product == "GSLC" { "grids" } else { "swaths" };
                let g = format!("/science/{}/{}/{root}/{f}", info.instrument, info.product);
                for d in h.datasets(&g) {
                    if d.len() == 2 && d.chars().all(|c| c.is_ascii_uppercase()) {
                        let p = format!("{g}/{d}");
                        if let Ok(ds) = h.dataset2d(&p) {
                            let grid = h5_grid(&h, &p, ds.rows as usize, ds.cols as usize);
                            layers.push(json!({"frequency": f, "pol": d, "path": p, "rows": ds.rows, "cols": ds.cols, "elem": ds.elem.name(), "layout": ds.layout_name,
                                "grid": grid.map(|g| json!({"epsg": g.epsg, "dx": g.dx, "dy": g.dy, "x_ul": g.x_ul, "y_ul": g.y_ul}))}));
                        }
                    }
                }
            }
            out["slc"] = json!({"layers": layers, "flatten": find_flatten(&h)});
        }
        _ => {}
    }
    Ok(out)
}

/// Options for [`deform`].
#[derive(Debug, Clone)]
pub struct DeformOpts {
    pub freq: String,
    pub pol: Option<String>,
    pub min_coherence: f32,
    /// Subtract the GUNW ionosphere phase screen.
    pub iono: bool,
    /// Mask pixels whose ionosphere uncertainty (radians) is above this.
    pub max_iono_uncertainty: Option<f32>,
    /// Reference point (lat, lon); default: the most coherent 9 x 9 window of the largest component.
    pub reference: Option<(f64, f64)>,
    /// Keep other connected components, each referenced to its own median (flagged in the report).
    pub all_components: bool,
    /// Override the wavelength (m) when the file has no centerFrequency.
    pub wavelength: Option<f64>,
    /// Report the line-of-sight change at this point (lat, lon): median of the usable pixels of a 3 x 3 window.
    pub probe: Option<(f64, f64)>,
    pub out: PathBuf,
}

fn pct(sorted: &[f32], p: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    Some(sorted[((p / 100.0) * (sorted.len() - 1) as f64).round() as usize] as f64)
}

fn r3(v: Option<f64>) -> Value {
    v.map(|x| json!((x * 1000.0).round() / 1000.0)).unwrap_or(Value::Null)
}

fn area(px_m2: f64) -> Value {
    json!({"km2": (px_m2 / 1e6 * 100.0).round() / 100.0, "acres": (px_m2 / M2_PER_ACRE).round()})
}

/// Window of side `w` (odd) with the highest mean coherence where every pixel is usable.
/// Falls back to the best (count x mean) window. Returns (centre row, centre col, count).
fn best_window(usable: &[bool], coh: &[f32], rows: usize, cols: usize, w: usize) -> Option<(usize, usize, usize)> {
    if rows < w || cols < w {
        return None;
    }
    let (sr, sc) = (rows + 1, cols + 1);
    let mut s_coh = vec![0f64; sr * sc];
    let mut s_n = vec![0u32; sr * sc];
    for r in 0..rows {
        let (mut acc, mut n) = (0f64, 0u32);
        for c in 0..cols {
            let i = r * cols + c;
            if usable[i] {
                acc += coh[i] as f64;
                n += 1;
            }
            s_coh[(r + 1) * sc + c + 1] = s_coh[r * sc + c + 1] + acc;
            s_n[(r + 1) * sc + c + 1] = s_n[r * sc + c + 1] + n;
        }
    }
    let full = (w * w) as u32;
    let mut best: Option<(f64, bool, usize, usize, usize)> = None;
    for r0 in 0..=rows - w {
        for c0 in 0..=cols - w {
            let (r1, c1) = (r0 + w, c0 + w);
            let n = s_n[r1 * sc + c1] + s_n[r0 * sc + c0] - s_n[r0 * sc + c1] - s_n[r1 * sc + c0];
            if n == 0 {
                continue;
            }
            let sum = s_coh[r1 * sc + c1] + s_coh[r0 * sc + c0] - s_coh[r0 * sc + c1] - s_coh[r1 * sc + c0];
            let is_full = n == full;
            let score = if is_full { sum / n as f64 } else { sum / full as f64 };
            let better = match best {
                None => true,
                Some((bs, bf, ..)) => (is_full && !bf) || (is_full == bf && score > bs),
            };
            if better {
                best = Some((score, is_full, r0 + w / 2, c0 + w / 2, n as usize));
            }
        }
    }
    best.map(|(_, _, r, c, n)| (r, c, n))
}

fn median_in(v: &mut [f32]) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    Some(v[v.len() / 2])
}

/// Deformation workflow: GUNW unwrapped phase -> line-of-sight change (mm, + toward the satellite),
/// with the ionosphere screen subtracted, low coherence and unreliable components masked, and one
/// stated reference point. Writes `los_mm.tif`, `coherence.tif`, `mask.tif`, `report.json` in `out`.
pub fn deform(file: &Path, o: &DeformOpts) -> Result<Value> {
    let t = std::time::Instant::now();
    let mut h = H5::open(file)?;
    let p = gunw_paths(&h, &o.freq, o.pol.as_deref())?;
    let g = &p.unwrapped;
    let phase_path = format!("{g}/unwrappedPhase");
    let ds = h.dataset2d(&phase_path).with_context(|| format!("{phase_path} missing"))?;
    let (rows, cols) = (ds.rows as usize, ds.cols as usize);
    let grid = h5_grid(&h, &phase_path, rows, cols).context("unwrappedPhase has no map grid (xCoordinates/yCoordinates/projection)")?;
    let wavelength = match (o.wavelength, p.center_frequency_hz) {
        (Some(w), _) => w,
        (None, Some(cf)) => C_LIGHT / cf,
        (None, None) => bail!("the file has no centerFrequency; give --wavelength in metres"),
    };
    eprintln!("[1/5] reading {}x{} layers of {} {}", rows, cols, p.pol, o.freq);
    let mut read = |name: &str| -> Result<Option<Vec<f32>>> {
        let path = format!("{g}/{name}");
        if !h.exists(&path) {
            return Ok(None);
        }
        let d = h.dataset2d(&path)?;
        if (d.rows as usize, d.cols as usize) != (rows, cols) {
            bail!("{name} is {}x{}, unwrappedPhase is {rows}x{cols}", d.rows, d.cols);
        }
        Ok(Some(h.read_window(&d, 0, d.rows, 0, d.cols, Part::Re)?))
    };
    let phase = read("unwrappedPhase")?.context("no unwrappedPhase")?;
    let coh = read("coherenceMagnitude")?.context("no coherenceMagnitude")?;
    let cc = read("connectedComponents")?;
    let iono = if o.iono { read("ionospherePhaseScreen")? } else { None };
    let iono_unc = if iono.is_some() { read("ionospherePhaseScreenUncertainty")? } else { None };
    let vmask = read("validDataMask")?;
    let (phase_units, phase_descr) = units_and_description(&h, &phase_path);

    eprintln!("[2/5] masking (coherence >= {}, connected components, valid data)", o.min_coherence);
    let n = rows * cols;
    let mut why = [0usize; 5]; // no data, invalid mask, component 0, low coherence, ionosphere
    let mut usable = vec![false; n];
    for i in 0..n {
        let ph = phase[i];
        if !ph.is_finite() || !coh[i].is_finite() {
            why[0] += 1;
            continue;
        }
        if let Some(m) = &vmask {
            // bit 1 = reference valid, bit 0 = secondary valid
            if !m[i].is_finite() || (m[i] as u32) & 3 != 3 {
                why[1] += 1;
                continue;
            }
        }
        if let Some(c) = &cc {
            if !c[i].is_finite() || c[i] == 0.0 {
                why[2] += 1;
                continue;
            }
        }
        if coh[i] < o.min_coherence {
            why[3] += 1;
            continue;
        }
        if let Some(io) = &iono {
            let bad_unc = match (&iono_unc, o.max_iono_uncertainty) {
                (Some(u), Some(mx)) => !u[i].is_finite() || u[i] > mx,
                _ => false,
            };
            if !io[i].is_finite() || bad_unc {
                why[4] += 1;
                continue;
            }
        }
        usable[i] = true;
    }

    // Components: the reference component holds the reference point; others cannot be tied to it.
    let comp_of = |i: usize| -> u32 { cc.as_ref().map(|c| c[i] as u32).unwrap_or(1) };
    let mut comp_n: HashMap<u32, usize> = HashMap::new();
    for i in 0..n {
        if usable[i] {
            *comp_n.entry(comp_of(i)).or_default() += 1;
        }
    }
    if comp_n.is_empty() {
        bail!("no usable pixels (coherence >= {} in a connected component); lower --min-coherence", o.min_coherence);
    }

    eprintln!("[3/5] reference point");
    let (ref_r, ref_c, ref_auto) = match o.reference {
        Some((lat, lon)) => {
            let (x, y) = grid.to_xy(lat, lon)?;
            let c = ((x - grid.x_ul) / grid.dx).floor();
            let r = ((grid.y_ul - y) / grid.dy).floor();
            if r < 0.0 || c < 0.0 || r as usize >= rows || c as usize >= cols {
                bail!("reference point {lat}, {lon} is outside the GUNW grid");
            }
            let i = r as usize * cols + c as usize;
            if !usable[i] {
                bail!("reference point {lat}, {lon} is masked (coherence {:.2}); pick a coherent, stable spot", coh[i]);
            }
            (r as usize, c as usize, false)
        }
        None => {
            let largest = *comp_n.iter().max_by_key(|(_, v)| **v).unwrap().0;
            let in_comp: Vec<bool> = (0..n).map(|i| usable[i] && comp_of(i) == largest).collect();
            let (r, c, _) = best_window(&in_comp, &coh, rows, cols, 9).context("image too small for a reference window")?;
            (r, c, true)
        }
    };
    let ref_comp = comp_of(ref_r * cols + ref_c);
    // Phase after the ionosphere correction (when applied); the reference is taken on the same values.
    let corrected = |i: usize| phase[i] - iono.as_ref().map(|x| x[i]).unwrap_or(0.0);
    let mut win: Vec<f32> = Vec::new();
    for r in ref_r.saturating_sub(4)..(ref_r + 5).min(rows) {
        for c in ref_c.saturating_sub(4)..(ref_c + 5).min(cols) {
            let i = r * cols + c;
            if usable[i] && comp_of(i) == ref_comp {
                win.push(corrected(i));
            }
        }
    }
    let ref_phase = median_in(&mut win).context("reference window has no usable pixel")?;

    // Per-component reference (only used with --all-components).
    let mut comp_ref: HashMap<u32, f32> = HashMap::new();
    if o.all_components {
        let mut vals: HashMap<u32, Vec<f32>> = HashMap::new();
        for i in 0..n {
            if usable[i] {
                vals.entry(comp_of(i)).or_default().push(corrected(i));
            }
        }
        for (k, mut v) in vals {
            if let Some(m) = median_in(&mut v) {
                comp_ref.insert(k, m);
            }
        }
    }
    comp_ref.insert(ref_comp, ref_phase);

    eprintln!("[4/5] line-of-sight change (wavelength {:.4} m)", wavelength);
    let k = -(wavelength * 1000.0 / (4.0 * std::f64::consts::PI)) as f32;
    let mut los = vec![f32::NAN; n];
    let mut mask = vec![255u8; n];
    let mut iono_mm = iono.as_ref().map(|_| vec![f32::NAN; n]);
    los.par_iter_mut().zip(mask.par_iter_mut()).enumerate().for_each(|(i, (l, m))| {
        if !phase[i].is_finite() {
            return;
        }
        *m = 0;
        if !usable[i] {
            return;
        }
        let comp = comp_of(i);
        let Some(r) = comp_ref.get(&comp) else { return };
        *l = (corrected(i) - r) * k;
        *m = if comp == ref_comp { 1 } else { 2 };
    });
    if let (Some(io), Some(im)) = (&iono, iono_mm.as_mut()) {
        for i in 0..n {
            if io[i].is_finite() {
                im[i] = io[i] * k;
            }
        }
    }

    eprintln!("[5/5] writing outputs to {}", o.out.display());
    std::fs::create_dir_all(&o.out)?;
    let arr = |v: Vec<f32>| Array2::from_shape_vec((rows, cols), v);
    write_tif_f32(&o.out.join("los_mm.tif"), &arr(los.clone())?, &grid)?;
    write_tif_f32(&o.out.join("coherence.tif"), &arr(coh.clone())?, &grid)?;
    write_tif_u8(&o.out.join("mask.tif"), &Array2::from_shape_vec((rows, cols), mask.clone())?, &grid, Some(255))?;
    if let Some(im) = iono_mm {
        write_tif_f32(&o.out.join("ionosphere_mm.tif"), &arr(im)?, &grid)?;
    }

    // Statistics.
    let mut vals: Vec<f32> = los.iter().copied().filter(|v| v.is_finite()).collect();
    vals.par_sort_unstable_by(|a, b| a.total_cmp(b));
    let px = grid.pixel_area_m2(rows / 2);
    let used_ref = mask.iter().filter(|m| **m == 1).count();
    let used_other = mask.iter().filter(|m| **m == 2).count();
    let data_px = mask.iter().filter(|m| **m != 255).count();
    let mut comps: Vec<(u32, usize)> = comp_n.into_iter().collect();
    comps.sort_by(|a, b| b.1.cmp(&a.1));
    let (lat, lon) = grid.latlon(ref_r as f64 + 0.5, ref_c as f64 + 0.5).unzip();
    // Picture for the map: symmetric stretch at the larger of |p2| and |p98| (at least 1 mm).
    let lim = pct(&vals, 2.0).unwrap_or(1.0).abs().max(pct(&vals, 98.0).unwrap_or(1.0).abs()).max(1.0) as f32;
    let lim = (lim * 10.0).ceil() / 10.0;
    png_ramp(&o.out.join("los_mm.png"), &arr(los.clone())?, -lim, lim, &LOS_STOPS)?;
    // Value at the asked point.
    let probe = o.probe.map(|(la, lo)| {
        let Ok((x, y)) = grid.to_xy(la, lo) else { return json!({"lat": la, "lon": lo, "inside": false}) };
        let (c, r) = (((x - grid.x_ul) / grid.dx).floor(), ((grid.y_ul - y) / grid.dy).floor());
        if r < 0.0 || c < 0.0 || r as usize >= rows || c as usize >= cols {
            return json!({"lat": la, "lon": lo, "inside": false});
        }
        let (r, c) = (r as usize, c as usize);
        let mut v: Vec<f32> = Vec::new();
        let mut cw: Vec<f32> = Vec::new();
        for rr in r.saturating_sub(1)..(r + 2).min(rows) {
            for cc in c.saturating_sub(1)..(c + 2).min(cols) {
                let i = rr * cols + cc;
                cw.push(coh[i]);
                if los[i].is_finite() {
                    v.push(los[i]);
                }
            }
        }
        v.sort_by(|a, b| a.total_cmp(b));
        cw.retain(|x| x.is_finite());
        let dist_km = ((r as f64 - ref_r as f64).powi(2) + (c as f64 - ref_c as f64).powi(2)).sqrt() * grid.dx.abs() / 1000.0;
        json!({"lat": la, "lon": lo, "inside": true, "row": r, "col": c, "window": "3 x 3 pixels",
               "usable_pixels": v.len(), "los_mm_median": r3(pct(&v, 50.0)), "los_mm_min": r3(pct(&v, 0.0)), "los_mm_max": r3(pct(&v, 100.0)),
               "coherence_mean": if cw.is_empty() { Value::Null } else { r3(Some(cw.iter().map(|x| *x as f64).sum::<f64>() / cw.len() as f64)) },
               "km_from_reference": (dist_km * 100.0).round() / 100.0})
    });
    let mut outputs = vec!["los_mm.tif", "los_mm.png", "coherence.tif", "mask.tif"];
    if iono.is_some() {
        outputs.push("ionosphere_mm.tif");
    }
    let gran: Option<Granule> = parse_name(&file.file_name().unwrap_or_default().to_string_lossy());
    let report = json!({
        "workflow": "deformation",
        "input": file.to_string_lossy(),
        "granule": gran,
        "frequency": o.freq, "pol": p.pol,
        "grid": {"epsg": grid.epsg, "dx": grid.dx, "dy": grid.dy, "rows": rows, "cols": cols, "x_ul": grid.x_ul, "y_ul": grid.y_ul},
        "bounds_latlon": grid.bounds_latlon(),
        "probe": probe,
        "map_grid": {"epsg": grid.epsg, "x_ul": grid.x_ul, "y_ul": grid.y_ul, "dx_m": grid.dx, "dy_m": grid.dy, "cols": cols, "rows": rows, "bounds_s_w_n_e": grid.bounds_latlon()},
        "png": {"file": "los_mm.png", "limit_mm": (lim as f64 * 10.0).round() / 10.0, "stretch": "symmetric, larger of |p2| and |p98|", "low": "red = away from the satellite", "high": "blue = toward the satellite", "stops": LOS_STOPS.iter().map(|(t, c)| json!([t, c])).collect::<Vec<_>>()},
        "wavelength_m": wavelength,
        "center_frequency_hz": p.center_frequency_hz,
        "phase_units": phase_units, "phase_description": phase_descr,
        "sign": "positive = ground moved toward the satellite along the line of sight (shorter path at the later date); d = -phase x wavelength / (4 pi)",
        "reference": {
            "auto": ref_auto, "row": ref_r, "col": ref_c, "lat": lat, "lon": lon,
            "component": ref_comp, "window": "9 x 9 pixels", "phase_rad": ref_phase,
            "rule": if ref_auto { "most coherent fully usable 9 x 9 window of the largest connected component" } else { "given by the user" },
        },
        "corrections": {
            "ionosphere": if iono.is_some() { "subtracted (GUNW ionospherePhaseScreen)" } else if o.iono { "not in file" } else { "not applied (switched off)" },
            "troposphere": "not applied (GUNW cubes need interpolation at DEM height: next step)",
            "solid_earth_tides": "not applied (next step)",
        },
        "mask": {
            "min_coherence": o.min_coherence,
            "max_iono_uncertainty_rad": o.max_iono_uncertainty,
            "pixels": {"no_data": why[0], "invalid_data_mask": why[1], "component_0": why[2], "low_coherence": why[3], "ionosphere": why[4]},
        },
        "area": {
            "with_data": area(data_px as f64 * px),
            "used_reference_component": area(used_ref as f64 * px),
            "used_other_components": area(used_other as f64 * px),
        },
        "components": comps.iter().take(10).map(|(k, v)| json!({"id": k, "usable_pixels": v, "area": area(*v as f64 * px), "reference": *k == ref_comp, "kept": *k == ref_comp || o.all_components})).collect::<Vec<_>>(),
        "components_total": comps.len(),
        "los_mm": {"p1": r3(pct(&vals, 1.0)), "p5": r3(pct(&vals, 5.0)), "median": r3(pct(&vals, 50.0)), "p95": r3(pct(&vals, 95.0)), "p99": r3(pct(&vals, 99.0)), "min": r3(pct(&vals, 0.0)), "max": r3(pct(&vals, 100.0))},
        "outputs": outputs,
        "mask_values": {"0": "masked", "1": "used, reference component", "2": "used, other component (own median removed)", "255": "no data"},
        "wording": "Line-of-sight change between two dates. Not confirmed on the ground.",
        "seconds": (t.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    });
    std::fs::write(o.out.join("report.json"), serde_json::to_vec_pretty(&report)?)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_window_prefers_full_coherent_window() {
        let (rows, cols) = (20, 20);
        let mut usable = vec![true; rows * cols];
        let mut coh = vec![0.5f32; rows * cols];
        for r in 10..19 {
            for c in 2..11 {
                coh[r * cols + c] = 0.95;
            }
        }
        // a brighter but incomplete window
        for r in 0..9 {
            for c in 10..19 {
                coh[r * cols + c] = 0.99;
            }
        }
        usable[4 * cols + 14] = false;
        let (r, c, n) = best_window(&usable, &coh, rows, cols, 9).unwrap();
        assert_eq!((r, c, n), (14, 6, 81));
    }

    #[test]
    fn los_sign() {
        // +1 cycle of phase (path longer, away) at L-band = -wavelength/2 toward the satellite.
        let wl = 0.2384f64;
        let k = -(wl * 1000.0 / (4.0 * std::f64::consts::PI));
        let d = 2.0 * std::f64::consts::PI * k;
        assert!((d + wl * 1000.0 / 2.0).abs() < 1e-9);
    }
}
