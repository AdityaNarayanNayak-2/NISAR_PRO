//! NISAR data viewer: any 2-D layer of any NISAR HDF5 product (GCOV, GSLC, RSLC, GUNW, ...),
//! read at its native pixels.
//!
//! * A tile is 256 x 256 raw f32 values. Level L = mean of 2^L x 2^L source pixels (NaN ignored);
//!   level 0 is the file's own pixels, unchanged.
//! * Coarse levels come from an overview (block mean, built once per layer, cached on disk as
//!   raw f32), so a 34k x 34k layer is never held in memory: building streams 512-row bands
//!   (about 70 MB), a tile reads only the chunks it touches. Made for 8 GB laptops.
//! * Export writes a window at any level as GeoTIFF (float32 values, georeferenced when the
//!   layer has a map grid), PNG (with transparency) or JPEG, capped at 64 Mpx.
use super::h5::{self, Dataset2D, Elem, Part, H5};
use super::raster::{geokeys, is_tif, tif_info, tif_read, Grid, TifInfo};
use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const TILE: usize = 256;
/// Largest export, in output pixels (64 Mpx: about 256 MB of f32 + 256 MB RGBA).
pub const MAX_EXPORT_PX: usize = 64 * 1024 * 1024;
/// Overviews are at most this many pixels (about 160 MB of f32).
const OV_MAX_PX: usize = 40_000_000;

/// Colour stops (t in 0..1) shared with the dashboard (`lib/viewer.js`): change both together.
pub fn cmap_stops(name: &str) -> &'static [(f32, [u8; 3])] {
    match name {
        "heat" => &[(0.0, [0, 0, 4]), (0.25, [87, 16, 110]), (0.5, [188, 55, 84]), (0.75, [249, 142, 9]), (1.0, [252, 255, 164])],
        "viridis" => &[(0.0, [68, 1, 84]), (0.25, [59, 82, 139]), (0.5, [33, 145, 140]), (0.75, [94, 201, 98]), (1.0, [253, 231, 37])],
        // Signed change (line of sight: negative = away from the satellite red, positive = toward blue), neutral grey middle.
        "diverging" => &[(0.0, [178, 24, 43]), (0.25, [239, 138, 98]), (0.5, [232, 232, 232]), (0.75, [103, 169, 207]), (1.0, [33, 102, 172])],
        "phase" => &[(0.0, [226, 217, 226]), (0.25, [94, 108, 180]), (0.5, [47, 20, 55]), (0.75, [176, 82, 58]), (1.0, [226, 217, 226])],
        _ => &[(0.0, [0, 0, 0]), (1.0, [255, 255, 255])],
    }
}

fn ramp(stops: &[(f32, [u8; 3])], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.0 {
            let u = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 0.0 };
            return [0, 1, 2].map(|i| (a.1[i] as f32 + (b.1[i] as f32 - a.1[i] as f32) * u).round() as u8);
        }
    }
    stops.last().map(|s| s.1).unwrap_or([255, 255, 255])
}

/// Overview factor for a layer: 0 = none (small layer, tiles read the file directly), else the
/// smallest power of two >= 4 that keeps the overview under `OV_MAX_PX`.
pub fn ov_factor(rows: usize, cols: usize) -> usize {
    if rows * cols <= 2048 * 2048 {
        return 0;
    }
    let mut f = 4;
    while rows.div_ceil(f) * cols.div_ceil(f) > OV_MAX_PX {
        f *= 2;
    }
    f
}

/// Coarsest level: the whole layer fits in one tile.
pub fn max_level(rows: usize, cols: usize) -> u32 {
    let mut l = 0;
    while rows.max(cols).div_ceil(1 << l) > TILE {
        l += 1;
    }
    l
}

/// Mean of k x k blocks of `src` (sw x sh, NaN ignored) into `out` (row stride `ow`).
fn block_mean(src: &[f32], sw: usize, sh: usize, k: usize, out: &mut [f32], ow: usize) {
    let oh = sh.div_ceil(k);
    let ocols = sw.div_ceil(k);
    out.par_chunks_mut(ow).take(oh).enumerate().for_each(|(i, row)| {
        for (j, o) in row.iter_mut().take(ocols).enumerate() {
            if k == 1 {
                *o = src[i * sw + j];
                continue;
            }
            let (mut s, mut n) = (0.0f64, 0u32);
            for r in i * k..((i + 1) * k).min(sh) {
                let base = r * sw;
                for c in j * k..((j + 1) * k).min(sw) {
                    let v = src[base + c];
                    if v.is_finite() {
                        s += v as f64;
                        n += 1;
                    }
                }
            }
            *o = if n > 0 { (s / n as f64) as f32 } else { f32::NAN };
        }
    });
}

/// Where a layer's pixels come from: a 2-D HDF5 dataset or band 1 of a GeoTIFF.
pub enum Src {
    H5 { h: Box<H5>, ds: Dataset2D },
    Tif { path: PathBuf, info: TifInfo },
}

/// One layer opened for viewing.
pub struct Layer {
    pub src: Src,
    pub part: Part,
    pub part_name: String,
    pub dir: PathBuf,
    pub ov: usize,
    pub rows: usize,
    pub cols: usize,
}

impl Layer {
    /// Open `dataset` of `file`; its cache folder is `cache/<hash of file, size, mtime, layer, part>`.
    pub fn open(file: &Path, dataset: &str, part: &str, cache: &Path) -> Result<Layer> {
        let p = Part::parse(part)?;
        let (src, path) = if is_tif(file) {
            let info = tif_info(file)?;
            (Src::Tif { path: file.to_path_buf(), info }, "band1".to_string())
        } else {
            let h = H5::open(file)?;
            let path = h5::resolve_dataset(&h, Some(dataset), "HH", "A")?;
            let ds = h.dataset2d(&path)?;
            (Src::H5 { h: Box::new(h), ds }, path)
        };
        let md = std::fs::metadata(file).with_context(|| format!("cannot read {}", file.display()))?;
        let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        let canon = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        let key = crate::sha256::sha256_hex(format!("{}|{}|{}|{}|{}|view1", canon.display(), md.len(), mtime, path, part).as_bytes());
        let dir = cache.join(&key[..16]);
        let (rows, cols) = match &src {
            Src::H5 { ds, .. } => (ds.rows as usize, ds.cols as usize),
            Src::Tif { info, .. } => (info.grid.rows, info.grid.cols),
        };
        Ok(Layer { src, part: p, part_name: part.to_string(), dir, ov: ov_factor(rows, cols), rows, cols })
    }

    /// Source pixels rows r0..r1, cols c0..c1 as f32 (NaN = no data).
    fn read(&mut self, r0: usize, r1: usize, c0: usize, c1: usize) -> Result<Vec<f32>> {
        match &mut self.src {
            Src::H5 { h, ds } => h.read_window(ds, r0 as u64, r1 as u64, c0 as u64, c1 as u64, self.part),
            Src::Tif { path, info } => tif_read(path, info, r0, r1, c0, c1),
        }
    }
    fn dataset_path(&self) -> String {
        match &self.src {
            Src::H5 { ds, .. } => ds.path.clone(),
            Src::Tif { path, .. } => path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "band1".into()),
        }
    }
    /// (element name, layout, complex, integer)
    fn kind(&self) -> (String, String, bool, bool) {
        match &self.src {
            Src::H5 { ds, .. } => (
                ds.elem.name().to_string(),
                ds.layout_name.clone(),
                ds.elem.is_complex(),
                !matches!(ds.elem, Elem::F32 | Elem::F64 | Elem::C64 | Elem::C128),
            ),
            Src::Tif { info, .. } => {
                let int = info.sample.contains("(8)") || info.sample.contains("(16)");
                (format!("GeoTIFF {}", info.sample), "GeoTIFF".into(), false, int)
            }
        }
    }

    fn ov_path(&self) -> PathBuf {
        self.dir.join("overview.f32")
    }
    fn ov_dims(&self) -> (usize, usize) {
        (self.rows.div_ceil(self.ov), self.cols.div_ceil(self.ov))
    }

    /// Build the overview (once), streaming 512-row bands of the layer.
    fn build_overview(&mut self) -> Result<()> {
        if self.ov == 0 || self.ov_path().exists() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.dir)?;
        let ov = self.ov;
        let (_, ocols) = self.ov_dims();
        let band = ov * (512 / ov).max(1);
        let tmp = self.dir.join("overview.f32.part");
        let mut w = BufWriter::new(File::create(&tmp)?);
        let mut out = vec![f32::NAN; band.div_ceil(ov) * ocols];
        for r0 in (0..self.rows).step_by(band) {
            let r1 = (r0 + band).min(self.rows);
            let src = self.read(r0, r1, 0, self.cols)?;
            out.iter_mut().for_each(|v| *v = f32::NAN);
            block_mean(&src, self.cols, r1 - r0, ov, &mut out, ocols);
            let n = (r1 - r0).div_ceil(ov) * ocols;
            let bytes: Vec<u8> = out[..n].iter().flat_map(|v| v.to_le_bytes()).collect();
            w.write_all(&bytes)?;
        }
        w.flush()?;
        drop(w);
        std::fs::rename(&tmp, self.ov_path())?;
        Ok(())
    }

    /// Overview rows or0..or1, cols oc0..oc1.
    fn read_ov(&self, or0: usize, or1: usize, oc0: usize, oc1: usize) -> Result<Vec<f32>> {
        let (_, ocols) = self.ov_dims();
        let mut f = File::open(self.ov_path()).context("overview missing: run view-prep first")?;
        let w = oc1 - oc0;
        let mut buf = vec![0u8; w * 4];
        let mut out = Vec::with_capacity((or1 - or0) * w);
        for r in or0..or1 {
            f.seek(SeekFrom::Start(((r * ocols + oc0) * 4) as u64))?;
            f.read_exact(&mut buf)?;
            out.extend(buf.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    /// Values of source rows r0..r1, cols c0..c1 averaged by f = 2^level (r0, c0 multiples of f),
    /// written into `out` (row stride `ow`). Uses the overview when f >= its factor.
    fn read_level(&mut self, f: usize, r0: usize, r1: usize, c0: usize, c1: usize, out: &mut [f32], ow: usize) -> Result<()> {
        if self.ov > 0 && f >= self.ov {
            let (orows, ocols) = self.ov_dims();
            let (or0, oc0) = (r0 / self.ov, c0 / self.ov);
            let (or1, oc1) = (r1.div_ceil(self.ov).min(orows), c1.div_ceil(self.ov).min(ocols));
            let src = self.read_ov(or0, or1, oc0, oc1)?;
            block_mean(&src, oc1 - oc0, or1 - or0, f / self.ov, out, ow);
            return Ok(());
        }
        // Straight from the file, in bands of about 512 source rows (memory stays small).
        let band = f * (512 / f).max(1);
        for b0 in (r0..r1).step_by(band) {
            let b1 = (b0 + band).min(r1);
            let src = self.read(b0, b1, c0, c1)?;
            let orow = (b0 - r0) / f;
            block_mean(&src, c1 - c0, b1 - b0, f, &mut out[orow * ow..], ow);
        }
        Ok(())
    }

    /// One TILE x TILE tile of raw values at `level` (NaN outside the layer or invalid).
    pub fn tile(&mut self, level: u32, tx: usize, ty: usize) -> Result<Vec<f32>> {
        let f = 1usize << level;
        let mut out = vec![f32::NAN; TILE * TILE];
        let (r0, c0) = (ty * TILE * f, tx * TILE * f);
        if r0 >= self.rows || c0 >= self.cols {
            return Ok(out);
        }
        let (r1, c1) = ((r0 + TILE * f).min(self.rows), (c0 + TILE * f).min(self.cols));
        self.read_level(f, r0, r1, c0, c1, &mut out, TILE)?;
        Ok(out)
    }

    /// Map grid of the layer (north-up projected or lat/lon), if the product has one.
    pub fn grid(&self) -> Option<Grid> {
        match &self.src {
            Src::H5 { h, ds } => super::raster::h5_grid(h, &ds.path, self.rows, self.cols),
            Src::Tif { info, .. } => Some(info.grid).filter(|g| g.epsg != 0),
        }
    }

    /// Build the overview if needed and describe the layer (cached as meta.json).
    pub fn prep(&mut self, file: &Path) -> Result<Value> {
        let meta_path = self.dir.join("meta.json");
        if let Ok(s) = std::fs::read_to_string(&meta_path) {
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                if self.ov == 0 || self.ov_path().exists() {
                    return Ok(v);
                }
            }
        }
        std::fs::create_dir_all(&self.dir)?;
        let t = std::time::Instant::now();
        self.build_overview()?;
        // Statistics from the overview, or the whole (small) layer.
        let vals: Vec<f32> = if self.ov > 0 {
            let (orows, ocols) = self.ov_dims();
            self.read_ov(0, orows, 0, ocols)?
        } else {
            self.read(0, self.rows, 0, self.cols)?
        };
        let total = vals.len().max(1);
        let mut v: Vec<f32> = vals.into_iter().filter(|x| x.is_finite()).collect();
        let valid_frac = v.len() as f64 / total as f64;
        v.par_sort_unstable_by(|a, b| a.total_cmp(b));
        let pct = |v: &[f32], p: f64| -> Option<f64> { if v.is_empty() { None } else { Some(v[((p / 100.0) * (v.len() - 1) as f64).round() as usize] as f64) } };
        let db: Vec<f32> = v.iter().filter(|x| **x > 0.0).map(|x| 10.0 * x.log10()).collect();
        let dpath = self.dataset_path();
        let (elem_name, layout_name, complex, integer) = self.kind();
        let lower = dpath.to_ascii_lowercase();
        let phase = lower.contains("phase") || self.part == Part::Phase;
        // Signed change maps (InSAR line-of-sight, differences) get a two-sided colour map.
        let diverging = lower.contains("los_mm") || lower.contains("ionosphere_mm") || lower.ends_with("_change");
        let (p2, p98) = (pct(&v, 2.0), pct(&v, 98.0));
        let use_db = !phase && !integer && v.first().map(|x| *x >= 0.0).unwrap_or(false) && match (p2, p98) {
            (Some(a), Some(b)) => b > 0.0 && b / a.max(1e-12) > 20.0,
            _ => false,
        };
        // dB: 2-98 %, but never darker than median - 25 dB (swath edges hold near-zero values).
        let mut db = db;
        db.par_sort_unstable_by(|a, b| a.total_cmp(b));
        let db_lo = match (pct(&db, 2.0), pct(&db, 50.0)) {
            (Some(a), Some(m)) => Some(a.max(m - 25.0)),
            (a, _) => a,
        };
        let (lo, hi) = if use_db {
            (db_lo, pct(&db, 98.0))
        } else if integer {
            (pct(&v, 0.0), pct(&v, 100.0))
        } else if phase && !lower.contains("unwrapped") {
            (Some(-std::f64::consts::PI), Some(std::f64::consts::PI))
        } else if diverging {
            let m = p2.unwrap_or(0.0).abs().max(p98.unwrap_or(0.0).abs());
            (Some(-m), Some(m))
        } else {
            (p2, p98)
        };
        let grid = self.grid();
        let name = dpath.rsplit('/').next().unwrap_or("").to_string();
        let meta = json!({
            "file": file.to_string_lossy(),
            "dataset": dpath, "name": name, "part": self.part_name,
            "rows": self.rows, "cols": self.cols, "elem": elem_name, "layout": layout_name,
            "complex": complex,
            "tile": TILE, "max_level": max_level(self.rows, self.cols), "overview": self.ov,
            "grid": grid.map(|g| json!({"epsg": g.epsg, "x_ul": g.x_ul, "y_ul": g.y_ul, "dx": g.dx, "dy": g.dy})),
            "bounds_latlon": grid.and_then(|g| g.bounds_latlon()),
            "date": match &self.src { Src::H5 { h, .. } => h5::acquisition_date(Some(h), file), Src::Tif { .. } => h5::acquisition_date(None, file) },
            "valid_fraction": valid_frac,
            "stats": {"min": pct(&v, 0.0), "p2": p2, "median": pct(&v, 50.0), "p98": p98, "max": pct(&v, 100.0),
                      "db_p2": pct(&db, 2.0), "db_p98": pct(&db, 98.0), "from": if self.ov > 0 { format!("overview 1/{}", self.ov) } else { "all pixels".into() }},
            "display": {"db": use_db, "lo": lo, "hi": hi, "cmap": if diverging { "diverging" } else if phase && !lower.contains("unwrapped") { "phase" } else { "grey" }},
            "prep_seconds": (t.elapsed().as_secs_f64() * 10.0).round() / 10.0,
        });
        std::fs::write(&meta_path, serde_json::to_vec_pretty(&meta)?)?;
        Ok(meta)
    }

    /// Export source window [r0, r1) x [c0, c1) at `level`.
    #[allow(clippy::too_many_arguments)]
    pub fn export(&mut self, level: u32, window: Option<[usize; 4]>, format: &str, out: &Path, db: bool, lo: Option<f32>, hi: Option<f32>, cmap: &str) -> Result<Value> {
        let f = 1usize << level;
        let [mut r0, mut r1, mut c0, mut c1] = window.unwrap_or([0, self.rows, 0, self.cols]);
        r1 = r1.min(self.rows);
        c1 = c1.min(self.cols);
        r0 = (r0 / f) * f;
        c0 = (c0 / f) * f;
        if r0 >= r1 || c0 >= c1 {
            bail!("empty window");
        }
        let (orows, ocols) = ((r1 - r0).div_ceil(f), (c1 - c0).div_ceil(f));
        if orows * ocols > MAX_EXPORT_PX {
            bail!(
                "{} x {} px is too big for one file (limit {} Mpx). Zoom in to a smaller area or pick a coarser level",
                ocols, orows, MAX_EXPORT_PX / (1024 * 1024)
            );
        }
        let fmt = format.to_ascii_lowercase();
        if (fmt == "jpg" || fmt == "jpeg") && (orows > 65_535 || ocols > 65_535) {
            bail!("JPEG is limited to 65,535 px per side; use PNG or GeoTIFF");
        }
        let mut a = vec![f32::NAN; orows * ocols];
        self.read_level(f, r0, r1, c0, c1, &mut a, ocols)?;
        if db {
            a.par_iter_mut().for_each(|v| *v = if *v > 0.0 { 10.0 * v.log10() } else { f32::NAN });
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        let grid = self.grid().map(|g| Grid { epsg: g.epsg, x_ul: g.x_ul + c0 as f64 * g.dx, y_ul: g.y_ul - r0 as f64 * g.dy, dx: g.dx * f as f64, dy: g.dy * f as f64, rows: orows, cols: ocols });
        match fmt.as_str() {
            "tif" | "tiff" | "geotiff" => write_tif(out, &a, ocols, orows, grid.as_ref())?,
            "png" | "jpg" | "jpeg" => {
                let (lo, hi) = match (lo, hi) {
                    (Some(l), Some(h)) if h > l => (l, h),
                    _ => {
                        let mut v: Vec<f32> = a.iter().copied().filter(|x| x.is_finite()).collect();
                        if v.is_empty() {
                            bail!("no valid pixels in this window");
                        }
                        v.par_sort_unstable_by(|x, y| x.total_cmp(y));
                        (v[v.len() * 2 / 100], v[(v.len() * 98 / 100).min(v.len() - 1)])
                    }
                };
                let stops = cmap_stops(cmap);
                let span = (hi - lo).max(1e-12);
                let png = fmt == "png";
                let ch = if png { 4 } else { 3 };
                let mut px = vec![0u8; orows * ocols * ch];
                px.par_chunks_mut(ch).zip(a.par_iter()).for_each(|(p, v)| {
                    if v.is_finite() {
                        let c = ramp(stops, (v - lo) / span);
                        p[..3].copy_from_slice(&c);
                        if png {
                            p[3] = 255;
                        }
                    }
                });
                drop(a);
                let file = BufWriter::new(File::create(out).with_context(|| format!("cannot write {}", out.display()))?);
                if png {
                    use image::ImageEncoder;
                    image::codecs::png::PngEncoder::new(file).write_image(&px, ocols as u32, orows as u32, image::ColorType::Rgba8)?;
                } else {
                    let mut file = file;
                    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 92).encode(&px, ocols as u32, orows as u32, image::ColorType::Rgb8)?;
                }
                if let Some(g) = grid {
                    // World file so GIS tools can place the picture (CRS: EPSG in the JSON).
                    let ext = if png { "pgw" } else { "jgw" };
                    std::fs::write(out.with_extension(ext), format!("{}\n0\n0\n{}\n{}\n{}\n", g.dx, -g.dy, g.x_ul + g.dx / 2.0, g.y_ul - g.dy / 2.0))?;
                }
            }
            o => bail!("unknown format {o} (png, jpg, tif)"),
        }
        Ok(json!({"out": out.to_string_lossy(), "level": level, "factor": f, "window": [r0, r1, c0, c1], "width": ocols, "height": orows,
                  "format": fmt, "db": db, "epsg": grid.map(|g| g.epsg), "georeferenced": grid.is_some()}))
    }
}

/// Float32 TIFF; GeoTIFF tags when a grid is known (NaN = nodata).
fn write_tif(path: &Path, a: &[f32], w: usize, h: usize, g: Option<&Grid>) -> Result<()> {
    use tiff::encoder::{colortype, TiffEncoder};
    use tiff::tags::Tag;
    let f = BufWriter::new(File::create(path).with_context(|| format!("cannot write {}", path.display()))?);
    let mut enc = TiffEncoder::new(f)?;
    let mut img = enc.new_image::<colortype::Gray32Float>(w as u32, h as u32)?;
    if let Some(g) = g {
        img.encoder().write_tag(Tag::ModelPixelScaleTag, &[g.dx, g.dy, 0.0][..])?;
        img.encoder().write_tag(Tag::ModelTiepointTag, &[0.0, 0.0, 0.0, g.x_ul, g.y_ul, 0.0][..])?;
        img.encoder().write_tag(Tag::GeoKeyDirectoryTag, &geokeys(g.epsg)[..])?;
    }
    img.encoder().write_tag(Tag::GdalNodata, "nan")?;
    img.write_data(a)?;
    Ok(())
}

/// The 2-D layers of a file (skipping tiny metadata grids), the product and a default layer.
pub fn layers(file: &Path) -> Result<Value> {
    if is_tif(file) {
        let info = tif_info(file)?;
        let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        return Ok(json!({
            "file": file.to_string_lossy(),
            "name": file.file_name().map(|n| n.to_string_lossy().into_owned()),
            "size_bytes": std::fs::metadata(file).map(|m| m.len()).unwrap_or(0),
            "instrument": Value::Null, "product": "GeoTIFF", "frequencies": [],
            "date": h5::acquisition_date(None, file),
            "layers": [{"path": "band1", "name": stem, "rows": info.grid.rows, "cols": info.grid.cols, "dtype": info.sample, "layout": "GeoTIFF"}],
            "default": "band1",
        }));
    }
    let h = H5::open(file)?;
    let info = h5::product_info(&h);
    let tree = h.tree();
    let list: Vec<Value> = tree
        .iter()
        .filter(|n| n.shape.len() == 2 && n.shape[0] >= 64 && n.shape[1] >= 64 && !n.path.contains("/metadata/"))
        .map(|n| json!({"path": n.path, "name": n.path.rsplit('/').next().unwrap_or(""), "rows": n.shape[0], "cols": n.shape[1], "dtype": n.dtype, "layout": n.layout}))
        .collect();
    let def = h5::resolve_dataset(&h, None, "HH", "A")
        .ok()
        .or_else(|| h5::resolve_dataset(&h, None, "HV", "A").ok())
        .or_else(|| h5::resolve_dataset(&h, None, "VV", "A").ok())
        .or_else(|| list.first().and_then(|l| l["path"].as_str().map(String::from)));
    Ok(json!({
        "file": file.to_string_lossy(),
        "name": file.file_name().map(|n| n.to_string_lossy().into_owned()),
        "size_bytes": std::fs::metadata(file).map(|m| m.len()).unwrap_or(0),
        "instrument": info.as_ref().map(|i| i.instrument.clone()),
        "product": info.as_ref().map(|i| i.product.clone()),
        "frequencies": info.as_ref().map(|i| i.frequencies.clone()),
        "date": h5::acquisition_date(Some(&h), file),
        "layers": list,
        "default": def,
    }))
}

/// "r0,r1,c0,c1"
pub fn parse_window(s: &str) -> Result<[usize; 4]> {
    let v: Vec<usize> = s.split(',').map(|x| x.trim().parse::<usize>()).collect::<std::result::Result<_, _>>().context("--window r0,r1,c0,c1")?;
    if v.len() != 4 {
        bail!("--window needs 4 numbers: r0,r1,c0,c1");
    }
    Ok([v[0], v[1], v[2], v[3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_mean_ignores_nan_and_edges() {
        // 3 x 3, k = 2 -> 2 x 2: [mean(1,2,4,5), mean(3,6), mean(7,8), 9]
        let src = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        let mut out = vec![f32::NAN; 4];
        block_mean(&src, 3, 3, 2, &mut out, 2);
        assert_eq!(out, vec![3.0, 4.5, 7.5, 9.0]);
        let src = [f32::NAN, 2.0, f32::NAN, f32::NAN];
        let mut out = vec![0.0; 1];
        block_mean(&src, 2, 2, 2, &mut out, 1);
        assert_eq!(out, vec![2.0]);
    }

    #[test]
    fn levels_and_overview() {
        assert_eq!(max_level(256, 100), 0);
        assert_eq!(max_level(33_696, 34_344), 8);
        assert_eq!(ov_factor(2000, 2000), 0);
        assert_eq!(ov_factor(33_696, 34_344), 8);
        assert!(33_696usize.div_ceil(8) * 34_344usize.div_ceil(8) <= OV_MAX_PX);
    }

    #[test]
    fn ramp_ends() {
        assert_eq!(ramp(cmap_stops("grey"), 0.0), [0, 0, 0]);
        assert_eq!(ramp(cmap_stops("grey"), 1.0), [255, 255, 255]);
        assert_eq!(ramp(cmap_stops("grey"), 2.0), [255, 255, 255]);
    }
}
