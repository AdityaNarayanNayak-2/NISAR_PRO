# Research

Experiments and proposals that are **not** part of the NISAR Pro flood engine or the dashboard. Nothing here changes
the engine output.

| Folder | What it is | Status |
|---|---|---|
| `forest_type_ingarss2026/` | After InGARSS 2026 Phase II: covariance-matrix classifiers in Rust (Wishart, Bures-Wasserstein, Gemini-style geometric median + MRF) against our hackathon random forest, on the same pixels | Done 6 Dec 2026. L+S macro-F1: RF 0.272, tangent-space QDA 0.201, Wishart 0.164, Gemini-style 0.133. The RF is better in 54 of 55 paired comparisons (1 tie, S-band, with tangent QDA). Overnight test (`beat_rf/`): an MLP on multi-scale radar features beats the RF in a leak-proof block test, +0.057 (+0.017 to +0.079) and +0.049 (+0.018 to +0.065) in two layouts |
| `flood_ml_bihar/` | Water on 12 Sep (Bihar): random forest / small neural net on NISAR L+S radar, taught by NASA DSWx-S1, judged by Sentinel-2 in leak-proof 20 km blocks, against the v1 engine | Done 7 Dec 2026. Neural net L+S vs engine L: +0.059 (+0.033 to +0.148) and +0.046 (+0.011 to +0.116), wins; vs engine S: +0.032 win, +0.010 tie. Not a clean win over S-band rules |
| `flood_paper/` | Illustrated page of the whole Bihar flood work (GIFs from real runs, charts from the result files), copied to the dashboard at `/research/flood/` | 7 Dec 2026 |
| `proposals/tc_rcm_terrain_conditioned_proposal.md` | AI research report: terrain-conditioned Riemannian class models plus a separability atlas (possible paper) | Step 1 (tangent-space QDA) passed on 6 Dec; terrain step not started |
| `proposals/tc_rcm_review.md` | Our check of that proposal against our own files and results, and the cheapest next experiments | Read this before the proposal |

Data is not in git: NISAR granules, exported inputs and maps stay on disk (see each folder's README for how to
rebuild them).
