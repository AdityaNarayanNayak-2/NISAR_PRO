# Pass-timing study: did NISAR / Sentinel-1 look while Indian rivers were high? (2026 monsoon)

Board #65. Question: for a flood map you need a radar pass while the water is there. How long after a river's
2026 peak did the first NISAR or Sentinel-1 look come, and did any look fall on the days the river was high?

```bash
python3 -I scripts/pass_timing_study/study.py     # fetch (cached in ~/Desktop/nisar_data/pass_timing_cache), writes results.json
python3 scripts/pass_timing_study/figure.py       # pass_timing_2026.png / .svg
```

Standard library only for `study.py` (matplotlib for the figure). Public APIs, no account. A full run from an
empty cache takes about an hour (it waits between requests on purpose: Nominatim 1/s, Open-Meteo fair use).

## Method (also at the top of study.py)

- 31 river towns on India's main flood rivers (`points.json`), chosen before any result was seen. Not random,
  not the CWC station list. Position from OpenStreetMap Nominatim.
- River cell: GloFAS v4 (Open-Meteo Flood API) cell with the largest mean flow Jun-Oct 2026 among the 3 x 3
  cells around the town (the gateway's Watch rule); if that is below 100 m³/s, among 7 x 7 cells (two towns,
  Goalpara and Sahibganj, first landed on side streams of 68 and 4 m³/s, which is why this rule exists).
- 2-year level: 50th percentile of yearly maxima of complete years 1984-2025 (same code rule as
  `sar-gateway/src/outlook.rs` `levels_from`). High-flow day = GloFAS flow at or above it.
- Looks, 1 Jun - 31 Oct 2026, scene footprint contains the river cell: NISAR L2 GCOV at NASA ASF (L-band only;
  S-band is distributed by ISRO, not ASF) and Sentinel-1 RTC on Planetary Computer. One look per UTC date per mission.
- Per town: season peak (largest flow in the window), days from the peak to the first look on or after it,
  high-flow spells with a look inside, high-flow days with a look that day, longest gap between looks.

## Limits (say these every time you quote a number)

- GloFAS is a global model. Its peak can be late or low (Assam July 2026: it only reached the 2-year level).
  Gauge peaks would be better; we do not have them.
- "A look" = the scene covers the river cell. It does not mean flood water was visible or mapped.
- 31 hand-picked towns are not a sample of all of India's rivers.
- Archive as of the run date: scenes not yet published at ASF / Planetary Computer count as missing.

Results: `RESULTS.md` (written after the run), `results.json`, `pass_timing_2026.png`.
