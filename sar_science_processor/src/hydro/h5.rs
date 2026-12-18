//! Generic HDF5 access for any NISAR product (GCOV, GSLC, GUNW, RSLC, SME2, ...).
//!
//! The flood engine reads only 2-D chunked f32 layers. This reader takes any 2-D numeric
//! dataset: f32/f64, 8/16/32-bit integers, complex (compound of two floats), chunked
//! (deflate/shuffle/fletcher32) or contiguous, and reads a pixel window of it as f32.
//! Chunked f32 layers go through the engine's own `ChunkedF32Reader` (same bytes, same speed);
//! everything else is decoded here, one chunk row at a time, chunks in parallel.
use anyhow::{anyhow, bail, Context, Result};
use rayon::prelude::*;
use rustyhdf5::{AttrValue, MmapFile};
use rustyhdf5_format::chunked_read::{collect_chunk_info, ChunkInfo};
use rustyhdf5_format::data_layout::DataLayout;
use rustyhdf5_format::dataspace::Dataspace;
use rustyhdf5_format::datatype::{Datatype, DatatypeByteOrder};
use rustyhdf5_format::filter_pipeline::FilterPipeline;
use rustyhdf5_format::filters::decompress_chunk;
use rustyhdf5_format::message_type::MessageType;
use rustyhdf5_format::object_header::ObjectHeader;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::windowed::{ChunkedF32Reader, Window};

/// Element types this reader converts to f32.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Elem {
    F32,
    F64,
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    U64,
    I64,
    /// Complex number stored as a compound of two 32-bit floats (re, im).
    C64,
    /// Complex number stored as a compound of two 64-bit floats.
    C128,
}

impl Elem {
    pub fn size(self) -> usize {
        match self {
            Elem::U8 | Elem::I8 => 1,
            Elem::U16 | Elem::I16 => 2,
            Elem::F32 | Elem::U32 | Elem::I32 => 4,
            Elem::F64 | Elem::U64 | Elem::I64 | Elem::C64 => 8,
            Elem::C128 => 16,
        }
    }
    pub fn is_complex(self) -> bool {
        matches!(self, Elem::C64 | Elem::C128)
    }
    pub fn name(self) -> &'static str {
        match self {
            Elem::F32 => "f32",
            Elem::F64 => "f64",
            Elem::U8 => "u8",
            Elem::I8 => "i8",
            Elem::U16 => "u16",
            Elem::I16 => "i16",
            Elem::U32 => "u32",
            Elem::I32 => "i32",
            Elem::U64 => "u64",
            Elem::I64 => "i64",
            Elem::C64 => "complex64",
            Elem::C128 => "complex128",
        }
    }
}

/// What to take from a complex value. Ignored for real data.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    /// |z|^2 (power; the default for complex: SLC pixels and off-diagonal covariance terms)
    Power,
    Abs,
    Re,
    Im,
    /// arg(z) in radians
    Phase,
}

impl Part {
    pub fn parse(s: &str) -> Result<Part> {
        Ok(match s.to_ascii_lowercase().as_str() {
            "power" | "pow" => Part::Power,
            "abs" | "amp" | "amplitude" => Part::Abs,
            "re" | "real" => Part::Re,
            "im" | "imag" => Part::Im,
            "phase" | "arg" => Part::Phase,
            o => bail!("unknown --part {o} (power, abs, re, im, phase)"),
        })
    }
}

fn elem_of(dt: &Datatype) -> Result<Elem> {
    let check_le = |o: &DatatypeByteOrder| {
        if *o != DatatypeByteOrder::LittleEndian {
            bail!("big-endian data is not supported")
        }
        Ok(())
    };
    Ok(match dt {
        Datatype::FloatingPoint { size, byte_order, .. } => {
            check_le(byte_order)?;
            match size {
                4 => Elem::F32,
                8 => Elem::F64,
                s => bail!("{s}-byte float not supported"),
            }
        }
        Datatype::FixedPoint { size, byte_order, signed, .. } => {
            check_le(byte_order)?;
            match (size, signed) {
                (1, false) => Elem::U8,
                (1, true) => Elem::I8,
                (2, false) => Elem::U16,
                (2, true) => Elem::I16,
                (4, false) => Elem::U32,
                (4, true) => Elem::I32,
                (8, false) => Elem::U64,
                (8, true) => Elem::I64,
                (s, _) => bail!("{s}-byte integer not supported"),
            }
        }
        Datatype::Compound { size, members, .. } => {
            // NISAR complex layers are compound {r, i} of two floats (h5py complex64/128).
            // rustyhdf5 can misread the member types, so go by member count and total size.
            match (members.len(), *size) {
                (2, 8) => Elem::C64,
                (2, 16) => Elem::C128,
                _ => bail!("compound type of {} members ({size} bytes) is not a complex number", members.len()),
            }
        }
        other => bail!("datatype {:?} is not numeric", std::mem::discriminant(other)),
    })
}

#[inline]
fn f32_at(b: &[u8], i: usize) -> f32 {
    f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
#[inline]
fn f64_at(b: &[u8], i: usize) -> f64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[i..i + 8]);
    f64::from_le_bytes(a)
}

/// Element `k` of raw little-endian bytes as f32.
#[inline]
pub fn convert(b: &[u8], k: usize, e: Elem, part: Part) -> f32 {
    let o = k * e.size();
    match e {
        Elem::F32 => f32_at(b, o),
        Elem::F64 => f64_at(b, o) as f32,
        Elem::U8 => b[o] as f32,
        Elem::I8 => b[o] as i8 as f32,
        Elem::U16 => u16::from_le_bytes([b[o], b[o + 1]]) as f32,
        Elem::I16 => i16::from_le_bytes([b[o], b[o + 1]]) as f32,
        Elem::U32 => u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as f32,
        Elem::I32 => i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as f32,
        Elem::U64 => {
            let mut a = [0u8; 8];
            a.copy_from_slice(&b[o..o + 8]);
            u64::from_le_bytes(a) as f32
        }
        Elem::I64 => {
            let mut a = [0u8; 8];
            a.copy_from_slice(&b[o..o + 8]);
            i64::from_le_bytes(a) as f32
        }
        Elem::C64 | Elem::C128 => {
            let (re, im) = if e == Elem::C64 {
                (f32_at(b, o) as f64, f32_at(b, o + 4) as f64)
            } else {
                (f64_at(b, o), f64_at(b, o + 8))
            };
            (match part {
                Part::Power => re * re + im * im,
                Part::Abs => (re * re + im * im).sqrt(),
                Part::Re => re,
                Part::Im => im,
                Part::Phase => im.atan2(re),
            }) as f32
        }
    }
}

enum Layout {
    Chunked {
        chunk_rows: u64,
        chunk_cols: u64,
        pipeline: FilterPipeline,
        chunks: HashMap<(u64, u64), ChunkInfo>,
    },
    Contiguous {
        addr: u64,
    },
    Compact(Vec<u8>),
}

/// One 2-D dataset ready for window reads.
pub struct Dataset2D {
    pub path: String,
    pub rows: u64,
    pub cols: u64,
    pub elem: Elem,
    /// `_FillValue` attribute (also treated as invalid), if any.
    pub fill: Option<f64>,
    pub layout_name: String,
    layout: Layout,
}

/// An open HDF5 file (memory-mapped; nothing is read until asked).
pub struct H5 {
    pub path: PathBuf,
    file: MmapFile,
    f32_reader: Option<ChunkedF32Reader>,
    /// Drop each chunk's file pages from this process after decoding (streaming reads of big
    /// files: keeps resident memory to the decoded windows instead of every page touched).
    release_pages: bool,
}

/// A node of the file tree, for `inspect`.
#[derive(Debug, Clone)]
pub struct Node {
    pub path: String,
    pub shape: Vec<u64>,
    pub dtype: String,
    pub layout: String,
}

fn attr_num(v: &AttrValue) -> Option<f64> {
    match v {
        AttrValue::F64(x) => Some(*x),
        AttrValue::I64(x) => Some(*x as f64),
        AttrValue::U64(x) => Some(*x as f64),
        AttrValue::F64Array(a) => a.first().copied(),
        AttrValue::I64Array(a) => a.first().map(|x| *x as f64),
        _ => None,
    }
}

pub fn attr_to_string(v: &AttrValue) -> String {
    match v {
        AttrValue::F64(x) => format!("{x}"),
        AttrValue::I64(x) => format!("{x}"),
        AttrValue::U64(x) => format!("{x}"),
        AttrValue::String(s) => s.clone(),
        AttrValue::F64Array(a) => format!("{a:?}"),
        AttrValue::I64Array(a) => format!("{a:?}"),
        AttrValue::StringArray(a) => a.join(", "),
    }
}

impl H5 {
    pub fn open(path: &Path) -> Result<H5> {
        let file = MmapFile::open(path).map_err(|e| anyhow!("cannot open {}: {e}", path.display()))?;
        Ok(H5 { path: path.to_path_buf(), file, f32_reader: None, release_pages: false })
    }

    /// See [`H5::release_pages`]. Off by default (the viewer re-reads the same chunks).
    pub fn set_release_pages(&mut self, on: bool) {
        self.release_pages = on;
    }

    pub fn exists(&self, path: &str) -> bool {
        self.file.dataset(path).is_ok()
    }

    pub fn group_exists(&self, path: &str) -> bool {
        self.file.group(path).is_ok()
    }

    pub fn groups(&self, path: &str) -> Vec<String> {
        let g = if path == "/" || path.is_empty() { Ok(self.file.root()) } else { self.file.group(path) };
        g.and_then(|g| g.groups()).unwrap_or_default()
    }

    pub fn datasets(&self, path: &str) -> Vec<String> {
        let g = if path == "/" || path.is_empty() { Ok(self.file.root()) } else { self.file.group(path) };
        g.and_then(|g| g.datasets()).unwrap_or_default()
    }

    /// Strings of a (scalar or 1-D) string dataset, or the number(s) as text.
    pub fn read_text(&self, path: &str) -> Option<String> {
        let ds = self.file.dataset(path).ok()?;
        if let Ok(s) = ds.read_string() {
            let s: Vec<String> = s.into_iter().map(|x| x.trim_matches(char::from(0)).trim().to_string()).collect();
            return Some(s.join(", "));
        }
        let shape = ds.shape().ok()?;
        let n: u64 = shape.iter().product();
        if n <= 16 {
            if let Ok(v) = ds.read_f64() {
                return Some(v.iter().map(|x| format!("{x}")).collect::<Vec<_>>().join(", "));
            }
        }
        None
    }

    pub fn read_f64_vec(&self, path: &str) -> Option<Vec<f64>> {
        self.file.dataset(path).ok()?.read_f64().ok()
    }

    pub fn attrs(&self, path: &str) -> HashMap<String, AttrValue> {
        self.file.dataset(path).and_then(|d| d.attrs()).unwrap_or_default()
    }

    pub fn attr_f64(&self, path: &str, name: &str) -> Option<f64> {
        self.attrs(path).get(name).and_then(attr_num)
    }

    /// Whole tree (datasets only), depth first.
    pub fn tree(&self) -> Vec<Node> {
        let mut out = Vec::new();
        self.walk("", &mut out, 0);
        out
    }

    fn walk(&self, path: &str, out: &mut Vec<Node>, depth: usize) {
        if depth > 16 {
            return;
        }
        let gpath = if path.is_empty() { "/" } else { path };
        for d in self.datasets(gpath) {
            let p = format!("{path}/{d}");
            let (shape, dtype, layout) = match self.file.dataset(&p) {
                Ok(ds) => {
                    let shape = ds.shape().unwrap_or_default();
                    let dtype = ds.dtype().map(|t| format!("{t}")).unwrap_or_else(|_| "?".into());
                    let layout = self.layout_text(&p).unwrap_or_default();
                    (shape, dtype, layout)
                }
                Err(_) => (vec![], "?".into(), String::new()),
            };
            out.push(Node { path: p, shape, dtype, layout });
        }
        for g in self.groups(gpath) {
            self.walk(&format!("{path}/{g}"), out, depth + 1);
        }
    }

    fn header(&self, path: &str) -> Result<ObjectHeader> {
        let data = self.file.as_bytes();
        let sb = self.file.superblock();
        let addr = rustyhdf5_format::group_v2::resolve_path_any(data, sb, path)
            .map_err(|_| anyhow!("dataset not found: {path}"))?;
        Ok(ObjectHeader::parse(data, addr as usize, sb.offset_size, sb.length_size)?)
    }

    fn layout_text(&self, path: &str) -> Option<String> {
        let h = self.header(path).ok()?;
        let sb = self.file.superblock();
        let m = h.messages.iter().find(|m| m.msg_type == MessageType::DataLayout)?;
        let l = DataLayout::parse(&m.data, sb.offset_size, sb.length_size).ok()?;
        Some(match l {
            DataLayout::Chunked { chunk_dimensions, .. } => {
                let f = h
                    .messages
                    .iter()
                    .find(|m| m.msg_type == MessageType::FilterPipeline)
                    .and_then(|m| FilterPipeline::parse(&m.data).ok())
                    .map(|p| {
                        p.filters
                            .iter()
                            .map(|f| match f.filter_id {
                                1 => "deflate".to_string(),
                                2 => "shuffle".to_string(),
                                3 => "fletcher32".to_string(),
                                x => format!("filter{x}"),
                            })
                            .collect::<Vec<_>>()
                            .join("+")
                    })
                    .unwrap_or_default();
                let dims: Vec<String> = chunk_dimensions.iter().take(2).map(|d| d.to_string()).collect();
                if f.is_empty() { format!("chunks {}", dims.join("x")) } else { format!("chunks {} {f}", dims.join("x")) }
            }
            DataLayout::Contiguous { .. } => "contiguous".into(),
            DataLayout::Compact { .. } => "compact".into(),
            #[allow(unreachable_patterns)]
            _ => "other".into(),
        })
    }

    /// Prepare a 2-D dataset for window reads.
    pub fn dataset2d(&self, path: &str) -> Result<Dataset2D> {
        let h = self.header(path)?;
        let sb = self.file.superblock();
        let msg = |ty: MessageType| h.messages.iter().find(|m| m.msg_type == ty);
        let space = Dataspace::parse(&msg(MessageType::Dataspace).context("no dataspace")?.data, sb.length_size)?;
        if space.rank != 2 {
            bail!("{path} has {} dimensions; only 2-D layers can be read as a raster", space.rank);
        }
        let (rows, cols) = (space.dimensions[0], space.dimensions[1]);
        let (dt, _) = Datatype::parse(&msg(MessageType::Datatype).context("no datatype")?.data)?;
        let elem = elem_of(&dt).with_context(|| format!("{path}"))?;
        let lm = msg(MessageType::DataLayout).context("no data layout")?;
        let layout = DataLayout::parse(&lm.data, sb.offset_size, sb.length_size)?;
        let (layout, layout_name) = match layout {
            DataLayout::Chunked { chunk_dimensions, btree_address, version, .. } => {
                if version != 3 {
                    bail!("{path}: chunk index of layout version {version} is not supported");
                }
                let bt = btree_address.filter(|a| *a != 0).context("chunked layout without chunk index")?;
                let pipeline = match msg(MessageType::FilterPipeline) {
                    Some(m) => FilterPipeline::parse(&m.data)?,
                    None => FilterPipeline { version: 0, filters: Vec::new() },
                };
                for f in &pipeline.filters {
                    if !matches!(f.filter_id, 1..=3) {
                        bail!("{path}: HDF5 filter {} is not supported (deflate, shuffle, fletcher32 are)", f.filter_id);
                    }
                }
                let infos = collect_chunk_info(self.file.as_bytes(), bt, chunk_dimensions.len(), sb.offset_size, sb.length_size)?;
                let mut chunks = HashMap::with_capacity(infos.len());
                for i in infos {
                    if i.offsets.len() >= 2 {
                        chunks.insert((i.offsets[0], i.offsets[1]), i);
                    }
                }
                let name = format!("chunks {}x{}", chunk_dimensions[0], chunk_dimensions[1]);
                (
                    Layout::Chunked { chunk_rows: chunk_dimensions[0] as u64, chunk_cols: chunk_dimensions[1] as u64, pipeline, chunks },
                    name,
                )
            }
            DataLayout::Contiguous { address, .. } => {
                (Layout::Contiguous { addr: address.context("contiguous dataset without data")? }, "contiguous".into())
            }
            DataLayout::Compact { data } => (Layout::Compact(data), "compact".into()),
            #[allow(unreachable_patterns)]
            _ => bail!("{path}: unsupported data layout"),
        };
        let fill = self.attr_f64(path, "_FillValue");
        Ok(Dataset2D { path: path.to_string(), rows, cols, elem, fill, layout_name, layout })
    }

    /// Read rows r0..r1, cols c0..c1 of `ds` as f32. Pixels equal to the fill value become NaN.
    pub fn read_window(&mut self, ds: &Dataset2D, r0: u64, r1: u64, c0: u64, c1: u64, part: Part) -> Result<Vec<f32>> {
        if r1 > ds.rows || c1 > ds.cols || r0 >= r1 || c0 >= c1 {
            bail!("window rows {r0}..{r1} cols {c0}..{c1} outside {}x{}", ds.rows, ds.cols);
        }
        let mut out = if ds.elem == Elem::F32 && matches!(ds.layout, Layout::Chunked { .. }) {
            // Same reader as the flood engine.
            if self.f32_reader.is_none() {
                self.f32_reader = Some(ChunkedF32Reader::open(&self.path).map_err(|e| anyhow!("{e}"))?);
            }
            let r = self.f32_reader.as_mut().unwrap();
            match r.read_window(&ds.path, Window { row_start: r0, row_end: r1, col_start: c0, col_end: c1 }) {
                Ok(v) => v,
                Err(_) => self.read_generic(ds, r0, r1, c0, c1, part)?,
            }
        } else {
            self.read_generic(ds, r0, r1, c0, c1, part)?
        };
        if let Some(f) = ds.fill {
            if f.is_finite() {
                let f = f as f32;
                out.par_iter_mut().for_each(|v| {
                    if *v == f {
                        *v = f32::NAN
                    }
                });
            }
        }
        Ok(out)
    }

    fn read_generic(&self, ds: &Dataset2D, r0: u64, r1: u64, c0: u64, c1: u64, part: Part) -> Result<Vec<f32>> {
        self.read_generic_with(ds, r0, r1, c0, c1, f32::NAN, |b: &[u8], k: usize| convert(b, k, ds.elem, part))
    }

    /// Read rows r0..r1, cols c0..c1 of a complex layer as (re, im) pairs in f32. Missing chunks
    /// are NaN. Chunks of one chunk row decode in parallel; with [`H5::set_release_pages`] the
    /// file pages are dropped after each chunk, so streaming a 20 GB file keeps a small footprint.
    pub fn read_window_c32(&self, ds: &Dataset2D, r0: u64, r1: u64, c0: u64, c1: u64) -> Result<Vec<[f32; 2]>> {
        if r1 > ds.rows || c1 > ds.cols || r0 >= r1 || c0 >= c1 {
            bail!("window rows {r0}..{r1} cols {c0}..{c1} outside {}x{}", ds.rows, ds.cols);
        }
        let e = ds.elem;
        if !e.is_complex() {
            bail!("{} is {}, not complex", ds.path, e.name());
        }
        self.read_generic_with(ds, r0, r1, c0, c1, [f32::NAN, f32::NAN], move |b: &[u8], k: usize| {
            let o = k * e.size();
            if e == Elem::C64 {
                [f32_at(b, o), f32_at(b, o + 4)]
            } else {
                [f64_at(b, o) as f32, f64_at(b, o + 8) as f32]
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn read_generic_with<T, F>(&self, ds: &Dataset2D, r0: u64, r1: u64, c0: u64, c1: u64, fill: T, conv: F) -> Result<Vec<T>>
    where
        T: Copy + Send + Sync,
        F: Fn(&[u8], usize) -> T + Sync,
    {
        let es = ds.elem.size();
        let wc = (c1 - c0) as usize;
        let n = (r1 - r0) as usize * wc;
        let mut out = vec![fill; n];
        let release = self.release_pages;
        match &ds.layout {
            Layout::Contiguous { addr } => {
                let data = self.file.as_bytes();
                let base = *addr as usize;
                let end = base + (ds.rows * ds.cols) as usize * es;
                if end > data.len() {
                    bail!("{}: data runs past end of file", ds.path);
                }
                let all = &data[base..end];
                out.par_chunks_mut(wc).enumerate().for_each(|(i, row)| {
                    let r = r0 as usize + i;
                    let start = r * ds.cols as usize + c0 as usize;
                    for (j, o) in row.iter_mut().enumerate() {
                        *o = conv(all, start + j);
                    }
                });
            }
            Layout::Compact(bytes) => {
                for i in 0..(r1 - r0) as usize {
                    let r = r0 as usize + i;
                    for j in 0..wc {
                        out[i * wc + j] = conv(bytes, r * ds.cols as usize + c0 as usize + j);
                    }
                }
            }
            Layout::Chunked { chunk_rows, chunk_cols, pipeline, chunks } => {
                let (cr, cc) = (*chunk_rows, *chunk_cols);
                let data = self.file.as_bytes();
                let expected = (cr * cc) as usize * es;
                for crow in r0 / cr..=(r1 - 1) / cr {
                    let cols: Vec<u64> = (c0 / cc..=(c1 - 1) / cc).collect();
                    let decoded: Vec<Result<Option<(u64, Vec<u8>)>>> = cols
                        .par_iter()
                        .map(|&ccol| {
                            let key = (crow * cr, ccol * cc);
                            let Some(info) = chunks.get(&key) else { return Ok(None) };
                            let s = info.address as usize;
                            let e = s + info.chunk_size as usize;
                            if e > data.len() {
                                bail!("chunk outside file");
                            }
                            let pl = crate::windowed::pipeline_for_chunk(pipeline, info.filter_mask);
                            let d = decompress_chunk(&data[s..e], &pl, expected, es as u32)?;
                            if release {
                                release_range(data, s, e);
                            }
                            if d.len() < expected {
                                bail!("short chunk at {}", info.address);
                            }
                            Ok(Some((ccol, d)))
                        })
                        .collect();
                    for d in decoded {
                        let Some((ccol, bytes)) = d? else { continue };
                        let (gr0, gc0) = (crow * cr, ccol * cc);
                        let rs = gr0.max(r0);
                        let re = (gr0 + cr).min(r1).min(ds.rows);
                        let cs = gc0.max(c0);
                        let ce = (gc0 + cc).min(c1).min(ds.cols);
                        for r in rs..re {
                            for c in cs..ce {
                                let k = ((r - gr0) * cc + (c - gc0)) as usize;
                                out[(r - r0) as usize * wc + (c - c0) as usize] = conv(&bytes, k);
                            }
                        }
                    }
                }
            }
        }
        Ok(out)
    }
}

/// Drop whole pages of `data[start..end]` (a read-only file mapping) from this process
/// (`MADV_DONTNEED`); a later read faults them back from the page cache. No-op off Unix.
fn release_range(data: &[u8], start: usize, end: usize) {
    #[cfg(unix)]
    {
        // SAFETY: sysconf has no preconditions.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        let page = if page > 0 { page as usize } else { 4096 };
        let base = data.as_ptr() as usize;
        let first = (base + start).div_ceil(page) * page;
        let last = (base + end.min(data.len())) / page * page;
        if last > first {
            // SAFETY: [first, last) lies inside the live read-only file mapping `data`;
            // MADV_DONTNEED there only drops this process's page references.
            unsafe { libc::madvise(first as *mut libc::c_void, last - first, libc::MADV_DONTNEED) };
        }
    }
    #[cfg(not(unix))]
    let _ = (data, start, end);
}

/// A NISAR product found in a file.
#[derive(Debug, Clone)]
pub struct ProductInfo {
    /// LSAR or SSAR
    pub instrument: String,
    /// GCOV, GSLC, GUNW, RSLC, SME2, ...
    pub product: String,
    /// frequencyA, frequencyB present
    pub frequencies: Vec<String>,
}

/// Find instrument and product groups under /science.
pub fn product_info(h: &H5) -> Option<ProductInfo> {
    for instr in h.groups("/science") {
        let base = format!("/science/{instr}");
        let products: Vec<String> = h
            .groups(&base)
            .into_iter()
            .filter(|g| !matches!(g.as_str(), "identification" | "metadata"))
            .collect();
        for p in products {
            let grids = format!("{base}/{p}/grids");
            let swaths = format!("{base}/{p}/swaths");
            let root = if h.group_exists(&grids) { grids } else if h.group_exists(&swaths) { swaths } else { continue };
            let freqs: Vec<String> = h.groups(&root).into_iter().filter(|f| f.starts_with("frequency")).collect();
            return Some(ProductInfo { instrument: instr.clone(), product: p, frequencies: freqs });
        }
    }
    None
}

/// Resolve which dataset to read.
///
/// * `dataset` given: a full path (`/science/...`) or a name searched in the tree
///   (`unwrappedPhase`, `HHHH`, `soilMoisture`); the first match whose path also contains
///   `frequency{freq}` (if any) wins.
/// * otherwise the covariance term (GCOV: HH -> HHHH) or SLC polarisation for `pol`.
pub fn resolve_dataset(h: &H5, dataset: Option<&str>, pol: &str, freq: &str) -> Result<String> {
    let freq_group = format!("frequency{}", freq.to_ascii_uppercase());
    if let Some(d) = dataset {
        if d.starts_with('/') {
            if h.exists(d) {
                return Ok(d.to_string());
            }
            bail!("dataset {d} not in file");
        }
        let tree = h.tree();
        let matches: Vec<&Node> = tree.iter().filter(|n| n.path.rsplit('/').next() == Some(d) && n.shape.len() == 2).collect();
        if let Some(m) = matches.iter().find(|n| n.path.contains(&freq_group)).or(matches.first()) {
            return Ok(m.path.clone());
        }
        let loose: Vec<&Node> = tree.iter().filter(|n| n.path.to_lowercase().contains(&d.to_lowercase()) && n.shape.len() == 2).collect();
        if let Some(m) = loose.first() {
            return Ok(m.path.clone());
        }
        bail!("no 2-D dataset named {d}; run `nisar_hydro inspect FILE` to list them");
    }
    let info = product_info(h).context("not a NISAR product (no /science/<LSAR|SSAR>/<product>/grids); give --dataset")?;
    let f = if info.frequencies.iter().any(|x| *x == freq_group) {
        freq_group.clone()
    } else {
        info.frequencies.first().cloned().context("no frequency group")?
    };
    let pol = pol.to_ascii_uppercase();
    let base = format!("/science/{}/{}/grids/{f}", info.instrument, info.product);
    let base_sw = format!("/science/{}/{}/swaths/{f}", info.instrument, info.product);
    let cands: Vec<String> = match info.product.as_str() {
        "GCOV" => vec![format!("{base}/{}", crate::nisar_parser::normalize_gcov_cov_term(&pol))],
        "GSLC" => vec![format!("{base}/{}", crate::nisar_parser::normalize_gslc_pol(&pol))],
        "RSLC" => vec![format!("{base_sw}/{}", crate::nisar_parser::normalize_gslc_pol(&pol))],
        "GUNW" => vec![
            format!("{base}/unwrappedInterferogram/{}/unwrappedPhase", crate::nisar_parser::normalize_gslc_pol(&pol)),
            format!("{base}/unwrappedPhase"),
        ],
        _ => vec![],
    };
    for c in &cands {
        if h.exists(c) {
            return Ok(c.clone());
        }
    }
    let have: Vec<String> = h.datasets(&base).into_iter().filter(|d| d.len() <= 4 && d.chars().all(|c| c.is_ascii_uppercase())).collect();
    bail!(
        "{} {} has no {pol} layer in {f} (layers there: {}). Use --pol with one of them or --dataset",
        info.instrument,
        info.product,
        if have.is_empty() { "none".into() } else { have.join(", ") }
    )
}

/// Georeferencing of a dataset: walk up from the dataset's group to find `xCoordinates` and
/// `yCoordinates` whose lengths match, and `projection` (epsg_code attribute).
#[derive(Debug, Clone)]
pub struct H5Grid {
    /// Pixel-centre coordinates of the first column/row.
    pub x0: f64,
    pub y0: f64,
    /// Signed spacing (y usually negative).
    pub dx: f64,
    pub dy: f64,
    pub epsg: Option<u32>,
}

pub fn dataset_grid(h: &H5, path: &str, rows: u64, cols: u64) -> Option<H5Grid> {
    let mut g = path.rsplit_once('/').map(|x| x.0.to_string())?;
    loop {
        let xs = h.read_f64_vec(&format!("{g}/xCoordinates"));
        let ys = h.read_f64_vec(&format!("{g}/yCoordinates"));
        if let (Some(xs), Some(ys)) = (xs, ys) {
            if xs.len() as u64 == cols && ys.len() as u64 == rows && xs.len() > 1 && ys.len() > 1 {
                let dx = h.read_f64_vec(&format!("{g}/xCoordinateSpacing")).and_then(|v| v.first().copied()).unwrap_or(xs[1] - xs[0]);
                let dy = h.read_f64_vec(&format!("{g}/yCoordinateSpacing")).and_then(|v| v.first().copied()).unwrap_or(ys[1] - ys[0]);
                let mut epsg = None;
                let mut pg = g.clone();
                loop {
                    let p = format!("{pg}/projection");
                    if let Some(e) = h.attr_f64(&p, "epsg_code") {
                        epsg = Some(e as u32);
                        break;
                    }
                    if let Some(v) = h.read_f64_vec(&p).and_then(|v| v.first().copied()) {
                        if v > 1000.0 {
                            epsg = Some(v as u32);
                            break;
                        }
                    }
                    match pg.rsplit_once('/') {
                        Some((parent, _)) if !parent.is_empty() => pg = parent.to_string(),
                        _ => break,
                    }
                }
                if epsg.is_none() && ys.iter().all(|v| v.abs() <= 90.0) && xs.iter().all(|v| v.abs() <= 360.0) {
                    epsg = Some(4326);
                }
                return Some(H5Grid { x0: xs[0], y0: ys[0], dx, dy, epsg });
            }
        }
        match g.rsplit_once('/') {
            Some((parent, _)) if !parent.is_empty() => g = parent.to_string(),
            _ => return None,
        }
    }
}

/// Acquisition date (YYYYMMDD) from identification or the file name.
pub fn acquisition_date(h: Option<&H5>, path: &Path) -> String {
    if let Some(h) = h {
        if let Some(info) = product_info(h) {
            if let Some(t) = h.read_text(&format!("/science/{}/identification/zeroDopplerStartTime", info.instrument)) {
                let d: String = t.chars().filter(|c| c.is_ascii_digit()).take(8).collect();
                if d.len() == 8 {
                    return d;
                }
            }
        }
    }
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    for t in name.split(|c: char| c == '_' || c == '-' || c == '.') {
        let b = t.as_bytes();
        if b.len() >= 8 && b[..8].iter().all(u8::is_ascii_digit) && (t[..4].starts_with("19") || t[..4].starts_with("20")) {
            return t[..8].to_string();
        }
    }
    name.to_string()
}
