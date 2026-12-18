use anyhow::Result;
use clap::Parser;
use log::{info, warn};
use sar_science_processor::crash_journal;
use sar_science_processor::io::{save_geotiff_f32, save_sar_geotiff, save_sar_image};
use sar_science_processor::nisar_parser;
use std::path::{Path, PathBuf};

/// SAR Science Processor — Memory-Efficient InSAR & GCOV Engine
///
/// Processes NISAR L-band products with aggressive memory management:
/// - HDF5 hyperslab crop-before-load (< 200 MB per SLC)
/// - Early multilooking to reduce working arrays to < 12 MB
/// - Explicit drop() boundaries at each phase transition
///
/// Reference implementations:
/// - SNAPHU tiled unwrapping: https://github.com/isce-framework/snaphu-py
/// - PyGMTSAR lazy chunked processing: https://github.com/AlexeyPechnikov/pygmtsar
/// - ISCE InSAR pipeline: https://insar.dev/
#[derive(Parser, Debug)]
#[command(
    name = "sar_science_processor",
    version = "0.1.0",
    about = "SAR Science: Memory-efficient InSAR & GCOV processing for NISAR products"
)]
struct Cli {
    /// Input file: NISAR HDF5 (.h5) — RSLC, GSLC, or GCOV
    #[arg(short, long, value_name = "FILE")]
    input: Option<PathBuf>,

    /// Secondary input file for InSAR (Slave SLC image)
    #[arg(long, value_name = "SLAVE_FILE")]
    slave: Option<PathBuf>,

    /// Output base path (extensions added automatically)
    #[arg(short, long, default_value = "sar_science_out")]
    output: String,

    /// Polarisation channel to process (HH, VV, HV, VH)
    #[arg(short, long, default_value = "HH")]
    polarization: String,

    /// Processing mode: flood | gcov | insar-legacy (old single-pair InSAR; new InSAR is `nisar_hydro insar-*`)
    #[arg(long, default_value = "gcov")]
    mode: String,

    // ── Geographic Crop (Required for InSAR) ─────────────────────────────
    /// Center latitude for geographic crop (user-provided text)
    #[arg(long)]
    crop_lat: Option<f64>,

    /// Center longitude for geographic crop (user-provided text)
    #[arg(long)]
    crop_lon: Option<f64>,

    /// Crop preset: 1x1km, 5x5km, 1x2km (rectangular window)
    #[arg(long, default_value = "5x5km")]
    crop_preset: String,

    // ── InSAR Pipeline Parameters ────────────────────────────────────────
    /// Spatial multilook factor (default: 4 for 4×4 averaging)
    #[arg(long, default_value = "4")]
    multilook_factor: usize,

    /// Coherence threshold for PS point selection (default: 0.85)
    #[arg(long, default_value = "0.85")]
    coherence_threshold: f32,

    /// Path to external SWBD water body mask (.wbd file)
    #[arg(long, value_name = "WATER_MASK_FILE")]
    water_mask: Option<PathBuf>,

    // ── Radar Band Preset ─────────────────────────────────────────
    /// Radar band: l | s | c | x (sets default thresholds for L-band, S-band, C-band, or X-band)
    #[arg(long, default_value = "l")]
    radar_band: String,

    // ── Flood Mapping Parameters ─────────────────────────────────────────
    /// Path to optional helper GUNW file for coherence fusion
    #[arg(long, value_name = "GUNW_FILE")]
    gunw: Option<PathBuf>,

    // Detection settings. When a flag is omitted the radar-band default is used
    // (FloodDetectionOptions::for_band); when given, it is applied as is, on any band.

    /// Minimum dB change for flood candidates (band default: L -3.0, S -2.7)
    #[arg(long, allow_hyphen_values = true)]
    min_change_db: Option<f32>,

    /// Seed dB threshold for region growing (band default: L -5.0, S -4.8)
    #[arg(long, allow_hyphen_values = true)]
    seed_threshold_db: Option<f32>,

    /// Growth dB threshold for region growing (band default: L -2.5, S -2.2)
    #[arg(long, allow_hyphen_values = true)]
    growth_threshold_db: Option<f32>,

    /// Minimum connected component area in pixels (band default: 8)
    #[arg(long)]
    min_area_pixels: Option<usize>,

    /// Swath boundary erosion in pixels to remove edge roll-off (band default: 3)
    #[arg(long)]
    swath_edge_erosion: Option<usize>,

    /// Permanent-water floor in dB; omitted uses the calibrated radar-band default
    #[arg(long, allow_hyphen_values = true)]
    permanent_water_thresh_db: Option<f32>,

    /// Detection method: v1 (the default), v2 (stable water must also be dark on the later date:
    /// L-band -14 dB; other bands unchanged until checked, see scripts/dswx_check/README.md),
    /// ki (Kittler-Illingworth seed), tiled (tile-based Otsu seed), vote (2 of 3: v1, tiled, later-date water)
    /// or ising (quantum-inspired: Ising model solved by simulated bifurcation instead of region growing).
    #[arg(long, default_value = "v1")]
    method: String,

    /// Ising method: neighbour coupling J (default 0.5)
    #[arg(long)]
    ising_coupling: Option<f32>,

    /// Ising method: simulated-bifurcation steps (default 300)
    #[arg(long)]
    ising_steps: Option<usize>,

    /// Method v2 cap in dB for stable water on the later date; given, it applies on any band and method
    #[arg(long, allow_hyphen_values = true)]
    active_water_max_db: Option<f32>,
}

/// Parse crop preset string into rectangular half-dimensions (km)
fn parse_crop_preset(preset: &str) -> (f64, f64) {
    match preset.to_lowercase().as_str() {
        "full" => (150.0, 150.0), // Full swath footprint placeholder
        "1x1km" => (0.5, 0.5),     // 1 km × 1 km → ±0.5 km
        "5x5km" => (2.5, 2.5),     // 5 km × 5 km → ±2.5 km
        "1x2km" => (0.5, 1.0),     // 1 km × 2 km → ±0.5 lat, ±1.0 lon
        "10x10km" => (5.0, 5.0),   // 10 km × 10 km
        "20x20km" => (10.0, 10.0), // 20 km × 20 km
        _ => {
            warn!("Unknown crop preset '{}', defaulting to 5x5km", preset);
            (2.5, 2.5)
        }
    }
}

fn main() -> Result<()> {
    env_logger::init();

    // Install panic hook that writes to crash journal
    std::panic::set_hook(Box::new(|info| {
        crash_journal::panic_hook(info);
        // Also print to stderr for immediate visibility
        eprintln!("\n💀 PANIC: {}", info);
    }));

    let mut cli = Cli::parse();

    fn normalize_file_path(p: &std::path::Path) -> PathBuf {
        if p.exists() {
            return p.to_path_buf();
        }
        let s = p.to_string_lossy();
        let with_slash = PathBuf::from(format!("/{}", s.trim_start_matches('/')));
        if with_slash.exists() {
            info!("Auto-correcting path missing leading slash: {:?} -> {:?}", p, with_slash);
            return with_slash;
        }
        p.to_path_buf()
    }

    if let Some(ref mut inp) = cli.input {
        *inp = normalize_file_path(inp);
    }
    if let Some(ref mut slv) = cli.slave {
        *slv = normalize_file_path(slv);
    }
    if let Some(ref mut gnw) = cli.gunw {
        *gnw = normalize_file_path(gnw);
    }
    if let Some(ref mut wtr) = cli.water_mask {
        *wtr = normalize_file_path(wtr);
    }

    // Initialize crash journal in the output directory (or current dir)
    let journal_dir = if cli.output.is_empty() {
        PathBuf::from(".")
    } else {
        Path::new(&cli.output)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    };
    crash_journal::init_journal(&journal_dir);

    info!("╔══════════════════════════════════════════════╗");
    info!("║    SAR Science Processor  v0.1.0             ║");
    info!("║    Memory-Efficient InSAR & GCOV Engine      ║");
    info!("╚══════════════════════════════════════════════╝");

    crash_journal::phase("STARTUP", &format!(
        "mode={} input={:?}",
        cli.mode,
        cli.input.as_ref().map(|p| p.file_name().unwrap_or_default())
    ));

    let input = cli.input.as_ref().expect("--input <FILE> is required");

    let ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match cli.mode.as_str() {
        // ═══════════════════════════════════════════════════════════════════
        //  MODE: GCOV Visualization (8 GB → 3 MB PNG)
        // ═══════════════════════════════════════════════════════════════════
        "gcov" => {
            info!("╔══════════════════════════════════════════════╗");
            info!("║         GCOV Visualization Pipeline          ║");
            info!("╚══════════════════════════════════════════════╝");

            if ext != "h5" && ext != "hdf5" && ext != "he5" {
                anyhow::bail!("GCOV mode requires a NISAR HDF5 file (.h5), got .{}", ext);
            }

            let crop = if let (Some(lat), Some(lon)) = (cli.crop_lat, cli.crop_lon) {
                let (lat_half, lon_half) = parse_crop_preset(&cli.crop_preset);
                Some(nisar_parser::CropRegion {
                    center_lat: lat,
                    center_lon: lon,
                    radius_km: lat_half.max(lon_half), // Use larger dimension for circular approximation
                })
            } else {
                None
            };

            info!("[1/4] Parsing NISAR GCOV product...");
            let product = if let Some(ref crop_region) = crop {
                info!(
                    "  Geographic crop: ({:.4}°, {:.4}°) preset={}",
                    crop_region.center_lat, crop_region.center_lon, cli.crop_preset
                );
                nisar_parser::validate_crop_intersection(input, crop_region)?;
                nisar_parser::parse_nisar_cropped(input, &cli.polarization, crop_region)?
            } else {
                nisar_parser::parse_nisar_auto(input, &cli.polarization)?
            };

            info!(
                "  Product: {:?} ({}×{})",
                product.product_type,
                product.slc.nrows(),
                product.slc.ncols()
            );

            // Emit georef event for gateway
            if let Some(ref bb) = product.bbox {
                if let Ok(serialized) = serde_json::to_string(&serde_json::json!({
                    "event": "georef",
                    "bbox": {
                        "south": bb.south,
                        "north": bb.north,
                        "west": bb.west,
                        "east": bb.east
                    }
                })) {
                    println!("{}", serialized);
                }
            }

            let mut output_png = cli.output.clone();
            if output_png.ends_with(".tif") {
                output_png = output_png.replace(".tif", ".png");
            } else if !output_png.ends_with(".png") {
                output_png = format!("{}.png", output_png);
            }

            info!("[2/4] Rendering SAR image (multilook + log-scale + gamma)...");
            save_sar_image(product.slc.view(), &output_png)?;

            info!("[3/4] Saving GeoTIFF...");
            let output_tif = output_png.replace(".png", ".tif");
            let bbox_arr = if let Some(ref bb) = product.bbox {
                [bb.west, bb.south, bb.east, bb.north]
            } else {
                [-180.0, -90.0, 180.0, 90.0]
            };

            // Compute intensity for GeoTIFF
            let mut intensity =
                ndarray::Array2::<f32>::zeros((product.slc.nrows(), product.slc.ncols()));
            use rayon::prelude::*;
            intensity
                .axis_iter_mut(ndarray::Axis(0))
                .into_par_iter()
                .enumerate()
                .for_each(|(r, mut row_view)| {
                    for c in 0..product.slc.ncols() {
                        let p = product.slc[[r, c]];
                        if p.re.is_finite() && p.im.is_finite() {
                            row_view[c] = p.re.powi(2) + p.im.powi(2);
                        }
                    }
                });

            save_sar_geotiff(intensity.view(), &output_tif, bbox_arr)?;
            info!("  ✓ GeoTIFF: {}", output_tif);

            // Save GeoJSON bounding box
            let geojson_path = output_tif.replace(".tif", ".geo.json");
            let geojson = serde_json::json!({
                "type": "Feature",
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [[
                        [bbox_arr[0], bbox_arr[1]],
                        [bbox_arr[2], bbox_arr[1]],
                        [bbox_arr[2], bbox_arr[3]],
                        [bbox_arr[0], bbox_arr[3]],
                        [bbox_arr[0], bbox_arr[1]],
                    ]]
                },
                "properties": {}
            });
            std::fs::write(&geojson_path, serde_json::to_string(&geojson)?)?;

            info!("[4/4] Emitting gateway events...");
            println!("{{\"event\":\"output\",\"path\":\"{}\"}}", output_png);

            info!("╔══════════════════════════════════════════════╗");
            info!("║       GCOV Pipeline Complete ✓               ║");
            info!("╚══════════════════════════════════════════════╝");
        }

        // ═══════════════════════════════════════════════════════════════════
        //  MODE: InSAR (Master + Slave → Displacement)
        //  Memory-safe pipeline with explicit drop() boundaries
        // ═══════════════════════════════════════════════════════════════════
        "insar" => {
            anyhow::bail!(
                "--mode insar was renamed --mode insar-legacy (old single-pair pipeline, kept for reference).\n\
                 For InSAR use nisar_hydro: insar-deform (GUNW -> LOS mm), insar-ifg (two GSLC), insar-compare."
            );
        }

        "insar-legacy" => {
            info!("╔══════════════════════════════════════════════╗");
            info!("║       InSAR Displacement Pipeline            ║");
            info!("║   (Memory-Safe Crop + Early Multilook)       ║");
            info!("╚══════════════════════════════════════════════╝");

            if ext != "h5" && ext != "hdf5" && ext != "he5" {
                anyhow::bail!("InSAR mode requires NISAR HDF5 files (.h5), got .{}", ext);
            }

            // ── Phase 0: Validate crop coordinates ────────────────────────
            let (crop_lat, crop_lon) = match (cli.crop_lat, cli.crop_lon) {
                (Some(lat), Some(lon)) => (lat, lon),
                _ => anyhow::bail!(
                    "InSAR mode requires --crop-lat and --crop-lon to prevent RAM blowup.\n\
                     Example: --crop-lat 18.7692 --crop-lon 82.8334 --crop-preset 5x5km"
                ),
            };

            let (lat_half_km, lon_half_km) = parse_crop_preset(&cli.crop_preset);
            info!(
                "  Crop window: ({:.4}°, {:.4}°) ± {:.1}×{:.1} km [{}]",
                crop_lat,
                crop_lon,
                lat_half_km * 2.0,
                lon_half_km * 2.0,
                cli.crop_preset
            );

            let crop_region = nisar_parser::CropRegion {
                center_lat: crop_lat,
                center_lon: crop_lon,
                radius_km: lat_half_km.max(lon_half_km),
            };

            // ── Phase 1: Load Master SLC (cropped hyperslab) ──────────────
            info!("[1/13] Loading Master SLC (cropped): {:?}", input);
            nisar_parser::validate_crop_intersection(input, &crop_region)?;
            let master_product =
                nisar_parser::parse_nisar_cropped(input, &cli.polarization, &crop_region)?;
            let bbox = master_product.bbox.clone();
            let focused = master_product.slc;
            let master_params = master_product.params;
            info!(
                "  Master loaded: {}×{} ({:.1} MB)",
                focused.nrows(),
                focused.ncols(),
                (focused.nrows() * focused.ncols() * 8) as f64 / 1_048_576.0
            );

            // Emit georef for gateway
            if let Some(ref bb) = bbox {
                if let Ok(serialized) = serde_json::to_string(&serde_json::json!({
                    "event": "georef",
                    "bbox": {
                        "south": bb.south,
                        "north": bb.north,
                        "west": bb.west,
                        "east": bb.east
                    }
                })) {
                    println!("{}", serialized);
                }
            }

            // ── Phase 2: Load Slave SLC (cropped hyperslab) ───────────────
            let slave_path = cli.slave.as_ref().unwrap_or(input);
            info!("[2/13] Loading Slave SLC (cropped): {:?}", slave_path);
            nisar_parser::validate_crop_intersection(slave_path, &crop_region)?;
            let slave_product =
                nisar_parser::parse_nisar_cropped(slave_path, &cli.polarization, &crop_region)?;
            let slave_data = slave_product.slc;
            info!(
                "  Slave loaded: {}×{} ({:.1} MB)",
                slave_data.nrows(),
                slave_data.ncols(),
                (slave_data.nrows() * slave_data.ncols() * 8) as f64 / 1_048_576.0
            );

            // ── Phase 3: Coregistration ───────────────────────────────────
            info!("[3/13] Coregistering slave to master...");
            let aligned_slave = {
                if focused.dim() == slave_data.dim() && std::ptr::eq(input, slave_path) {
                    info!("  Self-interferometry: skipping coregistration");
                    slave_data
                } else {
                    let aligned = sar_science_processor::coregister::coregister(
                        &focused,
                        &slave_data,
                        64, // patch_size
                        32, // overlap
                        2,  // oversample_factor
                    )?;
                    drop(slave_data); // ← FREE raw slave (~200 MB)
                    info!("  ✓ Slave coregistered and raw slave dropped");
                    aligned
                }
            };

            // ── Phase 4: Early Multilooking ───────────────────────────────
            let ml_factor = cli.multilook_factor;
            info!(
                "[4/13] Early multilooking ({}×{} spatial averaging)...",
                ml_factor, ml_factor
            );
            let ml_master =
                sar_science_processor::multilook::multilook(&focused, ml_factor, ml_factor);
            let ml_slave =
                sar_science_processor::multilook::multilook(&aligned_slave, ml_factor, ml_factor);
            info!(
                "  {}×{} → {}×{} (reduction: {}×)",
                focused.nrows(),
                focused.ncols(),
                ml_master.nrows(),
                ml_master.ncols(),
                ml_factor * ml_factor
            );

            // ── FREE full-resolution arrays ──
            drop(focused); // ← FREE ~200 MB
            drop(aligned_slave); // ← FREE ~200 MB
            info!(
                "  ✓ Full-resolution arrays dropped. Working set: {:.1} MB",
                (ml_master.nrows() * ml_master.ncols() * 8 * 2) as f64 / 1_048_576.0
            );

            // ── Phase 5: Interferogram + Coherence ────────────────────────
            info!("[5/13] Computing interferogram (master × conj(slave))...");
            let ifgram = sar_science_processor::insar::compute_interferogram(&ml_master, &ml_slave);

            info!("[5/13] Estimating coherence (SAT O(n²), window=5)...");
            let mut coherence =
                sar_science_processor::insar::estimate_coherence(&ml_master, &ml_slave, 5);
            drop(ml_slave); // ← FREE multilooked slave

            // ── Phase 6: Water Body Masking ───────────────────────────────
            if let Some(ref wbd_path) = cli.water_mask {
                info!("[6/13] Applying SWBD water body mask from {:?}", wbd_path);
                match sar_science_processor::water_mask::read_swbd_wbd(wbd_path) {
                    Ok(mask) => {
                        sar_science_processor::water_mask::apply_external_water_mask(
                            &mut coherence,
                            &mask,
                        );
                    }
                    Err(e) => warn!("  Water mask failed: {:?}. Skipping.", e),
                }
            } else {
                info!("[6/13] Water masking: skipped (no --water-mask)");
            }

            // ── Phase 7: Goldstein Adaptive Phase Filter ──────────────────
            info!("[7/13] Applying Goldstein adaptive phase filter...");
            let filtered_ifgram =
                sar_science_processor::phase_filter::goldstein_filter(&ifgram, &coherence, 32, 16);

            // ── Phase 8: Extract wrapped phase ────────────────────────────
            info!("[8/13] Extracting wrapped phase...");
            let wrapped_phase = sar_science_processor::insar::extract_phase(&filtered_ifgram);

            // ── Phase 9: Phase Unwrapping ─────────────────────────────────
            info!("[9/13] Unwrapping phase (quality-guided flood fill)...");
            let unwrapped_phase =
                sar_science_processor::unwrap::unwrap_phase(&wrapped_phase, &coherence);

            // ── Phase 10: Topographic phase ───────────────────────────────
            // Not removed. The old step used an all-zero DEM, a fixed 900 km range and 35° incidence,
            // so it subtracted nothing while logging that it had. Removed on 2026-12-18.
            info!("[10/13] Topographic phase: NOT removed (no DEM support in this legacy mode)");
            let defo_phase = unwrapped_phase;

            // ── Phase 11: Phase Deramping ─────────────────────────────────
            info!("[11/13] Removing orbital/atmospheric phase ramp (2D linear)...");
            let defo_phase = sar_science_processor::deramp::deramp_phase(
                &defo_phase,
                &coherence,
                cli.coherence_threshold,
            );

            // ── Phase 12: PS-InSAR Analysis ───────────────────────────────
            info!("[12/13] Analyzing persistent scatterers (PS-InSAR)...");
            let bbox_arr = bbox.as_ref().map(|b| [b.south, b.west, b.north, b.east]);
            let options = sar_science_processor::infra_health::InfraHealthOptions {
                bbox: bbox_arr,
                wavelength_m: master_params.wavelength() as f32,
                coherence_threshold: cli.coherence_threshold,
                max_points: 2000,
            };
            let report = sar_science_processor::infra_health::analyze_infrastructure_unwrapped(
                &defo_phase,
                &coherence,
                &options,
            );

            info!(
                "  PS summary: {} points, {}S/{}C/{}A/{}CR, max_disp={:.2}mm",
                report.summary.total_ps_points,
                report.summary.stable_count,
                report.summary.caution_count,
                report.summary.alert_count,
                report.summary.critical_count,
                report.summary.max_displacement_mm,
            );

            // ── Phase 13: Save Outputs ────────────────────────────────────
            info!("[13/13] Saving InSAR output products...");
            let base = cli.output.replace(".tif", "").replace(".png", "");
            let bbox_opt = bbox.as_ref().map(|b| [b.west, b.south, b.east, b.north]);

            // Convert phase to displacement (mm) using exact sensor wavelength
            let wl_m = master_params.wavelength() as f32;
            let displacement_mm = defo_phase.mapv(|phi| {
                if phi.is_finite() {
                    phi * wl_m * 1000.0 / (4.0 * std::f32::consts::PI)
                } else {
                    f32::NAN
                }
            });

            // Deformation GeoTIFF
            let defo_path = format!("{}_defo_phase.tif", base);
            save_geotiff_f32(displacement_mm.view(), &defo_path, bbox_opt)?;
            info!("  ✓ Displacement GeoTIFF: {}", defo_path);

            // Coherence GeoTIFF
            let coh_path = format!("{}_coherence.tif", base);
            save_geotiff_f32(coherence.view(), &coh_path, bbox_opt)?;
            info!("  ✓ Coherence GeoTIFF: {}", coh_path);

            // Colormapped PNG preview for Leaflet overlay
            let png_path = format!("{}_insar.png", base);
            sar_science_processor::io::save_colormap_png_f32(
                displacement_mm.view(),
                &png_path,
                -25.0,
                25.0,
            )?;
            info!("  ✓ InSAR PNG preview: {}", png_path);

            // InSAR report JSON
            let report_path = format!("{}_insar.json", base);
            std::fs::write(&report_path, serde_json::to_string_pretty(&report)?)?;
            info!("  ✓ InSAR report: {}", report_path);

            // Emit gateway events
            println!(
                "{{\"event\":\"insar_report\",\"path\":\"{}\",\"summary\":{}}}",
                report_path,
                serde_json::to_string(&report.summary)?
            );
            println!(
                "{{\"event\":\"insar_outputs\",\"defo_phase\":\"{}\",\"coherence\":\"{}\",\"report\":\"{}\"}}",
                defo_path, coh_path, report_path
            );

            info!("╔══════════════════════════════════════════════╗");
            info!("║     InSAR Pipeline Complete ✓                ║");
            info!("╚══════════════════════════════════════════════╝");
        }

        "flood" => {
            println!("{{\"event\":\"progress\",\"stage\":\"SUBMITTED\",\"message\":\"Job submitted to processor\"}}");
            info!("╔══════════════════════════════════════════════╗");
            info!("║       Flood & Inundation Mapping Pipeline    ║");
            info!("╚══════════════════════════════════════════════╝");

            let is_full_scene = cli.crop_preset.eq_ignore_ascii_case("full")
                || (cli.crop_lat.is_none() && cli.crop_lon.is_none());

            let (crop_lat, crop_lon) = if is_full_scene {
                (cli.crop_lat.unwrap_or(25.5), cli.crop_lon.unwrap_or(86.5))
            } else {
                match (cli.crop_lat, cli.crop_lon) {
                    (Some(lat), Some(lon)) => (lat, lon),
                    _ => anyhow::bail!(
                        "Flood mode requires --crop-lat and --crop-lon to prevent RAM blowup (or specify --crop-preset full for memory-bounded full-scene ingestion).\n\
                         Example: --crop-lat 18.7883 --crop-lon 82.6003 --crop-preset 10x10km"
                    ),
                }
            };

            let (lat_half_km, lon_half_km) = parse_crop_preset(&cli.crop_preset);
            if is_full_scene {
                info!("  Processing Mode: FULL SCENE (8x8 block-multilooked, 80m spacing)");
            } else {
                info!(
                    "  Crop window: ({:.4}°, {:.4}°) ± {:.1}×{:.1} km [{}]",
                    crop_lat,
                    crop_lon,
                    lat_half_km * 2.0,
                    lon_half_km * 2.0,
                    cli.crop_preset
                );
            }

            let crop_region = nisar_parser::CropRegion {
                center_lat: crop_lat,
                center_lon: crop_lon,
                radius_km: lat_half_km.max(lon_half_km),
            };

            sar_science_processor::timing::lap("start");
            // Sentinel-1 (C-band) GeoTIFFs: both dates are read together on one shared window.
            let is_s1 = sar_science_processor::sentinel1::is_geotiff(input);
            let (mut s1_active, mut s1_baseline) = if is_s1 {
                let slave = cli.slave.as_ref().ok_or_else(|| anyhow::anyhow!("Sentinel-1 flood runs need a baseline scene (--slave)"))?;
                println!("{{\"event\":\"progress\",\"stage\":\"PROCESSING\",\"message\":\"[1/5] Loading active product metadata...\"}}");
                crash_journal::phase("FLOOD_STEP_1", "Loading Sentinel-1 pair");
                let area = if is_full_scene {
                    sar_science_processor::sentinel1::Area::Full { look: 8 }
                } else {
                    sar_science_processor::sentinel1::Area::Crop { lat: crop_lat, lon: crop_lon, half_ns_km: lat_half_km, half_ew_km: lon_half_km }
                };
                let (a, b) = sar_science_processor::sentinel1::read_pair(input, slave, area)?;
                crash_journal::checkpoint_after_free("Sentinel-1 pair read");
                (Some(a), Some(b))
            } else {
                (None, None)
            };
            let polarization_used = s1_active.as_ref().map(|p| p.polarization.clone()).unwrap_or_else(|| cli.polarization.clone());

            println!("{{\"event\":\"progress\",\"stage\":\"PROCESSING\",\"message\":\"[1/5] Loading active product metadata...\"}}");
            // 1. Load Active GCOV
            let mut active_product = if let Some(p) = s1_active.take() {
                info!("[1/5] Sentinel-1 active scene: {:?}", input);
                p
            } else if is_full_scene {
                info!("[1/5] Ingesting Full-Scene Active GCOV: {:?}", input);
                crash_journal::phase("FLOOD_STEP_1", &format!("Loading Full-Scene Active GCOV: {:?}", input.file_name().unwrap_or_default()));
                nisar_parser::parse_nisar_full_scene_multilooked(input, &cli.polarization, 8)?
            } else {
                info!("[1/5] Loading Active GCOV: {:?}", input);
                crash_journal::phase("FLOOD_STEP_1", &format!("Loading Active GCOV: {:?}", input.file_name().unwrap_or_default()));
                nisar_parser::validate_crop_intersection(input, &crop_region)?;
                nisar_parser::parse_nisar_cropped(input, &cli.polarization, &crop_region)?
            };
            crash_journal::checkpoint_after_free("Active GCOV parsed");

            // Full-scene products keep the exact granule UTM grid for GIS outputs.
            // crop_origin_* holds the centre of the first native pixel here.
            let utm_grid = if is_full_scene {
                match (
                    active_product.crs.strip_prefix("EPSG:326").and_then(|z| z.parse::<i32>().ok()),
                    active_product.crop_origin_lon,
                    active_product.crop_origin_lat,
                    active_product.pixel_spacing_x_m,
                    active_product.pixel_spacing_y_m,
                ) {
                    (Some(zone), Some(x0), Some(y0), Some(dx), Some(dy)) => {
                        let (dx, dy) = (dx.abs(), dy.abs());
                        Some(sar_science_processor::io::UtmGrid {
                            epsg: 32600 + zone as u16,
                            zone,
                            northern: true,
                            x_ul: x0 - dx / 16.0,
                            y_ul: y0 + dy / 16.0,
                            dx,
                            dy,
                        })
                    }
                    _ => None,
                }
            } else {
                None
            };
            let mut bbox = active_product.bbox.clone();
            let mut active_slc = active_product.slc;

            // Emit georef for gateway/frontend
            if let Some(ref bb) = bbox {
                if let Ok(serialized) = serde_json::to_string(&serde_json::json!({
                    "event": "georef",
                    "bbox": {
                        "south": bb.south,
                        "north": bb.north,
                        "west": bb.west,
                        "east": bb.east
                    }
                })) {
                    println!("{}", serialized);
                }
            }

            // 2. Load Optional Baseline GCOV
            sar_science_processor::timing::lap("read active (or Sentinel-1 pair)");
            println!("{{\"event\":\"progress\",\"stage\":\"PROCESSING\",\"message\":\"[2/5] Loading baseline reference product...\"}}");
            let baseline_product = if let Some(p) = s1_baseline.take() {
                info!("[2/5] Sentinel-1 baseline scene: {:?}", cli.slave);
                Some(p)
            } else if let Some(ref slave_path) = cli.slave {
                if is_full_scene {
                    info!("[2/5] Ingesting Full-Scene Baseline GCOV: {:?}", slave_path);
                    crash_journal::phase("FLOOD_STEP_2", &format!("Loading Full-Scene Baseline GCOV: {:?}", slave_path.file_name().unwrap_or_default()));
                    let prod = nisar_parser::parse_nisar_full_scene_multilooked(slave_path, &cli.polarization, 8)?;
                    crash_journal::checkpoint_after_free("Baseline GCOV parsed");
                    Some(prod)
                } else {
                    info!("[2/5] Loading Baseline GCOV: {:?}", slave_path);
                    crash_journal::phase("FLOOD_STEP_2", &format!("Loading Baseline GCOV: {:?}", slave_path.file_name().unwrap_or_default()));
                    nisar_parser::validate_crop_intersection(slave_path, &crop_region)?;
                    let prod = nisar_parser::parse_nisar_cropped(slave_path, &cli.polarization, &crop_region)?;
                    crash_journal::checkpoint_after_free("Baseline GCOV parsed & cropped");
                    Some(prod)
                }
            } else {
                None
            };
            let baseline_slc = baseline_product.as_ref().map(|p| &p.slc);

            // Extract and validate pixel spacing from metadata (WGS-84 coordinate grids)
            let active_dx = active_product.pixel_spacing_x_m.ok_or_else(|| {
                anyhow::anyhow!("Active GCOV product is missing xCoordinateSpacing metadata. Cannot calculate flood acreage reliably.")
            })?;
            let active_dy = active_product.pixel_spacing_y_m.ok_or_else(|| {
                anyhow::anyhow!("Active GCOV product is missing yCoordinateSpacing metadata. Cannot calculate flood acreage reliably.")
            })?;

            let mut resolution_factor: usize = 1;
            if let Some(ref bp) = baseline_product {
                let (active_rows, active_cols) = active_slc.dim();
                let (baseline_rows, baseline_cols) = bp.slc.dim();

                let baseline_dx = bp.pixel_spacing_x_m.ok_or_else(|| {
                    anyhow::anyhow!("Baseline GCOV product is missing xCoordinateSpacing metadata. Cannot perform pixel-wise flood comparison safely.")
                })?;
                let baseline_dy = bp.pixel_spacing_y_m.ok_or_else(|| {
                    anyhow::anyhow!("Baseline GCOV product is missing yCoordinateSpacing metadata. Cannot perform pixel-wise flood comparison safely.")
                })?;

                if (active_rows, active_cols) != (baseline_rows, baseline_cols) {
                    let divisible = active_rows >= baseline_rows
                        && active_cols >= baseline_cols
                        && active_rows % baseline_rows == 0
                        && active_cols % baseline_cols == 0
                        && active_rows / baseline_rows == active_cols / baseline_cols;
                    if !divisible {
                        anyhow::bail!(
                            "Pre/post window shape mismatch: active {}x{} vs baseline {}x{}. Pixel-wise change detection requires identical crop windows, or the finer grid must be an integer multiple of the coarser one.",
                            active_rows, active_cols, baseline_rows, baseline_cols
                        );
                    }
                    resolution_factor = active_rows / baseline_rows;

                    match (
                        active_product.crop_start_row,
                        active_product.crop_start_col,
                        active_product.crop_origin_lat,
                        active_product.crop_origin_lon,
                        bp.crop_origin_lat,
                        bp.crop_origin_lon,
                    ) {
                        (Some(fine_row), Some(fine_col), Some(fine_lat), Some(fine_lon), Some(ref_lat), Some(ref_lon)) => {
                            let zone = ((crop_region.center_lon + 180.0) / 6.0).floor() as i32 + 1;
                            let (fine_e, fine_n) = if fine_lat.abs() <= 90.0 && fine_lon.abs() <= 180.0 {
                                nisar_parser::latlon_to_utm(fine_lat, fine_lon, zone)
                            } else {
                                (fine_lon, fine_lat)
                            };
                            let (ref_e, ref_n) = if ref_lat.abs() <= 90.0 && ref_lon.abs() <= 180.0 {
                                nisar_parser::latlon_to_utm(ref_lat, ref_lon, zone)
                            } else {
                                (ref_lon, ref_lat)
                            };
                            let shift_c = nisar_parser::phase_alignment_shift(fine_e, ref_e, active_dx, resolution_factor);
                            let shift_r = nisar_parser::phase_alignment_shift(fine_n, ref_n, active_dy, resolution_factor);
                            match (shift_r, shift_c) {
                                (Some(sr), Some(sc)) => {
                                    let aligned_row = fine_row as isize + sr;
                                    let aligned_col = fine_col as isize + sc;
                                    if aligned_row < 0 || aligned_col < 0 {
                                        anyhow::bail!(
                                            "Phase-aligned active window would start before the dataset (shift {sr} rows, {sc} cols). Increase the crop margin or choose a smaller AOI."
                                        );
                                    }
                                    let target_rows = baseline_rows * resolution_factor;
                                    let target_cols = baseline_cols * resolution_factor;
                                    let window = nisar_parser::IndexWindow {
                                        row_start: aligned_row as usize,
                                        row_end: aligned_row as usize + target_rows,
                                        col_start: aligned_col as usize,
                                        col_end: aligned_col as usize + target_cols,
                                    };
                                    info!(
                                        "Resolution align: re-cropping active {resolution_factor}x at window rows {}..{} cols {}..{} (phase-aligned to baseline grid)",
                                        window.row_start, window.row_end, window.col_start, window.col_end
                                    );
                                    active_product = nisar_parser::parse_nisar_cropped_window(
                                        input,
                                        &cli.polarization,
                                        &crop_region,
                                        Some(&window),
                                    )?;
                                    bbox = active_product.bbox.clone();
                                    active_slc = active_product.slc;
                                }
                                _ => anyhow::bail!(
                                    "Cannot phase-align active ({:.1}m) to baseline ({:.1}m): the finer grid lattices do not nest (non-integer offset). No geodetic alignment possible.",
                                    active_dx.abs(),
                                    baseline_dx.abs()
                                ),
                            }
                        }
                        _ => anyhow::bail!(
                            "Cannot phase-align active and baseline grids: crop-origin metadata missing."
                        ),
                    }

                    active_slc = sar_science_processor::multilook::multilook(
                        &active_slc,
                        resolution_factor,
                        resolution_factor,
                    );
                }

                let effective_dx = active_dx * resolution_factor as f64;
                let effective_dy = active_dy * resolution_factor as f64;
                if (effective_dx.abs() - baseline_dx.abs()).abs() > 1e-3
                    || (effective_dy.abs() - baseline_dy.abs()).abs() > 1e-3
                {
                    anyhow::bail!(
                        "ERROR: Incompatible grid spacing. Active grid (after {resolution_factor}x multilook) = {:.1}m × {:.1}m, Baseline grid = {:.1}m × {:.1}m. Cannot perform pixel-wise flood comparison safely.",
                        effective_dx.abs(),
                        effective_dy.abs(),
                        baseline_dx.abs(),
                        baseline_dy.abs()
                    );
                }
            }

            // 3. Load Optional Coherence from GUNW
            sar_science_processor::timing::lap("read baseline");
            println!("{{\"event\":\"progress\",\"stage\":\"PROCESSING\",\"message\":\"[3/5] Loading InSAR coherence helper...\"}}");
            let coherence = if let Some(ref gunw_path) = cli.gunw {
                info!("[3/5] Loading GUNW coherence magnitude: {:?}", gunw_path);
                match nisar_parser::parse_gunw_coherence_cropped(
                    gunw_path,
                    &cli.polarization,
                    &crop_region,
                ) {
                    Ok(coh) => {
                        info!("  Coherence loaded: {}×{}", coh.nrows(), coh.ncols());
                        Some(coh)
                    }
                    Err(e) => {
                        warn!(
                            "  Failed to load coherence: {:?}. Continuing without coherence.",
                            e
                        );
                        None
                    }
                }
            } else {
                None
            };

            // 4. Load External Water Mask
            println!("{{\"event\":\"progress\",\"stage\":\"PROCESSING\",\"message\":\"[4/5] Loading SWBD water body mask...\"}}");
            let external_mask = if let Some(ref wbd_path) = cli.water_mask {
                info!(
                    "[4/5] Loading external SWBD water body mask from {:?}",
                    wbd_path
                );
                match sar_science_processor::water_mask::read_swbd_wbd(wbd_path) {
                    Ok(mask) => Some(mask),
                    Err(e) => {
                        warn!(
                            "  SWBD mask loading failed: {:?}. Continuing without external mask.",
                            e
                        );
                        None
                    }
                }
            } else {
                None
            };

            // 5. Run 7-Stage Flood Detection Pipeline
            sar_science_processor::timing::lap("coherence + water mask");
            println!("{{\"event\":\"progress\",\"stage\":\"PROCESSING\",\"message\":\"[5/5] Running 7-stage change detection...\"}}");
            crash_journal::phase("FLOOD_STEP_5", "Running 7-stage flood detection pipeline");
            info!("[5/5] Running 7-stage flood detection pipeline...");
            // Band of the product itself; the CLI default "l" follows the product.
            let default_band = if is_s1 {
                sar_science_processor::flood_detect::RadarBand::CBand
            } else if active_product.params.is_s_band() {
                sar_science_processor::flood_detect::RadarBand::SBand
            } else {
                sar_science_processor::flood_detect::RadarBand::LBand
            };
            let band = if cli.radar_band.eq_ignore_ascii_case("l") {
                default_band
            } else {
                cli.radar_band.parse::<sar_science_processor::flood_detect::RadarBand>()
                    .unwrap_or(default_band)
            };
            let mut pipeline_opts = sar_science_processor::flood_detect::FloodDetectionOptions::for_band(band);

            // Flags given on the command line replace the band defaults, on every band.
            if let Some(v) = cli.min_change_db {
                pipeline_opts.min_change_db = v;
            }
            if let Some(v) = cli.seed_threshold_db {
                pipeline_opts.seed_threshold_db = v;
            }
            if let Some(v) = cli.growth_threshold_db {
                pipeline_opts.growth_threshold_db = v;
            }
            if let Some(v) = cli.min_area_pixels {
                pipeline_opts.min_area_pixels = v;
            }
            if let Some(v) = cli.swath_edge_erosion {
                pipeline_opts.swath_edge_erosion_pixels = v;
            }
            if let Some(threshold) = cli.permanent_water_thresh_db {
                pipeline_opts.permanent_water_thresh_db = threshold;
            }
            use sar_science_processor::flood_detect::SeedMethod;
            let method = cli.method.to_ascii_lowercase();
            pipeline_opts.seed_method = match method.as_str() {
                "v1" | "v2" => SeedMethod::Fixed,
                "ki" => SeedMethod::Ki,
                "tiled" => SeedMethod::Tiled,
                "vote" => SeedMethod::Vote,
                "ising" => SeedMethod::Ising,
                _ => anyhow::bail!("--method must be v1, v2, ki, tiled, vote or ising, got {}", cli.method),
            };
            if cli.method.eq_ignore_ascii_case("v2") && band == sar_science_processor::flood_detect::RadarBand::LBand {
                pipeline_opts.active_water_max_db = Some(-14.0);
            }
            if let Some(v) = cli.active_water_max_db {
                pipeline_opts.active_water_max_db = Some(v);
            }
            if let Some(v) = cli.ising_coupling {
                pipeline_opts.ising.coupling = v;
            }
            if let Some(v) = cli.ising_steps {
                pipeline_opts.ising.steps = v.max(1);
            }

            let (class_map, _delta_db, report) =
                sar_science_processor::flood_detect::run_flood_detection_pipeline(
                    &active_slc,
                    baseline_slc,
                    coherence.as_ref(),
                    external_mask.as_ref(),
                    &pipeline_opts,
                );
            let valid_ratio = report.valid_pixels as f64 / report.total_pixels as f64;
            let mut warnings = report.warnings.clone();

            if is_full_scene {
                if report.valid_pixels == 0 {
                    anyhow::bail!("Full-scene ingestion contains 0 valid pixels across the granule.");
                }
                let coverage_pct = 100.0 * valid_ratio;
                info!(
                    "  ✓ Full-scene valid swath coverage: {:.1}% ({}/{} pixels)",
                    coverage_pct, report.valid_pixels, report.total_pixels
                );
                warnings.push(format!(
                    "Full-scene swath coverage: {:.1}% valid pixels (rotated track within UTM bounding grid)",
                    coverage_pct
                ));
            } else if valid_ratio < 0.30 {
                anyhow::bail!(
                    "AOI coverage too low: {}/{} valid pixels ({:.1}%) < 30%. The crop window is mostly nodata or outside the granule footprint — adjust --crop-lat/--crop-lon before running change detection.",
                    report.valid_pixels,
                    report.total_pixels,
                    100.0 * valid_ratio
                );
            }

            // Save output files
            sar_science_processor::timing::lap("detection (total)");
            println!("{{\"event\":\"progress\",\"stage\":\"GENERATING_OUTPUTS\",\"message\":\"Generating geospatial products...\"}}");
            let base = cli.output.replace(".tif", "").replace(".png", "");
            let bbox_opt = bbox.as_ref().map(|b| [b.west, b.south, b.east, b.north]);

            // The class GeoTIFF and the three PNGs (class map + both radar previews, each
            // re-gridded to Web Mercator for web maps) do not depend on each other. PNG encoding
            // runs on one core, so the four files are written on parallel threads. Same bytes.
            use sar_science_processor::io as sio;
            let tif_path = format!("{}_flood_class.tif", base);
            let png_path = format!("{}_flood.png", base);
            let active_preview_path = format!("{}_flood_active.png", base);
            let baseline_preview_path = baseline_slc.map(|_| format!("{}_flood_baseline.png", base));
            let (rows, cols) = (class_map.nrows(), class_map.ncols());
            let warp = |path: &str| -> anyhow::Result<Option<[f64; 4]>> {
                Ok(match utm_grid.as_ref() {
                    Some(grid) => Some(sio::warp_png_to_web_mercator(path, grid, cols, rows)?),
                    None => None,
                })
            };
            let (tif_res, overlay_res, active_res, baseline_res) = std::thread::scope(|sc| {
                let tif = sc.spawn(|| -> anyhow::Result<()> {
                    // Compact 8-bit class raster; full scenes keep the native UTM grid.
                    match utm_grid.as_ref() {
                        Some(grid) => sio::save_geotiff_u8_utm(class_map.view(), &tif_path, grid)?,
                        None => sio::save_geotiff_u8(class_map.view(), &tif_path, bbox_opt)?,
                    }
                    Ok(())
                });
                let overlay = sc.spawn(|| -> anyhow::Result<Option<[f64; 4]>> {
                    sio::save_flood_map_png(class_map.view(), &png_path)?;
                    warp(&png_path)
                });
                // Replay source imagery: the loaded observations, rendered for presentation only.
                let active = sc.spawn(|| -> anyhow::Result<()> {
                    sio::save_sar_image(active_slc.view(), &active_preview_path)?;
                    warp(&active_preview_path).map(|_| ())
                });
                let baseline = sc.spawn(|| -> anyhow::Result<()> {
                    if let (Some(b), Some(p)) = (baseline_slc, baseline_preview_path.as_ref()) {
                        sio::save_sar_image(b.view(), p)?;
                        warp(p)?;
                    }
                    Ok(())
                });
                let j = |r: std::thread::Result<anyhow::Result<()>>| r.unwrap_or_else(|_| Err(anyhow::anyhow!("output thread panicked")));
                (
                    j(tif.join()),
                    overlay.join().unwrap_or_else(|_| Err(anyhow::anyhow!("output thread panicked"))),
                    j(active.join()),
                    j(baseline.join()),
                )
            });
            tif_res?;
            active_res?;
            baseline_res?;
            let overlay_bbox: Option<[f64; 4]> = overlay_res?;
            if let Some([w, s, e, n]) = overlay_bbox {
                println!(
                    "{}",
                    serde_json::json!({"event": "georef", "bbox": {"south": s, "north": n, "west": w, "east": e}})
                );
            }

            // Save GeoJSON flood polygons
            sar_science_processor::timing::lap("outputs: GeoTIFF + PNGs + warp");
            let geojson_path = format!("{}_flood.geo.json", base);
            if let Some(bbox_val) = bbox_opt {
                if let Some(grid) = utm_grid.as_ref() {
                    sar_science_processor::io::save_flood_geojson_utm(
                        class_map.view(),
                        bbox_val,
                        grid,
                        &geojson_path,
                    )?;
                } else {
                    sar_science_processor::io::save_flood_geojson(
                        class_map.view(),
                        bbox_val,
                        &geojson_path,
                    )?;
                }
            }

            // Save Reproducible JSON Report
            let report_path = format!("{}_flood.json", base);
            let active_filename = input
                .file_name()
                .and_then(|f| f.to_str())
                .unwrap_or("")
                .to_string();
            let baseline_filename = cli
                .slave
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|f| f.to_str())
                .unwrap_or("")
                .to_string();

            // Calculate physical areas in acres
            let effective_dx = active_dx * resolution_factor as f64;
            let effective_dy = active_dy * resolution_factor as f64;
            let pixel_area_m2 = effective_dx.abs() * effective_dy.abs();
            let pixel_area_acres = pixel_area_m2 / 4046.856; // 1 acre = 4046.856 sqm

            let total_area_acres = report.total_pixels as f64 * pixel_area_acres;
            let permanent_water_acres = report.permanent_water_pixels as f64 * pixel_area_acres;
            let flood_high_acres = report.flooded_pixels_high_conf as f64 * pixel_area_acres;
            let flood_med_acres = report.flooded_pixels_med_conf as f64 * pixel_area_acres;
            let flood_low_acres = report.flooded_pixels_low_conf as f64 * pixel_area_acres;
            let total_flood_acres = report.total_flooded_pixels as f64 * pixel_area_acres;
            let receded_water_acres = report.receded_water_pixels as f64 * pixel_area_acres;
            let stable_non_water_acres = report.stable_non_water_pixels as f64 * pixel_area_acres;
            let acres_to_km2 = 0.004046856;

            // Generate full JSON report
            let mut full_report = serde_json::json!({
                "product": {
                    "active_id": active_filename,
                    "baseline_id": baseline_filename,
                    "frequency": if is_s1 { "C" } else if active_product.params.is_s_band() { "S" } else { "L" },
                    "instrument": active_product.params.instrument,
                    "radar_band": active_product.params.radar_band,
                    "center_frequency_hz": active_product.params.center_frequency,
                    "wavelength_m": active_product.params.wavelength(),
                    "polarization": polarization_used,
                    "pixel_spacing_x_m": effective_dx,
                    "pixel_spacing_y_m": effective_dy,
                    "crs": active_product.crs
                },
                "method": {
                    "detector": "log_ratio_change_detection",
                    "threshold_method": "otsu_on_change_image",
                    "threshold_db": report.otsu_threshold_db,
                    "raw_otsu_db": report.raw_otsu_threshold_db,
                    // Values the pipeline really used (band defaults included).
                    "min_change_db": pipeline_opts.min_change_db,
                    "seed_threshold_db": pipeline_opts.seed_threshold_db,
                    "growth_threshold_db": pipeline_opts.growth_threshold_db,
                    "permanent_water_thresh_db": pipeline_opts.permanent_water_thresh_db,
                    "swath_edge_erosion_px": pipeline_opts.swath_edge_erosion_pixels,
                    "min_area_pixels": pipeline_opts.min_area_pixels,
                    "speckle_filter": "median_3x3",
                    "region_growing": true,
                    "morphology": format!("open_3x3 + close_3x3 + cc_filter_{}px", pipeline_opts.min_area_pixels),
                    "coherence_used": coherence.is_some()
                },
                "crop": {
                    "center_lat": crop_lat,
                    "center_lon": crop_lon,
                    "preset": cli.crop_preset
                },
                // Bounds of the PNG overlays as drawn on a web map.
                "georef_bbox": match overlay_bbox {
                    Some([w, s, e, n]) => Some(serde_json::json!({"south": s, "north": n, "west": w, "east": e})),
                    None => bbox.as_ref().map(|bb| serde_json::json!({
                        "south": bb.south,
                        "north": bb.north,
                        "west": bb.west,
                        "east": bb.east
                    })),
                },
                "overlay_crs": if overlay_bbox.is_some() { "EPSG:3857" } else { "EPSG:4326" },
                "replay": {
                    "available": baseline_preview_path.is_some(),
                    "baseline_preview": baseline_preview_path,
                    "active_preview": active_preview_path,
                    "mask_preview": png_path,
                    "rows": class_map.nrows(),
                    "columns": class_map.ncols(),
                    "row_order": "north_to_south",
                    "observation_model": "two_observations_plus_derived_detection",
                    "intermediate_observations": false
                },
                "areas": {
                    "total_area_acres": total_area_acres,
                    "total_area_km2": total_area_acres * acres_to_km2,
                    "permanent_water_acres": permanent_water_acres,
                    "permanent_water_km2": permanent_water_acres * acres_to_km2,
                    "new_inundation_high_acres": flood_high_acres,
                    "new_inundation_high_km2": flood_high_acres * acres_to_km2,
                    "new_inundation_medium_acres": flood_med_acres,
                    "new_inundation_medium_km2": flood_med_acres * acres_to_km2,
                    "new_inundation_low_acres": flood_low_acres,
                    "new_inundation_low_km2": flood_low_acres * acres_to_km2,
                    "total_flood_acres": total_flood_acres,
                    "total_flood_km2": total_flood_acres * acres_to_km2,
                    "receded_water_acres": receded_water_acres,
                    "receded_water_km2": receded_water_acres * acres_to_km2,
                    "stable_non_water_acres": stable_non_water_acres,
                    "stable_non_water_km2": stable_non_water_acres * acres_to_km2,
                    // Pixels with data on both dates: use this, not total_area, for percentages.
                    "valid_pixels": report.valid_pixels,
                    "valid_area_acres": report.valid_pixels as f64 * pixel_area_acres,
                    "valid_area_km2": report.valid_pixels as f64 * pixel_area_acres * acres_to_km2
                },
                "flood_regions": report.flood_regions_count,
                "confidence_reasons": report.confidence_reasons,
                "warnings": warnings
            });

            if let Some(cap) = pipeline_opts.active_water_max_db {
                // Only method v2 adds these, so v1 reports stay as they were.
                full_report["method"]["method_version"] = serde_json::json!("v2");
                full_report["method"]["active_water_max_db"] = serde_json::json!(cap);
            }
            if pipeline_opts.seed_method != SeedMethod::Fixed {
                // Research algorithms (ki, tiled, vote) describe themselves; v1/v2 reports are unchanged.
                let m = &mut full_report["method"];
                m["method_version"] = serde_json::json!(pipeline_opts.seed_method.name());
                m["threshold_method"] = serde_json::json!(match pipeline_opts.seed_method {
                    SeedMethod::Ki => "kittler_illingworth_on_change_image",
                    SeedMethod::Tiled => "otsu_on_selected_tiles",
                    SeedMethod::Ising => "ising_model_simulated_bifurcation",
                    _ => "vote_fixed_tiled_later_date_water",
                });
                m["seed_applied_db"] = serde_json::json!(report.seed_applied_db);
                m["ki_threshold_db"] = serde_json::json!(report.ki_threshold_db);
                m["tiled_threshold_db"] = serde_json::json!(report.tiled_threshold_db);
                m["tiles_used"] = serde_json::json!(report.tiles_used);
                m["tile_px"] = serde_json::json!(sar_science_processor::flood_detect::TILE_PX);
                if pipeline_opts.seed_method == SeedMethod::Ising {
                    m["ising"] = serde_json::json!({
                        "solver": "ballistic simulated bifurcation (Goto et al. 2019, 2021), quantum-inspired, runs on CPU",
                        "model": "E = -sum h_i s_i - J sum_<ij> s_i s_j; h = +1 at the seed threshold, -1 at the growth threshold, clamped to +-3",
                        "coupling_j": pipeline_opts.ising.coupling,
                        "steps": pipeline_opts.ising.steps,
                        "dt": pipeline_opts.ising.dt,
                        "c0": pipeline_opts.ising.c0,
                        "energy": report.ising_energy,
                        "v1_map_energy_same_model": report.ising_v1_energy,
                    });
                }
                if pipeline_opts.seed_method == SeedMethod::Vote {
                    m["vote_rule"] = serde_json::json!("new water if 2 of 3 agree: v1 change, tile-based change, later-date water (dark after, not before); 3 of 3 = high, 2 of 3 = medium");
                }
            }
            std::fs::write(&report_path, serde_json::to_string_pretty(&full_report)?)?;
            info!("  ✓ Flood mapping report: {}", report_path);

            sar_science_processor::timing::lap("outputs: GeoJSON + report");
            // Emit gateway event
            println!(
                "{{\"event\":\"flood_report\",\"path\":\"{}\",\"summary\":{}}}",
                report_path,
                serde_json::to_string(&full_report["areas"])?
            );
            println!("{{\"event\":\"output\",\"path\":\"{}\"}}", png_path);
            println!("{{\"event\":\"progress\",\"stage\":\"COMPLETE\",\"message\":\"Analysis completed successfully\"}}");

            info!("╔══════════════════════════════════════════════╗");
            info!("║     Flood Mapping Pipeline Complete ✓        ║");
            info!("╚══════════════════════════════════════════════╝");
        }

        other => {
            anyhow::bail!(
                "Unknown mode '{}'. Use --mode flood, --mode gcov or --mode insar-legacy",
                other
            );
        }
    }

    Ok(())
}
