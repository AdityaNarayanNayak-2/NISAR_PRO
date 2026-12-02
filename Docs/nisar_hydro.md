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
simplified). If no tile qualifies it falls back to whole-image Otsu and says so. `otsu`, `ki` and a
fixed dB value are also available.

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
