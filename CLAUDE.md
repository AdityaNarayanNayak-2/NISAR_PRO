# NISAR Pro — Official Engineering Brain & System Contract
> **Auto-loaded by Claude Code / AI Agents on every session.**
> **Mission**: InGARSS 2026 Phase-1 Hackathon (NASA-ISRO SAR Flood Inundation & Damage Mapping).
> **Status**: Verified pipeline on consumer hardware (2 × 1.157 billion samples per pair in 21–28 s @ about 1 GB peak RAM, measured 2026-11-23).

---

## 1. System Architecture & Directory Layout

NISAR Pro is split into three high-performance tiers:

```
sar_analyzer/
├── sar_science_processor/   # [Tier 1] Pure Rust SAR scientific engine (Rayon, chunked HDF5, Otsu, 4-class flood detection)
├── sar-gateway/             # [Tier 2] Axum + Tokio backend (0.0.0.0:3000), SSE log streaming, persistent job preloading
├── sar-dashboard-v3/        # [Tier 3] React 19 + Vite + MapLibre GL web dashboard
├── Docs/                    # Full technical documentation, research briefs, and blog drafts
└── sar-gateway/results/     # Canonical storage for preloaded showcase runs
```

### Port & Process Contract
- `sar-gateway` listens on `0.0.0.0:3000`.
- The gateway serves both the REST/SSE API (`/jobs`, `/results/*`, `/search/nisar`) AND the production frontend build from `sar-dashboard-v3/dist/` via SPA fallback.
- In dev mode, the frontend can also run on `http://localhost:5173` via `npm run dev`.

---

## 2. Mathematical Discoveries & Core Breakthroughs

### The 1.157 Billion Pixel Problem (Solved)
- Raw NISAR GCOV scenes over the Ganga Alluvial Plain in Bihar are **33,696 × 34,344 pixels** at 10m spacing.
- Two dates = **2.31 billion raw `f32` observations**.
- **Naive loading in Python/GDAL will instantly OOM** (exploding past 25 GB RAM).
- **The Breakthrough**:
  1. **Exact 8×8 Lattice Multiples**:
     - L-band shape: `33,696 × 34,344` (both divisible by 8)
     - S-band shape: `33,120 × 34,200` (both divisible by 8)
     - L-to-S origin offset: $\Delta X = 720\text{ m} = 72\text{ px}$, $\Delta Y = 2880\text{ m} = 288\text{ px}$ (both divisible by 8)
  2. **Streaming Chunked Hyperslabs**:
     - In `sar_science_processor/src/nisar_parser.rs`, `parse_nisar_full_scene_multilooked` uses `ChunkedF32Reader` to read **1,024-row strips** directly from HDF5.
     - Block-averages on the fly into an $80\text{ m} \times 80\text{ m}$ ground lattice ($4,212 \times 4,293$ pixels = 18.08M pixels = **72 MB** array).
     - **Performance (measured 2026-11-23, 4 cores, 3 runs each)**: L pair **22.9–27.7 s**, S pair **21.4–22.2 s**, peak RAM **0.98–1.01 GB**; Sentinel-1 pair 25.7–26.7 s, 0.52 GB. Before the speed work (2026-11-07): 44–65 s, 1.87–2.32 GB.
     - **What made it faster (output byte-identical, checked on all four reference runs)**: chunks of each chunk row decompressed in parallel (`windowed.rs`), zlib-rs deflate backend (`flate2` feature), parallel multilook rows, `MADV_DONTNEED` on each decoded chunk's file pages (most of the old "peak RAM" was mapped file pages), swath erosion as a chessboard distance transform (test `speed_equivalence` compares it with the old 40 passes), median filter without per-pixel allocation and with parallel rows, the four output files written on parallel threads, Sentinel-1 tiles decoded in parallel then summed in the old order. Reading both dates at the same time was tried and dropped: 1.4 s faster but peak RSS 3.9 GB.
     - Every run logs `[timing] <stage>: <s> s` (`src/timing.rs`) with `RUST_LOG=info` (the gateway sets it).
  3. **DO NOT revert to monolithic full-array reads** or claim full tiles cannot run on 8 GB RAM.

---

## 3. InGARSS 2026 Section 6: 4-Class Temporal Flood Partition

The flood engine (`sar_science_processor/src/flood_detect.rs`) does NOT just do binary water classification. It maps full temporal dynamics between Date 1 (Baseline) and Date 2 (Active/Flood):

| Class | Category | Condition | UI Color & Hex |
|---|---|---|---|
| **0** | **Stable Non-Water Land** | Non-water at both dates | Slate `#64748b` (not painted on the map) |
| **1** | **Stable Water Body** | Water at both dates | Deep blue `#2f5aa6` |
| **2** | **Newly Inundated (High Conf)** | Region-grown pixel with change below the seed threshold (Otsu is reported; it does not bind unless below the seed) | Blue `#3d8df0` |
| **3** | **Newly Inundated (Med Conf)** | Region-grown pixel between the growth and seed thresholds | Light blue `#82b8f4` |
| **4** | **Newly Inundated (Low Conf)** | Secondary water classification | Pale blue `#c2dbf7` |
| **5** | **Water Loss / Receded Water** | Baseline $< -15\text{dB}$, Active $\ge -15\text{dB}$, $\Delta\text{dB} \ge +3.0\text{dB}$ | Amber `#d4892f` |

### Measurement Units Rule
- Every metric in UI panels, reports, and logs MUST provide **dual units**:
  - $\text{km}^2$ (Metric)
  - Acres (Imperial)
  - Conversion: $1\text{ acre} = 0.004046856\text{ km}^2$.

---

## 4. Visual & UI System Rules

The colours above are what the dashboard paints (`CLASSES` in
`sar-dashboard-v3/src/pages/app/lib/report.js`). The engine writes separate key colours per class
into `<id>_flood.png` (`io.rs` `save_flood_map_png`); the dashboard reads the class back from those
(`FLOOD_PNG_COLORS`) and repaints it. Change the keys in both files together.

### A. Dashboard (`/app`)
- Structure and data flow: `Docs/Architecture/sar_dashboard_internals.md`. Design: `Docs/Dashboard_Design_Spec.md` §13 (v3).
- Obsidian, achromatic chrome: no cyan, teal or neon in the UI. Colour only on data (map classes,
  charts, status dots). Panels `rgba(18,19,22,.84)` blur 28 px, radius 24; porcelain `#f3f4f6`
  primary button; Plus Jakarta Sans, sentence case.
- Full-screen dark satellite map (Esri World Imagery, desaturated in MapLibre paint, Esri places on
  top). Floating nav pill top left (Live Map, Time Series, Regions, Impact, Reports, Processing,
  Watch, Evaluation Hub; tabs switch to a dropdown when they do not fit), command pill top right (place or lat, lon search, engine state), left bento stack (system
  status with the flood extent of the run in focus, latest four run cards), one 380 px right panel
  for the tab. Each fact has one owner tab; never show it twice. Nothing is tied to one region.
- `/app` opens on Live Map with no run (no result numbers). A result shows only after a run is opened.
- Dashboard wording: "Flood extent" plus the note "Water detected by radar … Not confirmed on
  the ground." The InGARSS package keeps "newly detected water" (§10.4).
- Sentinel-2 scores appear only in Validation, only for runs whose track/frame/dates match the
  study (`public/reference/sentinel2_validation.json`, a copy), labelled as agreement. Runs of that
  frame ending 12 Sep 2026 also get agreement with NASA OPERA DSWx-S1 (`public/reference/dswx_s1_agreement.json`,
  made by `scripts/dswx_check/`, see its README; L 0.739, S 0.809, Sentinel-1 0.815 F1).
- `method.threshold_db` is Otsu capped at the minimum change, not the applied threshold. The seed
  used is `min(seed, threshold_db)`; label it that way.
- Replay phases: `baseline`, `active`, `detected` (active at 0.65 + classes). Only `map/MapView.jsx`
  adds map layers. Every area through `<Area>`/`formatArea` (km² + acres). Missing value prints "—".
- Impact tab (`inspector/Impact.jsx`, `lib/impact.js`): free public data fetched by the browser,
  each section labelled with its source, never presented as NISAR output. Facilities within 1 km
  of the flood areas (OpenStreetMap Overpass; demo runs ship `facilities.json` from
  `scripts/build_impact_data.mjs`), GloFAS river flow on the largest river cell within ~11 km
  (Open-Meteo flood API), ERA5 rain, rain and river forecast. Bihar demo runs (and local runs with the same
  flood extent) also get Overture Maps data counted offline by `scripts/impact_overture/` (README there): buildings
  (Google Open Buildings + Microsoft + OSM) on the run's 80 m flood pixels in `buildings.json` `overture` (Microsoft-only
  count kept for comparison), and places (confidence ≥ 0.5) merged into `facilities.json` with `src: "overture"`.
  Method comparison (engine v1 vs nisar_hydro Otsu / KI / Otsu tiles + KI; L, S, Sentinel-1; vs NASA DSWx-S1):
  `Docs/method_comparison_bihar.md`. Website numbers:
  `scripts/build_impact_meta.mjs` -> `src/pages/marketing/impactMeta.json`.
- Place names: gateway `GET /geocode/reverse` (OpenStreetMap Nominatim, 1 request/s, cached in
  `results/geocode_cache.json`). Demo data stores them per run. Place search for the command pill:
  `GET /geocode/search?q=` (same limits, cached in memory).

### B. Map rendering (`io.rs`)
- Full-scene PNGs (class overlay + both radar previews) are re-gridded to Web Mercator by
  `warp_png_to_web_mercator`; `georef_bbox` in the report is their bounds. GeoTIFFs stay on UTM.
- 3D (map button "3D", `terrain` in `useMapStore`): MapLibre terrain from Mapzen Terrain Tiles on AWS
  Open Data (terrarium, no key), hill shading, height ×1/×3/×10; run layers drape over it. Labelled as
  SRTM terrain, not NISAR. 2D stays flat and north-up.
- Radar previews are real linear power (do not square), percentile stretch on valid pixels only,
  transparent outside the swath. A full scene is drawn at full 80 m resolution (no downsampling
  below 4,800 px) and written as grey + alpha. The map draws image pixels sharp (nearest) from
  zoom 10 and smoothed below it.

## 5. Gateway runs (`sar-gateway/results/jobs/<id>/`)

- Each run folder holds `job.json`, `run.log`, the report, PNGs, GeoJSON and class GeoTIFF.
  Startup loads every folder; runs with the same fingerprint (files + crop + thresholds) are
  duplicates and only the newest is kept. A request identical to a finished run returns it
  (`reused: true`) unless `force: true`. Details at the top of `sar-gateway/src/jobs.rs`.
- The four Bihar full-scene runs (L 26 Jul→31 Aug, L 31 Aug→12 Sep, L 12 Sep→18 Oct,
  S 31 Aug→12 Sep, `--crop-preset full --swath-edge-erosion 40`) reproduce the package numbers
  on their own grids (e.g. L Aug→Sep new water 1,166.21 km², 288,178 ac).
- Website demo data: `python3 sar-dashboard-v3/scripts/build_demo_data.py` with the gateway running.
- Only the flood pipeline runs. Deployment: root `Dockerfile` (engine + gateway + dashboard,
  non-root), `compose.yaml` (with Prometheus/Grafana), `compose.queue.yaml` (Redis + workers),
  `deploy/helm/nisar-pro` (one pod, or queue mode), `deploy/terraform/k8s-{eks,aks,gke}`,
  `deploy/argocd`, CI in `.github/workflows/ci.yml`. Gateway env: `NISAR_PORT`, `NISAR_PROCESSOR`, `NISAR_DASHBOARD_DIR`,
  `NISAR_DATA_DIRS`; probes `/healthz`, `/readyz`; Prometheus `/metrics` (`src/metrics.rs`).
- Watch (continuous monitoring, `src/watch.rs`): areas in `results/watch/areas.json`, results in
  `events.json`. Pairs the newest pass per band/track/frame with the one before, full scene,
  erosion 40 (reuses the reference runs), extent inside an area = regions whose centre is inside.
  Alerts: webhook/Telegram, Atom feed + CAP 1.2 (`/watch/feed.xml`, `/watch/cap/<id>.xml`,
  certainty `Possible`). STAC 1.0 of all runs: `/stac` (`src/stac.rs`). Dashboard tab `Watch`
  (`inspector/Watch.jsx`, `WatchTimeline.jsx`, `lib/watch.js`). Optional login `NISAR_BASIC_AUTH=user:pass` (`src/auth.rs`).
  Area `sources`: `nisar` (ASF, needs Earthdata token to download) and/or `sentinel1` (`src/sentinel1.rs`, Planetary
  Computer RTC, no account, VV, scenes covering >= 90% of the box, grouped by relative orbit + EPSG). Early-warning
  outlook `GET /watch/areas/:id/outlook` (`src/outlook.rs`, cached 30 min in `outlook_<id>.json`): GloFAS v4 river flow
  (Open-Meteo Flood API) at the area's `rivers` points (snapped to the largest-flow cell of 3 x 3) or auto-picked cells,
  2/5/20-year levels = 50/80/95th percentiles of yearly maxima of the GloFAS history (empirical), ERA5 / forecast rain
  over a 4 x 4 grid, NISAR + Sentinel-1 passes and next passes (last pass + 12 days, only orbits flown in the last
  12 days). Live areas: forecast median at the `river_level_years` level (default 5, 0 = off) -> event `kind: "river"`,
  alert + CAP (urgency Future). Replays (`end_date`) show model history, never a forecast. Assam demo area (replay to
  29 Jul 2026, Upper Assam): GloFAS reached only the 2-year level at the Dikhow and Dhansiri on 20 Jul (rain peak
  19 Jul); website snapshot `public/demo/watch.json` from `scripts/build_demo_assam.py` (additive; never re-run
  `build_demo_data.py` casually: it deletes `public/demo` first, including buildings/facilities).
- Pass-timing study (`scripts/pass_timing_study/`, README + RESULTS.md): 31 Indian river towns, 2026 monsoon, GloFAS
  2-year level vs real NISAR (ASF GCOV) + Sentinel-1 (Planetary Computer) looks. Peak to first look median NISAR 4,
  S1 3, both 2 days (worst 19 / 23 / 9). NISAR archive gap 27 Jul -> 10 Aug 2026. GloFAS model, not gauges.
- Queue mode (`src/queue.rs`): `NISAR_QUEUE_URL=redis://...` -> `POST /jobs` LPUSHes to
  `nisar:queue`; `sar-gateway worker [--once]` (same binary/image) BLMOVEs to `nisar:running`,
  holds a 60 s lease, runs the engine (`jobs::run_engine`, shared with local mode), writes
  job.json/run.log to the shared `results/`, publishes events on `nisar:events`. Every gateway
  copy applies events (`jobs::apply_event`); the reaper (Redis lock) requeues lease-less runs
  twice, then fails them. `queue_position` on `/jobs`. Helm: `queue.enabled`, `worker.mode=keda`
  (ScaledJob, one Job per waiting run) or `deployment`. Tested with processes and containers,
  not on a real cluster (rootless podman here lacks the cpuset cgroup for kind/k3s).
- Public demo (`src/public.rs`): `NISAR_PUBLIC_MODE=on`: visitors (no login) may GET and
  `POST /jobs` only with scenes from `/scenes`, no GUNW/mask, 1 active run each
  (`CF-Connecting-IP`), queue max 20 (429 `busy`); everything else needs `NISAR_BASIC_AUTH`.
  `GET /config` tells the dashboard (`canAdmin()` in the store hides admin controls).
- Sentinel-1 (`sar_science_processor/src/sentinel1.rs`): flood mode takes `.tif` inputs as
  C-band RTC GeoTIFFs (float32 linear power, UTM, tiled COG). Both dates are read on one window
  (overlap or crop) snapped to the shared lattice, tile by tile, 8 × 8 looks for full scenes.
  Report `frequency: "C"`, band defaults `RadarBand::CBand`, polarization from the file name.
  Gateway lists `S1x_...tif` / `OPERA_L2_RTC-S1_...tif` as band `c`. Download:
  `scripts/fetch_sentinel1.py` (Planetary Computer, no account). Test scenes: Sentinel-1D orbit
  121, 31 Aug and 12 Sep 2026, in `~/Desktop/nisar_data/sentinel1/`. Sentinel-2 check (water 12 Sep vs Sentinel-2 13 Sep, NDWI > 0, cloud-free, 6,280.34 km² / 1,551,906 acres): agreement F1 0.904 (DSWx-S1 0.878 on the same pixels), `scripts/dswx_check/tiebreak_s2.py`. Flood change itself not checked.
- One-click VMs: `deploy/vm/install.sh` (any Linux VM), `deploy/aws` (CloudFormation),
  `deploy/azure` (`main.bicep` -> `azuredeploy.json`, rebuild both together), `deploy/gcp`.
- NASA catalog: `GET /search/nisar` (ASF search, no login) and `GET /asf/download-stream` (needs an
  Earthdata token, see below); downloads land in `sar-gateway/data/`, which `/scenes` reads.
- Engine detection flags (`--seed-threshold-db`, `--growth-threshold-db`, `--min-change-db`,
  `--min-area-pixels`, `--swath-edge-erosion`) are optional: omitted means the band default
  (`FloodDetectionOptions::for_band`), given means applied on any band.
  The band defaults (L seed −5, growth −2.5, min change −3) were chosen by us, not taken from a paper or fitted;
  min change caps only the seed. Sensitivity (L Aug→Sep, full scene): `Docs/threshold_sensitivity_L_aug31_sep12.json`
  (seed ±1 dB: −2.5%/+1.0%; growth −2: +13.5%, −3.5: −23.4%).
- `--method` (gateway request `method`, Processing form "Algorithm", list in `lib/methods.js`):
  `v1` default (byte-identical, its report has no `method_version`); `v2` stable water must also be
  ≤ −14 dB on the later date (L-band only; `--active-water-max-db` sets any cap), flood extent unchanged;
  `ki` Kittler–Illingworth seed, `tiled` Otsu on the 5% most contrasted 64 px tiles (after Martinis 2009 /
  Twele 2016, simplified), `vote` 2 of 3 of v1, tiled and later-date dark water (3/3 = class 2, 2/3 = class 3).
  `ising` (quantum-inspired, `src/ising.rs`): new water = low-energy state of E = -sum h s - J sum s_i s_j (h +1 at the seed, -1 at
  the growth threshold, J 0.5), solved by ballistic simulated bifurcation (300 steps, CPU, deterministic), replaces region growing;
  report `method.ising` gives its energy and the v1 map's energy under the same model. S-band Bihar bench (`public/reference/method_bench_s.json`,
  `scripts/dswx_check/build_method_bench.py`, `BAND=s eval_methods.py`): v1/KI/Tiles/Ising extent 1,174.89/1,201.42/1,184.83/937.02 km²,
  DSWx F1 0.809/0.806/0.808/0.826, S-2 change F1 0.652/0.652/0.652/0.633. Quantum check (Evaluation hub under Compare,
  `inspector/Quantum.jsx`, `/hydro` command `qaoa`, `nisar_hydro qaoa`, `src/qaoa.rs`): 3x4 or 4x4 patch, brute force + SB + QAOA
  (exact statevector, p 1-6) + OpenQASM 2.0 files for IBM Quantum; whole square (default 1 km at 10 m, `--model otsu`): Otsu alone vs
  exact optimum by minimum cut (`ising::solve_exact`, proven minimum, what CPLEX must also reach) vs SB. Notes: `Docs/quantum_flood.md`.
  ki/tiled seeds are capped at the minimum change. Non-v1 reports add `method_version`, `seed_applied_db`
  and their thresholds; the run fingerprint includes `method_version` so other methods never count as
  duplicates of v1. Scores on the Bihar pair (`public/reference/method_bench.json`, Evaluation Hub
  "Compare algorithms", `inspector/Compare.jsx`): seed algorithms change extent ≤ 1.2% and F1 < 0.001.
  Evidence: `scripts/dswx_check/README.md`.
- Earthdata token (`src/earthdata.rs`): pasted in Processing → NASA catalog (step A), checked with NASA,
  saved in `%LOCALAPPDATA%\NISAR Pro\earthdata_token` / `~/.config/nisar-pro/earthdata_token` (0600) or kept
  for the session; `EARTHDATA_TOKEN` env/.env still works. `POST/DELETE /asf/token`; `/asf/auth-status` gives
  user and expiry from the JWT, never the token (hidden from public-demo visitors).
- Updates (`src/update.rs`): `GET /update/check` compares `NISAR_VERSION` (set by the Windows release
  build) with the latest GitHub release (cached 30 min). Installed Windows app only: `POST /update/download`
  saves `NISAR-Pro-Setup-<v>.exe` + `pending.json` in `%LOCALAPPDATA%\NISAR Pro\update`; the launcher
  runs it `/SILENT /RELAUNCH=1` when NISAR Pro closes or opens (also when a server left running is found: stopped first unless a run is processing); the installer relaunches the app
  (`RelaunchAfterUpdate` in the .iss). Results are kept (in-place install).

- Viewer module (`/app/viewer`, module menu "Viewer · any NISAR file"; `viewer/ViewerPage.jsx`, `viewer/tileView.js`,
  `lib/viewer.js`): open any NISAR HDF5 (GCOV, GSLC, RSLC, GUNW...) from the data folders or upload into `data/`, pick any
  2-D layer, pan/zoom down to native pixels with the real value, row/col and lat/lon under the cursor; export the view or the
  whole layer at any level (L = mean of 2^L x 2^L px, max 64 Mpx) as GeoTIFF (float32, georeferenced), PNG (+ world file) or
  JPEG. Gateway `src/viewer.rs` (`/viewer/files|upload|layers|prep|tile|export|download`, owner only in public mode) runs
  `nisar_hydro view-layers|view-prep|view-tile|view-export` (`src/hydro/view.rs`): tiles are 256 x 256 raw f32; coarse
  levels read a block-mean overview built once per layer (1/8 for a full GCOV, `results/viewer/cache`). Measured on the
  12 Sep L-band file: overview 12.7 s / 231 MB peak, tile 10-80 ms, 4,000 x 4,000 native export 1.2 s / 170 MB.
  Colour stops in `view.rs` `cmap_stops` and `lib/viewer.js` `CMAPS`: change both together. `?file=&layer=&r=&c=&z=` opens a view.
- InSAR module (`/app/insar`, module menu "InSAR · ground and ice motion"; `insar/InsarPage.jsx`, `insar/insar.css`, `lib/insar.js`):
  workflows A ground movement (GUNW -> LOS mm, ionosphere subtracted, troposphere/tides not yet), B own interferogram (two GSLC,
  streamed), C check against NASA (our ifg vs GUNW, "agreement, not accuracy"), D any layer in the Viewer; E-H (snow, glacier speed,
  coherence change, run my Python) shown as Planned. Data panel: files on disk by track, ASF search by point (Gangotri, Pine Island
  presets) with a one-at-a-time download queue through `/asf/download-stream`. Gateway `src/insar.rs`: `/insar/files|catalog|jobs`,
  results in `results/insar/<id>/` (owner only in public mode), runs `nisar_hydro insar-*` (`Docs/nisar_hydro.md`, InSAR commands).
  Checked on synthetic files (`scripts/insar_synthetic/`) and, from 2026-12-18, the real Gangotri GUNW (see Infrastructure below). Plan: `~/.claude/plans/first-make-an-plan-linear-pond.md`.
  The engine's old `--mode insar` is now `--mode insar-legacy` (reference only, fake zero-DEM topo step removed); review and
  research notes: `Docs/insar_review.md`, `Docs/insar_research.md`.
- Infrastructure module (`/app/infra`, module menu "Infrastructure · dams and ice"; `infra/InfraPage.jsx`, `infra/InfraMap.jsx`,
  `infra/infra.css`, `lib/infra.js`): full-screen 3D map (own MapLibre map; basemap shared with Flood in `map/baseStyle.js`),
  places rail (Hirakud Dam, Upper Kolab Dam, Gangotri, Pine Island + "Add a place" in localStorage), dossier with 3 steps:
  1 NASA GUNW over the point (ASF search, download, choose), 2 classical `insar-deform --probe` (LOS mm at the place, `los_mm.png`
  draped on the terrain, re-gridded by `lib/hydroWarp.js`), 3 quantum `insar-qaoa` (3 × 3 patch, exact / simulated bifurcation /
  QAOA vs NASA and the classical path, .qasm files). Gateway `/insar/jobs` workflows `deform` (+ `probe_lat/lon`) and `quantum`
  (`q_size` 2-3, `q_p` 1-6, near = `ref_lat/lon`), jobs carry `asset`. Wording: "one NASA pair ... not a safety check of the
  structure", LOS "not confirmed on the ground". NISAR has no quantum sensor; the quantum part is a simulation. First real file
  2026-12-18: Gangotri GUNW track 055, 3 -> 15 Dec 2026. Hands-on pieces: `scripts/insar_chunk/cut_gunw_chunk.py` cuts a 512 x 512
  piece (57 MB, values identical, README has the checks); the page lists `_CHUNK_` files first. Quantum step sends a coherence limit
  (default 0.6: mountains rarely reach 0.7). `lib/hydroWarp.js` makes power-of-two pictures one column wider (MapLibre drew a
  512 x 512 image source black); `InfraMap` clears the terrain drape cache when the LOS image loads.
- Hydrology/agriculture tool `nisar_hydro` (`sar_science_processor/src/bin/nisar_hydro.rs`, library `src/hydro/`,
  guide `Docs/nisar_hydro.md`): separate from the engine (engine output unchanged). Reads any 2-D layer of any
  NISAR product (any numeric/complex type, chunked or contiguous) or GeoTIFF onto one grid; commands `inspect`,
  `export`, `water` (default threshold: Kittler–Illingworth on bimodal 64 px tiles), `change`, `pol` (ratio, RVI,
  k-means), `stack` (temporal stats, flooded-then-growing, relative soil-moisture index), `zonal` (GeoJSON), `depth` (FwDET flood
  depth from a water map + DEM), `hand` (height above nearest drainage); hill rule `--dem --max-slope 7`, `--max-hand M`
  (no default; sweep vs DSWx in `Docs/hand_rule_dswx_sweep.json`) and `--nisar-mask` (GCOV `mask` 0/255; it does not mark shadow/layover).
  DSWx-S1 12 Sep agreement of its water map: `Docs/nisar_hydro_dswx_agreement.json` (L 0.779, S 0.862, S1 0.875 F1).
  Shipped in the Windows release (`deploy-dashboard.yml`).
  `forest` command (random forest in Rust, `src/hydro/forest.rs`) maps forest types from a reference class map; dashboard
  tab "Forest" (`inspector/Forest.jsx`) shows the Western Ghats study and runs it (gateway `forest` command, reference maps
  from `GET /hydro/references`). Scores are agreement with the reference map, never "accuracy". See `Docs/nisar_hydro.md` The tab links to the illustrated paper `public/research/forest/` (a copy written by
  `research/forest_type_ingarss2026/paper/make_figures.py`; edit the paper there, not the copy).
  Dashboard tab "Depth & 3D" (`inspector/Depth.jsx`, `lib/depth.js`): flood depth estimate (FwDET, `nisar_hydro depth`)
  for a finished run via gateway `POST/GET /jobs/:id/depth` (`src/depth.rs`: Copernicus DEM GLO-30 tiles found locally
  or downloaded once from AWS Open Data into `results/dem/`, then `depth` and `terrain` -> `results/terrain/` tiles that
  the 3D map uses when they cover the run). Shows area and Overture buildings per depth band, depth under the cursor and
  per area (area card), a camera tour of the 5 largest areas. Always "estimate, not measured". Demo data:
  `scripts/build_demo_depth.py` (also called by `build_demo_data.py`). Never force-rerun a reference run: the gateway
  deletes the older duplicate folder (S reference is now run-a3496444, class map byte-identical to the package).
  Dashboard tab "Hydro tools" (`inspector/Hydro.jsx`) runs it through the gateway (`src/hydro.rs`: `POST/GET /hydro`,
  `GET/DELETE /hydro/:id`, `POST /hydro/:id/cancel`, `GET /hydro/status`): commands water, change, stack, pol, inspect, on
  `/scenes` files only, one at a time with flood runs (same slot), results in `results/hydro/<id>/` (`hydro.json`, `run.log`,
  `out/`). Pictures go on the map re-gridded from UTM to Web Mercator in the browser (`lib/hydroWarp.js`). Binary: `NISAR_HYDRO`,
  else next to the engine.
  For new users the panel starts from a question, only lets scenes of one band/track/frame be combined, offers only the
  polarisations in the files, labels every result "Not the flood number", shows the Otsu / KI / used threshold ruler from
  the summary JSON, gives every picture a key and caption (`lib/hydroLegend.js`, colours copied from nisar_hydro.rs: change
  both together), shows the PowerShell command with each part explained, and turns tool errors into advice.
  Processing → Algorithm shows "Does the choice matter?" from `public/reference/method_bench.json`, and the Seed/Growth
  sliders show measured sensitivity from `public/reference/threshold_sensitivity_L_aug31_sep12.json` (copy of the Docs file).

## 6. How to Build & Verify

### Running Unit Tests
```bash
cd sar_science_processor
cargo test
# All unit tests must pass (120 passed; 0 failed on 2026-12-18)
```

### Compiling & Running Backend
```bash
cd sar-gateway
cargo build --release
./target/release/sar-gateway
# Health check: curl -s http://localhost:3000/jobs/health-ping
```

### Compiling Frontend
```bash
cd sar-dashboard-v3
npm run build
# Dist builds cleanly to dist/ and is served automatically by the gateway on :3000
```

---

## 7. IEEE InGARSS 2026 Hackathon Package (`ingarss_2026/`)

### Key Context & Problem Statement
- **Theme**: Dynamic & Seasonal Surface-Water Mapping over India Using NISAR L- and S-Band SAR (NISAR L2 GCOV).
- **Target Deadline**: 10th November 2026, 11:59 PM IST via Google Form.
- **Lead Author**: Aditya Narayan Nayak (NISAR Pro Systems & SAR Analytics, Kundura, Odisha, India).
- **Study Scene**: Bihar Ganga Alluvial Plain (Track 98, Frame 14, Center: 25.5°N, 86.5°E, common L/S comparison grid 59,083.56 km²).
- **Epochs**:
  - 2026-07-26 (L-band), 2026-08-31 and 2026-09-12 (L-band + S-band, seconds apart), 2026-10-18 (L-band)

### Standalone Python Evaluator (`ingarss_2026/run_bihar_analysis.py`)
- Standard-library Python only. Checks every file against `provenance_manifest.json` (SHA-256), prints Tasks A-H from the result JSONs, checks class sums, prints the computed answer to the research question, and ends with `ALL CHECKS PASSED` (exit 0).
- Result folders: `results/L_aug31_sep12`, `S_aug31_sep12`, `LS_fused_aug31_sep12`, `L_jul26_aug31`, `L_sep12_oct18` (erosion 40), `supplementary/L_sep12_oct18_edge3px` (erosion 3, JSON only), `validation/`.
- Fused JSON uses neutral key names (`rule_diagnostics`, `sandbar_test_pixels`, `canopy_rule_outside_s_gain`). Do not reintroduce "false_positives_rejected", "recovered", "double_bounce" or similar claims.
- Rebuild the manifest after any package change: `python3 ingarss_2026/scripts/build_provenance_manifest.py` (works from any directory). For the note: `./scripts/build_note_pdf.sh`.

---

## 8. Canonical Numbers (Strict Ground Truth — Never Alter or Invent)

| Category / Observable | Value (km²) | Value (Acres) | Notes |
|---|---|---|---|
| **Common L/S Comparison Grid** | **59,083.56 km²** | 14,599,867 ac | Valid in L and S on both dates; not the full L-band scene footprint |
| **L-band Inundation (Aug 31 → Sep 12)** | **1,137.14 km²** | 280,993 ac | Single-frequency L |
| **S-band Inundation (Aug 31 → Sep 12)** | **1,174.89 km²** | 290,322 ac | Single-frequency S |
| **Fused L+S Inundation** | **1,337.15 km²** | 330,417 ac | $+200.01\text{ km}^2$ vs L, $+162.26\text{ km}^2$ vs S |
| **Sandbar test: L water pixels flagged** | **347.76 km²** | 85,933 ac | Diagnostic. Removing the gate changes stable water by 31.97 km² |
| **Canopy rule outside S gain** | **625.95 km²** | 154,676 ac | Diagnostic. Actual fused contribution is 223.53 km² (55,236 ac). Not double-bounce: the rule needs HH to fall |
| **Stable water, HH ≥ −15 dB and HV < −21.5 dB** | **132.42 km²** | 32,722 ac | Diagnostic, not recovered by the wind gate. The gate adds 270.51 km² (66,844 ac) |
| **Task D Class 0 (Dry Land)** | **54,370.76 km²** | 13,435,308 ac | 92.02% of valid swath |
| **Task D Class 1 (Permanent Water)** | **2,652.29 km²** | 655,395 ac | 4.49% of valid swath |
| **Task D Class 2 (High Confidence Flood)** | **944.61 km²** | 233,418 ac | 1.60% of valid swath |
| **Task D Class 3 (Medium Confidence Flood)**| **392.54 km²** | 96,999 ac | 0.66% of valid swath |
| **Task D Class 5 (Receded Aug 31 → Sep 12)**| **723.37 km²** | 178,749 ac | 1.22% of valid swath |
| **Class Sum Consistency** | **59,083.57 km²** | Sums to $59,083.56 \pm 0.01\text{ km}^2$ | Task D PASS |
| **Post-Monsoon Recession (Sep 12 → Oct 18)**| **-2,650.27 km²** | 654,895 ac | Edge erosion 3 px. At erosion 40, which matches other periods: -2,551.94 km² (630,597 ac) |

---

## 9. Deliverables Status & Active Priorities

Package files, how each was made and how to check them are listed in `ingarss_2026/README.md`.

1. **Presentation**: `presentation.pptx` (8 slides, plain Office theme, native chart and tables) built by `python3 scripts/build_presentation_pptx.py` (python-pptx), and `presentation.pdf` exported from it with LibreOffice. Rebuild the manifest after changing either.
2. **Maps**: `maps/` and `results/`. Class GeoTIFFs are EPSG:32645.
3. **Code**: `run_bihar_analysis.py` plus `scripts/`. The notebook was removed by Aditya's decision; do not reintroduce it.
4. **README**: `README.md`.
5. **Technical Note**: `TECHNICAL_NOTE.md` and `TECHNICAL_NOTE.pdf` (4 pages, A4, IEEE two-column, 3 figures from `note_figures/`). Written in Aditya's plain voice. Figures: `scripts/make_note_figures.py`; PDF: `./scripts/build_note_pdf.sh` (also rebuilds the manifest).
6. **Polarization**: `POLARIZATION_ASSESSMENT.md`.

---

## 10. Strict Constraints & Rubric Defense (DO NOT VIOLATE)

1. **No invented accuracy numbers**:
   - Only report scores computed in `results/validation/sentinel2_validation.json`. Label them as agreement with Sentinel-2 on cloud-free pixels, with band, date and scored area.
   - Main result: L+S improves on L-only but does not beat S-only. Do not claim otherwise.
2. **Zero Hardcoded Result Fallbacks in Analysis Scripts**:
   - Every number reported must be read directly from the result JSONs.
3. **Dual Units Rule**:
   - Every area figure must report both km² and acres ($1\text{ acre} = 0.004046856\text{ km}^2$).
4. **Responsible wording**:
   - Say "newly detected water", not flood, unless independent evidence supports it. Rule names (sandbar, canopy, wind) describe intent, not verified surfaces. The sandbar rule has a Sentinel-2 check in `results/validation/sand_rule_check.json`: it rejects mostly non-water pixels, but they are not all sand.
