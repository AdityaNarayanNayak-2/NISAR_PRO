# InSAR research notes (from "Universal Laptop NISAR InSAR Toolkit", 2026-12-17)

Source: a 32-page research report made with another AI at Aditya's request (kept locally, not in the repo).
Below are the methods it recommends and what we will do with each. **Weak points are marked.** Nothing here is
measured by us yet: every runtime and RAM figure in the report is "calculated" or "unknown", not measured.

## Methods it recommends

| Method | What the report says | Our use | Weak point |
|---|---|---|---|
| Streamed GSLC crossmul, f64 sums, Touzi coherence bias table | Avoids f32 loss; RAM calculated 86–412 MB per strip | Done in `insar-ifg` (512-row strips, f64 sums); Touzi table not yet | RAM and runtime not measured in the report |
| Adaptive Goldstein filter (Baran / multi-quality) | Simulated phase RMSE 0.54 rad | Later, optional | Simulated data only |
| NL-InSAR edge-preserving filter | NISAR RMSE "unknown" | Not planned | No NISAR result |
| Whirlwind unwrapper + tophu-style tiling | Tested on 6,014 provisional NISAR GUNWs; 1–2 orders of magnitude faster than single-tile SNAPHU | Planned base (licence BSD-3 / Apache-2.0) | Global agreement % "unknown"; we benchmark before changing it |
| SNAPHU | Reference only | Not shipped | Non-commercial licence |
| Quality-guided flood fill | Fast, breaks on noisy bridges | Preview only | — |
| GUNW ionosphere layer subtraction | Removes dispersive L-band delay | Done in `insar-deform` | — |
| Circular stats per connected component (GUNW check) | Wrap-safe agreement | Done in `insar-compare` | — |
| Leinss 2015 dry-snow ΔSWE | NISAR vs lidar r = 0.82 (0.93 at γ > 0.2) | Snow workflow (E) | **Preprint** (egusphere-2026-5140), not peer reviewed |
| Amplitude NCC offset tracking (autoRIFT idea) | 12-day SAR uncertainty < 0.08 m/day | Glacier speed (F) | Compare with GOFF and published ranges |
| ARIA damage proxy map (coherence) | Maui AUC 0.870–0.879 | Coherence change (G) | Thresholds are event-calibrated |

## Sign convention

The report says positive GUNW `unwrappedPhase` = motion away from the satellite, and LOS = −φ·λ/4π (positive toward),
with λ from the file's `centerFrequency`. **Weak point:** its main source for the sign is an ArcGIS StoryMap tutorial;
the JPL product spec text was "unavailable" to it. Our `insar-deform` uses this convention and prints it in the report;
it must be checked on a real GUNW against a known signal before we state it publicly.

## Gangotri published velocities (for checking our glacier-speed results later)

From the report's table (each needs the original paper before we quote it): ERS-1/2 DInSAR 1996 ~8 cm/day;
TerraSAR-X Jun–Jul 2012 13–18 cm/day; SAR Stokes tracking Sep–Oct 2012 ~18 cm/day upper, 8–10 lower; Sentinel-1A
May 2018 15–20 cm/day. **Weak point:** the "1995, 70 m/yr" row has an unknown method.

## Also corrected from the report

The report said there is no GUNW above 60° latitude. ASF search on 2026-12-17 found GUNW over Pine Island (142),
Thwaites (105), Totten (62) and Lambert (66).
