# Review of the old InSAR mode (2026-12-18)

The engine's old single-pair InSAR pipeline (`sar_science_processor --mode insar`) was reviewed before the new
InSAR work. It is now `--mode insar-legacy`, kept only for reference. `--mode insar` stops with a message that
points to the new commands (`nisar_hydro insar-deform | insar-ifg | insar-compare`, see `Docs/nisar_hydro.md`).
Nothing in the gateway or dashboard ever called the old mode. Flood output is unchanged: the S-band reference run
(run-a3496444, full scene, erosion 40) was re-run after the change and all five outputs (class GeoTIFF, flood PNG,
GeoJSON, both radar previews) are byte-identical. Engine tests: 110 + 2 passed, 0 failed.

## What the old mode did (`src/main.rs`, 13 steps)

Crop (required) -> read reference and secondary SLC crop into RAM -> one global shift -> multilook ->
interferogram -> coherence (5 x 5 window) -> Goldstein filter -> quality-guided unwrapping -> (topo step) ->
quadratic deramp -> "PS-InSAR" points -> PNG/JSON.

## Problems found

| # | Problem | Where | Effect | Status |
|---|---|---|---|---|
| 1 | "Topographic phase removal" used a DEM filled with zeros, a fixed 900 km range and 35° incidence | `main.rs` step 10, `topo_phase.rs` | Subtracted nothing while the log said it removed topography | **Step deleted** (flags `--skip-topo-removal`, `--baseline-perp` removed). `topo_phase.rs` kept, unused |
| 2 | Any `.h5` accepted, including GCOV | `main.rs` | GCOV holds power, not phase; an interferogram from it means nothing | Legacy only; new code reads GUNW / GSLC by layer |
| 3 | Whole crop read into RAM; full scenes refused | `parse_nisar_cropped` | Cannot do a full frame; the crop is the memory limit | New `insar-ifg` streams strips |
| 4 | Coregistration = one global FFT shift for the whole crop (code warns "simplified") | `coregister.rs` | Fine for GSLC (already on one grid), wrong for RSLC where the shift varies across the scene | New code works on GSLC only; RSLC not offered |
| 5 | Unwrapping: quality-guided flood fill, coherence < 0.2 skipped, no connected components, no error check | `unwrap.rs` | Unwrapping errors spread silently across low-coherence bridges | Plan: Whirlwind + tiled driver |
| 6 | Quadratic surface removed from the whole crop | `deramp.rs` | Also removes real wide motion (a glacier moving across the crop) | Not used by the new code |
| 7 | Single pair labelled "PS-InSAR" with STABLE / CAUTION / ALERT / CRITICAL from MAD multiples | `infra_health.rs` | Persistent-scatterer analysis needs a stack of many dates; one pair cannot give it. "CRITICAL" is a statistical outlier, not a checked hazard | Legacy only; do not show these labels to users |
| 8 | Displacement = phase x λ / 4π with no stated sign; default λ 0.2384 m | `infra_health.rs` | Sign differs from the new code (new: −φ·λ/4π, positive toward the satellite, λ from `centerFrequency`) | New code reads λ from the file |
| 9 | No ionosphere, troposphere or solid-earth-tide correction | whole mode | L-band ionosphere alone can be many cm | New `insar-deform` subtracts the GUNW ionosphere layer; troposphere / tides next |

## Old architecture docs that described this mode

`Docs/Architecture/architecture-diagrams.md`, `gunw_data_flow.md`, `processor_ingestion.md` and
`Docs/FloodWalkthrough/01-main.md` still describe `--mode insar` (and a `handlers.rs` that no longer exists). They are
historical; the current InSAR path is `nisar_hydro insar-*` behind gateway `src/insar.rs`.
