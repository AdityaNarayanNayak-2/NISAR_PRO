# Review: "Make terrain the signal" (TC-RCM proposal), checked against our own data

The proposal is `tc_rcm_terrain_conditioned_proposal.md`, an AI research report saved from Downloads on 6 Dec 2026 and
kept unchanged. This note checks what it says about **our** data and results. Its literature claims and citations were
**not** checked here; check each paper before citing it.

## What it gets right about our results
- Its numbers match our files (`../forest_type_ingarss2026/outputs/bootstrap.json`): RF 0.272, Wishart 0.164, BW 0.158,
  Gemini-style pipeline 0.133 (L+S, 7×7 window).
- Its diagnosis is the same as ours: all matrix methods keep **one centre per class**, and that fits badly across slopes.
- It does not promise to beat the RF. Its success test is beating Wishart and a mixture model with the same number of
  parameters, with paired block-bootstrap intervals. That is the honest bar.

## Where it is wrong or untested for our data
| Claim in the proposal | What our data shows |
|---|---|
| "For dual-pol and compact-pol, NISAR GCOV contains only the diagonal terms", so GSLC (about 54 GB per file) is needed | **Wrong for our S-band dual-pol file.** The 2 Sep S-DP GCOV has `HHHV` (complex64) at 10 m (`submission/TEAM/outputs/product_inventory.txt`). The L-band dual-pol (2 Sep) has only HHHH and HVHV. The L full-pol GCOV has all 10 terms. The S compact-pol file (Karnak's laptop) was not checked on this PC. Inspect each file before planning a GSLC download. |
| "The MRF probably made things worse" | **Not what happened.** On top of Wishart the MRF changed macro-F1 by −0.003 to +0.003. In the Gemini pipeline the strength chosen on training squares was 0 in 4 of 5 channel sets. The Gemini drop came from its class-spread score and its filter, not from the MRF. |
| "Wishart 0.164 vs BW 0.158 is plausibly within noise; only a paired interval can say" | **Checked:** paired difference +0.006 (+0.000 to +0.011) for L+S at 7×7; at most 0.010 in any channel set. Practically a tie. |
| Speckle example: about 6 looks per 24 m pixel, so about 1.8 dB noise | At our 80 m grid each pixel averages 8 × 8 = 64 GCOV pixels (L/S DP) or 4 × 4 = 16 (L FP 20 m), each already multilooked. With 64 looks, 4.34/√64 ≈ 0.54 dB, so a 1 dB difference gives d′ ≈ 1.8. **At 80 m, speckle is not the main limit; natural within-class variation is.** That supports the proposal's "model natural dispersion" step. Measure it before claiming. |
| The reference is India's national vegetation-type map (Roy et al. 2015, about 90 % accurate) | **Not confirmed.** The organisers' README (`nisar_data/karnataka/organiser_ref/`) does not name the source of `Forest_Type_20201.tif`. Ask the organisers before using the 90 % figure or the "label circularity" argument. |
| Terrain covariates need the Copernicus DEM | That is outside data. It was not allowed in the hackathon, but it is fine for a paper. Our GCOV files also carry `metadata/radarGrid/incidenceAngle` (ellipsoid cube, not local) and a per-pixel `rtcGammaToSigmaFactor` layer. Whether that factor can stand in for local incidence angle is **untested**. |
| Suggested grid about 20–25 m | Our setup is 80 m. Going finer means more speckle per pixel (see above) and about 10× more pixels; the Rust tool handles that, the decision is scientific. |

## Cheapest next experiments, in order (no new data needed for the first two)
1. **Tangent-space QDA, constant model (φ = [1]).** This is the proposal's baseline that adds natural dispersion but no
   terrain. It uses our existing exported inputs and the same pixels. If it does not beat Wishart (0.164 on L+S), the
   dispersion idea is weak before terrain is even added.
   **Done 6 Dec 2026: passed.** L+S 7×7 scored 0.201, against 0.164 for Wishart (+0.036, interval +0.019 to +0.055). It
   ties the RF on S-DP. The RF is still best on L+S (0.272). Details: `../forest_type_ingarss2026/README.md`.
2. **RF with and without a terrain variable** (`rtcGammaToSigmaFactor` first, then DEM slope/aspect), plus a terrain-only
   classifier as the proposal's leakage alarm. This tells us quickly whether terrain carries class information here.
3. **Terrain-conditioned curves (TC-RCM)**, only if steps 1–2 show a signal. It needs a DEM for local incidence angle and
   azimuth slope.
4. **Separability atlas (Bhattacharyya bounds)**: useful whichever classifier wins, because it says which of the 14 types
   NISAR can separate in the monsoon at all.

## Rules for this line of work (same as the hackathon)
- The same frozen pixels, chessboard and training sample for every method. Paired block-bootstrap intervals, not single
  numbers.
- Plan fixed before results. Any later correction is written down (see the `bwgauss` fix in
  `../forest_type_ingarss2026/README.md`).
- Novelty wording only as "no prior work found in our search", after the proposal's checks 1–11.
