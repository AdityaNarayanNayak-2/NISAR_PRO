//! Interferogram from two NISAR GSLC files in one streaming pass, and its check against NASA's GUNW.
//!
//! GSLC phase is flattened (orbit + DEM range phase removed; ASF GSLC guide, ISCE3 `flatten`), so
//! reference x conj(secondary) on the shared map grid is the differential interferogram (same order
//! as ISCE3 crossmul). Both files are read strip by strip and tile by tile (chunks decoded in
//! parallel, file pages released after each chunk); every look cell sums
//! S = sum m s*, Pm = sum |m|^2, Ps = sum |s|^2 in f64, then
//! phase = arg S, coherence = |S| / sqrt(Pm Ps). No full-resolution array is ever held: memory is
//! two input tiles plus one output strip. Outputs go to raw files during the pass and become
//! GeoTIFFs strip by strip at the end.
use super::gunw::{gunw_paths, inspect as inspect_file};
use super::h5::{self, Part, H5};
use super::product::{days_between, parse_name};
use super::raster::{geokeys, h5_grid, tif_info, tif_read, Grid};
use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use tiff::tags::Tag;

#[derive(Debug, Clone)]
pub struct IfgOpts {
    pub freq: String,
    pub pol: String,
    /// (rows, cols) of source pixels per output pixel.
    pub looks: (usize, usize),
    /// Area to process: south, west, north, east (degrees). None = the whole overlap.
    pub bbox: Option<[f64; 4]>,
    /// Source columns per tile (rounded to a multiple of the column looks).
    pub tile_cols: usize,
    /// Source rows per strip (rounded to a multiple of the row looks).
    pub strip_rows: usize,
    /// Minimum share of valid source pixels in a look cell.
    pub min_valid: f32,
    pub out: PathBuf,
}

impl Default for IfgOpts {
    fn default() -> Self {
        IfgOpts { freq: "A".into(), pol: "HH".into(), looks: (4, 4), bbox: None, tile_cols: 4096, strip_rows: 512, min_valid: 0.5, out: PathBuf::from("ifg") }
    }
}

/// Look-cell sums -> (phase, coherence, mean power ref, mean power sec); NaN when too few valid.
#[inline]
fn cell(s_re: f64, s_im: f64, pm: f64, ps: f64, n: usize, need: usize) -> [f32; 4] {
    if n < need || pm <= 0.0 || ps <= 0.0 {
        return [f32::NAN; 4];
    }
    let coh = (s_re * s_re + s_im * s_im).sqrt() / (pm * ps).sqrt();
    [s_im.atan2(s_re) as f32, coh.min(1.0) as f32, (pm / n as f64) as f32, (ps / n as f64) as f32]
}

/// Multilook one tile pair into output cells. `m`, `s`: tile rows x `w` source pixels.
/// Writes `orows x (w / lx)` cells into `out[layer][row * ostride + col0 + j]`.
#[allow(clippy::too_many_arguments)]
pub fn look_tile(m: &[[f32; 2]], s: &[[f32; 2]], w: usize, ly: usize, lx: usize, need: usize, out: &mut [Vec<f32>; 4], ostride: usize, col0: usize) {
    let orows = m.len() / w / ly;
    let ocols = w / lx;
    let rows: Vec<Vec<[f32; 4]>> = (0..orows)
        .into_par_iter()
        .map(|i| {
            (0..ocols)
                .map(|j| {
                    let (mut sr, mut si, mut pm, mut ps, mut n) = (0f64, 0f64, 0f64, 0f64, 0usize);
                    for a in 0..ly {
                        let base = (i * ly + a) * w + j * lx;
                        for b in 0..lx {
                            let [mr, mi] = m[base + b];
                            let [qr, qi] = s[base + b];
                            if !(mr.is_finite() && mi.is_finite() && qr.is_finite() && qi.is_finite()) {
                                continue;
                            }
                            let (mr, mi, qr, qi) = (mr as f64, mi as f64, qr as f64, qi as f64);
                            let p1 = mr * mr + mi * mi;
                            let p2 = qr * qr + qi * qi;
                            if p1 == 0.0 || p2 == 0.0 {
                                continue;
                            }
                            // m * conj(s)
                            sr += mr * qr + mi * qi;
                            si += mi * qr - mr * qi;
                            pm += p1;
                            ps += p2;
                            n += 1;
                        }
                    }
                    cell(sr, si, pm, ps, n, need)
                })
                .collect()
        })
        .collect();
    for (i, row) in rows.into_iter().enumerate() {
        for (j, v) in row.into_iter().enumerate() {
            for (k, o) in out.iter_mut().enumerate() {
                o[i * ostride + col0 + j] = v[k];
            }
        }
    }
}

/// Raw little-endian f32 rows -> single-band float32 GeoTIFF, `strip` rows at a time.
pub fn raw_to_tif(raw: &Path, rows: usize, cols: usize, g: &Grid, tif: &Path) -> Result<()> {
    use tiff::encoder::{colortype, TiffEncoder};
    let f = BufWriter::new(File::create(tif).with_context(|| format!("cannot write {}", tif.display()))?);
    let mut enc = TiffEncoder::new(f)?;
    let mut img = enc.new_image::<colortype::Gray32Float>(cols as u32, rows as u32)?;
    let strip = (1usize << 20) / cols.max(1);
    let strip = strip.clamp(1, rows.max(1));
    img.rows_per_strip(strip as u32)?;
    img.encoder().write_tag(Tag::ModelPixelScaleTag, &[g.dx, g.dy, 0.0][..])?;
    img.encoder().write_tag(Tag::ModelTiepointTag, &[0.0, 0.0, 0.0, g.x_ul, g.y_ul, 0.0][..])?;
    img.encoder().write_tag(Tag::GeoKeyDirectoryTag, &geokeys(g.epsg)[..])?;
    img.encoder().write_tag(Tag::GdalNodata, "nan")?;
    let mut r = BufReader::new(File::open(raw)?);
    let mut done = 0usize;
    let mut buf = vec![0u8; strip * cols * 4];
    while done < rows {
        let n = strip.min(rows - done);
        let b = &mut buf[..n * cols * 4];
        r.read_exact(b)?;
        let v: Vec<f32> = b.chunks_exact(4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect();
        img.write_strip(&v)?;
        done += n;
    }
    img.finish()?;
    Ok(())
}

fn slc_layer(h: &H5, freq: &str, pol: &str) -> Result<String> {
    let info = h5::product_info(h).context("not a NISAR product")?;
    if info.product != "GSLC" {
        bail!("{} is a NISAR {} file; this step needs two GSLC files (RSLC needs geometry coregistration: not supported yet)", h.path.display(), info.product);
    }
    h5::resolve_dataset(h, None, pol, freq)
}

fn near_int(v: f64) -> Option<i64> {
    let r = v.round();
    if (v - r).abs() < 1e-3 {
        Some(r as i64)
    } else {
        None
    }
}

/// Stream two GSLCs into a multilooked interferogram. Writes `phase.tif` (radians, wrapped),
/// `coherence.tif`, `power_ref.tif`, `power_sec.tif` and `report.json` in `o.out`.
pub fn interferogram(reference: &Path, secondary: &Path, o: &IfgOpts) -> Result<Value> {
    let t = std::time::Instant::now();
    let (ly, lx) = o.looks;
    if ly == 0 || lx == 0 {
        bail!("looks must be at least 1x1");
    }
    let mut ha = H5::open(reference)?;
    let mut hb = H5::open(secondary)?;
    ha.set_release_pages(true);
    hb.set_release_pages(true);
    let pa = slc_layer(&ha, &o.freq, &o.pol)?;
    let pb = slc_layer(&hb, &o.freq, &o.pol)?;
    let da = ha.dataset2d(&pa)?;
    let db = hb.dataset2d(&pb)?;
    let ga = h5_grid(&ha, &pa, da.rows as usize, da.cols as usize).context("reference GSLC layer has no map grid")?;
    let gb = h5_grid(&hb, &pb, db.rows as usize, db.cols as usize).context("secondary GSLC layer has no map grid")?;
    let name = |p: &Path| p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let (na, nb) = (parse_name(&name(reference)), parse_name(&name(secondary)));
    if let (Some(a), Some(b)) = (&na, &nb) {
        if !a.same_stack(b) {
            bail!("the two files are not the same track/direction/frame ({:?} {:?} {:?} vs {:?} {:?} {:?})", a.track, a.direction, a.frame, b.track, b.direction, b.frame);
        }
    }
    if ga.epsg != gb.epsg {
        bail!("grids differ: EPSG {} vs {}", ga.epsg, gb.epsg);
    }
    if (ga.dx - gb.dx).abs() > 1e-6 * ga.dx || (ga.dy - gb.dy).abs() > 1e-6 * ga.dy {
        bail!("pixel spacing differs ({} x {} m vs {} x {} m): the acquisitions used different modes; resampling is not supported yet", ga.dx, ga.dy, gb.dx, gb.dy);
    }
    // ref (r, c) <-> sec (r + ro, c + co)
    let co = near_int((ga.x_ul - gb.x_ul) / ga.dx).context("grids are not aligned to whole pixels in x")?;
    let ro = near_int((gb.y_ul - ga.y_ul) / ga.dy).context("grids are not aligned to whole pixels in y")?;
    let (ra, ca, rb, cb) = (da.rows as i64, da.cols as i64, db.rows as i64, db.cols as i64);
    let (mut r0, mut r1) = ((-ro).max(0), ra.min(rb - ro));
    let (mut c0, mut c1) = ((-co).max(0), ca.min(cb - co));
    if let Some([s, w, n, e]) = o.bbox {
        let mut xs = Vec::new();
        for (lat, lon) in [(s, w), (s, e), (n, w), (n, e)] {
            xs.push(ga.to_xy(lat, lon)?);
        }
        let (xmin, xmax) = xs.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
        let (ymin, ymax) = xs.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        c0 = c0.max(((xmin - ga.x_ul) / ga.dx).floor() as i64);
        c1 = c1.min(((xmax - ga.x_ul) / ga.dx).ceil() as i64);
        r0 = r0.max(((ga.y_ul - ymax) / ga.dy).floor() as i64);
        r1 = r1.min(((ga.y_ul - ymin) / ga.dy).ceil() as i64);
    }
    if r1 - r0 < ly as i64 || c1 - c0 < lx as i64 {
        bail!("the two files (and the area) do not overlap");
    }
    let orows = ((r1 - r0) as usize) / ly;
    let ocols = ((c1 - c0) as usize) / lx;
    let (r1, c1) = (r0 + (orows * ly) as i64, c0 + (ocols * lx) as i64);
    let og = Grid { epsg: ga.epsg, x_ul: ga.x_ul + c0 as f64 * ga.dx, y_ul: ga.y_ul - r0 as f64 * ga.dy, dx: ga.dx * lx as f64, dy: ga.dy * ly as f64, rows: orows, cols: ocols };
    let need = ((o.min_valid * (ly * lx) as f32).ceil() as usize).max(1);
    let strip = (o.strip_rows / ly).max(1) * ly;
    let tile = (o.tile_cols / lx).max(1) * lx;
    std::fs::create_dir_all(&o.out)?;
    let names = ["phase", "coherence", "power_ref", "power_sec"];
    let raws: Vec<PathBuf> = names.iter().map(|n| o.out.join(format!("{n}.f32.part"))).collect();
    let mut writers: Vec<BufWriter<File>> = raws.iter().map(|p| File::create(p).map(BufWriter::new)).collect::<std::io::Result<_>>()?;
    eprintln!(
        "[ifg] {} x {} source px -> {} x {} cells ({}x{} looks), strips of {} rows, tiles of {} cols",
        r1 - r0, c1 - c0, orows, ocols, ly, lx, strip, tile
    );
    let mut sample: Vec<f32> = Vec::new();
    let mut valid = 0usize;
    let n_strips = ((r1 - r0) as usize).div_ceil(strip);
    for (si, s0) in (r0..r1).step_by(strip).enumerate() {
        let s1 = (s0 + strip as i64).min(r1);
        let k = ((s1 - s0) as usize) / ly;
        let mut out: [Vec<f32>; 4] = std::array::from_fn(|_| vec![f32::NAN; k * ocols]);
        for t0 in (c0..c1).step_by(tile) {
            let t1 = (t0 + tile as i64).min(c1);
            let w = (t1 - t0) as usize;
            let (a, b) = rayon::join(
                || ha.read_window_c32(&da, s0 as u64, s1 as u64, t0 as u64, t1 as u64),
                || hb.read_window_c32(&db, (s0 + ro) as u64, (s1 + ro) as u64, (t0 + co) as u64, (t1 + co) as u64),
            );
            let (a, b) = (a?, b?);
            look_tile(&a, &b, w, ly, lx, need, &mut out, ocols, ((t0 - c0) as usize) / lx);
        }
        for (i, v) in out[1].iter().enumerate() {
            if v.is_finite() {
                valid += 1;
                if i % 7 == 0 {
                    sample.push(*v);
                }
            }
        }
        for (wr, layer) in writers.iter_mut().zip(out.iter()) {
            let bytes: Vec<u8> = layer.iter().flat_map(|v| v.to_le_bytes()).collect();
            wr.write_all(&bytes)?;
        }
        if si % 8 == 0 || si + 1 == n_strips {
            eprintln!("[ifg] strip {}/{} ({:.0} s)", si + 1, n_strips, t.elapsed().as_secs_f64());
        }
    }
    for mut w in writers {
        w.flush()?;
    }
    eprintln!("[ifg] writing GeoTIFFs");
    for (n, raw) in names.iter().zip(&raws) {
        raw_to_tif(raw, orows, ocols, &og, &o.out.join(format!("{n}.tif")))?;
        let _ = std::fs::remove_file(raw);
    }
    sample.par_sort_unstable_by(|a, b| a.total_cmp(b));
    let pct = |p: f64| -> Value {
        if sample.is_empty() {
            Value::Null
        } else {
            json!((sample[((p / 100.0) * (sample.len() - 1) as f64).round() as usize] * 1000.0).round() / 1000.0)
        }
    };
    let flat = |p: &Path| inspect_file(p).ok().and_then(|v| v["slc"]["flatten"].as_str().map(String::from));
    let days = match (&na, &nb) {
        (Some(a), Some(b)) => a.ref_date.as_deref().zip(b.ref_date.as_deref()).and_then(|(x, y)| days_between(x, y)),
        _ => None,
    };
    let report = json!({
        "workflow": "interferogram",
        "reference": reference.to_string_lossy(), "secondary": secondary.to_string_lossy(),
        "granules": [na, nb], "days": days,
        "frequency": o.freq, "pol": o.pol, "layers": [pa, pb],
        "looks": {"rows": ly, "cols": lx, "count": ly * lx, "min_valid": need},
        "source_grid": {"epsg": ga.epsg, "dx": ga.dx, "dy": ga.dy},
        "secondary_offset_px": {"rows": ro, "cols": co},
        "window_px": {"r0": r0, "r1": r1, "c0": c0, "c1": c1},
        "grid": {"epsg": og.epsg, "dx": og.dx, "dy": og.dy, "rows": orows, "cols": ocols, "x_ul": og.x_ul, "y_ul": og.y_ul},
        "bounds_latlon": og.bounds_latlon(),
        "valid_fraction": valid as f64 / (orows * ocols).max(1) as f64,
        "coherence": {"p5": pct(5.0), "median": pct(50.0), "p95": pct(95.0), "from": "every 7th valid cell"},
        "convention": "phase = arg(reference x conj(secondary)), same order as ISCE3 crossmul; wrapped, radians",
        "flatten_in_files": [flat(reference), flat(secondary)],
        "notes": [
            "Coherence is the sample estimate over the look cell, not bias-corrected; GSLC pixels are oversampled, so the effective number of looks is below the count.",
            "No filtering, unwrapping or atmospheric correction at this step.",
        ],
        "outputs": names.iter().map(|n| format!("{n}.tif")).collect::<Vec<_>>(),
        "strips": n_strips, "strip_rows": strip, "tile_cols": tile,
        "seconds": (t.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    });
    std::fs::write(o.out.join("report.json"), serde_json::to_vec_pretty(&report)?)?;
    Ok(report)
}

/// Compare our interferogram folder (phase.tif, coherence.tif) with the GUNW of the same pair on
/// its 20 m wrapped grid: circular statistics of the phase difference and coherence agreement.
/// Pixels count when both coherences are >= `min_coh`. Writes `compare_gunw.json` in `dir`.
pub fn compare_gunw(dir: &Path, gunw: &Path, pol: Option<&str>, min_coh: f32) -> Result<Value> {
    let t = std::time::Instant::now();
    let ip = dir.join("phase.tif");
    let ic = dir.join("coherence.tif");
    let ia = tif_info(&ip)?;
    let mut h = H5::open(gunw)?;
    h.set_release_pages(true);
    let p = gunw_paths(&h, "A", pol)?;
    let wpath = format!("{}/wrappedInterferogram", p.wrapped);
    let cpath = format!("{}/coherenceMagnitude", p.wrapped);
    let dw = h.dataset2d(&wpath)?;
    let dc = h.dataset2d(&cpath)?;
    let gg = h5_grid(&h, &wpath, dw.rows as usize, dw.cols as usize).context("GUNW wrapped layer has no grid")?;
    let go = ia.grid;
    if go.epsg != gg.epsg || (go.dx - gg.dx).abs() > 1e-6 * gg.dx || (go.dy - gg.dy).abs() > 1e-6 * gg.dy {
        bail!(
            "our grid (EPSG {} {} x {} m) differs from the GUNW wrapped grid (EPSG {} {} x {} m): choose looks that give the GUNW spacing",
            go.epsg, go.dx, go.dy, gg.epsg, gg.dx, gg.dy
        );
    }
    let co = near_int((go.x_ul - gg.x_ul) / gg.dx).context("grids not aligned in x")?;
    let ro = near_int((gg.y_ul - go.y_ul) / gg.dy).context("grids not aligned in y")?;
    let (r0, r1) = ((-ro).max(0), (go.rows as i64).min(dw.rows as i64 - ro));
    let (c0, c1) = ((-co).max(0), (go.cols as i64).min(dw.cols as i64 - co));
    if r1 <= r0 || c1 <= c0 {
        bail!("our interferogram and the GUNW do not overlap");
    }
    let (mut sc, mut ss, mut n) = (0f64, 0f64, 0usize);
    let mut deltas: Vec<f32> = Vec::new();
    let (mut cb, mut cb2, mut cx, mut cy, mut cxx, mut cyy, mut cxy) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    let mut bins = [(0f64, 0f64, 0usize); 3];
    let mut overlap = 0usize;
    for s0 in (r0..r1).step_by(256) {
        let s1 = (s0 + 256).min(r1);
        let ours_p = tif_read(&ip, &ia, s0 as usize, s1 as usize, c0 as usize, c1 as usize)?;
        let ours_c = tif_read(&ic, &ia, s0 as usize, s1 as usize, c0 as usize, c1 as usize)?;
        let g = h.read_window_c32(&dw, (s0 + ro) as u64, (s1 + ro) as u64, (c0 + co) as u64, (c1 + co) as u64)?;
        let gc = h.read_window(&dc, (s0 + ro) as u64, (s1 + ro) as u64, (c0 + co) as u64, (c1 + co) as u64, Part::Re)?;
        for i in 0..ours_p.len() {
            let (op, oc, [gr, gi], gcv) = (ours_p[i], ours_c[i], g[i], gc[i]);
            if !(op.is_finite() && oc.is_finite() && gr.is_finite() && gi.is_finite() && gcv.is_finite()) || (gr == 0.0 && gi == 0.0) {
                continue;
            }
            overlap += 1;
            let d = (oc - gcv) as f64;
            cb += d;
            cb2 += d * d;
            cx += oc as f64;
            cy += gcv as f64;
            cxx += (oc * oc) as f64;
            cyy += (gcv * gcv) as f64;
            cxy += (oc * gcv) as f64;
            let b = if gcv < 0.2 { 0 } else if gcv < 0.5 { 1 } else { 2 };
            bins[b].0 += d;
            bins[b].1 += d * d;
            bins[b].2 += 1;
            if oc < min_coh || gcv < min_coh {
                continue;
            }
            let dp = (op as f64 - (gi as f64).atan2(gr as f64)).sin().atan2((op as f64 - (gi as f64).atan2(gr as f64)).cos());
            sc += dp.cos();
            ss += dp.sin();
            n += 1;
            if n % 13 == 0 {
                deltas.push(dp as f32);
            }
        }
    }
    if n == 0 {
        bail!("no pixels where both coherences are >= {min_coh}");
    }
    let mean = ss.atan2(sc);
    let rbar = (sc * sc + ss * ss).sqrt() / n as f64;
    let circ_std = (-2.0 * rbar.ln()).sqrt();
    let wrapped_rmse = {
        let mut acc = 0f64;
        for d in &deltas {
            let e = (*d as f64 - mean).sin().atan2((*d as f64 - mean).cos());
            acc += e * e;
        }
        (acc / deltas.len().max(1) as f64).sqrt()
    };
    let m = overlap.max(1) as f64;
    let pearson = {
        let cov = cxy / m - (cx / m) * (cy / m);
        let vx = cxx / m - (cx / m).powi(2);
        let vy = cyy / m - (cy / m).powi(2);
        cov / (vx * vy).sqrt()
    };
    let r = |v: f64| (v * 10000.0).round() / 10000.0;
    let mut hist = vec![0usize; 36];
    for d in &deltas {
        let b = (((*d as f64 + std::f64::consts::PI) / (2.0 * std::f64::consts::PI)) * 36.0).floor().clamp(0.0, 35.0) as usize;
        hist[b] += 1;
    }
    let by_bin: Vec<Value> = ["[0,0.2)", "[0.2,0.5)", "[0.5,1]"]
        .iter()
        .zip(bins.iter())
        .map(|(k, (s, s2, c))| {
            let (b, e) = if *c > 0 { (json!(r(s / *c as f64)), json!(r((s2 / *c as f64).sqrt()))) } else { (Value::Null, Value::Null) };
            json!({"range": k, "pixels": c, "bias": b, "rmse": e})
        })
        .collect();
    let res = json!({
        "ours": dir.to_string_lossy(), "gunw": gunw.to_string_lossy(), "pol": p.pol,
        "grid": {"epsg": gg.epsg, "dx": gg.dx, "dy": gg.dy}, "offset_px": {"rows": ro, "cols": co},
        "pixels": {"overlap": overlap, "phase_compared": n, "min_coherence": min_coh},
        "wrapped_phase": {
            "circular_mean_rad": r(mean), "mean_resultant_length": r(rbar), "circular_std_rad": r(circ_std),
            "wrapped_rmse_rad": r(wrapped_rmse), "histogram_36_bins_from_minus_pi": hist,
            "how": "difference = wrap(ours - arg(GUNW wrappedInterferogram)); a constant offset is expected only if the references differ",
        },
        "coherence": {
            "bias": r(cb / m), "rmse": r((cb2 / m).sqrt()), "pearson": r(pearson),
            "by_gunw_coherence": by_bin,
        },
        "wording": "Agreement with NASA's GUNW of the same pair, not accuracy.",
        "seconds": (t.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    });
    std::fs::write(dir.join("compare_gunw.json"), serde_json::to_vec_pretty(&res)?)?;
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(re: f32, im: f32) -> [f32; 2] {
        [re, im]
    }

    #[test]
    fn identical_images_give_zero_phase_and_full_coherence() {
        let w = 8;
        let m: Vec<[f32; 2]> = (0..w * 4).map(|i| c((i as f32 * 0.37).cos() * (1.0 + i as f32), (i as f32 * 0.37).sin())).collect();
        let mut out: [Vec<f32>; 4] = std::array::from_fn(|_| vec![f32::NAN; 2 * 4]);
        look_tile(&m, &m, w, 2, 2, 1, &mut out, 4, 0);
        for i in 0..8 {
            assert!(out[0][i].abs() < 1e-6, "phase {}", out[0][i]);
            assert!((out[1][i] - 1.0).abs() < 1e-5, "coherence {}", out[1][i]);
        }
    }

    #[test]
    fn known_phase_shift_and_conjugate_order() {
        // secondary = reference rotated by -0.7 rad -> ref x conj(sec) has phase +0.7
        let w = 6;
        let m: Vec<[f32; 2]> = (0..w * 3).map(|i| c(1.0 + (i % 5) as f32, 0.5 * (i % 3) as f32)).collect();
        let (cs, sn) = ((-0.7f32).cos(), (-0.7f32).sin());
        let s: Vec<[f32; 2]> = m.iter().map(|[a, b]| [a * cs - b * sn, a * sn + b * cs]).collect();
        let mut out: [Vec<f32>; 4] = std::array::from_fn(|_| vec![f32::NAN; 3 * 2]);
        look_tile(&m, &s, w, 1, 3, 1, &mut out, 2, 0);
        for v in &out[0] {
            assert!((v - 0.7).abs() < 1e-5, "{v}");
        }
    }

    #[test]
    fn invalid_pixels_and_min_valid() {
        let w = 2;
        let mut m = vec![c(1.0, 0.0); 4];
        let s = vec![c(1.0, 0.0); 4];
        m[0] = c(f32::NAN, 0.0);
        m[1] = c(0.0, 0.0);
        let mut out: [Vec<f32>; 4] = std::array::from_fn(|_| vec![0.0; 1]);
        look_tile(&m, &s, w, 2, 2, 3, &mut out, 1, 0);
        assert!(out[1][0].is_nan(), "2 of 4 valid < 3 needed");
        look_tile(&m, &s, w, 2, 2, 2, &mut out, 1, 0);
        assert!((out[1][0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn decorrelated_noise_has_low_coherence() {
        // deterministic pseudo-random phases
        let w = 64;
        let mut x = 12345u64;
        let mut rnd = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % 10_000) as f32 / 10_000.0 * std::f32::consts::TAU
        };
        let m: Vec<[f32; 2]> = (0..w * 64).map(|_| { let a = rnd(); c(a.cos(), a.sin()) }).collect();
        let s: Vec<[f32; 2]> = (0..w * 64).map(|_| { let a = rnd(); c(a.cos(), a.sin()) }).collect();
        let mut out: [Vec<f32>; 4] = std::array::from_fn(|_| vec![0.0; 1]);
        look_tile(&m, &s, w, 64, 64, 1, &mut out, 1, 0);
        // expected |gamma| ~ sqrt(pi/(4N)) ~ 0.014 for N = 4096
        assert!(out[1][0] < 0.05, "{}", out[1][0]);
    }
}
