# NISAR hackathon kit (4 Dec 2026)

One Python file, works on Windows and Linux, on **any** NISAR HDF5 file. Checked on the Bihar pair:
same areas as the NISAR Pro engine (full scene new water 1,166.16 km² vs engine 1,166.21 km²;
new-water maps 99.7 % the same pixels). Full L-band pair: 53 s, 3 GB peak memory (ThinkCentre).

> **Rust tool, no Python needed:** `nisar_hydro` (water per date, seasonal water, change, polarimetry/RVI,
> crop time series, soil-moisture index, areas per district). See `../HYDRO_PLAYBOOK.md`.

## Setup (once per laptop, needs internet)
- **Windows:** install Python 3.11 or newer from python.org (tick "Add python.exe to PATH"),
  then double-click `setup_windows.bat`.
- **Linux:** `python3 -m pip install --user -r requirements.txt`

Then test with no internet: `python nisar_kit.py info <file.h5>`.

## Phase II tool: `nisar_pol.py` (added 3 Dec, tested on the Karnataka files)
Polarimetry, L vs S, references and scoring. Uses `nisar_hydro` when it finds it (fast). Without it, h5py gives the same areas, more slowly.
Start with `python nisar_pol.py -h`.

**First, on any new computer:** `python selftest.py FOLDER_WITH_H5`. It runs every command on 15 km crops of the real files and prints PASS/FAIL. That takes about 45 s, works without `nisar_hydro`, and was checked 4 Dec: 18/18 on the three files, 9/9 on a compact-pol test file. Delete `FOLDER/selftest_out` afterwards.

| Task | Command |
|---|---|
| What is in each file (DP / quad-pol / compact-pol, pixel size) | `python nisar_pol.py layers *.h5` |
| Water map (+ incidence normalisation, DEM slope rule, sea split) | `python nisar_pol.py water FILE.h5 --pol HH --inc-norm --dem dem [--open 3]` |
| Quad-pol: Pauli, Freeman-Durden, H/A/alpha (phase calibrated) | `python nisar_pol.py fp L_FP.h5` |
| Compact-pol m-chi (real, or simulated from quad-pol) | `python nisar_pol.py cp S_CP.h5` / `cp L_FP.h5 --from-fp` |
| Dual-pol ratio, RVI, k-means (+ H/alpha if the file has HHHV) | `python nisar_pol.py dp FILE.h5` |
| L vs S on the same date | `python nisar_pol.py ls L.h5 S.h5 --dem dem` |
| Incidence angle and noise floor | `python nisar_pol.py geometry FILE.h5` |
| Any reference on our grid (WorldCover, JRC, the organisers' map) | `python nisar_pol.py refgrid MAP.tif REF*.tif -o ref.tif [--water-codes 80]` |
| Score (confusion matrix, OA, kappa, F1); reference may be tif/geojson/kml/csv/shapefile (.shp or .zip) | `python nisar_pol.py score MAP.tif REF --map-classes ... --ref-classes ...` |
| Classify (k-means, or supervised with labels) | `python nisar_pol.py classify features.tif [--train labels]` |
| Water bodies / named reservoirs / two maps compared | `bodies`, `reservoirs`, `compare` |
| Area per polygon (their districts / AOI / outlines; shp, zip, geojson, kml) | `python nisar_pol.py zonal POLYGONS.shp water.tif --codes 1 [--name-field NAME]` |
| Polygons for submission (GeoJSON, WGS84, areas; `--shp` adds an ESRI shapefile + zip, no GDAL needed) | `python nisar_pol.py vectorize water.tif --codes 1 --shp` |
| All numbers in one file | `python nisar_pol.py report pol_out -o results.md` |
| One-band threshold map (forest from HV, crops, bright targets) + agreement | `python thresh_map.py LAYER.tif --db --thr otsu --above --mask water.tif --ref wc.tif --ref-classes "10:1;20,30,40,50,60,90,95:0"` |
| L vs S vs L+S on the same pixels (feature stacks for `classify`) | `python fuse_stack.py --a L_HH.tif:db L_HV.tif:db --b S_HH.tif:db S_HV.tif:db --out pol_out/lsfuse` |
| Two decompositions per land-cover class (share of power, chart) | `python decomp_compare.py A/m_chi_odd_even_vol.tif B/m_chi_odd_even_vol.tif --names L S --classes wc.tif --out ...` |
| Honest hold-out for classify | add `--split block --block 64` |

Offline install on Windows: copy `wheels_windows/` next to `kit/` and run `setup_windows_offline.bat`. Full plan: `../PHASE2_PLAYBOOK.md`.

## Commands (nisar_kit.py)
| Do this first on the day | Command |
|---|---|
| What is in the file (band, dates, track/frame, layers, area) | `python nisar_kit.py info FILE.h5 [more files]` |
| Picture of any layer, dB stats, Otsu | `python nisar_kit.py look FILE.h5 --pol HH` |
| Any other 2-D layer (GSLC, GUNW, masks...) | `python nisar_kit.py look FILE.h5 --dataset /science/LSAR/.../name --linear` |
| Water on one date | `python nisar_kit.py water FILE.h5 --thr -13` (or `--thr otsu`) |
| Change between two dates (stable / new / lost water) | `python nisar_kit.py change BEFORE.h5 AFTER.h5` |
| DEM tiles (Copernicus 30 m) for the hill rule and flood depth, needs internet | `python get_dem.py S W N E --out dem` |
| Agreement with Sentinel-2, any area, needs internet | `python s2_agree.py water_20260912.tif` (class maps: `--water 1,2,3 --date 2026-09-12`) |
| Score a map against a reference mask | `python nisar_kit.py score classes.tif reference.tif --map-water 1,2,3 --ref-water 1` |
| Same pair in the fast NISAR Pro engine | `python nisar_kit.py engine BEFORE.h5 AFTER.h5` (prints the command) |

Options for look/water/change:
- `--center 25.35,86.78 --km 40`: a crop, which runs in seconds. Try it first, then the full scene.
- `--pol HV`: the polarization.
- `--looks 8`: pixel size, 8 = 80 m.
- `--edge 40`: scene edge cut.
- `--out folder`: where the files go.

Change thresholds:
- L-band: `--seed -5 --grow -2.5 --perm -13` (the defaults).
- S-band: `--seed -4.8 --grow -2.2 --perm -12.5`.

Outputs per run (folder in `kit_out/`):
- `*.png`: pictures for the slides. `change_4panel.png` shows before, after, change and classes with areas.
- `*.tif`: GeoTIFF in the scene's UTM grid. Classes: 1 stable water, 2 new water high, 3 new water medium, 5 water loss, 255 no data.
- `*.json`: every number, with areas in km² and acres.

## Plan for 4 Dec
1. 09:00 read the problem. Run `info` on every dataset file at once. Write down the band, dates, layers and grid.
2. 09:00–09:30 ask the organisers (only chance):
   - What counts as the result: maps, areas, accuracy, code?
   - Is there a reference or ground truth?
   - Which output format?
   - Is AI or outside data allowed?
   - How will it be judged?
3. 09:30 run a 40 km crop first (`--center ... --km 40`), then look at the PNG. If it looks right, run the full scene.
4. From the start, keep `results.md` with every number (km² + acres) and the command that made it.
5. 11:30 stop new ideas. Make the final pictures and zip the code, outputs and `results.md`.
6. 12:00–12:20 submit.
7. 12:20–14:00 slides (8 min, 5–10 slides): problem → data → method → results → check → use.

Say "agreement", not "accuracy", unless the organisers give ground truth.
