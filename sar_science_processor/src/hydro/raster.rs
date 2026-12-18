//! Rasters on a common grid: read one or many inputs (NISAR HDF5 layers or GeoTIFFs) onto
//! one multilooked pixel lattice, and write GeoTIFF / PNG outputs.
use super::h5::{acquisition_date, dataset_grid, resolve_dataset, Dataset2D, Part, H5};
use crate::nisar_parser::{latlon_to_utm, utm_to_latlon};
use anyhow::{bail, Context, Result};
use ndarray::{Array2, Axis};
use rayon::prelude::*;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::tags::Tag;

/// A north-up grid. `x_ul`, `y_ul` are the outer upper-left corner; `dx`, `dy` > 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub epsg: u32,
    pub x_ul: f64,
    pub y_ul: f64,
    pub dx: f64,
    pub dy: f64,
    pub rows: usize,
    pub cols: usize,
}

pub const M2_PER_ACRE: f64 = 4046.856;

impl Grid {
    pub fn utm_zone(&self) -> Option<(i32, bool)> {
        match self.epsg {
            32601..=32660 => Some(((self.epsg - 32600) as i32, true)),
            32701..=32760 => Some(((self.epsg - 32700) as i32, false)),
            _ => None,
        }
    }
    pub fn geographic(&self) -> bool {
        self.epsg == 4326
    }
    /// Area of one pixel in row `r`, m². Exact for projected (UTM grid metres, equal-area
    /// grids); for EPSG:4326 it uses the spherical cos(latitude) rule.
    pub fn pixel_area_m2(&self, r: usize) -> f64 {
        if self.geographic() {
            let lat = self.y_ul - (r as f64 + 0.5) * self.dy;
            let m = 111_320.0;
            (self.dx * m * lat.to_radians().cos()) * (self.dy * m)
        } else {
            self.dx * self.dy
        }
    }
    /// Projected x, y of a lat/lon.
    pub fn to_xy(&self, lat: f64, lon: f64) -> Result<(f64, f64)> {
        if self.geographic() {
            return Ok((lon, lat));
        }
        let (zone, north) = self.utm_zone().with_context(|| format!("EPSG:{} is not UTM or EPSG:4326; give a full-scene area", self.epsg))?;
        let (x, mut y) = latlon_to_utm(lat, lon, zone);
        if !north && y < 0.0 {
            y += 10_000_000.0;
        }
        Ok((x, y))
    }
    /// lat, lon of a (fractional) pixel position; (r + 0.5, c + 0.5) is a pixel centre.
    pub fn latlon(&self, r: f64, c: f64) -> Option<(f64, f64)> {
        let x = self.x_ul + c * self.dx;
        let y = self.y_ul - r * self.dy;
        if self.geographic() {
            return Some((y, x));
        }
        let (zone, north) = self.utm_zone()?;
        Some(utm_to_latlon(x, y, zone, north))
    }
    pub fn bounds_latlon(&self) -> Option<[f64; 4]> {
        let mut s = f64::MAX;
        let mut w = f64::MAX;
        let mut n = f64::MIN;
        let mut e = f64::MIN;
        for (r, c) in [(0.0, 0.0), (0.0, self.cols as f64), (self.rows as f64, 0.0), (self.rows as f64, self.cols as f64)] {
            let (la, lo) = self.latlon(r, c)?;
            s = s.min(la);
            n = n.max(la);
            w = w.min(lo);
            e = e.max(lo);
        }
        Some([s, w, n, e])
    }
}

/// How stored values become the numbers we work on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scale {
    /// Linear power (NISAR GCOV, Sentinel-1 RTC). Valid: finite and >= 1e-4 (like the engine).
    Power,
    /// Amplitude (DN): squared to power.
    Amplitude,
    /// Already dB: converted to linear power.
    Db,
    /// Any other quantity (phase, coherence, soil moisture, masks): valid = finite.
    Raw,
}

impl Scale {
    pub fn parse(s: &str) -> Result<Scale> {
        Ok(match s.to_ascii_lowercase().as_str() {
            "power" | "linear" => Scale::Power,
            "amplitude" | "amp" | "dn" => Scale::Amplitude,
            "db" => Scale::Db,
            "raw" | "value" => Scale::Raw,
            o => bail!("unknown --scale {o} (power, amplitude, db, raw)"),
        })
    }
    #[inline]
    pub fn apply(self, v: f32) -> f32 {
        if !v.is_finite() {
            return f32::NAN;
        }
        match self {
            Scale::Power => {
                if v >= 1e-4 {
                    v
                } else {
                    f32::NAN
                }
            }
            Scale::Amplitude => {
                if v > 0.0 {
                    v * v
                } else {
                    f32::NAN
                }
            }
            Scale::Db => 10f32.powf(v / 10.0),
            Scale::Raw => v,
        }
    }
}

/// How a look × look block becomes one output pixel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Resample {
    /// Mean of valid pixels, needs at least half valid (the engine rule).
    Mean,
    /// Centre pixel of the block (for phase, ids).
    Nearest,
    /// Most common integer value (for class / mask layers).
    Mode,
}

impl Resample {
    pub fn parse(s: &str) -> Result<Resample> {
        Ok(match s.to_ascii_lowercase().as_str() {
            "mean" | "average" => Resample::Mean,
            "nearest" | "centre" | "center" => Resample::Nearest,
            "mode" | "majority" => Resample::Mode,
            o => bail!("unknown --resample {o} (mean, nearest, mode)"),
        })
    }
}

/// Native grid of an input: same as [`Grid`] at full resolution.
#[derive(Debug, Clone)]
pub struct TifInfo {
    pub grid: Grid,
    pub nodata: Option<f64>,
    pub sample: String,
    /// Values per pixel inside one chunk (samples per pixel; 1 for band-separate files).
    pub bands: usize,
}

enum Src {
    H5 { h: Box<H5>, ds: Dataset2D, part: Part },
    Tif { info: TifInfo },
}

/// One input layer (one date of one polarisation).
pub struct Input {
    pub path: PathBuf,
    pub date: String,
    /// What was read, e.g. `LSAR GCOV frequencyA HHHH` or the tif name.
    pub label: String,
    pub native: Grid,
    src: Src,
}

pub fn is_tif(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff"))
}

fn open_tif(path: &Path) -> Result<Decoder<BufReader<File>>> {
    let f = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    Ok(Decoder::new(BufReader::new(f))?.with_limits(Limits::unlimited()))
}

/// Grid, nodata and sample type of a GeoTIFF (UTM, any projected EPSG, or EPSG:4326).
pub fn tif_info(path: &Path) -> Result<TifInfo> {
    let mut d = open_tif(path)?;
    let (w, h) = d.dimensions()?;
    let scale = d.get_tag_f64_vec(Tag::ModelPixelScaleTag).context("GeoTIFF has no ModelPixelScale tag (not georeferenced?)")?;
    let tie = d.get_tag_f64_vec(Tag::ModelTiepointTag).context("GeoTIFF has no ModelTiepoint tag")?;
    let keys = d.get_tag_u16_vec(Tag::GeoKeyDirectoryTag).unwrap_or_default();
    let key = |id: u16| keys.chunks(4).skip(1).find(|k| k.len() == 4 && k[0] == id && k[1] == 0).map(|k| k[3] as u32);
    let epsg = key(3072).or_else(|| key(2048)).unwrap_or(0);
    let nodata = d.get_tag_ascii_string(Tag::GdalNodata).ok().and_then(|s| s.trim_matches(char::from(0)).trim().parse::<f64>().ok());
    let raster_point = key(1025) == Some(2);
    if scale.len() < 2 || tie.len() < 6 {
        bail!("GeoTIFF georeferencing tags are incomplete");
    }
    let (dx, dy) = (scale[0], scale[1]);
    let (mut x_ul, mut y_ul) = (tie[3] - tie[0] * dx, tie[4] + tie[1] * dy);
    if raster_point {
        x_ul -= dx / 2.0;
        y_ul += dy / 2.0;
    }
    let bands = d.get_tag_u32(Tag::SamplesPerPixel).unwrap_or(1) as usize;
    // PlanarConfiguration 2: every band in its own chunks (band 1 first), one value per pixel in a
    // chunk. 1 (default): bands interleaved pixel by pixel. Store the values per pixel in a chunk.
    let bands = if d.get_tag_u32(Tag::PlanarConfiguration).unwrap_or(1) == 2 { 1 } else { bands };
    let sample = format!("{:?}", d.colortype()?);
    Ok(TifInfo { grid: Grid { epsg, x_ul, y_ul, dx, dy, rows: h as usize, cols: w as usize }, nodata, sample, bands })
}

fn decoded_to_f32(r: DecodingResult) -> Vec<f32> {
    match r {
        DecodingResult::U8(v) => v.into_iter().map(|x| x as f32).collect(),
        DecodingResult::U16(v) => v.into_iter().map(|x| x as f32).collect(),
        DecodingResult::U32(v) => v.into_iter().map(|x| x as f32).collect(),
        DecodingResult::U64(v) => v.into_iter().map(|x| x as f32).collect(),
        DecodingResult::I8(v) => v.into_iter().map(|x| x as f32).collect(),
        DecodingResult::I16(v) => v.into_iter().map(|x| x as f32).collect(),
        DecodingResult::I32(v) => v.into_iter().map(|x| x as f32).collect(),
        DecodingResult::I64(v) => v.into_iter().map(|x| x as f32).collect(),
        DecodingResult::F32(v) => v,
        DecodingResult::F64(v) => v.into_iter().map(|x| x as f32).collect(),
    }
}

/// Read rows r0..r1, cols c0..c1 of band 1 of a GeoTIFF as f32 (nodata -> NaN), chunk by chunk.
pub fn tif_read(path: &Path, info: &TifInfo, r0: usize, r1: usize, c0: usize, c1: usize) -> Result<Vec<f32>> {
    let d = open_tif(path)?;
    let (cw, ch) = d.chunk_dimensions();
    let (cw, ch) = (cw as usize, ch as usize);
    let tiled = matches!(d.get_chunk_type(), tiff::decoder::ChunkType::Tile);
    let across = if tiled { info.grid.cols.div_ceil(cw) } else { 1 };
    let cw = if tiled { cw } else { info.grid.cols };
    let wc = c1 - c0;
    let mut out = vec![f32::NAN; (r1 - r0) * wc];
    let nod = info.nodata.map(|v| v as f32);
    let bands = info.bands.max(1);
    for ty in r0 / ch..r1.div_ceil(ch) {
        let txs: Vec<usize> = (c0 / cw..c1.div_ceil(cw).min(across)).collect();
        let tiles: Vec<Result<(usize, u32, u32, Vec<f32>)>> = txs
            .par_iter()
            .map_init(
                || open_tif(path),
                |dec, &tx| {
                    let d = dec.as_mut().map_err(|e| anyhow::anyhow!("{e:#}"))?;
                    let idx = (ty * across + tx) as u32;
                    let (tw, th) = d.chunk_data_dimensions(idx);
                    let v = decoded_to_f32(d.read_chunk(idx)?);
                    Ok((tx, tw, th, v))
                },
            )
            .collect();
        for t in tiles {
            let (tx, tw, th, data) = t?;
            let (gr0, gc0) = (ty * ch, tx * cw);
            let stride = tw as usize * bands;
            for lr in 0..th as usize {
                let gr = gr0 + lr;
                if gr < r0 || gr >= r1 {
                    continue;
                }
                for lc in 0..tw as usize {
                    let gc = gc0 + lc;
                    if gc < c0 || gc >= c1 {
                        continue;
                    }
                    let Some(&v) = data.get(lr * stride + lc * bands) else { continue };
                    out[(gr - r0) * wc + gc - c0] = if nod.is_some_and(|n| n == v) { f32::NAN } else { v };
                }
            }
        }
    }
    Ok(out)
}

/// What to read from a NISAR HDF5 file.
#[derive(Debug, Clone)]
pub struct Pick {
    pub dataset: Option<String>,
    pub pol: String,
    pub freq: String,
    pub part: Part,
}

impl Input {
    pub fn open(path: &Path, pick: &Pick) -> Result<Input> {
        if is_tif(path) {
            let info = tif_info(path)?;
            let date = acquisition_date(None, path);
            let label = path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
            return Ok(Input { path: path.into(), date, label, native: info.grid, src: Src::Tif { info } });
        }
        let h = H5::open(path)?;
        let dpath = resolve_dataset(&h, pick.dataset.as_deref(), &pick.pol, &pick.freq)?;
        let ds = h.dataset2d(&dpath)?;
        let g = dataset_grid(&h, &dpath, ds.rows, ds.cols)
            .with_context(|| format!("{dpath}: no xCoordinates/yCoordinates found for this layer"))?;
        if g.dy > 0.0 {
            bail!("{dpath}: south-up grids (positive y spacing) are not supported");
        }
        let native = Grid {
            epsg: g.epsg.unwrap_or(0),
            x_ul: g.x0 - g.dx / 2.0,
            y_ul: g.y0 - g.dy / 2.0,
            dx: g.dx.abs(),
            dy: g.dy.abs(),
            rows: ds.rows as usize,
            cols: ds.cols as usize,
        };
        let date = acquisition_date(Some(&h), path);
        let label = dpath.trim_start_matches("/science/").replace("/grids/", " ").replace('/', " ");
        Ok(Input { path: path.into(), date, label, native, src: Src::H5 { h: Box::new(h), ds, part: pick.part } })
    }

    pub fn elem_name(&self) -> String {
        match &self.src {
            Src::H5 { ds, .. } => format!("{} ({})", ds.elem.name(), ds.layout_name),
            Src::Tif { info } => info.sample.clone(),
        }
    }

    /// Native rows r0..r1, cols c0..c1.
    pub fn read_native(&mut self, r0: usize, r1: usize, c0: usize, c1: usize) -> Result<Vec<f32>> {
        match &mut self.src {
            Src::H5 { h, ds, part } => h.read_window(ds, r0 as u64, r1 as u64, c0 as u64, c1 as u64, *part),
            Src::Tif { info } => tif_read(&self.path, info, r0, r1, c0, c1),
        }
    }

    /// Read `out_rows × out_cols` output pixels of `look × look` native pixels, starting at native
    /// (r0, c0). Strips of `look * 128` rows keep memory low (about 140 MB for a NISAR strip).
    pub fn read_multilooked(&mut self, r0: usize, c0: usize, out_rows: usize, out_cols: usize, look: usize, scale: Scale, rs: Resample) -> Result<Array2<f32>> {
        let mut out = Array2::<f32>::from_elem((out_rows, out_cols), f32::NAN);
        let strip_out = 128usize;
        let mut o = 0;
        while o < out_rows {
            let n = strip_out.min(out_rows - o);
            let (ra, rb) = (r0 + o * look, r0 + (o + n) * look);
            let (ca, cb) = (c0, c0 + out_cols * look);
            let mut raw = self.read_native(ra, rb, ca, cb)?;
            raw.par_iter_mut().for_each(|v| *v = scale.apply(*v));
            let wc = cb - ca;
            let min_valid = (look * look).div_ceil(2);
            out.slice_mut(ndarray::s![o..o + n, ..]).axis_iter_mut(Axis(0)).into_par_iter().enumerate().for_each(|(i, mut row)| {
                for j in 0..out_cols {
                    let at = |a: usize, b: usize| raw[(i * look + a) * wc + j * look + b];
                    row[j] = match rs {
                        Resample::Nearest => at(look / 2, look / 2),
                        Resample::Mean => {
                            let (mut s, mut k) = (0f64, 0usize);
                            for a in 0..look {
                                for b in 0..look {
                                    let v = at(a, b);
                                    if v.is_finite() {
                                        s += v as f64;
                                        k += 1;
                                    }
                                }
                            }
                            if k >= min_valid && k > 0 {
                                (s / k as f64) as f32
                            } else {
                                f32::NAN
                            }
                        }
                        Resample::Mode => {
                            let mut counts: Vec<(f32, usize)> = Vec::new();
                            for a in 0..look {
                                for b in 0..look {
                                    let v = at(a, b);
                                    if v.is_finite() {
                                        match counts.iter_mut().find(|c| c.0 == v) {
                                            Some(c) => c.1 += 1,
                                            None => counts.push((v, 1)),
                                        }
                                    }
                                }
                            }
                            counts.iter().max_by_key(|c| c.1).map(|c| c.0).unwrap_or(f32::NAN)
                        }
                    };
                }
            });
            o += n;
        }
        Ok(out)
    }
}

/// Where to read.
#[derive(Debug, Clone, Copy)]
pub enum Area {
    Full,
    /// Square of `km` side around a centre.
    Center { lat: f64, lon: f64, km: f64 },
    /// south, west, north, east (degrees)
    BBox { s: f64, w: f64, n: f64, e: f64 },
}

impl Area {
    pub fn parse(center: Option<&str>, km: f64, bbox: Option<&str>) -> Result<Area> {
        let nums = |s: &str| -> Result<Vec<f64>> { s.split(',').map(|x| x.trim().parse::<f64>().with_context(|| format!("bad number {x}"))).collect() };
        if let Some(b) = bbox {
            let v = nums(b)?;
            if v.len() != 4 {
                bail!("--bbox needs S,W,N,E");
            }
            return Ok(Area::BBox { s: v[0].min(v[2]), w: v[1].min(v[3]), n: v[0].max(v[2]), e: v[1].max(v[3]) });
        }
        if let Some(c) = center {
            let v = nums(c)?;
            if v.len() != 2 {
                bail!("--center needs LAT,LON");
            }
            return Ok(Area::Center { lat: v[0], lon: v[1], km });
        }
        Ok(Area::Full)
    }
    pub fn is_full(&self) -> bool {
        matches!(self, Area::Full)
    }
}

/// Where each input starts on the common output grid.
pub struct Plan {
    pub grid: Grid,
    pub look: usize,
    pub starts: Vec<(usize, usize)>,
}

/// Common window of all inputs (same EPSG and pixel size), snapped to the `look` lattice of
/// the first input (the flood engine's 8 × 8 lattice for NISAR full scenes).
pub fn plan(inputs: &[Input], look: usize, area: Area) -> Result<Plan> {
    let look = look.max(1);
    let g0 = inputs.first().context("no inputs")?.native;
    for i in inputs.iter().skip(1) {
        let g = i.native;
        if g.epsg != g0.epsg {
            bail!("{} is EPSG:{} but {} is EPSG:{}; all inputs must share one grid", i.path.display(), g.epsg, inputs[0].path.display(), g0.epsg);
        }
        if (g.dx - g0.dx).abs() > 1e-6 * g0.dx || (g.dy - g0.dy).abs() > 1e-6 * g0.dy {
            bail!("pixel size differs ({}x{} vs {}x{}); read the same frequency (--freq) or resample first", g.dx, g.dy, g0.dx, g0.dy);
        }
    }
    let mut x0 = inputs.iter().map(|i| i.native.x_ul).fold(f64::MIN, f64::max);
    let mut x1 = inputs.iter().map(|i| i.native.x_ul + i.native.cols as f64 * i.native.dx).fold(f64::MAX, f64::min);
    let mut y1 = inputs.iter().map(|i| i.native.y_ul).fold(f64::MAX, f64::min);
    let mut y0 = inputs.iter().map(|i| i.native.y_ul - i.native.rows as f64 * i.native.dy).fold(f64::MIN, f64::max);
    let corners: Option<Vec<(f64, f64)>> = match area {
        Area::Full => None,
        Area::Center { lat, lon, km } => {
            let dlat = km / 2.0 / 111.32;
            let dlon = km / 2.0 / (111.32 * lat.to_radians().cos().max(0.01));
            Some(vec![(lat - dlat, lon - dlon), (lat - dlat, lon + dlon), (lat + dlat, lon - dlon), (lat + dlat, lon + dlon)])
        }
        Area::BBox { s, w, n, e } => Some(vec![(s, w), (s, e), (n, w), (n, e)]),
    };
    if let Some(cs) = corners {
        if let Area::Center { lat, lon, km } = area {
            // Exact square in projected metres around the centre.
            let (cx, cy) = g0.to_xy(lat, lon)?;
            let h = if g0.geographic() { km / 2.0 / 111.32 } else { km * 500.0 };
            let hx = if g0.geographic() { h / lat.to_radians().cos().max(0.01) } else { h };
            x0 = x0.max(cx - hx);
            x1 = x1.min(cx + hx);
            y0 = y0.max(cy - h);
            y1 = y1.min(cy + h);
        } else {
            let pts: Vec<(f64, f64)> = cs.iter().map(|(la, lo)| g0.to_xy(*la, *lo)).collect::<Result<_>>()?;
            x0 = x0.max(pts.iter().map(|p| p.0).fold(f64::MAX, f64::min));
            x1 = x1.min(pts.iter().map(|p| p.0).fold(f64::MIN, f64::max));
            y0 = y0.max(pts.iter().map(|p| p.1).fold(f64::MAX, f64::min));
            y1 = y1.min(pts.iter().map(|p| p.1).fold(f64::MIN, f64::max));
        }
    }
    if x1 <= x0 || y1 <= y0 {
        bail!("the inputs (and area) do not overlap");
    }
    let snap_up = |v: f64| -> usize {
        let p = (v - 1e-6).ceil().max(0.0) as usize;
        p.div_ceil(look) * look
    };
    let c_start = snap_up((x0 - g0.x_ul) / g0.dx);
    let r_start = snap_up((g0.y_ul - y1) / g0.dy);
    let c_end = ((x1 - g0.x_ul) / g0.dx + 1e-6).floor() as usize;
    let r_end = ((g0.y_ul - y0) / g0.dy + 1e-6).floor() as usize;
    if c_end <= c_start || r_end <= r_start {
        bail!("area too small for {look} x {look} looks");
    }
    let mut out_cols = (c_end - c_start) / look;
    let mut out_rows = (r_end - r_start) / look;
    let xs = g0.x_ul + c_start as f64 * g0.dx;
    let ys = g0.y_ul - r_start as f64 * g0.dy;
    let mut starts = Vec::new();
    for i in inputs {
        let g = i.native;
        let fc = (xs - g.x_ul) / g.dx;
        let fr = (g.y_ul - ys) / g.dy;
        if (fc - fc.round()).abs() > 0.05 || (fr - fr.round()).abs() > 0.05 {
            bail!("{} is not on the same pixel lattice as {} (offset {:.2}, {:.2} px)", i.path.display(), inputs[0].path.display(), fc, fr);
        }
        let (c, r) = (fc.round().max(0.0) as usize, fr.round().max(0.0) as usize);
        out_cols = out_cols.min(g.cols.saturating_sub(c) / look);
        out_rows = out_rows.min(g.rows.saturating_sub(r) / look);
        starts.push((r, c));
    }
    if out_rows == 0 || out_cols == 0 {
        bail!("empty common window");
    }
    let grid = Grid { epsg: g0.epsg, x_ul: xs, y_ul: ys, dx: g0.dx * look as f64, dy: g0.dy * look as f64, rows: out_rows, cols: out_cols };
    Ok(Plan { grid, look, starts })
}

/// Read every input on the plan.
pub fn read_all(inputs: &mut [Input], plan: &Plan, scale: Scale, rs: Resample) -> Result<Vec<Array2<f32>>> {
    let mut out = Vec::with_capacity(inputs.len());
    for (i, inp) in inputs.iter_mut().enumerate() {
        let t = std::time::Instant::now();
        let (r, c) = plan.starts[i];
        let a = inp.read_multilooked(r, c, plan.grid.rows, plan.grid.cols, plan.look, scale, rs)?;
        eprintln!("  read {} [{}] {}x{} in {:.1} s", inp.date, inp.label, a.nrows(), a.ncols(), t.elapsed().as_secs_f64());
        out.push(a);
    }
    Ok(out)
}

/// North-up map grid of a 2-D HDF5 layer (outer corner, positive spacing), if it has one.
pub fn h5_grid(h: &H5, path: &str, rows: usize, cols: usize) -> Option<Grid> {
    let g = dataset_grid(h, path, rows as u64, cols as u64)?;
    let epsg = g.epsg?;
    if g.dy >= 0.0 || g.dx <= 0.0 {
        return None;
    }
    Some(Grid { epsg, x_ul: g.x0 - g.dx / 2.0, y_ul: g.y0 - g.dy / 2.0, dx: g.dx, dy: -g.dy, rows, cols })
}

// ───────────────────────────── writers ─────────────────────────────

pub fn geokeys(epsg: u32) -> Vec<u16> {
    if epsg == 4326 || epsg == 0 {
        vec![1, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, if epsg == 0 { 32767 } else { 4326 }]
    } else {
        vec![1, 1, 0, 3, 1024, 0, 1, 1, 1025, 0, 1, 1, 3072, 0, 1, epsg.min(65535) as u16]
    }
}

/// Write a single-band float32 GeoTIFF (NaN = nodata).
pub fn write_tif_f32(path: &Path, a: &Array2<f32>, g: &Grid) -> Result<()> {
    use tiff::encoder::{colortype, TiffEncoder};
    let f = BufWriter::new(File::create(path).with_context(|| format!("cannot write {}", path.display()))?);
    let mut enc = TiffEncoder::new(f)?;
    let mut img = enc.new_image::<colortype::Gray32Float>(a.ncols() as u32, a.nrows() as u32)?;
    img.encoder().write_tag(Tag::ModelPixelScaleTag, &[g.dx, g.dy, 0.0][..])?;
    img.encoder().write_tag(Tag::ModelTiepointTag, &[0.0, 0.0, 0.0, g.x_ul, g.y_ul, 0.0][..])?;
    img.encoder().write_tag(Tag::GeoKeyDirectoryTag, &geokeys(g.epsg)[..])?;
    img.encoder().write_tag(Tag::GdalNodata, "nan")?;
    let data: Vec<f32> = a.iter().copied().collect();
    img.write_data(&data)?;
    Ok(())
}

/// Write a single-band uint8 GeoTIFF.
pub fn write_tif_u8(path: &Path, a: &Array2<u8>, g: &Grid, nodata: Option<u8>) -> Result<()> {
    use tiff::encoder::{colortype, TiffEncoder};
    let f = BufWriter::new(File::create(path).with_context(|| format!("cannot write {}", path.display()))?);
    let mut enc = TiffEncoder::new(f)?;
    let mut img = enc.new_image::<colortype::Gray8>(a.ncols() as u32, a.nrows() as u32)?;
    img.encoder().write_tag(Tag::ModelPixelScaleTag, &[g.dx, g.dy, 0.0][..])?;
    img.encoder().write_tag(Tag::ModelTiepointTag, &[0.0, 0.0, 0.0, g.x_ul, g.y_ul, 0.0][..])?;
    img.encoder().write_tag(Tag::GeoKeyDirectoryTag, &geokeys(g.epsg)[..])?;
    if let Some(n) = nodata {
        img.encoder().write_tag(Tag::GdalNodata, n.to_string().as_str())?;
    }
    let data: Vec<u8> = a.iter().copied().collect();
    img.write_data(&data)?;
    Ok(())
}

/// Read a whole single-band GeoTIFF as f32 (nodata -> NaN).
pub fn read_tif_all(path: &Path) -> Result<(Array2<f32>, TifInfo)> {
    let info = tif_info(path)?;
    let v = tif_read(path, &info, 0, info.grid.rows, 0, info.grid.cols)?;
    Ok((Array2::from_shape_vec((info.grid.rows, info.grid.cols), v)?, info))
}

/// dB grey PNG (2–98 % stretch of valid pixels), NaN transparent.
pub fn png_db(path: &Path, db: &Array2<f32>) -> Result<(f32, f32)> {
    let mut v: Vec<f32> = db.iter().copied().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        bail!("no valid pixels to draw");
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let lo = v[v.len() * 2 / 100];
    let hi = v[(v.len() * 98 / 100).min(v.len() - 1)];
    png_ramp(path, db, lo, hi, &[(0.0, [0, 0, 0]), (1.0, [255, 255, 255])])?;
    Ok((lo, hi))
}

/// Continuous PNG through colour stops (t in 0..1), NaN transparent.
pub fn png_ramp(path: &Path, a: &Array2<f32>, lo: f32, hi: f32, stops: &[(f32, [u8; 3])]) -> Result<()> {
    let (h, w) = a.dim();
    let mut img = image::RgbaImage::new(w as u32, h as u32);
    let span = (hi - lo).max(1e-9);
    for ((r, c), &v) in a.indexed_iter() {
        if !v.is_finite() {
            continue;
        }
        let t = ((v - lo) / span).clamp(0.0, 1.0);
        let mut col = stops.last().unwrap().1;
        for k in 1..stops.len() {
            if t <= stops[k].0 {
                let (t0, c0) = stops[k - 1];
                let (t1, c1) = stops[k];
                let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
                col = [0, 1, 2].map(|i| (c0[i] as f32 + f * (c1[i] as f32 - c0[i] as f32)).round() as u8);
                break;
            }
        }
        img.put_pixel(c as u32, r as u32, image::Rgba([col[0], col[1], col[2], 255]));
    }
    img.save(path).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

/// Value PNG for software, not for eyes: centimetres as R·256 + G (0–655.35 m), alpha 255 where
/// the value is finite, 0 elsewhere. The dashboard reads it back for colouring and the cursor readout.
pub fn png_value_cm(path: &Path, a: &Array2<f32>) -> Result<()> {
    let (h, w) = a.dim();
    let mut img = image::RgbaImage::new(w as u32, h as u32);
    for ((r, c), &v) in a.indexed_iter() {
        if v.is_finite() {
            let cm = (v.max(0.0) * 100.0).round().min(65535.0) as u32;
            img.put_pixel(c as u32, r as u32, image::Rgba([(cm >> 8) as u8, (cm & 255) as u8, 0, 255]));
        }
    }
    img.save(path).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

/// Class PNG: value -> RGBA; values not listed are transparent.
pub fn png_classes(path: &Path, a: &Array2<u8>, palette: &[(u8, [u8; 4])]) -> Result<()> {
    let (h, w) = a.dim();
    let mut img = image::RgbaImage::new(w as u32, h as u32);
    let mut lut = [[0u8; 4]; 256];
    for (v, c) in palette {
        lut[*v as usize] = *c;
    }
    for ((r, c), &v) in a.indexed_iter() {
        let p = lut[v as usize];
        if p[3] > 0 {
            img.put_pixel(c as u32, r as u32, image::Rgba(p));
        }
    }
    img.save(path).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

/// Linear power -> dB (NaN stays NaN).
pub fn to_db(a: &Array2<f32>) -> Array2<f32> {
    let mut o = a.clone();
    o.par_mapv_inplace(|v| if v.is_finite() && v > 0.0 { 10.0 * v.log10() } else { f32::NAN });
    o
}

// ───────────────────────────── terrain (DEM) ─────────────────────────────

/// Terrain heights from one or more DEM GeoTIFFs (e.g. Copernicus GLO-30 tiles, EPSG:4326, or any
/// DEM on the grid's own EPSG), bilinearly sampled at the pixel centres of `g`. Only the window of
/// each tile that the grid touches is read. Pixels no tile covers stay NaN; where tiles overlap the
/// first one given wins.
pub fn dem_on_grid(paths: &[std::path::PathBuf], g: &Grid) -> Result<Array2<f32>> {
    let mut out = Array2::<f32>::from_elem((g.rows, g.cols), f32::NAN);
    for p in paths {
        let info = tif_info(p).with_context(|| format!("DEM {}", p.display()))?;
        let dg = info.grid;
        let same = dg.epsg == g.epsg;
        if !same && dg.epsg != 4326 {
            bail!("DEM {} is EPSG:{}; give EPSG:4326 (e.g. Copernicus GLO-30) or EPSG:{}", p.display(), dg.epsg, g.epsg);
        }
        let (rows, cols) = (dg.rows as f64, dg.cols as f64);
        let pos: Vec<(f64, f64)> = (0..g.rows * g.cols)
            .into_par_iter()
            .map(|i| {
                let (r, c) = ((i / g.cols) as f64 + 0.5, (i % g.cols) as f64 + 0.5);
                let (x, y) = if same {
                    (g.x_ul + c * g.dx, g.y_ul - r * g.dy)
                } else {
                    match g.latlon(r, c) {
                        Some((la, lo)) => (lo, la),
                        None => (f64::NAN, f64::NAN),
                    }
                };
                ((dg.y_ul - y) / dg.dy - 0.5, (x - dg.x_ul) / dg.dx - 0.5)
            })
            .collect();
        let inside = |&(fr, fc): &(f64, f64)| fr >= -0.5 && fc >= -0.5 && fr <= rows - 0.5 && fc <= cols - 0.5;
        let (mut r_lo, mut r_hi, mut c_lo, mut c_hi) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for q in pos.iter().filter(|q| inside(q)) {
            r_lo = r_lo.min(q.0);
            r_hi = r_hi.max(q.0);
            c_lo = c_lo.min(q.1);
            c_hi = c_hi.max(q.1);
        }
        if r_lo > r_hi {
            eprintln!("  DEM {} does not cover the area, skipped", p.display());
            continue;
        }
        let r0 = r_lo.floor().max(0.0) as usize;
        let r1 = ((r_hi.ceil() as usize) + 2).min(dg.rows);
        let c0 = c_lo.floor().max(0.0) as usize;
        let c1 = ((c_hi.ceil() as usize) + 2).min(dg.cols);
        let win = tif_read(p, &info, r0, r1, c0, c1)?;
        let (wr, wc) = (r1 - r0, c1 - c0);
        out.as_slice_mut().expect("standard layout").par_iter_mut().zip(pos.par_iter()).for_each(|(o, q)| {
            if o.is_finite() || !inside(q) {
                return;
            }
            let fr = (q.0 - r0 as f64).clamp(0.0, (wr - 1) as f64);
            let fc = (q.1 - c0 as f64).clamp(0.0, (wc - 1) as f64);
            let (i0, j0) = (fr.floor() as usize, fc.floor() as usize);
            let (i1, j1) = ((i0 + 1).min(wr - 1), (j0 + 1).min(wc - 1));
            let (a, b) = (fr - i0 as f64, fc - j0 as f64);
            let v = [win[i0 * wc + j0], win[i0 * wc + j1], win[i1 * wc + j0], win[i1 * wc + j1]];
            *o = if v.iter().all(|x| x.is_finite()) {
                ((1.0 - a) * (1.0 - b) * v[0] as f64 + (1.0 - a) * b * v[1] as f64 + a * (1.0 - b) * v[2] as f64 + a * b * v[3] as f64) as f32
            } else {
                win[(fr.round() as usize).min(wr - 1) * wc + (fc.round() as usize).min(wc - 1)]
            };
        });
    }
    Ok(out)
}

// ───────────────────────────── class maps (reference labels) ─────────────────────────────

/// Class codes from a reference GeoTIFF, nearest neighbour at the pixel centres of `g`. The map
/// may be on the grid's EPSG, EPSG:4326 or any UTM zone (e.g. a zone-44 map under a zone-43 radar
/// grid). Pixels outside the map, or equal to its nodata value, are 255.
pub fn classes_on_grid(path: &Path, g: &Grid) -> Result<Array2<u8>> {
    let info = tif_info(path).with_context(|| format!("reference map {}", path.display()))?;
    let dg = info.grid;
    let utm = match dg.epsg {
        e if e == g.epsg => None,
        4326 => Some(None),
        32601..=32660 => Some(Some((dg.epsg - 32600) as i32)),
        32701..=32760 => Some(Some(-((dg.epsg - 32700) as i32))),
        e => bail!("reference map {} is EPSG:{e}; give it on EPSG:{}, EPSG:4326 or a UTM zone", path.display(), g.epsg),
    };
    let pos: Vec<(f64, f64)> = (0..g.rows * g.cols)
        .into_par_iter()
        .map(|i| {
            let (r, c) = ((i / g.cols) as f64 + 0.5, (i % g.cols) as f64 + 0.5);
            let (x, y) = match utm {
                None => (g.x_ul + c * g.dx, g.y_ul - r * g.dy),
                Some(z) => match g.latlon(r, c) {
                    None => (f64::NAN, f64::NAN),
                    Some((la, lo)) => match z {
                        None => (lo, la),
                        Some(zone) => {
                            let (x, mut y) = latlon_to_utm(la, lo, zone.abs());
                            if zone < 0 && y < 0.0 {
                                y += 10_000_000.0;
                            }
                            (x, y)
                        }
                    },
                },
            };
            ((dg.y_ul - y) / dg.dy, (x - dg.x_ul) / dg.dx)
        })
        .collect();
    let inside = |q: &(f64, f64)| q.0 >= 0.0 && q.1 >= 0.0 && q.0 < dg.rows as f64 && q.1 < dg.cols as f64;
    let mut out = Array2::<u8>::from_elem((g.rows, g.cols), 255);
    let (mut r0, mut r1, mut c0, mut c1) = (usize::MAX, 0usize, usize::MAX, 0usize);
    for q in pos.iter().filter(|q| inside(q)) {
        r0 = r0.min(q.0 as usize);
        r1 = r1.max(q.0 as usize + 1);
        c0 = c0.min(q.1 as usize);
        c1 = c1.max(q.1 as usize + 1);
    }
    if r0 >= r1 {
        bail!("reference map {} does not overlap the radar area", path.display());
    }
    let win = tif_read(path, &info, r0, r1, c0, c1)?;
    let wc = c1 - c0;
    let nod = info.nodata;
    out.as_slice_mut().expect("standard layout").par_iter_mut().zip(pos.par_iter()).for_each(|(o, q)| {
        if !inside(q) {
            return;
        }
        let v = win[(q.0 as usize - r0) * wc + (q.1 as usize - c0)];
        if v.is_finite() && (0.0..255.0).contains(&v) && nod.is_none_or(|nd| (v as f64 - nd).abs() > 1e-9) {
            *o = v as u8;
        }
    });
    Ok(out)
}
