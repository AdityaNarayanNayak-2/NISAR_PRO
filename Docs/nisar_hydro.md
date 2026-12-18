# nisar_hydro: hydrology and agriculture tools (Rust)

`sar_science_processor/src/bin/nisar_hydro.rs` with the library in `src/hydro/` (`h5.rs` reader,
`raster.rs` grid/IO, `algo.rs` methods). It is separate from the flood engine: the engine's output
is unchanged (the reference L-band pair 31 Aug → 12 Sep gives a byte-identical class GeoTIFF).

```bash
cd sar_science_processor && cargo build --release --bin nisar_hydro
./target/release/nisar_hydro --help            # Windows: nisar_hydro.exe, shipped in the release from v1.1.4
```

Every area is printed and saved in km² and acres (1 acre = 4,046.856 m²). Every command writes
GeoTIFFs (scene UTM grid), PNGs for slides, and a JSON with all numbers and parameters.

## From the dashboard (no command line)

Tab **Hydro tools** in `/app` (installed app or local gateway): pick a tool (Water, Change, Time series,
Polarimetry, Inspect), the scenes, the area (full scene, a square around a centre, or the map view) and the
options; press Run. The panel shows the same numbers as the JSON (km² and acres), every PNG (each can be shown on
the map), the files to download and the log, plus the same command to type in PowerShell. Runs are kept in
`sar-gateway/results/hydro/<id>/`. Only scenes found by `/scenes` can be used, and (except Inspect)
only scenes of one band, track and frame together: L and S, or NISAR and Sentinel-1, read onto one grid would make the
band difference look like change. Each result says it is not the flood number, shows the Otsu (whole image), KI (whole
image) and used thresholds with the water and land averages, a colour key and caption for every picture, and the
PowerShell command. Depth, HAND, zonal and export stay
command line only (they need a DEM or GeoJSON file).

## What it reads

| Input | How |
|---|---|
| NISAR GCOV (L or S, frequency A or B, HH/HV/VV/VH; compact-pol RH/RV untested) | `--pol HV --freq B` |
| Any other 2-D layer of any NISAR product (GSLC, GUNW, RSLC, masks, numberOfLooks, rtcGammaToSigmaFactor, soil moisture...) | `--dataset NAME` or a full path |
| Complex layers (GSLC pixels, S-band HHHV) | `--part power|abs|re|im|phase` |
| f32/f64, 8–64-bit integers, complex64/128; chunked (deflate, shuffle, fletcher32) or contiguous | automatic |
| GeoTIFF (Sentinel-1 RTC, OPERA, any UTM or EPSG:4326 raster, tiled or striped, any numeric type) | the `.tif` path; `--scale db|amplitude|raw` if not linear power |

Georeferencing is found by walking up from the dataset to the `xCoordinates`/`yCoordinates` whose
lengths match it, and `projection` (`epsg_code`). Several files are read on one common window,
snapped to the first file's `looks × looks` lattice (the engine's 8 × 8 lattice for full scenes);
files on a different EPSG, pixel size or lattice are refused with the reason.
Checked against h5py on the S-band complex HHHV layer (magnitude mean 0.0350, phase median 0.082 rad:
same values).

## Commands

| Command | Gives |
|---|---|
| `inspect FILE...` | product, band, track/frame, dates, coverage, every 2-D layer with type, chunking, pixel size, EPSG |
| `export FILE [--dataset X] [--db] [--mult M]` | one layer as GeoTIFF + PNG + stats (GUNW phase to LOS metres: `--mult -0.01897` L-band) |
| `water FILES...` | open water per date; with 2+ dates: occurrence %, water on every / some dates, new and gone water per step, `water_areas.csv` |
| `change BEFORE AFTER` | dB change, water on both dates / new / gone, land brighter / darker by `--change-db` (3 dB) |
| `pol FILE` | HH, HV (VV) dB, cross/co ratio, RVI (dual 4·HV/(HH+HV), quad 8·HV/(HH+VV+2·HV)), false colour, k-means classes |
| `stack FILES... [--pol2 HV]` | temporal mean/std/min/max/range dB, date of minimum, per-date water, flooded-then-growing signature, relative soil-moisture index, land/water classes, k-means class profiles, `timeseries.csv` |
| `depth WATER.tif --dem DEM.tif` | flood depth in metres (FwDET), water level, slope, area per depth band; see below |
| `terrain --dem T.tif ... [--bbox S,W,N,E] [--zoom 6-11]` | 3D terrain tiles (Terrarium PNG, Web Mercator z/x/y) for MapLibre; see below |
| `forest FILES... --labels MAP.tif` | class map (e.g. forest types) by a random forest trained on a reference class map; agreement on chessboard squares never used for training; see below |
| `zonal RASTER --geojson F` | area per class (class rasters) or statistics (float rasters) per polygon; holes and MultiPolygons work |

File wildcards (`D:\data\*.h5`, `dem\*.tif`) are expanded by the tool itself, so they work in Windows cmd and PowerShell too.

Area: `--center LAT,LON --km 20` or `--bbox S,W,N,E`, default the full common area. Swath edge
cut `--edge 40` (output pixels, the engine's full-scene rule; a crop border is not cut).

## Water threshold (`--thr auto`, the default)

Median 3 × 3 on dB, then a threshold, then regions smaller than 8 pixels are dropped.
`auto`: split the image into 64 × 64 pixel tiles; keep tiles whose histogram is clearly two-class
(Otsu split with Ashman D ≥ 2, each class ≥ 10 %) and whose dark class mean is below −15 dB
(co-pol) or −22 dB (cross-pol), so the dark class is water and not a dark field; then
Kittler–Illingworth on all kept pixels (after Martinis et al. 2009/2015, Chini et al. 2017,
simplified). If no tile qualifies, no water is mapped and the summary says "no water-like tiles" (before
2026-12-12 it fell back to whole-image Otsu, which splits land from land when there is no water). Every threshold and
Ashman's D ignore the darkest and brightest 0.5 % of pixels, and in the tiled rule a KI cut outside the two Otsu
class means is replaced by the Otsu cut. Why, and the check on 446 hand-labelled Sentinel-1 chips (Sen1Floods11,
VH auto IoU 0.314 -> 0.492 on the test split): `scripts/sen1floods11_check/README.md`. The Bihar 12 Sep numbers
below did not change. `otsu`, `ki` and a fixed dB value are also available.

A single Otsu over a whole scene does not work for water: the scene is mostly land, so Otsu splits
dark fields from bright fields (L-band 12 Sep: −10.2 dB, 8,371 km² of "water" in the scored area).

### Check against NASA OPERA DSWx-S1 (12 Sep 2026, open water)

`scripts/dswx_check/score_hydro_water.py`, same scored pixels as `dswx_s1_agreement.json`
(35,326.32 km² / 8,729,324 acres), result `Docs/nisar_hydro_dswx_agreement.json`. The 12 Sep water
map only, full scene, default settings (Sentinel-1 read on the 31 Aug / 12 Sep common window). Agreement with another model product, not accuracy.

| Map | Threshold | F1 nisar_hydro water | F1 engine water on 12 Sep | Water km² (acres) | DSWx km² |
|---|---|---|---|---|---|
| NISAR L-band HH | −13.4 dB | 0.779 | 0.739 | 3,833.55 (947,291) | 2,692.47 |
| NISAR S-band HH | −13.8 dB | 0.862 | 0.809 | 2,876.42 (710,778) | 2,692.48 |
| Sentinel-1 VV | −12.7 dB | 0.875 | 0.815 | 3,085.75 (762,506) | 2,693.11 |

How the default was chosen: tile selection rules (Ashman D ≥ 2, 10 %, −15 dB) were set before
scoring. The first version used Otsu on the kept tiles (L-band F1 0.680); it was changed to
Kittler–Illingworth, the method Martinis et al. use on tiles, after seeing that score. Whole-image
KI scored L 0.795, S 0.822, Sentinel-1 0.856. No threshold value was tuned to DSWx.

## Hills: `--dem`, `--max-slope`, `--nisar-mask` (water, change, pol, stack)

The GCOV `mask` layer is the subswath number: 0 = made from partially focused radar samples,
255 = outside the swath. It does not mark radar shadow or layover, and the 12 Sep L-band file has
`shadowMaskingApplied = False`; its `demSource` is the NISAR DEM v1.2 based on Copernicus GLO-30.
- `--nisar-mask` drops output pixels whose look block is mostly 0 or 255 (12 Sep L-band full scene,
  after the 40-pixel edge cut: 1,231.59 km², 304,333 acres removed).
- `--dem T.tif` (repeat per tile; EPSG:4326 such as Copernicus GLO-30 from
  `ingarss_finals/kit/get_dem.py`, or the grid's own EPSG) samples heights bilinearly at the output
  pixel centres, writes `slope_pct.tif`, and drops pixels steeper than `--max-slope` (7 %, the limit of
  Sadhwani & Eldho for SAR flood depth). 40 km Bihar crop around 25.6 N 86.6 E: 3.27 km² (808 acres) removed.
- `--max-hand M` (with `--dem`): drops pixels more than M metres above the nearest stream (HAND, below).
Removed pixels are left out (no data), not called land; the JSON has `terrain_rules` with the areas.

Full L-band scene 12 Sep, all 12 tiles, scored against DSWx-S1 like the table above (`Docs/hand_rule_dswx_sweep.json`):

| Rule | F1 | Precision | Recall | Water km² (acres) | Removed from scene km² |
|---|---|---|---|---|---|
| none | 0.7789 | 0.663 | 0.944 | 3,833.55 (947,291) | — |
| slope > 7 % | 0.7785 | 0.6632 | 0.9422 | 3,824.86 (945,145) | 5,492.42 |
| + HAND > 20 m | 0.7802 | 0.6657 | 0.9422 | 3,810.67 (941,637) | 7,875.24 |
| + HAND > 10 m | 0.7896 | 0.681 | 0.9393 | 3,713.63 (917,659) | 18,006.66 |
| + HAND > 5 m | 0.7724 | 0.6772 | 0.8986 | 3,572.68 (882,828) | 26,560.15 |

The HAND values were compared on the same reference, so none is calibrated and `--max-hand` has no default.

## HAND (`hand FILE --dem ...`)

Height Above Nearest Drainage (Rennó 2008, Nobre 2011) on the grid of any NISAR file or GeoTIFF (its
pixels are not read): priority-flood fill (Barnes 2014, 1 mm step), D8 steepest descent, flow
accumulation, streams = `--stream-km2` (1 km²) or more upstream, HAND = height above the first stream
cell downstream. Writes `hand_m`, `dem_m`, `upstream_km2`, `streams` (GeoTIFF + PNG) and the area per
HAND band. Full Bihar grid (4,212 × 4,293, 80 m): 33.7 s, peak 856,544 KB; median 3.2 m, 90th percentile 22.2 m.
Low HAND = low ground next to a stream, where water collects first: a terrain-only flood-prone map,
not a forecast. A crop cuts rivers at its border (treated as outlets): use the full scene or a margin.

## Flood depth (`depth`)

FwDET (Cohen et al. 2018), simplified: edge pixels are water pixels touching land (8 neighbours);
their DEM height is the water level; every other water pixel takes the level of the nearest edge
pixel (breadth-first through water), averaged over (2·`--smooth`+1)² pixels (default 7 × 7);
depth = level − DEM, at least 0; no depth where slope > `--max-slope`. For an engine
`*_flood_class.tif` the defaults are water = 2,3,4 and stable water (1) is not an edge.
Outputs `depth_m.tif/png`, `water_level_m.tif`, `slope_pct.tif`, `depth_summary.json` (areas per depth band).

Full scene with all 12 tiles, engine flood map L 31 Aug → 12 Sep: depth for 1,165.45 km² (287,988 acres)
of 1,166.21 km², median 0.03 m, 90th percentile 0.63 m, max 11.14 m, 20.5 s.
Tests (Copernicus tile N25 E086 only): 40 km crop water map of 12 Sep, 288.08 km² (71,187 acres) with depth,
median 0.01 m, 90th percentile 1.44 m, max 8.17 m. Engine flood map L 31 Aug → 12 Sep: 503.47 km²
(124,410 acres) of 1,166.21 km² inside the tile, median 0.00 m, 90th percentile 0.67 m, max 8.48 m.
Thin patches at 80 m are almost all edge, so their depth is 0; trees or buildings at an edge raise
the level. An estimate, not a measurement; DEM errors go straight into the depth.

Also writes `depth_cm.png`: centimetres as R·256 + G, alpha 0 where there is no estimate. It is for software
(the dashboard colours it and reads the value under the cursor), not for eyes.

Dashboard: tab **Depth & 3D** (`inspector/Depth.jsx`). The gateway runs it for a finished flood run
(`POST /jobs/<id>/depth`, `src/depth.rs`): Copernicus DEM GLO-30 tiles for the run box from `results/dem/`,
`NISAR_DEM_DIRS` or `<data dir>/dem`, missing ones downloaded once from the public AWS bucket
(no account), then `depth` and `terrain`. About 30 s per Bihar full scene here (7 Dec 2026):

| Run | Flood extent km² | Depth estimated km² | Median / 90th pct / max m |
|---|---|---|---|
| L 26 Jul → 31 Aug | 1,695.81 | 1,695.01 | 0.01 / 0.85 / 12.01 |
| L 31 Aug → 12 Sep | 1,166.21 | 1,165.45 | 0.03 / 0.63 / 11.14 |
| L 12 Sep → 18 Oct | 239.60 | 239.52 | 0.05 / 0.53 / 5.19 |
| S 31 Aug → 12 Sep | 1,174.89 | 1,174.23 | 0.05 / 0.67 / 19.69 |

Buildings by estimated depth (Overture, same "inside" rule as the Impact tab):
`scripts/impact_overture/build_depth_buildings.py`. L 31 Aug → 12 Sep: 16,605 under 0.5 m, 765 at 0.5–1 m,
337 at 1–2 m, 78 at 2–3 m, 54 over 3 m, 7 without an estimate (17,846 in all). Exposure, not damage.

## 3D terrain tiles (`terrain`)

Terrarium-encoded RGB PNG tiles (height = R·256 + G + B/256 − 32768 m, 256 px, Web Mercator z/x/y), the
encoding MapLibre `raster-dem` reads. The DEM tiles are mosaicked on a lon/lat grid at the pixel size of the
deepest zoom, then sampled bilinearly at each tile pixel centre; outside the DEM the nearest edge height is
used (no wall down to 0 m), sea / no data counts as 0 m. `meta.json` lists every box made so far. Bihar box,
16 Copernicus tiles, zoom 6–11: 577–615 tiles, about 73 MB, 9–10 s, 0.74 GB peak. Copernicus is a surface
model (trees and buildings included). The dashboard uses these tiles in 3D when they cover the open run
(same DEM as the depth, works offline), else Mapzen's SRTM tiles from the internet. The website demo ships
zoom 6–10 (`sar-dashboard-v3/scripts/build_demo_depth.py`, 157 tiles, 18.8 MB).

## Forest types (`forest`)

```
nisar_hydro forest L_GCOV.h5 S_GCOV.h5 --labels Forest_Type.tif --names Forest_Type_Class_Lookup.csv --edge 0 --out forest
```

- Reads HH, HV (VV, VH) of every file on one grid (L and S of one track/frame line up), 8 looks = 80 m. By default only
  the reference map's extent is read. The reference may be on another UTM zone or EPSG:4326 (nearest neighbour).
- Features per file: HH dB, HV dB, HV−HH; `--scales 7` (default) = the 7×7 mean of each and the 7×7 spread of the dB
  powers, as in the InGARSS 2026 hackathon. `--scales 1,3,7,15,31,61` adds the pixel and wider windows; with a random
  forest that only tied in the leak-proof block test (`research/forest_type_ingarss2026/beat_rf/README.md`), the gain
  there came from a neural network, which this tool does not have yet.
- Random forest in Rust (`src/hydro/forest.rs`): 300 trees, √F features per split, leaf ≥ 2, class weights balanced in
  each bootstrap sample, splits on 255 quantile bins. `--smooth N` averages the class probabilities over about N pixels
  (training pixels left out).
- Check: chessboard of `--square-km 5` squares; up to `--per-class 3000` training pixels per class from the light
  squares only; agreement (macro-F1, overall, kappa, per class) only on the dark squares. It is agreement with a map,
  not accuracy.
- Classes: `--classes 5,14,16`, else every code with ≥ `--min-class-px 2000` pixels except `--ignore 0`.
- Outputs: `forest_type.tif/png` (codes, 255 = none; only where the reference has a class unless `--map-all`),
  `confidence.tif/png` (share of trees for the chosen class), `reference_on_grid.png`, `forest_summary.json`.
- Western Ghats (2 Sep 2026 L + S, 14 types, 6 Dec 2026): macro-F1 0.259, overall 0.351, kappa 0.249 on 522,006 check
  pixels; 300.5 s through the gateway, peak 0.9 GB. The hackathon's Python RF on its own grid gave 0.272 (different grid,
  squares and RF code).
- Dashboard tab "Forest" (`inspector/Forest.jsx`): the study numbers (`public/reference/forest_karnataka.json`, from
  `research/forest_type_ingarss2026/scripts/export_dashboard_json.py`) and "New forest map". Reference maps are listed
  by `GET /hydro/references`: GeoTIFFs in a folder named `*ref*` or `*label*` inside the data folders (two levels deep),
  with a names CSV next to it whose name starts with the map's name.

## Time-series definitions (`stack`)

- **Flooded then growing**: water on a date, then not water and at least `--rise-db` (3 dB) brighter
  on a later date. Typical of transplanted paddy; any field that drained also does it.
- **Dynamic land**: never water, temporal standard deviation ≥ `--dyn-db` (1.5 dB): crop growth,
  harvest, tillage, wetness.
- **Soil-moisture index** (change detection, after Wagner et al. 1999): per pixel
  (dB − min dB)/(max dB − min dB) over the dates, only land never water, range ≥ 1 dB, 3+ dates.
  Relative wetness 0–1, not volumetric soil moisture; roughness and vegetation change move it too.
- **k-means classes**: features = temporal mean and the dB of every date (and of `--pol2`), seeded,
  numbered darkest first; `class_profiles.csv` gives each class's dB per date to name them.

Classes describe how the radar signal behaves, not verified land cover.

## Speed (ThinkCentre, 4 cores, full L-band scenes at 80 m)

| Run | Time | Peak memory |
|---|---|---|
| `water` 4 dates HH | 46 s | 1.17 GB |
| `pol` one date HH+HV | 25 s | 1.36 GB |
| `stack` 4 dates HH + HV | 100 s | 2.95 GB |
| `export`, `change` on a 20–40 km crop | < 1 s | < 0.1 GB |

## Viewer commands (used by the dashboard Viewer)

```bash
nisar_hydro view-layers FILE.h5                       # 2-D layers as JSON
nisar_hydro view-prep FILE.h5 --dataset HHHH --cache c  # overview (once) + statistics, JSON
nisar_hydro view-tile FILE.h5 --dataset HHHH --cache c --level 0 --tx 60 --ty 60 --out t.f32
nisar_hydro view-export FILE.h5 --dataset HHHH --cache c --level 0 --window 16000,20000,16000,20000 --format tif --out view.tif
```

A tile is 256 x 256 float32 (little-endian, NaN = no data). Level L is the mean of 2^L x 2^L source pixels; level 0 is the
file's own pixels. Complex layers take `--part power|abs|re|im|phase`. Exports: `tif` (float32, georeferenced when the layer
has a map grid, `--db` writes dB), `png` / `jpg` (stretch `--lo --hi`, colour map `--cmap grey|heat|viridis|phase`, plus a world
file). Exports are capped at 64 Mpx so they fit in an 8 GB laptop.

The viewer also opens GeoTIFFs (layer `band1`), including every InSAR output. Colour map `diverging` (red = away,
blue = toward, grey = 0) is the default for `los_mm` and `ionosphere_mm`; wrapped phase defaults to −π..π.

## InSAR commands (dashboard: InSAR module, `/app/insar`)

```bash
nisar_hydro insar-inspect FILE.h5                     # GUNW: layers + which corrections are in the file; GSLC: grid, flatten
nisar_hydro insar-deform GUNW.h5 --out dir            # line-of-sight change in mm from NASA's GUNW
    [--pol HH] [--min-coherence 0.3] [--no-iono] [--max-iono-uncertainty R] [--ref lat,lon] [--all-components] [--probe lat,lon]
nisar_hydro insar-qaoa GUNW.h5 --out dir [--near lat,lon] [--size 3] [--p 3] [--min-coherence 0.7]   # quantum unwrapping of one patch
nisar_hydro insar-ifg REF_GSLC.h5 SEC_GSLC.h5 --out dir [--pol HH] [--looks 4x4] [--bbox s,w,n,e]
nisar_hydro insar-compare dir GUNW.h5 [--pol HH] [--min-coherence 0.3]   # our ifg vs NASA's wrapped GUNW, same pair
```

- `insar-deform` reads the 80 m unwrapped layers. Masks: no data, `validDataMask` not 3, connected component 0, coherence
  below the minimum, ionosphere uncertainty (optional). The ionosphere screen is subtracted (NASA ships it, does not apply it).
  Reference: your point, or the most coherent fully usable 9 × 9 window of the largest component (median there = 0).
  LOS mm = −phase × λ / (4π) × 1000, λ from `centerFrequency`; positive = toward the satellite. Troposphere and solid-earth
  tides are NOT applied yet (the GUNW cubes need interpolation at DEM height); the report says so. Outputs `los_mm.tif`,
  `coherence.tif`, `mask.tif` (0 masked, 1 reference component, 2 other component, 255 no data), `ionosphere_mm.tif`, `report.json`,
  and `los_mm.png` for maps (symmetric stretch at the larger of |p2| and |p98|; colours `LOS_STOPS` in `gunw.rs`, copied in the
  dashboard `lib/infra.js`: change both). `--probe lat,lon` adds `probe` to the report: median LOS of the usable pixels of the
  3 × 3 window at that point, mean coherence, distance to the reference point, or `inside: false`. `map_grid` gives the grid for
  the browser re-gridding to Web Mercator.
- `insar-qaoa` (`src/hydro/qunwrap.rs`): phase unwrapping of one size × size patch (3 × 3 = 16 qubits) as a QUBO. Patch: all
  pixels coherence ≥ the minimum, one non-zero connected component, NASA's unwrapped phase crosses at least one wrap (±π) inside
  it, every neighbour step below π; nearest to `--near`, else the most coherent. ψ = wrap(NASA unwrapped) (the GUNW wrapped layer
  is 20 m, so it is not used). k₀ = 0, other pixels k = −1 + b₀ + 2b₁. Cost Σ over 4-neighbour edges of min(coherence) ×
  (a_ij + k_j − k_i)², a_ij = round((ψ_j − ψ_i − wrap(ψ_j − ψ_i)) / 2π) (integer least squares, zero when the patch has no
  residue). Answers: classical path (Itoh, row by row), NASA, exact (all 2ⁿ), simulated bifurcation, QAOA most likely; LOS mm
  relative to the first pixel; `unwrap_quantum.json` + `unwrap_qaoa_p<k>.qasm`. A unit test checks the QUBO equals the edge sum
  for all 65,536 answers and that a patch with a residue has a non-zero minimum.
- `insar-ifg` needs two GSLC of the same track/frame (RSLC refused: not map geometry). GSLC is already flattened (checked from
  the runconfig). The later date is aligned by map coordinates (integer pixel shift). Strips of 512 rows, tiles of 4,096
  columns, both dates read in parallel, f64 sums per look cell, file pages released after each chunk. Phase = arg(ref × conj(sec))
  like ISCE3. Outputs `phase.tif`, `coherence.tif` (not bias-corrected), `power_ref.tif`, `power_sec.tif`, `report.json`.
  No filtering or unwrapping yet.
- `insar-compare` puts our phase on the GUNW 20 m wrapped grid: circular mean / std / R̄ / wrapped RMSE of the difference and
  the coherence difference, in `compare_gunw.json`. "Agreement with NASA's GUNW of the same pair, not accuracy."
- Checked only on synthetic files so far (`scripts/insar_synthetic/make_synthetic.py`, known bowl and ramp): LOS min
  −357.69 mm vs truth −357.73 mm; ifg of a 2 × 686 MB pair in 11.9 s at 178 MB peak. Real NISAR checks come with real data.
  `insar-qaoa` on the synthetic GUNW (2026-12-18): 3,048 usable patches; all answers equal NASA's; QAOA p 1–4 in 22.2 s at
  13.7 MB peak, exact-answer probability 0.04 / 0.15 / 0.30 / 0.56 % (random: 0.0015 %); at the patch nearest Gangotri
  (1.05 km away) the most likely QAOA answer at p = 3 was not the exact one (cost 4.25 vs 0).

## Quantum check: `qaoa`

    nisar_hydro qaoa BEFORE.h5 AFTER.h5 --center LAT,LON --km 4 [--rows 3 --cols 4 --p 4 --coupling 0.5 --at ROW,COL] --out DIR

Reads a small area at 80 m (dB, 3 x 3 median, change = after − before, stable water left out, as the flood engine), builds the
Ising / QUBO problem of `--method ising` on a rows x cols patch (at most 20 qubits; the gateway allows 16), and solves it by
brute force, simulated bifurcation and QAOA (exact statevector simulation, depth 1..p). The patch is picked where the exact answer
differs most from a plain threshold, unless `--at` is given. Writes `qaoa_summary.json` and `qaoa_p<k>.qasm` (OpenQASM 2.0 for IBM
Quantum; bit 1 = water). Numbers and the honest reading: `Docs/quantum_flood.md`.
`--model otsu` takes the fields from the Otsu threshold of the area (± 1 at the two class means) instead of the flood engine's
seed/growth; `--looks 1 --km 1` reads a 1 km square at 10 m. Every run also writes `square` in the summary: Otsu/threshold alone,
the exact optimum by minimum cut (`ising::solve_exact`, proven minimum for J >= 0) and simulated bifurcation on the whole area,
each with its map, water km² and acres, energy above the minimum and pixels that differ. Gateway `/hydro` qaoa: `q_looks` 1/2/4/8,
`q_model` engine/otsu, at most about 400 x 400 pixels.
