//! nisar_hydro: hydrology and agriculture tools for NISAR (and any SAR GeoTIFF).
//!
//! Every area is printed and saved in km² and acres (1 acre = 4,046.856 m²).
//! Run `nisar_hydro <command> --help` for the options of each command.
use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use ndarray::{Array2, Zip};
use sar_science_processor::hydro::algo::{self, area_of, area_of_class, AreaKm2, ThrRule};
use sar_science_processor::hydro::h5::{self, Part, H5};
use sar_science_processor::hydro::terrain;
use sar_science_processor::hydro::view;
use sar_science_processor::hydro::{gunw, ifg, qunwrap};
use sar_science_processor::hydro::raster::{self, png_classes, png_db, png_ramp, png_value_cm, to_db, write_tif_f32, write_tif_u8, Area, Grid, Input, Pick, Resample, Scale};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Parser)]
#[command(name = "nisar_hydro", version, about = "Hydrology and agriculture tools for NISAR GCOV/GSLC/GUNW HDF5 and SAR GeoTIFFs. Areas in km² and acres.")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Args, Clone)]
struct Common {
    /// Polarisation: HH, HV, VV, VH (GCOV: HH -> HHHH layer)
    #[arg(long, default_value = "HH")]
    pol: String,
    /// NISAR frequency group: A (main, 10 m here) or B
    #[arg(long, default_value = "A")]
    freq: String,
    /// Read this dataset instead (full path, or a name such as unwrappedPhase, coherenceMagnitude, mask)
    #[arg(long)]
    dataset: Option<String>,
    /// Complex layers: power, abs, re, im, phase
    #[arg(long, default_value = "power")]
    part: String,
    /// Values are: power (linear), amplitude, db, raw. Default: power for backscatter, raw for --dataset other than a covariance term
    #[arg(long)]
    scale: Option<String>,
    /// Block size for multilooking (8 -> 80 m from 10 m)
    #[arg(long, default_value_t = 8)]
    looks: usize,
    /// How a block becomes one pixel: mean, nearest, mode (default mean; mode for masks)
    #[arg(long)]
    resample: Option<String>,
    /// Centre of a square area: LAT,LON
    #[arg(long, allow_hyphen_values = true)]
    center: Option<String>,
    /// Side of the square area in km (with --center)
    #[arg(long, default_value_t = 20.0)]
    km: f64,
    /// Area box: S,W,N,E in degrees (instead of --center)
    #[arg(long, allow_hyphen_values = true)]
    bbox: Option<String>,
    /// Drop pixels within this many output pixels of a swath edge (40 = engine full-scene rule)
    #[arg(long, default_value_t = 40)]
    edge: usize,
    /// auto threshold: a tile counts only if its dark class mean is below this (default: -15 dB co-pol, -22 dB cross-pol)
    #[arg(long, allow_hyphen_values = true)]
    dark_mean_db: Option<f32>,
    /// Terrain height GeoTIFF for the hill rule (repeat for several tiles), e.g. Copernicus GLO-30 from kit/get_dem.py
    #[arg(long = "dem", action = clap::ArgAction::Append)]
    dem: Vec<PathBuf>,
    /// With --dem: drop pixels steeper than this slope in percent (radar shadow / layover / fast-moving water on hills)
    #[arg(long, default_value_t = 7.0)]
    max_slope: f32,
    /// With --dem: drop pixels higher than this many metres above the nearest stream (HAND); dark pixels high above
    /// any river are usually shadow or dark dry land, not water. Off unless given
    #[arg(long)]
    max_hand: Option<f32>,
    /// HAND: a cell is a stream when at least this many km² drain through it
    #[arg(long, default_value_t = 1.0)]
    stream_km2: f64,
    /// Drop pixels the NISAR `mask` layer marks invalid (0 = made from partially focused radar samples, 255 = outside the swath)
    #[arg(long)]
    nisar_mask: bool,
    /// Output folder
    #[arg(long, default_value = "hydro_out")]
    out: PathBuf,
}

#[derive(Args, Clone)]
struct ViewArgs {
    /// Full path or name of the 2-D layer (see view-layers)
    #[arg(long)]
    dataset: String,
    /// For complex layers: power, abs, re, im, phase
    #[arg(long, default_value = "power")]
    part: String,
    /// Cache folder for overviews
    #[arg(long, default_value = "viewer_cache")]
    cache: PathBuf,
}

#[derive(Subcommand)]
enum Cmd {
    /// List everything in a file: product, dates, frequencies, layers, grid, bounds (HDF5 or GeoTIFF)
    Inspect {
        files: Vec<PathBuf>,
        /// Also list metadata datasets
        #[arg(long)]
        all: bool,
    },
    /// Export one layer to GeoTIFF + PNG + statistics (any 2-D dataset of any product)
    Export {
        file: PathBuf,
        #[command(flatten)]
        c: Common,
        /// Write dB (10 log10) instead of linear values
        #[arg(long)]
        db: bool,
        /// Multiply values by this (e.g. GUNW unwrapped phase to line-of-sight metres: -wavelength/(4*pi);
        /// L-band 1.257 GHz -0.01897, S-band 3.2 GHz -0.00746; check the sign convention in the product spec)
        #[arg(long, allow_hyphen_values = true)]
        mult: Option<f32>,
    },
    /// Open-water extent per date; with 2+ dates also water occurrence, permanent/seasonal water and changes
    Water {
        files: Vec<PathBuf>,
        #[command(flatten)]
        c: Common,
        /// Threshold: auto (Kittler-Illingworth on bimodal water-like 64 px tiles), otsu or ki (whole image), or a dB value (e.g. -15)
        #[arg(long, default_value = "auto", allow_hyphen_values = true)]
        thr: String,
        /// One threshold for all dates (from all dates pooled) instead of one per date
        #[arg(long)]
        common_thr: bool,
        /// Smallest water region kept, in output pixels
        #[arg(long, default_value_t = 8)]
        min_px: usize,
    },
    /// Change between two dates: dB difference, new/receded water, brightening/darkening land
    Change {
        before: PathBuf,
        after: PathBuf,
        #[command(flatten)]
        c: Common,
        /// Water threshold: auto (tiled Kittler-Illingworth), otsu, ki or a dB value
        #[arg(long, default_value = "auto", allow_hyphen_values = true)]
        thr: String,
        /// dB change counted as brightening / darkening of land
        #[arg(long, default_value_t = 3.0)]
        change_db: f32,
        /// Smallest region kept, in output pixels
        #[arg(long, default_value_t = 8)]
        min_px: usize,
    },
    /// Polarimetric indices of one date: HH, HV (VV) dB, HV/HH ratio, RVI, unsupervised classes
    Pol {
        /// One NISAR HDF5 (reads HH, HV and VV if present), or two GeoTIFFs: co-pol then cross-pol
        files: Vec<PathBuf>,
        #[command(flatten)]
        c: Common,
        /// Number of unsupervised classes (0 = none)
        #[arg(long, default_value_t = 6)]
        k: usize,
    },
    /// Time series of 2+ dates: temporal statistics, crop/land classes, flooded-then-growing
    /// (paddy-like) signature, relative soil-moisture index, per-date water
    Stack {
        files: Vec<PathBuf>,
        #[command(flatten)]
        c: Common,
        /// Also read this polarisation (e.g. HV) for cross-pol and RVI series
        #[arg(long)]
        pol2: Option<String>,
        /// Water threshold: auto (tiled Kittler-Illingworth), otsu, ki or a dB value
        #[arg(long, default_value = "auto", allow_hyphen_values = true)]
        thr: String,
        /// Rise in dB after a water date that marks the flooded-then-growing signature
        #[arg(long, default_value_t = 3.0)]
        rise_db: f32,
        /// Temporal standard deviation (dB) above which land counts as dynamic (crops, tillage)
        #[arg(long, default_value_t = 1.5)]
        dyn_db: f32,
        /// Number of unsupervised classes from the time series (0 = none)
        #[arg(long, default_value_t = 6)]
        k: usize,
        /// Smallest region kept, in output pixels
        #[arg(long, default_value_t = 8)]
        min_px: usize,
    },
    /// Flood depth in metres from a water map and terrain heights (FwDET method: water level = terrain height at the flood edge)
    Depth {
        /// Water map GeoTIFF: nisar_hydro water_<date>.tif, or the NISAR Pro engine's *_flood_class.tif
        water: PathBuf,
        /// Terrain height GeoTIFF (repeat for several tiles), e.g. Copernicus GLO-30 from kit/get_dem.py
        #[arg(long = "dem", action = clap::ArgAction::Append, required = true)]
        dem: Vec<PathBuf>,
        /// Map values that are the water to measure (default: 1; engine class map: 2,3,4 = flood extent)
        #[arg(long)]
        water_values: Option<String>,
        /// Map values that are other water, not land, so not a flood edge (default: none; engine class map: 1 = stable water)
        #[arg(long)]
        other_water: Option<String>,
        /// No depth where the terrain is steeper than this slope in percent
        #[arg(long, default_value_t = 7.0)]
        max_slope: f32,
        /// Average the water level over (2*smooth+1)^2 pixels
        #[arg(long, default_value_t = 3)]
        smooth: usize,
        #[arg(long, default_value = "hydro_out")]
        out: PathBuf,
    },
    /// Terrain tiles for 3D maps (Terrarium PNG, Web Mercator z/x/y, as MapLibre raster-dem reads) from DEM GeoTIFFs
    Terrain {
        /// DEM GeoTIFF in EPSG:4326 (repeat per tile), e.g. Copernicus GLO-30 from kit/get_dem.py
        #[arg(long = "dem", action = clap::ArgAction::Append, required = true)]
        dem: Vec<PathBuf>,
        /// Box to cover: S,W,N,E in degrees (default: all the DEM tiles)
        #[arg(long, allow_hyphen_values = true)]
        bbox: Option<String>,
        /// Zoom levels, e.g. 6-11 (11 is about 70 m per pixel at 25 degrees N)
        #[arg(long, default_value = "6-11")]
        zoom: String,
        #[arg(long, default_value = "terrain")]
        out: PathBuf,
    },
    /// Height Above Nearest Drainage from a DEM on the grid of a NISAR file or GeoTIFF: flood-prone
    /// low ground, streams, upstream area (no radar needed)
    Hand {
        /// NISAR HDF5 or GeoTIFF that sets the grid (its pixels are not read); --looks, --center/--bbox apply
        file: PathBuf,
        #[command(flatten)]
        c: Common,
    },
    /// Map classes (e.g. forest types) with a random forest trained on a reference class map. Training
    /// pixels come only from the light squares of a chessboard; agreement with the reference is
    /// measured only on the dark squares
    Forest {
        /// NISAR GCOV HDF5 files on one grid (e.g. L-band and S-band of the same date). HH, HV
        /// (and VV, VH when present) are read from each
        files: Vec<PathBuf>,
        #[command(flatten)]
        c: Common,
        /// Reference class map GeoTIFF (codes 0-254; its nodata value is skipped); any UTM zone or EPSG:4326
        #[arg(long)]
        labels: PathBuf,
        /// Class names: CSV with the code in the first column and the name in the last
        #[arg(long)]
        names: Option<PathBuf>,
        /// Classes to map, e.g. 5,14,16 (default: every code with at least --min-class-px pixels, minus --ignore)
        #[arg(long)]
        classes: Option<String>,
        /// Codes that are not classes (background)
        #[arg(long, default_value = "0")]
        ignore: String,
        /// Smallest class kept by default, in output pixels
        #[arg(long, default_value_t = 2000)]
        min_class_px: usize,
        /// Window sizes in pixels for the features; 1 = the pixel itself (e.g. 1,3,7,15,31)
        #[arg(long, default_value = "7")]
        scales: String,
        /// Chessboard square side in km
        #[arg(long, default_value_t = 5.0)]
        square_km: f64,
        /// Training pixels per class at most (random, from light squares)
        #[arg(long, default_value_t = 3000)]
        per_class: usize,
        #[arg(long, default_value_t = 300)]
        trees: usize,
        #[arg(long, default_value_t = 2)]
        min_leaf: usize,
        /// Average class probabilities over about this many pixels (three box passes; 0 = off).
        /// Training pixels are left out of the averaging
        #[arg(long, default_value_t = 0)]
        smooth: usize,
        /// Map every valid pixel, not only where the reference map has a class
        #[arg(long)]
        map_all: bool,
        #[arg(long, default_value_t = 0)]
        seed: u64,
    },
    /// Viewer: the 2-D layers of a NISAR file, as JSON
    ViewLayers { file: PathBuf },
    /// Viewer: prepare one layer (overview + statistics, cached once) and print it as JSON
    ViewPrep {
        file: PathBuf,
        #[command(flatten)]
        v: ViewArgs,
    },
    /// Viewer: one 256 x 256 tile of raw float32 values (little-endian, NaN = no data) to stdout or --out
    ViewTile {
        file: PathBuf,
        #[command(flatten)]
        v: ViewArgs,
        #[arg(long, default_value_t = 0)]
        level: u32,
        #[arg(long)]
        tx: usize,
        #[arg(long)]
        ty: usize,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Viewer: export a window of a layer at a level as GeoTIFF (float32), PNG or JPEG
    ViewExport {
        file: PathBuf,
        #[command(flatten)]
        v: ViewArgs,
        #[arg(long, default_value_t = 0)]
        level: u32,
        /// Source pixels r0,r1,c0,c1 (default: whole layer)
        #[arg(long)]
        window: Option<String>,
        /// png, jpg or tif
        #[arg(long, default_value = "tif")]
        format: String,
        #[arg(long)]
        out: PathBuf,
        /// Write dB (10 log10) values / stretch in dB
        #[arg(long)]
        db: bool,
        /// Colour stretch for PNG/JPEG (default 2-98 % of the window)
        #[arg(long, allow_hyphen_values = true)]
        lo: Option<f32>,
        #[arg(long, allow_hyphen_values = true)]
        hi: Option<f32>,
        /// grey, heat, viridis, phase
        #[arg(long, default_value = "grey")]
        cmap: String,
    },
    /// InSAR: what a NISAR file is (product, track, frame, dates) and its InSAR layers, as JSON
    InsarInspect { file: PathBuf },
    /// InSAR deformation from a NASA GUNW: line-of-sight change in mm (+ toward the satellite),
    /// ionosphere screen subtracted, low coherence and unreliable components masked, one reference point
    InsarDeform {
        gunw: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        pol: Option<String>,
        #[arg(long, default_value = "A")]
        freq: String,
        /// Pixels below this coherence are masked (chosen by us; see the report)
        #[arg(long, default_value_t = 0.3)]
        min_coherence: f32,
        /// Do not subtract the GUNW ionosphere phase screen
        #[arg(long)]
        no_iono: bool,
        /// Mask pixels whose ionosphere uncertainty (radians) is above this
        #[arg(long)]
        max_iono_uncertainty: Option<f32>,
        /// Reference point lat,lon (default: most coherent 9 x 9 window of the largest component)
        #[arg(long = "ref", allow_hyphen_values = true)]
        reference: Option<String>,
        /// Keep every connected component (each referenced to its own median)
        #[arg(long)]
        all_components: bool,
        /// Wavelength in metres when the file has no centerFrequency
        #[arg(long)]
        wavelength: Option<f64>,
        /// Report the change at this lat,lon (median of a 3 x 3 window), e.g. a dam
        #[arg(long, allow_hyphen_values = true)]
        probe: Option<String>,
    },
    /// InSAR: quantum phase unwrapping of one tiny GUNW patch (QUBO; exact, simulated bifurcation, QAOA, NASA, classical path) + OpenQASM files
    InsarQaoa {
        gunw: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        pol: Option<String>,
        #[arg(long, default_value = "A")]
        freq: String,
        /// Look for the patch nearest this lat,lon (default: most coherent usable patch)
        #[arg(long, allow_hyphen_values = true)]
        near: Option<String>,
        /// Patch side in pixels (2 = 6 qubits, 3 = 16 qubits)
        #[arg(long, default_value_t = 3)]
        size: usize,
        /// QAOA depths 1..=p
        #[arg(long, default_value_t = 3)]
        p: usize,
        #[arg(long, default_value_t = 0.7)]
        min_coherence: f32,
    },
    /// InSAR: interferogram + coherence from two GSLC files in one streaming pass (small memory)
    InsarIfg {
        reference: PathBuf,
        secondary: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value = "HH")]
        pol: String,
        #[arg(long, default_value = "A")]
        freq: String,
        /// Looks as ROWSxCOLS (4x4 on 5 m GSLC = 20 m, the GUNW wrapped spacing)
        #[arg(long, default_value = "4x4")]
        looks: String,
        /// Area south,west,north,east in degrees (default: whole overlap)
        #[arg(long, allow_hyphen_values = true)]
        bbox: Option<String>,
        #[arg(long, default_value_t = 4096)]
        tile_cols: usize,
        #[arg(long, default_value_t = 512)]
        strip_rows: usize,
        /// Minimum share of valid pixels in a look cell
        #[arg(long, default_value_t = 0.5)]
        min_valid: f32,
    },
    /// InSAR: compare an interferogram folder (insar-ifg) with NASA's GUNW of the same pair
    InsarCompare {
        dir: PathBuf,
        gunw: PathBuf,
        #[arg(long)]
        pol: Option<String>,
        #[arg(long, default_value_t = 0.3)]
        min_coherence: f32,
    },
    /// Quantum demo: a tiny patch of the flood change as an Ising/QUBO problem, solved by brute force,
    /// simulated bifurcation and QAOA (exact statevector simulation), with the OpenQASM circuit for IBM Quantum
    Qaoa {
        before: PathBuf,
        after: PathBuf,
        #[command(flatten)]
        c: Common,
        /// Patch rows (pixels)
        #[arg(long, default_value_t = 3)]
        rows: usize,
        /// Patch columns (pixels); rows x cols = qubits, at most 20
        #[arg(long, default_value_t = 4)]
        cols: usize,
        /// Deepest QAOA layer count p (every depth from 1 is reported)
        #[arg(long, default_value_t = 3)]
        p: usize,
        /// Neighbour coupling J (same as the flood engine --method ising)
        #[arg(long, default_value_t = 0.5)]
        coupling: f64,
        /// Seed threshold in dB (default: the band's flood-engine seed, capped at its minimum change)
        #[arg(long, allow_hyphen_values = true)]
        seed_db: Option<f32>,
        /// Growth threshold in dB (default: the band's flood-engine value)
        #[arg(long, allow_hyphen_values = true)]
        growth_db: Option<f32>,
        /// Simulated measurements of the final circuit
        #[arg(long, default_value_t = 1024)]
        shots: usize,
        /// Patch top-left as ROW,COL in the read area (default: chosen automatically)
        #[arg(long)]
        at: Option<String>,
        /// Fields from: engine (seed/growth thresholds, as --method ising) or otsu (Otsu threshold of the
        /// area's change, +-1 at the two class means: Otsu alone = the J = 0 answer of this model)
        #[arg(long, default_value = "engine")]
        model: String,
    },
    /// Area per class or statistics of a raster inside polygons (GeoJSON) or a box
    Zonal {
        raster: PathBuf,
        /// GeoJSON with Polygon/MultiPolygon features in lon/lat (e.g. districts)
        #[arg(long)]
        geojson: Option<PathBuf>,
        /// Box S,W,N,E
        #[arg(long, allow_hyphen_values = true)]
        bbox: Option<String>,
        /// Treat values as classes (default: automatic for integer rasters)
        #[arg(long)]
        classes: bool,
        #[arg(long, default_value = "hydro_out")]
        out: PathBuf,
    },
}

fn main() {
    // Windows shells (cmd, PowerShell) do not expand `*.h5` for programs, so we do it here.
    let cli = Cli::parse_from(expand_wildcards(std::env::args_os()));
    let t = Instant::now();
    let r = match cli.cmd {
        Cmd::Inspect { files, all } => inspect(&files, all),
        Cmd::Export { file, c, db, mult } => export(&file, &c, db, mult),
        Cmd::Water { files, c, thr, common_thr, min_px } => water(&files, &c, &thr, common_thr, min_px),
        Cmd::Change { before, after, c, thr, change_db, min_px } => change(&before, &after, &c, &thr, change_db, min_px),
        Cmd::Pol { files, c, k } => pol(&files, &c, k),
        Cmd::Stack { files, c, pol2, thr, rise_db, dyn_db, k, min_px } => stack(&files, &c, pol2.as_deref(), &thr, rise_db, dyn_db, k, min_px),
        Cmd::Depth { water, dem, water_values, other_water, max_slope, smooth, out } => depth(&water, &dem, water_values.as_deref(), other_water.as_deref(), max_slope, smooth, &out),
        Cmd::Hand { file, c } => hand_cmd(&file, &c),
        Cmd::Terrain { dem, bbox, zoom, out } => terrain_cmd(&dem, bbox.as_deref(), &zoom, &out),
        Cmd::Forest { files, c, labels, names, classes, ignore, min_class_px, scales, square_km, per_class, trees, min_leaf, smooth, map_all, seed } => {
            forest_cmd(&files, &c, &ForestOpts { labels, names, classes, ignore, min_class_px, scales, square_km, per_class, trees, min_leaf, smooth, map_all, seed })
        }
        Cmd::ViewLayers { file } => view::layers(&file).map(|v| println!("{v}")),
        Cmd::ViewPrep { file, v } => view::Layer::open(&file, &v.dataset, &v.part, &v.cache).and_then(|mut l| l.prep(&file)).map(|m| println!("{m}")),
        Cmd::ViewTile { file, v, level, tx, ty, out } => view_tile(&file, &v, level, tx, ty, out.as_deref()),
        Cmd::ViewExport { file, v, level, window, format, out, db, lo, hi, cmap } => (|| {
            let w = window.as_deref().map(view::parse_window).transpose()?;
            let mut l = view::Layer::open(&file, &v.dataset, &v.part, &v.cache)?;
            let r = l.export(level, w, &format, &out, db, lo, hi, &cmap)?;
            println!("{r}");
            Ok(())
        })(),
        Cmd::InsarInspect { file } => gunw::inspect(&file).map(|v| println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default())),
        Cmd::InsarDeform { gunw: f, out, pol, freq, min_coherence, no_iono, max_iono_uncertainty, reference, all_components, wavelength, probe } => (|| {
            let reference = reference.as_deref().map(parse_latlon).transpose()?;
            let probe = probe.as_deref().map(parse_latlon).transpose()?;
            let o = gunw::DeformOpts { freq, pol, min_coherence, iono: !no_iono, max_iono_uncertainty, reference, all_components, wavelength, probe, out };
            let r = gunw::deform(&f, &o)?;
            println!("{}", serde_json::to_string_pretty(&r)?);
            Ok(())
        })(),
        Cmd::InsarQaoa { gunw: f, out, pol, freq, near, size, p, min_coherence } => (|| {
            let near = near.as_deref().map(parse_latlon).transpose()?;
            if !(1..=6).contains(&p) {
                bail!("--p must be 1 to 6");
            }
            let o = qunwrap::QOpts { freq, pol, near, size, p_max: p, min_coherence, out };
            let r = qunwrap::run(&f, &o)?;
            println!("{}", serde_json::to_string_pretty(&r)?);
            Ok(())
        })(),
        Cmd::InsarIfg { reference, secondary, out, pol, freq, looks, bbox, tile_cols, strip_rows, min_valid } => (|| {
            let (a, b) = looks.split_once(['x', 'X']).context("--looks ROWSxCOLS, e.g. 4x4")?;
            let looks = (a.trim().parse::<usize>()?, b.trim().parse::<usize>()?);
            let bbox = bbox.as_deref().map(parse_bbox).transpose()?;
            let o = ifg::IfgOpts { freq, pol, looks, bbox, tile_cols, strip_rows, min_valid, out };
            let r = ifg::interferogram(&reference, &secondary, &o)?;
            println!("{}", serde_json::to_string_pretty(&r)?);
            Ok(())
        })(),
        Cmd::InsarCompare { dir, gunw: f, pol, min_coherence } => ifg::compare_gunw(&dir, &f, pol.as_deref(), min_coherence).map(|v| println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default())),
        Cmd::Qaoa { before, after, c, rows, cols, p, coupling, seed_db, growth_db, shots, at, model } => {
            qaoa_cmd(&before, &after, &c, rows, cols, p, coupling, seed_db, growth_db, shots, at.as_deref(), &model)
        }
        Cmd::Zonal { raster, geojson, bbox, classes, out } => zonal(&raster, geojson.as_deref(), bbox.as_deref(), classes, &out),
    };
    match r {
        Ok(()) => eprintln!("done in {:.1} s", t.elapsed().as_secs_f64()),
        Err(e) => {
            eprintln!("error: {e:#}");
            std::process::exit(1);
        }
    }
}

// ───────────────────────────── viewer ─────────────────────────────

fn view_tile(file: &Path, v: &ViewArgs, level: u32, tx: usize, ty: usize, out: Option<&Path>) -> Result<()> {
    let mut l = view::Layer::open(file, &v.dataset, &v.part, &v.cache)?;
    let t = l.tile(level, tx, ty)?;
    let bytes: Vec<u8> = t.iter().flat_map(|x| x.to_le_bytes()).collect();
    match out {
        Some(p) => std::fs::write(p, &bytes)?,
        None => {
            let mut so = std::io::stdout().lock();
            so.write_all(&bytes)?;
            so.flush()?;
        }
    }
    Ok(())
}

// ───────────────────────────── wildcards ─────────────────────────────

/// `D:\data\*.h5` or `dem/*.tif` -> the matching files, sorted. Only the file-name part may hold
/// `*` or `?`. Options (`-x`) and arguments with no match are passed on unchanged, so a typo still
/// gives the usual "not found" error. On Linux/macOS the shell has already expanded them.
fn expand_wildcards(args: impl Iterator<Item = std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    let mut out = Vec::new();
    for a in args {
        let s = a.to_string_lossy().to_string();
        let path = Path::new(&s);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if s.starts_with('-') || !(name.contains('*') || name.contains('?')) {
            out.push(a);
            continue;
        }
        let dir = match path.parent() {
            Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let mut hits: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter(|e| wildcard_match(&name.to_lowercase(), &e.file_name().to_string_lossy().to_lowercase()))
                    .map(|e| dir.join(e.file_name()))
                    .collect()
            })
            .unwrap_or_default();
        hits.sort();
        if hits.is_empty() {
            out.push(a);
        } else {
            out.extend(hits.into_iter().map(|p| p.into_os_string()));
        }
    }
    out
}

/// `*` = any run of characters, `?` = one character (case already folded by the caller).
fn wildcard_match(pat: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pat.chars().collect(), name.chars().collect());
    let (mut i, mut j, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while j < n.len() {
        if i < p.len() && (p[i] == '?' || p[i] == n[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(si) = star {
            i = si + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == '*' {
        i += 1;
    }
    i == p.len()
}

#[cfg(test)]
mod wildcard_tests {
    use super::*;

    #[test]
    fn wildcard_patterns() {
        assert!(wildcard_match("*.h5", "nisar_l2_pr_gcov_030.h5"));
        assert!(!wildcard_match("*.h5", "water.tif"));
        assert!(wildcard_match("copernicus_dsm_*_dem.tif", "copernicus_dsm_cog_10_n25_00_e086_00_dem.tif"));
        assert!(wildcard_match("water_2026091?.tif", "water_20260912.tif"));
        assert!(!wildcard_match("water_2026091?.tif", "water_202609123.tif"));
    }

    #[test]
    fn expands_files_and_keeps_options() {
        let dir = std::env::temp_dir().join(format!("nh_wild_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["b.h5", "a.h5", "c.tif"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let pat = dir.join("*.h5");
        let args = ["nisar_hydro", "inspect", "--out", "x*", pat.to_str().unwrap(), "nomatch_*.h5"];
        let out: Vec<String> = expand_wildcards(args.iter().map(std::ffi::OsString::from))
            .into_iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert_eq!(out[..4], ["nisar_hydro", "inspect", "--out", "x*"]);
        assert_eq!(out[4], dir.join("a.h5").to_string_lossy());
        assert_eq!(out[5], dir.join("b.h5").to_string_lossy());
        assert_eq!(out[6], "nomatch_*.h5");
        std::fs::remove_dir_all(&dir).ok();
    }
}

// ───────────────────────────── helpers ─────────────────────────────

fn pick(c: &Common, pol: &str) -> Result<Pick> {
    Ok(Pick { dataset: c.dataset.clone(), pol: pol.to_string(), freq: c.freq.clone(), part: Part::parse(&c.part)? })
}

fn scale_of(c: &Common) -> Result<Scale> {
    if let Some(s) = &c.scale {
        return Scale::parse(s);
    }
    // real part, imaginary part and phase can be negative: never drop them as invalid power
    if matches!(Part::parse(&c.part)?, Part::Re | Part::Im | Part::Phase) {
        return Ok(Scale::Raw);
    }
    match &c.dataset {
        Some(d) => {
            let name = d.rsplit('/').next().unwrap_or(d);
            let cov = name.len() == 4 && name.chars().all(|ch| "HVRL".contains(ch));
            Ok(if cov || name == "HH" || name == "HV" || name == "VV" || name == "VH" { Scale::Power } else { Scale::Raw })
        }
        None => Ok(Scale::Power),
    }
}

fn resample_of(c: &Common) -> Result<Resample> {
    match &c.resample {
        Some(r) => Resample::parse(r),
        None => Ok(match &c.dataset {
            Some(d) if d.to_lowercase().contains("mask") => Resample::Mode,
            _ => Resample::Mean,
        }),
    }
}

fn open_all(files: &[PathBuf], p: &Pick) -> Result<Vec<Input>> {
    if files.is_empty() {
        bail!("give at least one file");
    }
    files.iter().map(|f| Input::open(f, p).with_context(|| format!("{}", f.display()))).collect()
}

fn area_arg(c: &Common) -> Result<Area> {
    Area::parse(c.center.as_deref(), c.km, c.bbox.as_deref())
}

fn valid(a: &Array2<f32>) -> Array2<bool> {
    a.mapv(|v| v.is_finite())
}

fn and_all(ms: &[Array2<bool>]) -> Array2<bool> {
    let mut m = ms[0].clone();
    for x in &ms[1..] {
        Zip::from(&mut m).and(x).for_each(|a, &b| *a = *a && b);
    }
    m
}

fn mkdir(p: &Path) -> Result<()> {
    std::fs::create_dir_all(p).with_context(|| format!("cannot create {}", p.display()))
}

fn save_json(p: &Path, v: &Value) -> Result<()> {
    std::fs::write(p, serde_json::to_string_pretty(v)?)?;
    Ok(())
}

fn grid_json(g: &Grid) -> Value {
    json!({"epsg": g.epsg, "x_ul": g.x_ul, "y_ul": g.y_ul, "dx_m": g.dx, "dy_m": g.dy, "rows": g.rows, "cols": g.cols,
           "bounds_s_w_n_e": g.bounds_latlon()})
}

fn inputs_json(inputs: &[Input]) -> Value {
    Value::Array(inputs.iter().map(|i| json!({"file": i.path.display().to_string(), "date": i.date, "layer": i.label, "type": i.elem_name()})).collect())
}

fn a_json(a: &AreaKm2) -> Value {
    json!({"km2": round2(a.km2), "acres": a.acres.round(), "pixels": a.pixels})
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn fmt_date(d: &str) -> String {
    if d.len() == 8 && d.chars().all(|c| c.is_ascii_digit()) {
        format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..])
    } else {
        d.to_string()
    }
}

/// Blue water / grey land / transparent nodata.
const WATER_PAL: &[(u8, [u8; 4])] = &[(1, [47, 90, 166, 255]), (0, [110, 110, 110, 120])];

fn mask_u8(m: &Array2<bool>, v: &Array2<bool>) -> Array2<u8> {
    let mut o = Array2::<u8>::from_elem(m.dim(), 255);
    Zip::from(&mut o).and(m).and(v).for_each(|o, &w, &ok| {
        if ok {
            *o = w as u8
        }
    });
    o
}

/// Parse --thr and fill the auto rule's dark-class limit for the polarisation.
fn rule_of(thr: &str, c: &Common) -> Result<ThrRule> {
    Ok(match ThrRule::parse(thr)? {
        ThrRule::Tiled { .. } => {
            let cross = matches!(c.pol.to_ascii_uppercase().as_str(), "HV" | "VH" | "HVHV" | "VHVH");
            ThrRule::Tiled { dark_mean_max_db: c.dark_mean_db.unwrap_or(if cross { -22.0 } else { -15.0 }) }
        }
        r => r,
    })
}

fn edge_valid(v: &Array2<bool>, c: &Common) -> Array2<bool> {
    algo::cut_edge(v, c.edge)
}

/// Hill rule (--dem, --max-slope) and NISAR mask (--nisar-mask): removes pixels from `joint`, writes
/// slope_pct.tif, returns what was removed (for the summary JSON).
fn terrain_rules(c: &Common, files: &[PathBuf], inputs: &[Input], plan: &raster::Plan, joint: &mut Array2<bool>) -> Result<Value> {
    let g = plan.grid;
    let mut out = json!({});
    if c.nisar_mask {
        let p = Pick { dataset: Some("mask".into()), pol: c.pol.clone(), freq: c.freq.clone(), part: Part::Power };
        let mut ms = Vec::new();
        for (f, inp) in files.iter().zip(inputs) {
            if raster::is_tif(f) {
                eprintln!("  --nisar-mask: {} is a GeoTIFF, no NISAR mask, skipped", f.display());
                continue;
            }
            let m = Input::open(f, &p).with_context(|| format!("mask layer of {}", f.display()))?;
            if m.native != inp.native {
                bail!("mask layer of {} is on a different grid from the data", f.display());
            }
            ms.push(m);
        }
        if !ms.is_empty() {
            let sub = raster::Plan { grid: g, look: plan.look, starts: plan.starts[..ms.len()].to_vec() };
            let vals = raster::read_all(&mut ms, &sub, Scale::Raw, Resample::Mode)?;
            let before = joint.clone();
            for v in &vals {
                Zip::from(&mut *joint).and(v).for_each(|j, &x| *j = *j && x.is_finite() && x != 0.0 && x != 255.0);
            }
            let dropped = area_of(&Zip::from(&before).and(&*joint).map_collect(|&a, &b| a && !b), &g);
            println!("NISAR mask (majority of each block is 0 or 255) removed {}", dropped.text());
            out["nisar_mask"] = json!({"removed": a_json(&dropped), "rule": "majority of the multilook block has mask 0 (partially focused samples) or 255 (outside the swath)"});
        }
    }
    if c.max_hand.is_some() && c.dem.is_empty() {
        bail!("--max-hand needs --dem");
    }
    if !c.dem.is_empty() {
        let dem = raster::dem_on_grid(&c.dem, &g)?;
        if let Some(mh) = c.max_hand {
            let hd = algo::hand(&dem, &g, c.stream_km2);
            write_tif_f32(&c.out.join("hand_m.tif"), &hd.hand, &g)?;
            let before = joint.clone();
            Zip::from(&mut *joint).and(&hd.hand).for_each(|j, &v| *j = *j && !(v > mh));
            let dropped = area_of(&Zip::from(&before).and(&*joint).map_collect(|&a, &b| a && !b), &g);
            println!("HAND rule: more than {mh} m above the nearest stream removed {}", dropped.text());
            out["hand_rule"] = json!({"max_hand_m": mh, "stream_km2": c.stream_km2, "removed": a_json(&dropped)});
        }
        let slope = algo::slope_pct(&dem, &g);
        write_tif_f32(&c.out.join("slope_pct.tif"), &slope, &g)?;
        let before = joint.clone();
        Zip::from(&mut *joint).and(&slope).for_each(|j, &s| *j = *j && !(s > c.max_slope));
        let dropped = area_of(&Zip::from(&before).and(&*joint).map_collect(|&a, &b| a && !b), &g);
        let no_dem = area_of(&Zip::from(&before).and(&slope).map_collect(|&a, &s| a && !s.is_finite()), &g);
        println!("hill rule: slope > {}% removed {} (no DEM for {})", c.max_slope, dropped.text(), no_dem.text());
        out["hill_rule"] = json!({"max_slope_pct": c.max_slope, "removed": a_json(&dropped), "no_dem": a_json(&no_dem),
            "dem": c.dem.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            "note": "Slope from the DEM sampled at the output pixel centres. Steep pixels can be radar shadow or layover; they are left out, not called land."});
    }
    Ok(out)
}

// ───────────────────────────── inspect ─────────────────────────────

fn inspect(files: &[PathBuf], all: bool) -> Result<()> {
    for f in files {
        println!("━━ {}", f.display());
        if let Ok(md) = std::fs::metadata(f) {
            println!("size            {:.2} GB", md.len() as f64 / 1e9);
        }
        if raster::is_tif(f) {
            let i = raster::tif_info(f)?;
            let g = i.grid;
            println!("type            GeoTIFF, {} band(s), {}", i.bands, i.sample);
            println!("grid            {} x {} px, {} x {} {}, EPSG:{}", g.cols, g.rows, g.dx, g.dy, if g.epsg == 4326 { "deg" } else { "m" }, g.epsg);
            println!("upper left      {:.3}, {:.3}", g.x_ul, g.y_ul);
            println!("nodata          {:?}", i.nodata);
            if let Some(b) = g.bounds_latlon() {
                println!("lat {:.4} .. {:.4}, lon {:.4} .. {:.4}", b[0], b[2], b[1], b[3]);
            }
            println!("date (name)     {}", h5::acquisition_date(None, f));
            continue;
        }
        let h = H5::open(f)?;
        match h5::product_info(&h) {
            Some(p) => {
                println!("product         {} {} ({})", p.instrument, p.product, p.frequencies.join(", "));
                let id = format!("/science/{}/identification", p.instrument);
                for k in [
                    "productType", "radarBand", "missionId", "trackNumber", "frameNumber", "orbitPassDirection", "lookDirection",
                    "zeroDopplerStartTime", "zeroDopplerEndTime", "listOfFrequencies", "processingType", "productVersion",
                    "isFullFrame", "isGeocoded", "granuleId",
                ] {
                    if let Some(v) = h.read_text(&format!("{id}/{k}")) {
                        println!("  {k:<22}{v}");
                    }
                }
                if let Some(poly) = h.read_text(&format!("{id}/boundingPolygon")) {
                    // WKT "POLYGON ((lon lat [h], ...))": vertices split by commas, 2 or 3 numbers each
                    let inner = poly.replace("POLYGON", "").replace(['(', ')'], "");
                    let (mut lons, mut lats) = (Vec::new(), Vec::new());
                    for v in inner.split(',') {
                        let n: Vec<f64> = v.split_whitespace().filter_map(|t| t.parse::<f64>().ok()).collect();
                        if n.len() >= 2 {
                            lons.push(n[0]);
                            lats.push(n[1]);
                        }
                    }
                    if !lats.is_empty() {
                        println!(
                            "  coverage              lat {:.4} .. {:.4}, lon {:.4} .. {:.4}",
                            lats.iter().cloned().fold(f64::MAX, f64::min),
                            lats.iter().cloned().fold(f64::MIN, f64::max),
                            lons.iter().cloned().fold(f64::MAX, f64::min),
                            lons.iter().cloned().fold(f64::MIN, f64::max)
                        );
                    }
                }
                for fr in &p.frequencies {
                    let base = format!("/science/{}/{}/grids/{fr}", p.instrument, p.product);
                    let terms = h.read_text(&format!("{base}/listOfCovarianceTerms")).or_else(|| h.read_text(&format!("{base}/listOfPolarizations")));
                    println!("  {fr}: layers {}", terms.unwrap_or_else(|| "?".into()));
                }
            }
            None => println!("product         not a NISAR L1/L2 layout; layers below can still be read with --dataset"),
        }
        println!("2-D layers (read with --dataset NAME or path):");
        for n in h.tree() {
            if !all && (n.path.contains("/metadata/") || n.shape.len() != 2) {
                continue;
            }
            let shape: Vec<String> = n.shape.iter().map(|x| x.to_string()).collect();
            let mut line = format!("  {:<78} {:>13} {:<10} {}", n.path, shape.join("x"), n.dtype, n.layout);
            if n.shape.len() == 2 {
                if let Some(g) = h5::dataset_grid(&h, &n.path, n.shape[0], n.shape[1]) {
                    line.push_str(&format!("  {}{} EPSG:{}", g.dx.abs(), if g.epsg == Some(4326) { "°" } else { "m" }, g.epsg.map(|e| e.to_string()).unwrap_or("?".into())));
                }
            }
            println!("{line}");
        }
        println!("date            {}", h5::acquisition_date(Some(&h), f));
    }
    Ok(())
}

// ───────────────────────────── export ─────────────────────────────

fn export(file: &Path, c: &Common, db: bool, mult: Option<f32>) -> Result<()> {
    mkdir(&c.out)?;
    let p = pick(c, &c.pol)?;
    let mut inputs = open_all(&[file.to_path_buf()], &p)?;
    let plan = raster::plan(&inputs, c.looks, area_arg(c)?)?;
    let scale = scale_of(c)?;
    let mut a = raster::read_all(&mut inputs, &plan, scale, resample_of(c)?)?.remove(0);
    if let Some(m) = mult {
        a.mapv_inplace(|v| v * m);
    }
    let g = plan.grid;
    let name = inputs[0].label.split_whitespace().last().unwrap_or("layer").to_string();
    let out_a = if db { to_db(&a) } else { a };
    let base = c.out.join(format!("{}_{}{}", inputs[0].date, name, if db { "_db" } else { "" }));
    write_tif_f32(&base.with_extension("tif"), &out_a, &g)?;
    let pr = algo::percentiles(&out_a, &[0.0, 2.0, 50.0, 98.0, 100.0]);
    if db || (scale != Scale::Raw && mult.is_none()) {
        png_db(&base.with_extension("png"), &if db { out_a.clone() } else { to_db(&out_a) })?;
    } else {
        png_ramp(&base.with_extension("png"), &out_a, pr[1] as f32, pr[3] as f32, &[(0.0, [68, 1, 84]), (0.5, [33, 145, 140]), (1.0, [253, 231, 37])])?;
    }
    let v = valid(&out_a);
    let va = area_of(&v, &g);
    let mean = out_a.iter().filter(|x| x.is_finite()).map(|x| *x as f64).sum::<f64>() / va.pixels.max(1) as f64;
    println!("{} {} -> {}", inputs[0].date, inputs[0].label, base.with_extension("tif").display());
    println!("grid {} x {} at {} {}, EPSG:{}", g.cols, g.rows, g.dx, if g.geographic() { "deg" } else { "m" }, g.epsg);
    println!("valid {}", va.text());
    println!("min {:.4}  p2 {:.4}  median {:.4}  p98 {:.4}  max {:.4}  mean {:.4}{}", pr[0], pr[1], pr[2], pr[3], pr[4], mean, if db { " dB" } else { "" });
    save_json(
        &base.with_extension("json"),
        &json!({"input": inputs_json(&inputs), "grid": grid_json(&g), "scale": format!("{scale:?}"), "db": db, "multiplied_by": mult, "looks": c.looks,
                "valid": a_json(&va), "min": pr[0], "p2": pr[1], "median": pr[2], "p98": pr[3], "max": pr[4], "mean": mean}),
    )?;
    Ok(())
}

// ───────────────────────────── water ─────────────────────────────

fn water(files: &[PathBuf], c: &Common, thr: &str, common_thr: bool, min_px: usize) -> Result<()> {
    mkdir(&c.out)?;
    let p = pick(c, &c.pol)?;
    let mut inputs = open_all(files, &p)?;
    let plan = raster::plan(&inputs, c.looks, area_arg(c)?)?;
    let g = plan.grid;
    let lin = raster::read_all(&mut inputs, &plan, scale_of(c)?, resample_of(c)?)?;
    let dbs: Vec<Array2<f32>> = lin.iter().map(to_db).collect();
    let vs: Vec<Array2<bool>> = dbs.iter().map(valid).collect();
    let mut joint = edge_valid(&and_all(&vs), c);
    let terrain = terrain_rules(c, files, &inputs, &plan, &mut joint)?;
    let n = inputs.len();
    let mut rule = rule_of(thr, c)?;
    if common_thr && !matches!(rule, ThrRule::Fixed(_)) {
        let t = match rule {
            ThrRule::Tiled { dark_mean_max_db } => {
                // median of the per-date tiled thresholds
                let mut ts: Vec<f32> = dbs.iter().filter_map(|d| algo::tiled_threshold(&algo::median3(d), &joint, 64, dark_mean_max_db).map(|x| x.0)).collect();
                ts.sort_by(|a, b| a.total_cmp(b));
                *ts.get(ts.len() / 2).context("no bimodal water tiles on any date; give --thr")?
            }
            _ => {
                let pooled: Vec<f32> = dbs.iter().flat_map(|d| algo::median3(d).into_iter().zip(joint.iter()).filter(|(_, ok)| **ok).map(|(v, _)| v).collect::<Vec<_>>()).collect();
                let pooled = algo::trim_tails(&pooled, algo::TRIM_PCT);
                match rule {
                    ThrRule::Ki => algo::kittler_illingworth(&pooled, -40.0, 10.0, 500),
                    _ => algo::otsu(&pooled, -40.0, 10.0, 500),
                }
                .context("pooled threshold failed")?
            }
        };
        eprintln!("  common threshold for all dates: {t:.2} dB");
        rule = ThrRule::Fixed(t);
    }
    let mut masks = Vec::new();
    let mut rows = Vec::new();
    println!("water, {} ({}), {} looks -> {} m pixels, valid on all dates {}", c.pol, inputs[0].label, c.looks, g.dx, area_of(&joint, &g).text());
    println!("{:<12} {:>9} {:>8} {:>26} {:>8}", "date", "thr dB", "Ashman", "water", "share");
    for (i, db) in dbs.iter().enumerate() {
        let (m, r) = algo::water_mask(db, &joint, rule, min_px, &g);
        let d = r.split.as_ref().map(|s| s.ashman_d).unwrap_or(f64::NAN);
        println!("{:<12} {:>9.2} {:>8.2} {:>26} {:>7.2}%", fmt_date(&inputs[i].date), r.threshold_db, d, r.water.text(), 100.0 * r.water.km2 / r.valid.km2.max(1e-9));
        let u = mask_u8(&m, &joint);
        let base = c.out.join(format!("water_{}", inputs[i].date));
        write_tif_u8(&base.with_extension("tif"), &u, &g, Some(255))?;
        png_classes(&base.with_extension("png"), &u, WATER_PAL)?;
        rows.push(json!({"date": inputs[i].date, "threshold_db": r.threshold_db, "threshold_source": r.threshold_source, "otsu_db": r.otsu_db,
                         "ki_db": r.ki_db, "two_class_split": r.split, "regions": r.regions_kept, "water": a_json(&r.water), "valid": a_json(&r.valid)}));
        masks.push(m);
    }
    let mut csv = String::from("date,threshold_db,water_km2,water_acres,valid_km2,water_share_pct\n");
    for r in &rows {
        let w = &r["water"];
        let v = &r["valid"];
        csv.push_str(&format!("{},{:.2},{},{},{},{:.3}\n", r["date"].as_str().unwrap_or(""), r["threshold_db"].as_f64().unwrap_or(f64::NAN), w["km2"], w["acres"], v["km2"],
            100.0 * w["km2"].as_f64().unwrap_or(0.0) / v["km2"].as_f64().unwrap_or(1.0).max(1e-9)));
    }
    std::fs::write(c.out.join("water_areas.csv"), csv)?;
    let mut summary = json!({"command": "water", "input": inputs_json(&inputs), "grid": grid_json(&g), "pol": c.pol, "looks": c.looks, "edge_px": c.edge,
                             "min_region_px": min_px, "threshold_rule": thr, "common_threshold": common_thr, "dates": rows, "terrain_rules": terrain,
                             "note": "Open water detected by radar backscatter below the threshold. Not confirmed on the ground."});
    if n >= 2 {
        // occurrence, permanent / seasonal water, consecutive changes
        let mut count = Array2::<u8>::zeros(joint.dim());
        for m in &masks {
            Zip::from(&mut count).and(m).for_each(|c, &w| *c += w as u8);
        }
        let mut occ = Array2::<f32>::from_elem(joint.dim(), f32::NAN);
        let mut cls = Array2::<u8>::from_elem(joint.dim(), 255);
        Zip::from(&mut occ).and(&mut cls).and(&count).and(&joint).for_each(|o, k, &cnt, &ok| {
            if ok {
                *o = 100.0 * cnt as f32 / n as f32;
                *k = if cnt as usize == n { 1 } else if cnt > 0 { 2 } else { 0 };
            }
        });
        write_tif_f32(&c.out.join("water_occurrence_pct.tif"), &occ, &g)?;
        png_ramp(&c.out.join("water_occurrence_pct.png"), &occ.mapv(|v| if v > 0.0 { v } else { f32::NAN }), 0.0, 100.0, &[(0.0, [194, 219, 247]), (1.0, [20, 50, 120])])?;
        write_tif_u8(&c.out.join("water_classes.tif"), &cls, &g, Some(255))?;
        png_classes(&c.out.join("water_classes.png"), &cls, &[(1, [47, 90, 166, 255]), (2, [130, 184, 244, 255])])?;
        let perm = area_of_class(&cls, 1, &g);
        let seas = area_of_class(&cls, 2, &g);
        let maxw = area_of(&count.mapv(|x| x > 0), &g);
        println!("permanent water (all {n} dates)   {}", perm.text());
        println!("seasonal water (1..{} dates)      {}", n - 1, seas.text());
        println!("largest extent (any date)        {}", maxw.text());
        let mut changes = Vec::new();
        for i in 1..n {
            let gain = area_of(&Zip::from(&masks[i]).and(&masks[i - 1]).map_collect(|&b, &a| b && !a), &g);
            let loss = area_of(&Zip::from(&masks[i]).and(&masks[i - 1]).map_collect(|&b, &a| a && !b), &g);
            println!("{} -> {}: new water {}, water gone {}", fmt_date(&inputs[i - 1].date), fmt_date(&inputs[i].date), gain.text(), loss.text());
            changes.push(json!({"from": inputs[i - 1].date, "to": inputs[i].date, "new_water": a_json(&gain), "water_gone": a_json(&loss)}));
        }
        summary["permanent_water"] = a_json(&perm);
        summary["seasonal_water"] = a_json(&seas);
        summary["largest_extent"] = a_json(&maxw);
        summary["changes"] = Value::Array(changes);
        summary["classes"] = json!({"0": "never water", "1": "water on every date", "2": "water on some dates", "255": "no data"});
    }
    save_json(&c.out.join("water_summary.json"), &summary)?;
    println!("outputs in {}", c.out.display());
    Ok(())
}

// ───────────────────────────── change ─────────────────────────────

fn change(before: &Path, after: &Path, c: &Common, thr: &str, change_db: f32, min_px: usize) -> Result<()> {
    mkdir(&c.out)?;
    let p = pick(c, &c.pol)?;
    let mut inputs = open_all(&[before.to_path_buf(), after.to_path_buf()], &p)?;
    let plan = raster::plan(&inputs, c.looks, area_arg(c)?)?;
    let g = plan.grid;
    let lin = raster::read_all(&mut inputs, &plan, scale_of(c)?, resample_of(c)?)?;
    let b = algo::median3(&to_db(&lin[0]));
    let a = algo::median3(&to_db(&lin[1]));
    let mut joint = edge_valid(&and_all(&[valid(&a), valid(&b)]), c);
    let terrain = terrain_rules(c, &[before.to_path_buf(), after.to_path_buf()], &inputs, &plan, &mut joint)?;
    let rule = rule_of(thr, c)?;
    let (wb, rb) = algo::water_mask(&b, &joint, rule, min_px, &g);
    let (wa, ra) = algo::water_mask(&a, &joint, rule, min_px, &g);
    let mut d = Array2::<f32>::from_elem(a.dim(), f32::NAN);
    Zip::from(&mut d).and(&a).and(&b).and(&joint).for_each(|d, &x, &y, &ok| {
        if ok {
            *d = x - y
        }
    });
    let mut cls = Array2::<u8>::from_elem(a.dim(), 255);
    Zip::from(&mut cls).and(&d).and(&wb).and(&wa).and(&joint).for_each(|k, &dd, &w0, &w1, &ok| {
        if !ok {
            return;
        }
        *k = match (w0, w1) {
            (true, true) => 1,
            (false, true) => 2,
            (true, false) => 3,
            _ if dd >= change_db => 4,
            _ if dd <= -change_db => 5,
            _ => 0,
        };
    });
    // isolated brightening/darkening pixels are speckle: keep regions of min_px
    for v in [4u8, 5u8] {
        let mut m = cls.mapv(|x| x == v);
        algo::remove_small(&mut m, min_px);
        Zip::from(&mut cls).and(&m).for_each(|k, &keep| {
            if *k == v && !keep {
                *k = 0
            }
        });
    }
    write_tif_f32(&c.out.join("change_db.tif"), &d, &g)?;
    png_ramp(&c.out.join("change_db.png"), &d, -10.0, 10.0, &[(0.0, [178, 24, 43]), (0.5, [235, 235, 235]), (1.0, [33, 102, 172])])?;
    write_tif_u8(&c.out.join("change_classes.tif"), &cls, &g, Some(255))?;
    png_classes(&c.out.join("change_classes.png"), &cls, &[(1, [47, 90, 166, 255]), (2, [61, 141, 240, 255]), (3, [212, 137, 47, 255]), (4, [120, 170, 60, 255]), (5, [150, 80, 140, 255])])?;
    let names = ["no change", "water on both dates", "new water", "water gone", "land brighter", "land darker"];
    println!("{} -> {} ({}, {} m pixels), valid {}", fmt_date(&inputs[0].date), fmt_date(&inputs[1].date), c.pol, g.dx, area_of(&joint, &g).text());
    println!("water thresholds: before {:.2} dB, after {:.2} dB; land change ±{change_db} dB", rb.threshold_db, ra.threshold_db);
    let mut res = serde_json::Map::new();
    for (v, nm) in names.iter().enumerate() {
        let ar = area_of_class(&cls, v as u8, &g);
        println!("  {v} {nm:<22} {}", ar.text());
        res.insert(nm.to_string(), a_json(&ar));
    }
    let pr = algo::percentiles(&d, &[2.0, 50.0, 98.0]);
    println!("dB change: p2 {:.2}, median {:.2}, p98 {:.2}", pr[0], pr[1], pr[2]);
    save_json(&c.out.join("change_summary.json"), &json!({"command": "change", "input": inputs_json(&inputs), "grid": grid_json(&g), "pol": c.pol,
        "threshold_before": rb, "threshold_after": ra, "terrain_rules": terrain, "change_db": change_db, "areas": res, "db_change_p2_median_p98": pr,
        "classes": {"0": names[0], "1": names[1], "2": names[2], "3": names[3], "4": names[4], "5": names[5], "255": "no data"},
        "note": "Radar backscatter change. Brighter/darker land can be crops growing, harvest, tillage, wetness or rain; not confirmed on the ground."}))?;
    println!("outputs in {}", c.out.display());
    Ok(())
}

// ───────────────────────────── pol ─────────────────────────────

fn pol(files: &[PathBuf], c: &Common, k: usize) -> Result<()> {
    mkdir(&c.out)?;
    let area = area_arg(c)?;
    let scale = scale_of(c)?;
    // Read co-pol, cross-pol (and VV) on one plan.
    let (mut inputs, names): (Vec<Input>, Vec<String>) = if files.len() == 1 && !raster::is_tif(&files[0]) {
        let h = H5::open(&files[0])?;
        let mut v = Vec::new();
        let mut n = Vec::new();
        for pp in ["HH", "HV", "VV", "VH"] {
            if h5::resolve_dataset(&h, None, pp, &c.freq).is_ok() {
                v.push(Input::open(&files[0], &Pick { dataset: None, pol: pp.into(), freq: c.freq.clone(), part: Part::Power })?);
                n.push(pp.to_string());
            }
        }
        (v, n)
    } else if files.len() == 2 {
        let p = pick(c, &c.pol)?;
        (open_all(files, &p)?, vec!["CO".into(), "CROSS".into()])
    } else {
        bail!("give one NISAR HDF5 file, or two GeoTIFFs (co-pol, cross-pol)");
    };
    let co = names.iter().position(|n| n == "HH" || n == "CO").or_else(|| names.iter().position(|n| n == "VV")).context("no co-pol (HH/VV) layer")?;
    let cross = names.iter().position(|n| n == "HV" || n == "CROSS").or_else(|| names.iter().position(|n| n == "VH")).context("no cross-pol (HV/VH) layer: single-pol data")?;
    let vv = names.iter().position(|n| n == "VV").filter(|&i| i != co);
    let plan = raster::plan(&inputs, c.looks, area)?;
    let g = plan.grid;
    let lin = raster::read_all(&mut inputs, &plan, scale, Resample::Mean)?;
    let mut joint = edge_valid(&and_all(&lin.iter().map(valid).collect::<Vec<_>>()), c);
    let terrain = terrain_rules(c, &[inputs[0].path.clone()], &inputs[..1], &plan, &mut joint)?;
    let mask = |a: &Array2<f32>| {
        let mut o = a.clone();
        Zip::from(&mut o).and(&joint).for_each(|v, &ok| {
            if !ok {
                *v = f32::NAN
            }
        });
        o
    };
    let co_db = mask(&algo::median3(&to_db(&lin[co])));
    let cr_db = mask(&algo::median3(&to_db(&lin[cross])));
    let ratio = &cr_db - &co_db;
    let quad = vv.is_some();
    let mut rvi = Array2::<f32>::from_elem(co_db.dim(), f32::NAN);
    Zip::indexed(&mut rvi).for_each(|(r, cc), o| {
        if !joint[[r, cc]] {
            return;
        }
        let (hh, hv) = (lin[co][[r, cc]], lin[cross][[r, cc]]);
        *o = match vv {
            Some(iv) => 8.0 * hv / (hh + lin[iv][[r, cc]] + 2.0 * hv),
            None => 4.0 * hv / (hh + hv),
        };
    });
    let (cn, xn) = (names[co].clone(), names[cross].clone());
    write_tif_f32(&c.out.join(format!("{cn}_db.tif")), &co_db, &g)?;
    write_tif_f32(&c.out.join(format!("{xn}_db.tif")), &cr_db, &g)?;
    write_tif_f32(&c.out.join("cross_ratio_db.tif"), &ratio, &g)?;
    write_tif_f32(&c.out.join("rvi.tif"), &rvi, &g)?;
    png_db(&c.out.join(format!("{cn}_db.png")), &co_db)?;
    png_db(&c.out.join(format!("{xn}_db.png")), &cr_db)?;
    png_ramp(&c.out.join("rvi.png"), &rvi, 0.0, 1.0, &[(0.0, [140, 81, 10]), (0.5, [246, 232, 195]), (1.0, [1, 102, 94])])?;
    // false colour: R = co, G = cross, B = co/cross
    {
        let (h, w) = co_db.dim();
        let mut img = image::RgbaImage::new(w as u32, h as u32);
        let s = |v: f32, lo: f32, hi: f32| (((v - lo) / (hi - lo)).clamp(0.0, 1.0) * 255.0) as u8;
        for ((r, cc), &a) in co_db.indexed_iter() {
            let b = cr_db[[r, cc]];
            if a.is_finite() && b.is_finite() {
                img.put_pixel(cc as u32, r as u32, image::Rgba([s(a, -25.0, 0.0), s(b, -32.0, -8.0), s(a - b, 0.0, 15.0), 255]));
            }
        }
        img.save(c.out.join("false_colour_co_cross_ratio.png"))?;
    }
    let st = |a: &Array2<f32>| algo::percentiles(a, &[10.0, 50.0, 90.0]);
    println!("polarimetry {} ({} m pixels), valid {}", inputs[0].date, g.dx, area_of(&joint, &g).text());
    for (nm, a) in [(format!("{cn} dB"), &co_db), (format!("{xn} dB"), &cr_db), ("cross/co ratio dB".to_string(), &ratio), (if quad { "RVI 8HV/(HH+VV+2HV)".to_string() } else { format!("RVI 4{xn}/({cn}+{xn})") }, &rvi)] {
        let p = st(a);
        println!("  {nm:<24} p10 {:>7.2}  median {:>7.2}  p90 {:>7.2}", p[0], p[1], p[2]);
    }
    let mut summary = json!({"command": "pol", "terrain_rules": terrain, "input": inputs_json(&inputs), "grid": grid_json(&g), "valid": a_json(&area_of(&joint, &g)),
        "co_db_p10_p50_p90": st(&co_db), "cross_db_p10_p50_p90": st(&cr_db), "ratio_db_p10_p50_p90": st(&ratio), "rvi_p10_p50_p90": st(&rvi),
        "rvi_formula": if quad { "8*HV/(HH+VV+2*HV)" } else { "4*cross/(co+cross), dual-pol form" }});
    if k > 0 {
        let idx: Vec<(usize, usize)> = joint.indexed_iter().filter(|(_, ok)| **ok).map(|(i, _)| i).collect();
        let feats: Vec<Vec<f32>> = idx.iter().map(|&(r, cc)| vec![co_db[[r, cc]], cr_db[[r, cc]]]).collect();
        let (lab, cents) = algo::kmeans(&feats, k, 60, 200_000);
        let mut cls = Array2::<u8>::zeros(joint.dim());
        for (&(r, cc), &l) in idx.iter().zip(&lab) {
            cls[[r, cc]] = l;
        }
        write_tif_u8(&c.out.join("pol_classes.tif"), &cls, &g, Some(0))?;
        png_classes(&c.out.join("pol_classes.png"), &cls, &class_palette(cents.len()))?;
        println!("unsupervised classes (k-means on {cn}, {xn} dB; numbered darkest {cn} first):");
        let mut cl = Vec::new();
        for (i, ce) in cents.iter().enumerate() {
            let ar = area_of_class(&cls, (i + 1) as u8, &g);
            println!("  class {}  {cn} {:>7.2} dB  {xn} {:>7.2} dB  ratio {:>6.2} dB  {}", i + 1, ce[0], ce[1], ce[1] - ce[0], ar.text());
            cl.push(json!({"class": i + 1, "co_db": ce[0], "cross_db": ce[1], "ratio_db": ce[1] - ce[0], "area": a_json(&ar)}));
        }
        println!("  (read the table: lowest {cn}+{xn} = open water; high {xn} and ratio = woody/tall vegetation; very high {cn} with low ratio = buildings)");
        summary["kmeans_classes"] = Value::Array(cl);
    }
    save_json(&c.out.join("pol_summary.json"), &summary)?;
    println!("outputs in {}", c.out.display());
    Ok(())
}

fn class_palette(n: usize) -> Vec<(u8, [u8; 4])> {
    // ordered dark -> bright; distinct, no cyan
    let cols: [[u8; 3]; 10] = [[47, 90, 166], [130, 184, 244], [140, 81, 10], [216, 179, 101], [120, 170, 60], [27, 120, 55], [150, 80, 140], [230, 120, 60], [200, 200, 200], [90, 90, 90]];
    (0..n.min(10)).map(|i| ((i + 1) as u8, [cols[i][0], cols[i][1], cols[i][2], 255])).collect()
}

// ───────────────────────────── stack ─────────────────────────────

#[allow(clippy::too_many_arguments)]
fn stack(files: &[PathBuf], c: &Common, pol2: Option<&str>, thr: &str, rise_db: f32, dyn_db: f32, k: usize, min_px: usize) -> Result<()> {
    if files.len() < 2 {
        bail!("stack needs 2 or more dates");
    }
    mkdir(&c.out)?;
    let p = pick(c, &c.pol)?;
    let mut inputs = open_all(files, &p)?;
    // sort by date
    inputs.sort_by(|a, b| a.date.cmp(&b.date));
    let mut second: Vec<Input> = match pol2 {
        Some(p2) => {
            let mut v = Vec::new();
            for i in &inputs {
                v.push(Input::open(&i.path, &pick(c, p2)?)?);
            }
            v
        }
        None => vec![],
    };
    let n = inputs.len();
    let area = area_arg(c)?;
    let mut all: Vec<Input> = Vec::new();
    all.append(&mut inputs);
    all.append(&mut second);
    let plan = raster::plan(&all, c.looks, area)?;
    let g = plan.grid;
    let lin = raster::read_all(&mut all, &plan, scale_of(c)?, resample_of(c)?)?;
    let dates: Vec<String> = all[..n].iter().map(|i| i.date.clone()).collect();
    let dbs: Vec<Array2<f32>> = lin[..n].iter().map(|a| algo::median3(&to_db(a))).collect();
    let mut joint = edge_valid(&and_all(&lin.iter().map(valid).collect::<Vec<_>>()), c);
    let terrain = terrain_rules(c, &all[..n].iter().map(|i| i.path.clone()).collect::<Vec<_>>(), &all[..n], &plan, &mut joint)?;
    let rule = rule_of(thr, c)?;
    // per-date water
    let mut water = Vec::new();
    let mut wres = Vec::new();
    for db in &dbs {
        let (m, r) = algo::water_mask(db, &joint, rule, min_px, &g);
        water.push(m);
        wres.push(r);
    }
    // temporal statistics
    let (h, w) = joint.dim();
    let nan = || Array2::<f32>::from_elem((h, w), f32::NAN);
    let (mut mean, mut std, mut mn, mut mx) = (nan(), nan(), nan(), nan());
    let mut argmin = Array2::<u8>::from_elem((h, w), 255);
    let mut paddy = Array2::<u8>::from_elem((h, w), 255);
    let mut summary_cls = Array2::<u8>::from_elem((h, w), 255);
    let mut smi: Vec<Array2<f32>> = (0..n).map(|_| nan()).collect();
    for r in 0..h {
        for cc in 0..w {
            if !joint[[r, cc]] {
                continue;
            }
            let s: Vec<f32> = dbs.iter().map(|d| d[[r, cc]]).collect();
            let m = s.iter().sum::<f32>() / n as f32;
            let sd = (s.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / n as f32).sqrt();
            let (mut lo, mut hi, mut ai) = (f32::MAX, f32::MIN, 0usize);
            for (i, &x) in s.iter().enumerate() {
                if x < lo {
                    lo = x;
                    ai = i;
                }
                hi = hi.max(x);
            }
            mean[[r, cc]] = m;
            std[[r, cc]] = sd;
            mn[[r, cc]] = lo;
            mx[[r, cc]] = hi;
            argmin[[r, cc]] = ai as u8;
            let wet: Vec<bool> = water.iter().map(|wm| wm[[r, cc]]).collect();
            let nw = wet.iter().filter(|x| **x).count();
            // flooded then growing: water on a date i < last, and a later date >= rise above date i, not water then
            let mut sig = false;
            for i in 0..n {
                if wet[i] && ((i + 1)..n).any(|j| !wet[j] && s[j] - s[i] >= rise_db) {
                    sig = true;
                    break;
                }
            }
            paddy[[r, cc]] = sig as u8;
            summary_cls[[r, cc]] = if nw == n {
                1
            } else if sig {
                3
            } else if nw > 0 {
                2
            } else if sd >= dyn_db {
                4
            } else {
                5
            };
            // relative soil-moisture index (change detection): only land never water, n >= 3, range >= 1 dB
            if nw == 0 && n >= 3 && hi - lo >= 1.0 {
                for i in 0..n {
                    smi[i][[r, cc]] = (s[i] - lo) / (hi - lo);
                }
            }
        }
    }
    let range = &mx - &mn;
    write_tif_f32(&c.out.join("temporal_mean_db.tif"), &mean, &g)?;
    write_tif_f32(&c.out.join("temporal_std_db.tif"), &std, &g)?;
    write_tif_f32(&c.out.join("temporal_min_db.tif"), &mn, &g)?;
    write_tif_f32(&c.out.join("temporal_max_db.tif"), &mx, &g)?;
    write_tif_f32(&c.out.join("temporal_range_db.tif"), &range, &g)?;
    write_tif_u8(&c.out.join("date_of_minimum.tif"), &argmin, &g, Some(255))?;
    write_tif_u8(&c.out.join("flooded_then_growing.tif"), &paddy, &g, Some(255))?;
    write_tif_u8(&c.out.join("landwater_classes.tif"), &summary_cls, &g, Some(255))?;
    png_db(&c.out.join("temporal_mean_db.png"), &mean)?;
    png_ramp(&c.out.join("temporal_std_db.png"), &std, 0.0, 4.0, &[(0.0, [20, 20, 20]), (0.5, [216, 179, 101]), (1.0, [255, 250, 230])])?;
    png_classes(&c.out.join("landwater_classes.png"), &summary_cls, &[(1, [47, 90, 166, 255]), (2, [130, 184, 244, 255]), (3, [120, 170, 60, 255]), (4, [216, 179, 101, 255]), (5, [90, 90, 90, 255])])?;
    // RGB composite: first, middle, last date
    {
        let (a, b, cc) = (&dbs[0], &dbs[n / 2], &dbs[n - 1]);
        let mut img = image::RgbaImage::new(w as u32, h as u32);
        let s = |v: f32| (((v + 25.0) / 25.0).clamp(0.0, 1.0) * 255.0) as u8;
        for ((r, col), &ok) in joint.indexed_iter() {
            if ok {
                img.put_pixel(col as u32, r as u32, image::Rgba([s(a[[r, col]]), s(b[[r, col]]), s(cc[[r, col]]), 255]));
            }
        }
        img.save(c.out.join("rgb_first_middle_last.png"))?;
    }
    let names = ["", "water on every date", "water on some dates", "flooded, then rising (paddy-like)", "dynamic land (crops, tillage)", "stable land"];
    println!("stack of {n} dates, {} ({} m pixels), valid on all dates {}", c.pol, g.dx, area_of(&joint, &g).text());
    println!("{:<12} {:>9} {:>9} {:>26} {:>9}", "date", "median dB", "thr dB", "open water", "mean SMI");
    let mut series = Vec::new();
    let mut csv = String::from("date,median_db,p10_db,p90_db,threshold_db,water_km2,water_acres,mean_soil_moisture_index");
    let cross_db: Vec<Array2<f32>> = if lin.len() == 2 * n { lin[n..].iter().map(|a| algo::median3(&to_db(a))).collect() } else { vec![] };
    if !cross_db.is_empty() {
        csv.push_str(",median_cross_db,median_cross_ratio_db,median_rvi");
    }
    csv.push('\n');
    for i in 0..n {
        let mut dm = dbs[i].clone();
        Zip::from(&mut dm).and(&joint).for_each(|v, &ok| {
            if !ok {
                *v = f32::NAN
            }
        });
        let pr = algo::percentiles(&dm, &[10.0, 50.0, 90.0]);
        let sm: Vec<f64> = smi[i].iter().filter(|x| x.is_finite()).map(|x| *x as f64).collect();
        let msmi = if sm.is_empty() { f64::NAN } else { sm.iter().sum::<f64>() / sm.len() as f64 };
        if !sm.is_empty() {
            write_tif_f32(&c.out.join(format!("soil_moisture_index_{}.tif", dates[i])), &smi[i], &g)?;
            png_ramp(&c.out.join(format!("soil_moisture_index_{}.png", dates[i])), &smi[i], 0.0, 1.0, &[(0.0, [140, 81, 10]), (0.5, [246, 232, 195]), (1.0, [47, 90, 166])])?;
        }
        println!("{:<12} {:>9.2} {:>9.2} {:>26} {:>9.3}", fmt_date(&dates[i]), pr[1], wres[i].threshold_db, wres[i].water.text(), msmi);
        let mut row = json!({"date": dates[i], "median_db": pr[1], "p10_db": pr[0], "p90_db": pr[2], "threshold_db": wres[i].threshold_db,
                             "ashman_d": wres[i].split.as_ref().map(|s| s.ashman_d), "water": a_json(&wres[i].water), "mean_soil_moisture_index": if msmi.is_finite() { json!(msmi) } else { Value::Null }});
        csv.push_str(&format!("{},{:.3},{:.3},{:.3},{:.2},{:.2},{:.0},{}", dates[i], pr[1], pr[0], pr[2], wres[i].threshold_db, wres[i].water.km2, wres[i].water.acres, if msmi.is_finite() { format!("{msmi:.4}") } else { String::new() }));
        if !cross_db.is_empty() {
            let mut xm = cross_db[i].clone();
            Zip::from(&mut xm).and(&joint).for_each(|v, &ok| {
                if !ok {
                    *v = f32::NAN
                }
            });
            let ratio = &xm - &dm;
            let mut rvi = Array2::<f32>::from_elem(xm.dim(), f32::NAN);
            Zip::from(&mut rvi).and(&lin[i]).and(&lin[n + i]).and(&joint).for_each(|o, &co, &cr, &ok| {
                if ok {
                    *o = 4.0 * cr / (co + cr)
                }
            });
            let (px, pr2, pv) = (algo::percentiles(&xm, &[50.0])[0], algo::percentiles(&ratio, &[50.0])[0], algo::percentiles(&rvi, &[50.0])[0]);
            println!("{:<12} cross {:>7.2} dB  ratio {:>6.2} dB  RVI {:.3}", "", px, pr2, pv);
            csv.push_str(&format!(",{px:.3},{pr2:.3},{pv:.4}"));
            row["median_cross_db"] = json!(px);
            row["median_cross_ratio_db"] = json!(pr2);
            row["median_rvi"] = json!(pv);
            write_tif_f32(&c.out.join(format!("rvi_{}.tif", dates[i])), &rvi, &g)?;
        }
        csv.push('\n');
        series.push(row);
    }
    std::fs::write(c.out.join("timeseries.csv"), csv)?;
    let mut cls_json = Vec::new();
    println!("land and water classes:");
    for v in 1..=5u8 {
        let ar = area_of_class(&summary_cls, v, &g);
        println!("  {v} {:<36} {}", names[v as usize], ar.text());
        cls_json.push(json!({"class": v, "name": names[v as usize], "area": a_json(&ar)}));
    }
    let mut summary = json!({"command": "stack", "terrain_rules": terrain, "input": inputs_json(&all), "grid": grid_json(&g), "pol": c.pol, "pol2": pol2, "dates": dates, "series": series,
        "landwater_classes": cls_json, "parameters": {"threshold_rule": thr, "rise_db": rise_db, "dynamic_std_db": dyn_db, "min_region_px": min_px, "edge_px": c.edge, "looks": c.looks},
        "definitions": {
            "flooded_then_growing": format!("water on a date, then not water and at least {rise_db} dB brighter on a later date (typical of transplanted paddy; also any field that drained)"),
            "dynamic_land": format!("never water, temporal standard deviation of dB >= {dyn_db} (crop growth, harvest, tillage, wetness)"),
            "soil_moisture_index": "change-detection index per pixel: (dB - min dB) / (max dB - min dB) over the dates, land never water, range >= 1 dB, needs 3+ dates. Relative wetness 0..1, not volumetric soil moisture; roughness and vegetation change also move it."},
        "note": "Radar backscatter only. Classes describe how the signal behaves, not verified land cover."});
    if k > 0 {
        let idx: Vec<(usize, usize)> = joint.indexed_iter().filter(|(_, ok)| **ok).map(|(i, _)| i).collect();
        let feats: Vec<Vec<f32>> = idx
            .iter()
            .map(|&(r, cc)| {
                let mut f: Vec<f32> = vec![mean[[r, cc]]];
                f.extend(dbs.iter().map(|d| d[[r, cc]]));
                if !cross_db.is_empty() {
                    f.extend(cross_db.iter().map(|d| d[[r, cc]]));
                }
                f
            })
            .collect();
        let (lab, cents) = algo::kmeans(&feats, k, 60, 250_000);
        let mut cls = Array2::<u8>::zeros(joint.dim());
        for (&(r, cc), &l) in idx.iter().zip(&lab) {
            cls[[r, cc]] = l;
        }
        write_tif_u8(&c.out.join("timeseries_classes.tif"), &cls, &g, Some(0))?;
        png_classes(&c.out.join("timeseries_classes.png"), &cls, &class_palette(cents.len()))?;
        let mut prof = String::from("class,area_km2,area_acres,mean_db");
        for d in &dates {
            prof.push_str(&format!(",{}_{}", c.pol, d));
        }
        if !cross_db.is_empty() {
            for d in &dates {
                prof.push_str(&format!(",{}_{}", pol2.unwrap_or("X"), d));
            }
        }
        prof.push('\n');
        println!("time-series classes (k-means on dB of every date; class 1 darkest). dB per date:");
        let mut kj = Vec::new();
        for (i, ce) in cents.iter().enumerate() {
            let ar = area_of_class(&cls, (i + 1) as u8, &g);
            let series: Vec<String> = ce[1..=n].iter().map(|x| format!("{x:>6.1}")).collect();
            println!("  class {} {:>26}  {}", i + 1, ar.text(), series.join(" "));
            prof.push_str(&format!("{},{:.2},{:.0}", i + 1, ar.km2, ar.acres));
            for x in ce {
                prof.push_str(&format!(",{x:.3}"));
            }
            prof.push('\n');
            kj.push(json!({"class": i + 1, "area": a_json(&ar), "centroid_db": ce}));
        }
        std::fs::write(c.out.join("class_profiles.csv"), prof)?;
        summary["timeseries_classes"] = Value::Array(kj);
    }
    save_json(&c.out.join("stack_summary.json"), &summary)?;
    println!("outputs in {}", c.out.display());
    Ok(())
}

// ───────────────────────────── hand ─────────────────────────────

fn hand_cmd(file: &Path, c: &Common) -> Result<()> {
    if c.dem.is_empty() {
        bail!("give --dem (Copernicus GLO-30 tiles from kit/get_dem.py)");
    }
    mkdir(&c.out)?;
    let inputs = open_all(&[file.to_path_buf()], &pick(c, &c.pol)?)?;
    let plan = raster::plan(&inputs, c.looks, area_arg(c)?)?;
    let g = plan.grid;
    let t = Instant::now();
    let dem = raster::dem_on_grid(&c.dem, &g)?;
    let hd = algo::hand(&dem, &g, c.stream_km2);
    eprintln!("  HAND on {}x{} in {:.1} s", g.rows, g.cols, t.elapsed().as_secs_f64());
    write_tif_f32(&c.out.join("dem_m.tif"), &dem, &g)?;
    write_tif_f32(&c.out.join("hand_m.tif"), &hd.hand, &g)?;
    write_tif_f32(&c.out.join("upstream_km2.tif"), &hd.upstream_km2, &g)?;
    let st = Zip::from(&hd.streams).and(&dem).map_collect(|&s, &z| if z.is_finite() { s as u8 } else { 255 });
    write_tif_u8(&c.out.join("streams.tif"), &st, &g, Some(255))?;
    png_ramp(&c.out.join("hand_m.png"), &hd.hand, 0.0, 20.0, &[(0.0, [20, 50, 120]), (0.25, [90, 150, 215]), (0.6, [225, 225, 215]), (1.0, [150, 120, 80])])?;
    png_classes(&c.out.join("streams.png"), &st, &[(1, [47, 90, 166, 255])])?;
    let bands: [(f32, f32, &str); 5] = [(0.0, 2.0, "0-2 m"), (2.0, 5.0, "2-5 m"), (5.0, 10.0, "5-10 m"), (10.0, 20.0, "10-20 m"), (20.0, f32::INFINITY, "over 20 m")];
    let with = area_of(&hd.hand.mapv(|v| v.is_finite()), &g);
    println!("HAND, {} m pixels, streams = {} km² or more upstream; area with DEM {}", g.dx, c.stream_km2, with.text());
    let mut by = Vec::new();
    for (lo, hi, name) in bands {
        let ar = area_of(&hd.hand.mapv(|v| v.is_finite() && v >= lo && v < hi), &g);
        println!("  {name:<10} above nearest stream  {}", ar.text());
        by.push(json!({"band": name, "area": a_json(&ar)}));
    }
    let pr = algo::percentiles(&hd.hand, &[50.0, 90.0]);
    println!("HAND median {:.1} m, 90th percentile {:.1} m", pr[0], pr[1]);
    save_json(&c.out.join("hand_summary.json"), &json!({"command": "hand", "grid_from": file.display().to_string(), "grid": grid_json(&g),
        "dem": c.dem.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(), "stream_km2": c.stream_km2, "area_with_dem": a_json(&with),
        "area_by_hand": by, "hand_m_median_p90": pr,
        "method": "Priority-flood fill (Barnes 2014, 1 mm step), D8 steepest descent, flow accumulation, streams = upstream area >= stream_km2 or grid/no-data border, HAND = filled height - filled height of the first stream cell downstream (Renno 2008, Nobre 2011).",
        "note": "Terrain only, no radar. Low HAND = low ground near a stream, where water collects first. Not a flood forecast. Bands are display bands, not calibrated risk classes. Rivers cut by the area border are treated as outlets."}))?;
    println!("outputs in {}", c.out.display());
    Ok(())
}

// ───────────────────────────── depth ─────────────────────────────

fn parse_values(s: &str) -> Result<Vec<f32>> {
    s.split(',').filter(|x| !x.trim().is_empty()).map(|x| x.trim().parse::<f32>().with_context(|| format!("bad value {x}"))).collect()
}

fn depth(water: &Path, dems: &[PathBuf], water_values: Option<&str>, other_water: Option<&str>, max_slope: f32, smooth: usize, out: &Path) -> Result<()> {
    mkdir(out)?;
    let (a, info) = raster::read_tif_all(water)?;
    let g = info.grid;
    let engine = water.file_name().map(|n| n.to_string_lossy().contains("flood_class")).unwrap_or(false);
    let wv = parse_values(water_values.unwrap_or(if engine { "2,3,4" } else { "1" }))?;
    let ov = parse_values(other_water.unwrap_or(if engine { "1" } else { "" }))?;
    let ok = a.mapv(|v| v.is_finite() && v != 255.0);
    let wat = Zip::from(&a).and(&ok).map_collect(|v, &k| k && wv.contains(v));
    let land = Zip::from(&a).and(&ok).and(&wat).map_collect(|v, &k, &w| k && !w && !ov.contains(v));
    let dem = raster::dem_on_grid(dems, &g)?;
    let slope = algo::slope_pct(&dem, &g);
    let (mut d, level, n_edge) = algo::flood_depth(&wat, &land, &dem, smooth);
    let steep = Zip::from(&wat).and(&slope).map_collect(|&w, &s| w && s > max_slope);
    Zip::from(&mut d).and(&steep).for_each(|d, &st| {
        if st {
            *d = f32::NAN
        }
    });
    let water_a = area_of(&wat, &g);
    let measured = area_of(&d.mapv(|x| x.is_finite()), &g);
    let steep_a = area_of(&steep, &g);
    let no_dem = area_of(&Zip::from(&wat).and(&dem).map_collect(|&w, &z| w && !z.is_finite()), &g);
    let no_edge = area_of(&Zip::from(&wat).and(&level).and(&dem).map_collect(|&w, &l, &z| w && z.is_finite() && !l.is_finite()), &g);
    let pr = algo::percentiles(&d, &[50.0, 90.0, 100.0]);
    write_tif_f32(&out.join("depth_m.tif"), &d, &g)?;
    write_tif_f32(&out.join("water_level_m.tif"), &level, &g)?;
    write_tif_f32(&out.join("slope_pct.tif"), &slope, &g)?;
    png_value_cm(&out.join("depth_cm.png"), &d)?;
    png_ramp(&out.join("depth_m.png"), &d, 0.0, 3.0, &[(0.0, [214, 230, 247]), (0.5, [90, 150, 215]), (1.0, [12, 44, 110])])?;
    let bands: [(f32, f32, &str); 5] = [(0.0, 0.5, "0-0.5 m"), (0.5, 1.0, "0.5-1 m"), (1.0, 2.0, "1-2 m"), (2.0, 3.0, "2-3 m"), (3.0, f32::INFINITY, "over 3 m")];
    println!("water map {} ({} m pixels), water values {:?}, other water {:?}", water.display(), g.dx, wv, ov);
    println!("water                       {}", water_a.text());
    println!("depth estimated             {}", measured.text());
    println!("left out: slope > {max_slope}%      {}", steep_a.text());
    println!("left out: no DEM            {}", no_dem.text());
    println!("left out: no land edge      {}", no_edge.text());
    println!("flood edge pixels: {n_edge}; depth median {:.2} m, 90th percentile {:.2} m, max {:.2} m", pr[0], pr[1], pr[2]);
    let mut by = Vec::new();
    for (lo, hi, name) in bands {
        let ar = area_of(&d.mapv(|x| x.is_finite() && x >= lo && x < hi), &g);
        println!("  {name:<10} {}", ar.text());
        by.push(json!({"band": name, "area": a_json(&ar)}));
    }
    save_json(&out.join("depth_summary.json"), &json!({"command": "depth", "water_map": water.display().to_string(),
        "dem": dems.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(), "grid": grid_json(&g),
        "water_values": wv, "other_water_values": ov, "max_slope_pct": max_slope, "smooth_px": smooth, "flood_edge_pixels": n_edge,
        "water": a_json(&water_a), "depth_estimated": a_json(&measured), "left_out_steep": a_json(&steep_a), "left_out_no_dem": a_json(&no_dem),
        "left_out_no_land_edge": a_json(&no_edge), "depth_m_median_p90_max": pr, "area_by_depth": by,
        "method": "FwDET (Cohen et al. 2018), simplified: water level = DEM height of the nearest flood-edge pixel (water touching land), averaged over the window; depth = level - DEM, at least 0. Slope limit as in Sadhwani & Eldho (slope < 7 %).",
        "note": "Estimate from radar water extent and a global DEM. Not measured, not confirmed on the ground. DEM height errors go straight into the depth."}))?;
    println!("outputs in {}", out.display());
    Ok(())
}

// ───────────────────────────── terrain tiles ─────────────────────────────

fn terrain_cmd(dems: &[PathBuf], bbox: Option<&str>, zoom: &str, out: &Path) -> Result<()> {
    let (zmin, zmax) = match zoom.split_once('-') {
        Some((a, b)) => (a.trim().parse::<u32>()?, b.trim().parse::<u32>()?),
        None => (zoom.trim().parse::<u32>()?, zoom.trim().parse::<u32>()?),
    };
    if zmin > zmax || zmax > 14 {
        bail!("--zoom must be like 6-11 (at most 14)");
    }
    // Mosaic at about the pixel size of the deepest zoom (256 px tiles).
    let res = 360.0 / (256.0 * (1u64 << zmax) as f64);
    let (m, g) = terrain::mosaic(dems, res)?;
    let [ds, dw, dn, de] = g.bounds_latlon().context("mosaic bounds")?;
    let b = match bbox {
        Some(t) => {
            let Area::BBox { s, w, n, e } = Area::parse(None, 0.0, Some(t))? else { unreachable!() };
            [s.max(ds), w.max(dw), n.min(dn), e.min(de)]
        }
        None => [ds, dw, dn, de],
    };
    if b[0] >= b[2] || b[1] >= b[3] {
        bail!("the box does not overlap the DEM tiles");
    }
    mkdir(out)?;
    let n = terrain::write_tiles(&m, &g, b, zmin, zmax, out)?;
    let valid: Vec<f32> = m.iter().copied().filter(|v| v.is_finite()).collect();
    let (lo, hi) = valid.iter().fold((f32::MAX, f32::MIN), |(a, z), &v| (a.min(v), z.max(v)));
    // meta.json lists every box made so far, so the dashboard knows where local terrain exists.
    let meta_p = out.join("meta.json");
    let mut boxes: Vec<Value> = std::fs::read_to_string(&meta_p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["boxes"].as_array().cloned()).unwrap_or_default();
    let this = json!([b[1], b[0], b[3], b[2]]);
    if !boxes.contains(&this) {
        boxes.push(this);
    }
    save_json(&meta_p, &json!({"encoding": "terrarium", "tile_size": terrain::TILE, "minzoom": zmin, "maxzoom": zmax,
        "boxes": boxes, "box_order": "west, south, east, north",
        "source": "Copernicus DEM GLO-30 (ESA, AWS Open Data) or the DEM files given",
        "dem": dems.iter().map(|p| p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()).collect::<Vec<_>>(),
        "note": "Surface heights (trees and buildings included), not NISAR data."}))?;
    println!("{n} tiles, zoom {zmin}-{zmax}, box S {:.3} W {:.3} N {:.3} E {:.3}, heights {lo:.1} to {hi:.1} m", b[0], b[1], b[2], b[3]);
    println!("outputs in {}", out.display());
    Ok(())
}

// ───────────────────────────── zonal ─────────────────────────────

fn zonal(rpath: &Path, geojson: Option<&Path>, bbox: Option<&str>, classes: bool, out: &Path) -> Result<()> {
    mkdir(out)?;
    let (a, info) = raster::read_tif_all(rpath)?;
    let g = info.grid;
    let zones: Vec<(String, Array2<bool>)> = if let Some(gj) = geojson {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(gj)?).context("GeoJSON parse")?;
        algo::geojson_polygons(&v, &g)?.into_iter().map(|(n, rings)| (n, algo::rasterize(&rings, &g))).collect()
    } else if let Some(b) = bbox {
        let Area::BBox { s, w, n, e } = Area::parse(None, 0.0, Some(b))? else { unreachable!() };
        let ring: Vec<(f64, f64)> = [(s, w), (s, e), (n, e), (n, w)].iter().map(|(la, lo)| g.to_xy(*la, *lo)).collect::<Result<_>>()?;
        vec![("box".into(), algo::rasterize(&[ring], &g))]
    } else {
        vec![("whole raster".into(), Array2::from_elem(a.dim(), true))]
    };
    let integer = a.iter().filter(|x| x.is_finite()).take(2_000_000).all(|x| x.fract() == 0.0 && *x >= 0.0 && *x < 256.0);
    let as_classes = classes || integer;
    let mut csv = String::new();
    let mut rows = Vec::new();
    if as_classes {
        let mut values: Vec<u8> = a.iter().filter(|x| x.is_finite()).map(|x| *x as u8).collect::<std::collections::BTreeSet<u8>>().into_iter().collect();
        values.retain(|v| info.nodata.map(|n| n as u8 != *v).unwrap_or(true));
        csv.push_str("zone,zone_km2");
        for v in &values {
            csv.push_str(&format!(",class{v}_km2,class{v}_acres"));
        }
        csv.push('\n');
        for (name, z) in &zones {
            let za = area_of(z, &g);
            println!("{name}: zone {}", za.text());
            csv.push_str(&format!("\"{name}\",{:.2}", za.km2));
            let mut cj = serde_json::Map::new();
            for v in &values {
                let m = Zip::from(&a).and(z).map_collect(|&x, &inz| inz && x.is_finite() && x as u8 == *v);
                let ar = area_of(&m, &g);
                println!("  class {v:<4} {}", ar.text());
                csv.push_str(&format!(",{:.2},{:.0}", ar.km2, ar.acres));
                cj.insert(v.to_string(), a_json(&ar));
            }
            csv.push('\n');
            rows.push(json!({"zone": name, "zone_area": a_json(&za), "classes": cj}));
        }
    } else {
        csv.push_str("zone,valid_km2,valid_acres,mean,min,p10,median,p90,max\n");
        for (name, z) in &zones {
            let m = Zip::from(&a).and(z).map_collect(|&x, &inz| if inz { x } else { f32::NAN });
            let va = area_of(&valid(&m), &g);
            let vals: Vec<f64> = m.iter().filter(|x| x.is_finite()).map(|x| *x as f64).collect();
            let mean = vals.iter().sum::<f64>() / vals.len().max(1) as f64;
            let p = algo::percentiles(&m, &[0.0, 10.0, 50.0, 90.0, 100.0]);
            println!("{name}: valid {}  mean {mean:.4}  min {:.4}  p10 {:.4}  median {:.4}  p90 {:.4}  max {:.4}", va.text(), p[0], p[1], p[2], p[3], p[4]);
            csv.push_str(&format!("\"{name}\",{:.2},{:.0},{mean:.5},{:.5},{:.5},{:.5},{:.5},{:.5}\n", va.km2, va.acres, p[0], p[1], p[2], p[3], p[4]));
            rows.push(json!({"zone": name, "valid": a_json(&va), "mean": mean, "min": p[0], "p10": p[1], "median": p[2], "p90": p[3], "max": p[4]}));
        }
    }
    let stem = rpath.file_stem().and_then(|s| s.to_str()).unwrap_or("raster");
    std::fs::write(out.join(format!("zonal_{stem}.csv")), csv)?;
    save_json(&out.join(format!("zonal_{stem}.json")), &json!({"raster": rpath.display().to_string(), "classes": as_classes, "zones": rows,
        "rule": "a pixel belongs to a zone when its centre is inside"}))?;
    std::io::stdout().flush()?;
    println!("outputs in {}", out.display());
    Ok(())
}

// ───────────────────────────── forest ─────────────────────────────

struct ForestOpts {
    labels: PathBuf,
    names: Option<PathBuf>,
    classes: Option<String>,
    ignore: String,
    min_class_px: usize,
    scales: String,
    square_km: f64,
    per_class: usize,
    trees: usize,
    min_leaf: usize,
    smooth: usize,
    map_all: bool,
    seed: u64,
}

/// Same order as the InGARSS 2026 forest maps for the first 14; no cyan.
const CLASS_COLOURS: [[u8; 3]; 20] = [
    [0, 68, 27], [35, 139, 69], [116, 196, 118], [199, 233, 192], [140, 81, 10], [191, 129, 45], [223, 194, 125], [246, 232, 195],
    [227, 26, 28], [251, 154, 153], [255, 127, 0], [255, 255, 153], [31, 120, 180], [166, 206, 227], [106, 61, 154], [202, 178, 214],
    [177, 89, 40], [153, 153, 153], [82, 82, 82], [253, 191, 111],
];

fn read_names(p: &Path) -> Result<std::collections::HashMap<u8, String>> {
    let t = std::fs::read_to_string(p).with_context(|| format!("cannot read {}", p.display()))?;
    let mut m = std::collections::HashMap::new();
    for line in t.lines() {
        let line = line.trim_start_matches('\u{feff}');
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() >= 2 {
            if let Ok(code) = parts[0].trim().parse::<u8>() {
                m.insert(code, parts[parts.len() - 1].trim().trim_matches('"').to_string());
            }
        }
    }
    Ok(m)
}

fn forest_cmd(files: &[PathBuf], c: &Common, o: &ForestOpts) -> Result<()> {
    use sar_science_processor::hydro::forest::{self as fo, Forest, ForestParams, Rng};
    mkdir(&c.out)?;
    if files.is_empty() {
        bail!("give at least one NISAR GCOV file");
    }
    // HH, HV (VV, VH) of every file, one plan
    let mut inputs = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for f in files {
        if raster::is_tif(f) {
            bail!("forest reads NISAR GCOV HDF5 files ({} is a GeoTIFF)", f.display());
        }
        let h = H5::open(f)?;
        let band = if h5::resolve_dataset(&h, None, "HH", &c.freq).map(|d| d.contains("SSAR")).unwrap_or(false) { "S" } else { "L" };
        let tag = format!("{band}{}", fmt_date(&raster::Input::open(f, &Pick { dataset: None, pol: "HH".into(), freq: c.freq.clone(), part: Part::Power })?.date).replace('-', ""));
        for pp in ["HH", "HV", "VV", "VH"] {
            if h5::resolve_dataset(&h, None, pp, &c.freq).is_ok() {
                inputs.push(Input::open(f, &Pick { dataset: None, pol: pp.into(), freq: c.freq.clone(), part: Part::Power })?);
                names.push(format!("{tag}_{pp}"));
            }
        }
    }
    // default area: the reference map's extent (no need to read radar where there are no labels)
    let area = match area_arg(c)? {
        raster::Area::Full => {
            let b = raster::tif_info(&o.labels)?.grid.bounds_latlon().context("reference map: unknown projection")?;
            raster::Area::BBox { s: b[0], w: b[1], n: b[2], e: b[3] }
        }
        a => a,
    };
    let plan = raster::plan(&inputs, c.looks, area)?;
    let g = plan.grid;
    let lin = raster::read_all(&mut inputs, &plan, Scale::Power, Resample::Mean)?;
    let valid = edge_valid(&and_all(&lin.iter().map(valid).collect::<Vec<_>>()), c);
    let (rows, cols) = (g.rows, g.cols);
    let n = rows * cols;
    // base features: dB powers and ratios to the co-pol of the same file
    let mut base: Vec<(String, Vec<f32>, bool)> = Vec::new(); // (name, values, is_power)
    for (i, nm) in names.iter().enumerate() {
        let db: Vec<f32> = lin[i].iter().zip(valid.iter()).map(|(&v, &ok)| if ok && v > 0.0 { 10.0 * v.log10() } else { f32::NAN }).collect();
        base.push((format!("{nm}_dB"), db, true));
    }
    let nb = base.len();
    for i in 0..nb {
        let nm = &names[i];
        if nm.ends_with("_HH") {
            continue;
        }
        let pre = &nm[..nm.len() - 2];
        if let Some(j) = names.iter().position(|x| x == &format!("{pre}HH")) {
            let r: Vec<f32> = base[i].1.iter().zip(&base[j].1).map(|(a, b)| a - b).collect();
            base.push((format!("{nm}_minus_HH_dB"), r, false));
        }
    }
    let scales: Vec<usize> = o.scales.split(',').map(|s| s.trim().parse::<usize>().context("bad --scales")).collect::<Result<_>>()?;
    let mut feat: Vec<(String, Vec<f32>)> = Vec::new();
    for &w in &scales {
        for (nm, v, pw) in &base {
            if w <= 1 {
                feat.push((nm.clone(), v.clone()));
                continue;
            }
            let (m, s) = fo::window_mean_std(v, rows, cols, w | 1);
            feat.push((format!("{nm}_mean{w}"), m));
            if *pw {
                feat.push((format!("{nm}_std{w}"), s));
            }
        }
    }
    drop(base);
    let nf = feat.len();
    eprintln!("  {nf} features at {} m, {} valid pixels", g.dx, valid.iter().filter(|v| **v).count());
    // labels and classes
    let lab = raster::classes_on_grid(&o.labels, &g)?;
    let ignore: Vec<u8> = o.ignore.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let mut hist = [0usize; 256];
    for (&l, &ok) in lab.iter().zip(valid.iter()) {
        if ok {
            hist[l as usize] += 1;
        }
    }
    let classes: Vec<u8> = match &o.classes {
        Some(s) => s.split(',').map(|x| x.trim().parse::<u8>().context("bad --classes")).collect::<Result<_>>()?,
        None => (0..255u8).filter(|&v| hist[v as usize] >= o.min_class_px && !ignore.contains(&v)).collect(),
    };
    if classes.len() < 2 {
        bail!("fewer than 2 classes with enough pixels under the radar area; check --labels / --classes / --min-class-px");
    }
    if classes.len() > CLASS_COLOURS.len() {
        bail!("at most {} classes", CLASS_COLOURS.len());
    }
    let k = classes.len();
    let mut ci = [255u8; 256];
    for (i, &v) in classes.iter().enumerate() {
        ci[v as usize] = i as u8;
    }
    let names_map = match &o.names {
        Some(p) => read_names(p)?,
        None => Default::default(),
    };
    // chessboard
    let sq = ((o.square_km * 1000.0 / g.dx).round() as usize).max(4);
    let dark = |i: usize| ((i / cols) / sq + (i % cols) / sq) % 2 == 0;
    let labs = lab.as_slice().expect("standard layout");
    let vs = valid.as_slice().expect("standard layout");
    let row_of = |i: usize, out: &mut [f32]| {
        for (j, f) in feat.iter().enumerate() {
            out[j] = f.1[i];
        }
    };
    let ok_feat = |i: usize| feat.iter().all(|f| f.1[i].is_finite());
    let mut rng = Rng(o.seed);
    let mut train: Vec<usize> = Vec::new();
    let mut counts = vec![(0usize, 0usize, 0usize); k]; // (light pool, used, dark test)
    for (ki, &cv) in classes.iter().enumerate() {
        let mut pool: Vec<usize> = (0..n).filter(|&i| vs[i] && labs[i] == cv && !dark(i) && ok_feat(i)).collect();
        counts[ki].0 = pool.len();
        let take = pool.len().min(o.per_class);
        for j in 0..take {
            let r = j + rng.below(pool.len() - j);
            pool.swap(j, r);
        }
        pool.truncate(take);
        counts[ki].1 = take;
        train.extend(pool);
    }
    train.sort_unstable();
    let mut x = vec![0f32; train.len() * nf];
    let y: Vec<u8> = train.iter().map(|&i| ci[labs[i] as usize]).collect();
    for (t, &i) in train.iter().enumerate() {
        row_of(i, &mut x[t * nf..(t + 1) * nf]);
    }
    let t0 = Instant::now();
    let model = Forest::fit(&x, &y, k, &ForestParams { trees: o.trees, min_leaf: o.min_leaf, seed: o.seed });
    eprintln!("  random forest: {} trees on {} training pixels in {:.1} s", o.trees, train.len(), t0.elapsed().as_secs_f64());
    // probabilities for every valid pixel
    let pos: Vec<usize> = (0..n).filter(|&i| vs[i] && ok_feat(i)).collect();
    let mut prob = vec![0f32; pos.len() * k];
    prob.par_chunks_mut(k).zip(pos.par_iter()).for_each_init(|| vec![0f32; nf], |buf, (p, &i)| {
        row_of(i, buf);
        model.proba(buf, p);
    });
    if o.smooth > 1 {
        let mut is_train = vec![false; n];
        for &i in &train {
            is_train[i] = true;
        }
        let src: Vec<bool> = pos.iter().map(|&i| !is_train[i]).collect();
        fo::smooth_probs(&mut prob, k, &pos, &src, rows, cols, o.smooth | 1);
    }
    let arg: Vec<u8> = prob.par_chunks(k).map(|p| p.iter().enumerate().fold((0usize, f32::MIN), |b, (j, &v)| if v > b.1 { (j, v) } else { b }).0 as u8).collect();
    let conf: Vec<f32> = prob.par_chunks(k).map(|p| p.iter().cloned().fold(f32::MIN, f32::max)).collect();
    // outputs
    let mut map = Array2::<u8>::from_elem((rows, cols), 255);
    let mut cmap = Array2::<f32>::from_elem((rows, cols), f32::NAN);
    let ms = map.as_slice_mut().unwrap();
    let cs = cmap.as_slice_mut().unwrap();
    let in_ref = |l: u8| l != 255 && !ignore.contains(&l);
    for (t, &i) in pos.iter().enumerate() {
        if o.map_all || in_ref(labs[i]) {
            ms[i] = classes[arg[t] as usize];
            cs[i] = conf[t];
        }
    }
    let (mut rc, mut mc) = (Vec::new(), Vec::new());
    for (t, &i) in pos.iter().enumerate() {
        if dark(i) && ci[labs[i] as usize] != 255 {
            rc.push(ci[labs[i] as usize]);
            mc.push(arg[t]);
            counts[ci[labs[i] as usize] as usize].2 += 1;
        }
    }
    let ag = fo::agreement(&rc, &mc, k);
    let palette: Vec<(u8, [u8; 4])> = classes.iter().enumerate().map(|(i, &v)| (v, [CLASS_COLOURS[i][0], CLASS_COLOURS[i][1], CLASS_COLOURS[i][2], 255])).collect();
    write_tif_u8(&c.out.join("forest_type.tif"), &map, &g, Some(255))?;
    png_classes(&c.out.join("forest_type.png"), &map, &palette)?;
    write_tif_f32(&c.out.join("confidence.tif"), &cmap, &g)?;
    png_ramp(&c.out.join("confidence.png"), &cmap, 0.0, 1.0, &[(0.0, [140, 81, 10]), (0.5, [246, 232, 195]), (1.0, [27, 120, 55])])?;
    let mut refmap = Array2::<u8>::from_elem((rows, cols), 255);
    for ((r, cc), v) in refmap.indexed_iter_mut() {
        let l = lab[[r, cc]];
        if valid[[r, cc]] && ci[l as usize] != 255 {
            *v = l;
        }
    }
    png_classes(&c.out.join("reference_on_grid.png"), &refmap, &palette)?;
    // printed table + summary
    println!("forest types: {k} classes, {} training pixels (light squares), {} check pixels (dark squares, {} km squares)", train.len(), rc.len(), o.square_km);
    println!("agreement with the reference map on the dark squares: macro-F1 {:.3}, overall {:.3}, kappa {:.3}", ag.macro_f1, ag.overall, ag.kappa);
    let mut cl = Vec::new();
    for (i, &v) in classes.iter().enumerate() {
        let ar = area_of_class(&map, v, &g);
        let nm = names_map.get(&v).cloned().unwrap_or_else(|| format!("class {v}"));
        println!("  {v:>3} {nm:<48} F1 {:.3}  mapped {}", ag.per_class[i].2, ar.text());
        cl.push(json!({"code": v, "name": nm, "colour": format!("#{:02x}{:02x}{:02x}", CLASS_COLOURS[i][0], CLASS_COLOURS[i][1], CLASS_COLOURS[i][2]),
            "train_pool_pixels": counts[i].0, "train_pixels": counts[i].1, "check_pixels": counts[i].2,
            "precision": round3(ag.per_class[i].0), "recall": round3(ag.per_class[i].1), "f1": round3(ag.per_class[i].2), "mapped": a_json(&ar)}));
    }
    let imp: Vec<Value> = feat.iter().zip(&model.importance).map(|(f, v)| json!({"feature": f.0, "importance": round3(*v)})).collect();
    let mapped = area_of(&map.mapv(|v| v != 255), &g);
    let summary = json!({"command": "forest", "input": inputs_json(&inputs), "grid": grid_json(&g), "valid": a_json(&area_of(&valid, &g)), "mapped": a_json(&mapped),
        "labels": o.labels.display().to_string(),
        "settings": {"scales": scales, "square_km": o.square_km, "per_class": o.per_class, "trees": o.trees, "min_leaf": o.min_leaf, "smooth_px": o.smooth,
                     "map_all": o.map_all, "seed": o.seed, "looks": c.looks, "edge_px": c.edge, "features": nf},
        "agreement": {"what": "agreement with the reference map on dark chessboard squares never used for training; the reference is a map, not a field survey",
                      "macro_f1": round3(ag.macro_f1), "overall": round3(ag.overall), "kappa": round3(ag.kappa), "check_pixels": rc.len(),
                      "confusion_rows_reference_cols_map": ag.confusion},
        "classes": cl, "feature_importance": imp,
        "note": "Mapped from radar backscatter with a model trained on the reference map. Not confirmed on the ground."});
    save_json(&c.out.join("forest_summary.json"), &summary)?;
    println!("outputs in {}", c.out.display());
    Ok(())
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// "lat,lon"
fn parse_latlon(s: &str) -> Result<(f64, f64)> {
    let v: Vec<f64> = s.split(',').map(|x| x.trim().parse::<f64>()).collect::<std::result::Result<_, _>>().context("expected lat,lon")?;
    if v.len() != 2 || v[0].abs() > 90.0 || v[1].abs() > 180.0 {
        bail!("expected lat,lon in degrees, got {s}");
    }
    Ok((v[0], v[1]))
}

/// "south,west,north,east"
fn parse_bbox(s: &str) -> Result<[f64; 4]> {
    let v: Vec<f64> = s.split(',').map(|x| x.trim().parse::<f64>()).collect::<std::result::Result<_, _>>().context("expected south,west,north,east")?;
    if v.len() != 4 || v[0] >= v[2] || v[1] >= v[3] {
        bail!("--bbox needs south,west,north,east with south < north and west < east");
    }
    Ok([v[0], v[1], v[2], v[3]])
}

/// `qaoa`: one tiny flood patch, three solvers, one circuit. See src/qaoa.rs.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn qaoa_cmd(before: &Path, after: &Path, c: &Common, rows: usize, cols: usize, p_max: usize, coupling: f64, seed_db: Option<f32>, growth_db: Option<f32>, shots: usize, at: Option<&str>, model: &str) -> Result<()> {
    use sar_science_processor::flood_detect::{FloodDetectionOptions, RadarBand};
    use sar_science_processor::{ising, qaoa};
    let n = rows * cols;
    if n == 0 || n > qaoa::MAX_QUBITS {
        bail!("rows x cols must be 1..={} pixels (qubits), got {n}", qaoa::MAX_QUBITS);
    }
    if c.center.is_none() && c.bbox.is_none() {
        bail!("give --center LAT,LON (and --km, e.g. 3) or --bbox: the patch is read from a small area");
    }
    mkdir(&c.out)?;
    let pk = pick(c, &c.pol)?;
    let mut inputs = open_all(&[before.to_path_buf(), after.to_path_buf()], &pk)?;
    let band = if inputs[0].label.starts_with("SSAR") { RadarBand::SBand } else { RadarBand::LBand };
    let bo = FloodDetectionOptions::for_band(band);
    let seed = seed_db.unwrap_or(bo.seed_threshold_db.min(bo.min_change_db));
    let growth = growth_db.unwrap_or(bo.growth_threshold_db);
    if seed >= growth {
        bail!("seed threshold ({seed} dB) must be below the growth threshold ({growth} dB)");
    }
    let plan = raster::plan(&inputs, c.looks, area_arg(c)?)?;
    let g = plan.grid;
    let lin = raster::read_all(&mut inputs, &plan, scale_of(c)?, resample_of(c)?)?;
    // Same steps as the flood engine: dB, 3 x 3 median, change = after - before, stable water left out.
    let b = algo::median3(&to_db(&lin[0]));
    let a = algo::median3(&to_db(&lin[1]));
    let (hr, wc) = a.dim();
    let perm = bo.permanent_water_thresh_db;
    let eligible = Array2::from_shape_fn((hr, wc), |(r, cc)| {
        let (x, y) = (a[[r, cc]], b[[r, cc]]);
        x.is_finite() && y.is_finite() && !(x < perm && y < perm)
    });
    let delta = Array2::from_shape_fn((hr, wc), |(r, cc)| a[[r, cc]] - b[[r, cc]]);
    if !(0.0..=3.0).contains(&coupling) {
        bail!("--coupling must be 0 to 3 (the exact cut needs J >= 0)");
    }
    // Fields. engine: seed/growth band of the flood engine. otsu: Otsu threshold T of this area's change,
    // h = (T - change) / w with w = half the distance between the two Otsu class means, clamped to +-3.
    let vals: Vec<f32> = delta.iter().zip(eligible.iter()).filter(|(d, &e)| e && d.is_finite()).map(|(d, _)| *d).collect();
    let (otsu_t, otsu_means) = {
        let lo = vals.iter().cloned().fold(f32::MAX, f32::min).max(-30.0);
        let hi = vals.iter().cloned().fold(f32::MIN, f32::max).min(30.0);
        match (vals.len() >= 16 && hi > lo).then(|| algo::otsu(&vals, lo, hi, 256)).flatten() {
            Some(t) => {
                let (mut s0, mut n0, mut s1, mut n1) = (0f64, 0usize, 0f64, 0usize);
                for &v in &vals {
                    if v < t { s0 += v as f64; n0 += 1 } else { s1 += v as f64; n1 += 1 }
                }
                (Some(t), (n0 > 0 && n1 > 0).then(|| (s0 / n0 as f64, s1 / n1 as f64)))
            }
            None => (None, None),
        }
    };
    let h_all = match model {
        "engine" => ising::fields(&delta, &eligible, seed, growth),
        "otsu" => {
            let (t, (m0, m1)) = otsu_t.zip(otsu_means).context("Otsu found no two classes in this area; use a larger --km")?;
            let w = ((m1 - m0) / 2.0).max(0.25) as f32;
            Array2::from_shape_fn((hr, wc), |(r, cc)| if eligible[[r, cc]] { ((t - delta[[r, cc]]) / w).clamp(-ising::H_MAX, ising::H_MAX) } else { 0.0 })
        }
        m => bail!("--model must be engine or otsu, got {m}"),
    };
    // Whole area: threshold alone (J = 0), exact minimum (minimum cut), simulated bifurcation.
    let t = Instant::now();
    let sq_exact = ising::solve_exact(&h_all, &eligible, coupling as f32);
    let t_cut = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let sq_sb = ising::solve_sb(&h_all, &eligible, &ising::IsingParams { coupling: coupling as f32, ..Default::default() });
    let t_sq_sb = t.elapsed().as_secs_f64();
    let sq_thr = Array2::from_shape_fn((hr, wc), |(r, cc)| eligible[[r, cc]] && h_all[[r, cc]] > 0.0);
    let px_m2 = g.pixel_area_m2(hr / 2);
    let sq_map = |m: &Array2<bool>| -> Vec<String> {
        (0..hr).map(|r| (0..wc).map(|cc| if !eligible[[r, cc]] { '.' } else if m[[r, cc]] { '1' } else { '0' }).collect()).collect()
    };
    let e_exact = ising::energy(&sq_exact, &h_all, &eligible, coupling as f32);
    let sq_res = |m: &Array2<bool>, secs: Option<f64>| {
        let water = m.iter().filter(|&&w| w).count();
        let km2 = water as f64 * px_m2 / 1e6;
        let diff = m.iter().zip(sq_exact.iter()).filter(|(a, b)| a != b).count();
        let e = ising::energy(m, &h_all, &eligible, coupling as f32);
        json!({"water_pixels": water, "water_km2": (km2 * 100.0).round() / 100.0, "water_acres": (km2 * 1e6 / raster::M2_PER_ACRE).round(),
               "energy": e, "energy_above_exact": e - e_exact, "pixels_differing_from_exact": diff, "seconds": secs, "map": sq_map(m)})
    };
    let square = json!({
        "rows": hr, "cols": wc, "pixel_m": g.dx, "eligible_pixels": eligible.iter().filter(|&&e| e).count(),
        "side_km": [(hr as f64 * g.dy.abs() / 1000.0 * 100.0).round() / 100.0, (wc as f64 * g.dx.abs() / 1000.0 * 100.0).round() / 100.0],
        "bounds_latlon": g.bounds_latlon(),
        "map_key": {"1": "new water", "0": "not new water", ".": "left out (no data or stable water)"},
        "threshold_alone": sq_res(&sq_thr, None),
        "exact_minimum_cut": sq_res(&sq_exact, Some(t_cut)),
        "simulated_bifurcation": sq_res(&sq_sb, Some(t_sq_sb)),
        "exact_note": "Minimum s-t cut (max-flow): with J >= 0 this energy is submodular, so the cut is the proven global minimum, the same energy an exact solver such as CPLEX must reach.",
    });
    let patch_h = |r0: usize, c0: usize| -> Vec<f64> { (0..n).map(|k| h_all[[r0 + k / cols, c0 + k % cols]] as f64).collect() };
    let all_ok = |r0: usize, c0: usize| (0..n).all(|k| eligible[[r0 + k / cols, c0 + k % cols]]);
    if hr < rows || wc < cols {
        bail!("the area is smaller than the patch; use a larger --km");
    }
    // Pick the patch: all pixels usable, both answers present, and the exact Ising answer differs most
    // from a plain threshold (sign of h), i.e. where the neighbour term matters.
    let (r0, c0, how) = if let Some(s) = at {
        let (x, y) = s.split_once(',').context("--at ROW,COL")?;
        let (r0, c0) = (x.trim().parse::<usize>()?, y.trim().parse::<usize>()?);
        if r0 + rows > hr || c0 + cols > wc {
            bail!("--at is outside the read area ({hr} x {wc} pixels)");
        }
        (r0, c0, "given with --at")
    } else {
        let mut cands: Vec<(usize, usize, usize)> = Vec::new();
        for r0 in 0..=hr - rows {
            for c0 in 0..=wc - cols {
                if !all_ok(r0, c0) {
                    continue;
                }
                let h = patch_h(r0, c0);
                let pos = h.iter().filter(|&&v| v > 0.0).count();
                if pos == 0 || pos == n {
                    continue;
                }
                let unsure = h.iter().filter(|&&v| v.abs() < 1.5).count();
                cands.push((unsure * 100 + pos.min(n - pos), r0, c0));
            }
        }
        if cands.is_empty() {
            bail!("no {rows} x {cols} patch here has both water-like and land-like change; try another --center or a larger --km");
        }
        cands.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
        cands.truncate(300);
        let mut best = (0usize, 0usize, 0usize, 0usize);
        for &(score, r0, c0) in &cands {
            let pr = qaoa::Problem::grid(rows, cols, patch_h(r0, c0), coupling);
            let (gs, _, _) = qaoa::brute_force(&pr.energies());
            let diff = (0..n).filter(|&k| (gs >> k & 1 == 1) != (pr.h[k] > 0.0)).count();
            if (diff, score) > (best.0, best.1) {
                best = (diff, score, r0, c0);
            }
        }
        (best.2, best.3, "chosen automatically: mixed water and land, where neighbours change the threshold answer most")
    };
    let h = patch_h(r0, c0);
    let pr = qaoa::Problem::grid(rows, cols, h.clone(), coupling);
    let e = pr.energies();
    let t = Instant::now();
    let (gs, ge, ties) = qaoa::brute_force(&e);
    let t_brute = t.elapsed().as_secs_f64();
    let thr_state: usize = (0..n).filter(|&k| h[k] > 0.0).map(|k| 1 << k).sum();
    let h2 = Array2::from_shape_vec((rows, cols), h.iter().map(|&v| v as f32).collect())?;
    let el2 = Array2::from_elem((rows, cols), true);
    let t = Instant::now();
    let sb = ising::solve_sb(&h2, &el2, &ising::IsingParams { coupling: coupling as f32, ..Default::default() });
    let t_sb = t.elapsed().as_secs_f64();
    let sb_state: usize = sb.iter().enumerate().filter(|(_, &w)| w).map(|(k, _)| 1 << k).sum();
    let t = Instant::now();
    let runs = qaoa::run_qaoa(&pr, p_max);
    let t_qaoa = t.elapsed().as_secs_f64();
    let last = runs.last().context("no QAOA run")?;
    let counts = qaoa::sample(&last.probs, shots, 7);
    let shots_ground: usize = counts.iter().filter(|(z, _)| (e[*z] - ge).abs() < 1e-9).map(|(_, k)| k).sum();
    for r in &runs {
        std::fs::write(c.out.join(format!("qaoa_p{}.qasm", r.p)), qaoa::to_qasm(&pr, r))?;
    }
    let bits = |z: usize| -> Vec<Vec<u8>> { (0..rows).map(|r| (0..cols).map(|cc| (z >> (r * cols + cc) & 1) as u8).collect()).collect() };
    let qiskit_str = |z: usize| -> String { (0..n).rev().map(|k| if z >> k & 1 == 1 { '1' } else { '0' }).collect() };
    let state = |z: usize| json!({"map": bits(z), "energy": e[z], "qiskit_bitstring": qiskit_str(z), "is_exact_minimum": (e[z] - ge).abs() < 1e-9});
    let (q, qc) = pr.qubo();
    let px = |r: usize, cc: usize| {
        let (gr, gc) = ((r0 + r) as f64 + 0.5, (c0 + cc) as f64 + 0.5);
        g.latlon(gr, gc).map(|(la, lo)| json!([la, lo]))
    };
    let mut top: Vec<(usize, f64)> = last.probs.iter().cloned().enumerate().collect();
    top.sort_by(|x, y| y.1.total_cmp(&x.1));
    let out = json!({
        "what": "One small flood patch as an Ising / QUBO problem. Same model as the flood engine's --method ising. The quantum circuit is simulated exactly on this computer; qaoa_p*.qasm runs on IBM Quantum.",
        "files": {"before": before, "after": after},
        "band": if band == RadarBand::SBand { "S" } else { "L" },
        "pixel_m": g.dx,
        "patch": {"rows": rows, "cols": cols, "qubits": n, "top_left_in_area": [r0, c0], "how": how,
                   "pixel_centres_latlon": (0..rows).map(|r| (0..cols).map(|cc| px(r, cc)).collect::<Vec<_>>()).collect::<Vec<_>>()},
        "square": square,
        "model": {"energy": "E = - sum_i h_i s_i - J sum_<ij> s_i s_j, s = +1 new water", "fields_from": model,
                  "otsu_threshold_db": otsu_t, "otsu_class_means_db": otsu_means.map(|(a, b)| [a, b]),
                  "seed_db": if model == "engine" { Some(seed) } else { None }, "growth_db": if model == "engine" { Some(growth) } else { None },
                  "coupling_j": coupling, "h": h.chunks(cols).map(|r| r.to_vec()).collect::<Vec<_>>(),
                  "change_db": (0..rows).map(|r| (0..cols).map(|cc| delta[[r0 + r, c0 + cc]]).collect::<Vec<_>>()).collect::<Vec<_>>(),
                  "pairs": pr.pairs.len(), "qubo_matrix_upper": q, "qubo_constant": qc, "states": 1usize << n},
        "threshold_only": state(thr_state),
        "brute_force": {"best": state(gs), "states_with_min_energy": ties, "seconds": t_brute,
                        "note": "The patch is solved on its own (its border edges to the rest of the area are left out), so it can differ from the whole-area answer."},
        "simulated_bifurcation": {"best": state(sb_state), "seconds": t_sb},
        "qaoa": {
            "simulator": "exact statevector in Rust (no noise)", "seconds_all_depths": t_qaoa,
            "depths": runs.iter().map(|r| json!({"p": r.p, "gammas": r.gammas, "betas": r.betas, "scale": r.scale,
                "expected_energy": r.expected_energy, "approximation_ratio": r.approximation_ratio,
                "prob_exact_minimum": r.prob_ground_state, "most_likely": state(r.most_likely_state),
                "most_likely_prob": r.most_likely_prob, "optimizer_evaluations": r.evaluations,
                "qasm": format!("qaoa_p{}.qasm", r.p)})).collect::<Vec<_>>(),
            "top_states_last_depth": top.iter().take(8).map(|&(z, pz)| json!({"prob": pz, "state": state(z)})).collect::<Vec<_>>(),
            "shots": shots, "shots_on_exact_minimum": shots_ground,
            "counts_top": counts.iter().take(8).map(|&(z, k)| json!({"qiskit_bitstring": qiskit_bitstring(z, n), "count": k})).collect::<Vec<_>>(),
        },
        "honest_note": "On a patch this small a classical computer checks every answer in well under a second. QAOA here shows how the problem maps to qubits, not a speed-up.",
    });
    save_json(&c.out.join("qaoa_summary.json"), &out)?;
    println!("{}", serde_json::to_string_pretty(&json!({
        "qubits": n, "patch_top_left": [r0, c0], "exact_min_energy": ge, "model": model, "otsu_threshold_db": otsu_t,
        "square": {"pixels": [hr, wc], "otsu_or_threshold_water_px": sq_thr.iter().filter(|&&w| w).count(), "exact_water_px": sq_exact.iter().filter(|&&w| w).count(),
                   "sb_water_px": sq_sb.iter().filter(|&&w| w).count(), "cut_seconds": t_cut, "sb_energy_above_exact": ising::energy(&sq_sb, &h_all, &eligible, coupling as f32) - e_exact},
        "threshold_energy": e[thr_state], "sb_energy": e[sb_state],
        "qaoa": runs.iter().map(|r| json!({"p": r.p, "prob_exact_minimum": r.prob_ground_state, "approximation_ratio": r.approximation_ratio, "most_likely_is_exact": (e[r.most_likely_state] - ge).abs() < 1e-9})).collect::<Vec<_>>(),
        "out": c.out,
    }))?);
    Ok(())
}

fn qiskit_bitstring(z: usize, n: usize) -> String {
    (0..n).rev().map(|k| if z >> k & 1 == 1 { '1' } else { '0' }).collect()
}
