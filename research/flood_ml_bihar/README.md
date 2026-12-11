# Can a learned model map water better than the NISAR Pro rules? (Bihar, 12 Sep 2026)

Made on 7 Dec 2026. The design is written at the top of `flood_ml.py`, before any result, and was not changed after.

**In short:** a random forest and a small neural network learn "water or not" from NISAR radar (L-band, S-band, 31 Aug and
12 Sep, with 3–31 px window statistics). They are taught by NASA OPERA DSWx-S1 in training blocks and judged by
Sentinel-2 (optical, 13 Sep, cloud-free pixels) in leak-proof test blocks, against the NISAR Pro v1 engine maps (L and S).
A model is never judged only by its own teacher.

## Results
See `outputs/flood_ml.json` and section 8 of the illustrated paper (`../flood_paper/index.html`).
F1 against Sentinel-2 13 Sep (cloud-free test pixels), models taught by DSWx-S1. Layout A = blocks as made, B = shifted 125 px (10 km).

| Map | A: F1 (95 %) | A: minus engine L | A: minus engine S | B: F1 (95 %) | B: minus engine L | B: minus engine S |
|---|---|---|---|---|---|---|
| Engine, L-band | 0.877 (0.682–0.923) | — | -0.026 (-0.084 to -0.009) | 0.846 (0.691–0.901) | — | -0.037 (-0.083 to -0.017) |
| Engine, S-band | 0.903 (0.765–0.934) | +0.026 (+0.009 to +0.084) | — | 0.882 (0.770–0.924) | +0.037 (+0.017 to +0.083) | — |
| Random forest, L | 0.911 (0.763–0.948) | +0.034 (+0.022 to +0.080) | +0.007 (-0.019 to +0.022) | 0.871 (0.749–0.927) | +0.026 (-0.003 to +0.064) | -0.011 (-0.051 to +0.018) |
| Neural net, L | 0.912 (0.764–0.948) | +0.036 (+0.022 to +0.088) | +0.009 (-0.014 to +0.025) | 0.873 (0.753–0.928) | +0.027 (-0.007 to +0.077) | -0.010 (-0.049 to +0.023) |
| Random forest, L + S | 0.934 (0.820–0.959) | +0.057 (+0.035 to +0.139) | +0.031 (+0.022 to +0.061) | 0.901 (0.805–0.943) | +0.055 (+0.029 to +0.113) | +0.018 (-0.004 to +0.045) |
| **Neural net, L + S** | 0.935 (0.829–0.957) | +0.059 (+0.033 to +0.148) | +0.032 (+0.021 to +0.068) | 0.892 (0.808–0.928) | +0.046 (+0.011 to +0.116) | +0.010 (-0.020 to +0.047) |

Scored by Sentinel-2: 3,306.87 km² (817,146 acres) in layout A, 3,295.83 km² (814,417 acres) in layout B.

**Pre-registered claim** (neural net L + S, taught by DSWx, judged by Sentinel-2): **wins against the L-band engine in both layouts; against the S-band engine it wins in layout A and ties in layout B.** So it is not a clean win over our best rules (S-band). L-only models tie with the S-band engine. Models taught by Sentinel-2 itself and judged by DSWx are in the JSON (`judges.dswx`).

## Run
```
cd /tmp && python3 -E -P ~/Desktop/sar_analyzer/research/flood_ml_bihar/flood_ml.py   # ~30–60 min, ~3 GB RAM
```
Inputs: `~/Desktop/nisar_data/dswx_s1/` (L dB cache, DSWx and engine masks, Sentinel-2 cache, all made by
`scripts/dswx_check/`), the two NISAR S-band GCOV files of 31 Aug and 12 Sep. Cache and maps: `~/Desktop/nisar_data/flood_ml/`.

These are agreement scores with other products, not accuracy on the ground.
