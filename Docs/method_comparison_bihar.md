# Which water map matches NASA best? (Bihar, 12 Sep 2026)

Made by `scripts/dswx_check/compare_all_methods.py`; numbers in `Docs/method_comparison_bihar.json`.

**What the score means.** We put our water map on top of NASA's water map (OPERA DSWx-S1, made by NASA from
Sentinel-1 radar on the same day) and count where they agree. Score = F1 shown as a percent:
- 100% = exactly the same water as NASA. 0% = no water in common.
- It goes down for water we miss **and** for extra water we add.
- Rough guide used in flood-mapping papers (a rule of thumb, not an official standard): 80%+ good, 70–80% fair, below 70% poor.
- NASA's map is not ground truth either, so this is agreement, not accuracy.

Same area for every map: 35,322.55 km² (8,728,394 acres). NASA water there: 2,692.46 km² (665,322 acres).

Methods: **Otsu** = one cut-off for the whole image. **KI** (Kittler–Illingworth) = one cut-off for the whole image, a different rule.
**Otsu + KI** = Otsu first finds small tiles with clear water and land, then KI sets the cut-off from those tiles.

| Band | Method | Cut-off | Water found | Match with NASA |
|---|---|---|---|---|
| NISAR L-band | NISAR Pro v1 (engine) | engine rule | 3,926.28 km² (970,206 acres) | **74%** (fair) |
| NISAR L-band | Hydro, Otsu only | -10.2 dB | 8,369.94 km² (2,068,257 acres) | **48%** (poor) |
| NISAR L-band | Hydro, KI only | -13.8 dB | 3,627.12 km² (896,280 acres) | **79%** (fair) |
| NISAR L-band | Hydro, Otsu + KI (default) | -13.4 dB | 3,833.52 km² (947,284 acres) | **78%** (fair) |
| NISAR S-band | NISAR Pro v1 (engine) | engine rule | 3,335.23 km² (824,152 acres) | **81%** (good) |
| NISAR S-band | Hydro, Otsu only | -11.4 dB | 3,883.96 km² (959,748 acres) | **79%** (fair) |
| NISAR S-band | Hydro, KI only | -11.9 dB | 3,574.92 km² (883,383 acres) | **82%** (good) |
| NISAR S-band | Hydro, Otsu + KI (default) | -13.8 dB | 2,876.35 km² (710,761 acres) | **86%** (good) |
| Sentinel-1 (radar) | NISAR Pro v1 (engine) | engine rule | 3,394.98 km² (838,919 acres) | **81%** (good) |
| Sentinel-1 (radar) | Hydro, Otsu only | -11.4 dB | 3,412.42 km² (843,228 acres) | **85%** (good) |
| Sentinel-1 (radar) | Hydro, KI only | -11.6 dB | 3,355.77 km² (829,229 acres) | **85%** (good) |
| Sentinel-1 (radar) | Hydro, Otsu + KI (default) | -12.7 dB | 3,085.75 km² (762,505 acres) | **87%** (good) |

## In plain words

1. **Otsu alone is broken on L-band: 48%.** It calls 8,369.94 km² (2,068,257 acres) water, about three times NASA's. L-band farmland is dark, so Otsu cuts between dark fields and bright fields instead of water and land.
2. **KI fixes L-band:** 74% (v1 engine) → 79% (Hydro KI).
3. **S-band matches NASA better than L-band** with every method. Best: S-band Otsu + KI, 86%.
4. **Best per band:** L-band KI 79%, S-band Otsu + KI 86%, Sentinel-1 Otsu + KI 87%.
5. **Otsu + KI vs KI:** Otsu + KI wins on S-band and Sentinel-1, KI wins on L-band. Use both together (the Hydro default) for S-band; for L-band KI alone is a little better.

Flood extent (new water 31 Aug → 12 Sep) is not scored here: NASA has no water map for 31 Aug in this test.
