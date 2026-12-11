# After the hackathon: would a covariance-matrix method have beaten our random forest?

**Simple illustrated version of everything below (pictures, GIFs, charts): open `paper/index.html` in a browser.**
Rebuild its pictures and numbers with `python3 paper/make_figures.py` (it needs the leak-proof maps from
`python3 beat_rf/leakcheck.py --methods rf_ctx7h,mlp_big --save-maps /tmp/leakmaps`).

Made on 6 Dec 2026, after InGARSS 2026 Phase II. The hackathon submission (`~/Desktop/ingarss_finals/submission/TEAM`) is not changed.
Working copy: `~/Desktop/ingarss_finals/after_hackathon` (it also holds the 700 MB of exported inputs and maps, which are not in git).

## The question
At the hackathon we used a random forest (RF) on dB features. Most teams used RF too. Gemini proposed a method that works
on the radar covariance matrix itself (Bures-Wasserstein geometry, geometric-median filter, Potts MRF). This folder tests,
on exactly the same pixels, whether that kind of method would have scored higher.

## What is the same as the hackathon
`scripts/export_inputs.py` uses the hackathon functions (`forest_exp.py`) to put the cached NISAR covariance terms on the
same 80 m grid. So the new classifiers get:
- the same labels, chessboard, 36,380 training pixels and 434,447 test pixels;
- the same RF maps, for paired comparison.

Only the classifier changes.

## What is new (Rust, `covclass/`)
`covclass/src/herm.rs` holds the small complex-matrix maths (2×2 and 3×3, no LAPACK), with tests: `cargo test --release --offline`.

**Matrices per pixel:**
- L-DP: 2×2 HH/HV. The product has no HH–HV term.
- S-DP: 2×2 with the HH–HV term.
- L+S: block-diagonal.
- L-DP-from-FP: 2×2 with the HH–HV term.
- L-FP: 3×3 reciprocal covariance C3.

**Filters:**
- `px`: the 80 m pixel.
- `box7`: the 7×7 mean of the matrix. This matches the RF's 7×7 window.
- `gm5`: the geometric-median style filter Gemini proposed (5×5 window, 5 steps).

**Classifiers** (no tuning, equal class priors):
- `wishart`: the classic Wishart minimum distance (Lee et al. 1994).
- `bw`: nearest Bures-Wasserstein barycentre.
- `bwgauss`: BW distance with each class's spread, as in Gemini's stage 4.
- `+mrf`: Potts smoothing with edge-aware weights, as in Gemini's stage 5. Its strength is chosen on light (training)
  squares only.

The full plan (45 runs, plus 10 tangent-QDA runs added later the same day) is written at the top of
`covclass/src/main.rs`. Each plan was fixed before its results.

**One correction after a first result.** The first `bwgauss` formula weighted the spread term k times too much: it sent
94 % of test pixels to class 33. The fixed formula is (k/2)(d²/s² + ln s²), which is the correct isotropic Gaussian. This
fixed a formula mistake; nothing was tuned.

## How to run
```
python3 scripts/export_inputs.py                       # once, about 1 min -> inputs/ (needs the hackathon TEAM folder and its
                                                       #   layer cache in ~/Desktop/nisar_data/karnataka/pol_out/_layers)
cd covclass && cargo build --release --offline
./target/release/covclass run                          # 45 runs in about 4 min -> outputs/metrics/*.json, outputs/maps/*.u8
./target/release/covclass bootstrap                    # 95 % intervals + paired differences -> outputs/bootstrap.json
```
`inputs/` and `outputs/maps/` are not in git (`.gitignore`). `covclass` reads and writes the folder above the crate,
or the folder in `COVCLASS_DIR`.

## Results (macro-F1, 95 % interval from 1000 resamples of the 276 test squares)

**Check first:** the Rust scorer gives the same RF macro-F1 values as the hackathon files (0.272, 0.152, 0.157, 0.163,
0.244 for the 7×7 runs). Its intervals differ slightly, because it uses a different random-number generator.

**With the 7×7 window** (the hackathon's best setting):

| Channels | RF, 7×7 (hackathon) | Wishart, 7×7 | BW, 7×7 | Wishart, 7×7 + MRF | Gemini full (BW-Gauss, GM5 + MRF) | Gemini minus RF |
|---|---|---|---|---|---|---|
| L_DP_0902 | **0.152 (0.130–0.167)** | 0.086 (0.074–0.096) | 0.083 (0.071–0.093) | 0.083 (0.071–0.093) | 0.076 (0.064–0.085) | -0.076 (-0.088 to -0.060) |
| S_DP_0902 | **0.157 (0.133–0.172)** | 0.123 (0.102–0.137) | 0.120 (0.101–0.133) | 0.125 (0.102–0.141) | 0.090 (0.074–0.102) | -0.067 (-0.077 to -0.051) |
| LS_DP_0902 | **0.272 (0.229–0.294)** | 0.164 (0.136–0.181) | 0.158 (0.132–0.174) | 0.168 (0.137–0.186) | 0.133 (0.111–0.148) | -0.139 (-0.154 to -0.109) |
| L_DPfromFP_0918 | **0.163 (0.136–0.180)** | 0.103 (0.087–0.116) | 0.099 (0.084–0.111) | 0.104 (0.088–0.118) | 0.089 (0.070–0.103) | -0.074 (-0.086 to -0.055) |
| L_FP_0918 | **0.244 (0.205–0.266)** | 0.138 (0.115–0.154) | 0.140 (0.120–0.155) | 0.139 (0.115–0.156) | 0.096 (0.076–0.110) | -0.148 (-0.163 to -0.120) |

**Single 80 m pixels:**

| Channels | RF pixel | Wishart pixel | BW pixel | BW-Gauss pixel |
|---|---|---|---|---|
| L_DP_0902 | **0.067 (0.060–0.071)** | 0.053 (0.047–0.059) | 0.050 (0.044–0.055) | 0.043 (0.036–0.049) |
| S_DP_0902 | **0.068 (0.061–0.073)** | 0.053 (0.046–0.058) | 0.053 (0.047–0.058) | 0.033 (0.026–0.039) |
| LS_DP_0902 | **0.097 (0.084–0.106)** | 0.083 (0.072–0.090) | 0.073 (0.065–0.079) | 0.049 (0.041–0.056) |
| L_DPfromFP_0918 | **0.072 (0.064–0.078)** | 0.064 (0.056–0.071) | 0.060 (0.053–0.066) | 0.050 (0.040–0.059) |
| L_FP_0918 | **0.091 (0.079–0.100)** | 0.077 (0.066–0.087) | 0.075 (0.065–0.083) | 0.052 (0.041–0.062) |

## What it means
- **The random forest wins every comparison: 45 of 45.** Every matrix run, for every channel set, is below the RF with
  the same channels, and the whole 95 % interval of the difference is below zero.
- **Gemini's full pipeline would have scored 0.133 on our best channels (L+S), against the RF's 0.272.** It is also
  below the plain classic Wishart (difference −0.032, interval −0.044 to −0.015). Its parts did not help here:
  - the geometric-median filter (BW-Gauss, GM5 vs 7×7 mean) was lower in 3 of 5 channel sets, equal in L_FP and higher
    in L_DPfromFP (0.089 vs 0.086);
  - the class-spread term (BW-Gauss vs plain BW, 7×7) was lower in 4 of 5; the exception is L_DP (0.089 vs 0.083);
  - the MRF strength chosen on training squares was 0 for 4 of the 5 channel sets, so it made no change there. On L+S
    it chose b = 4 and moved the score from 0.129 to 0.133.
- **The Potts MRF on top of Wishart changes little:** −0.003 to +0.003.
- **Wishart vs plain BW is practically a tie.** The paired differences are at most 0.010 in any channel set. With the
  7×7 window: L+S +0.006 (+0.000 to +0.011), L_FP −0.002 (−0.007 to +0.002).
- **The physics findings still hold with the matrix methods:**
  - L+S beats L or S alone: Wishart 7×7 gives 0.164, against 0.086 for L and 0.123 for S.
  - Full-pol beats dual-pol from the same file: 0.138 against 0.103.

  So the hackathon conclusions don't depend on the random forest.

**Why the RF wins here (likely reasons, not tested one by one):**
- A matrix classifier keeps one centre per class. One forest type looks different on different slopes and aspects, so a
  single centre fits it badly. A random forest can learn many regions of feature space for the same class.
- In the monsoon the 14 types differ by about 1 dB. The RF works on dB values and ratios and can use any combination of
  them.
- The RF 7×7 run also had the 7×7 spread (texture) of the dB powers; the matrix methods use only the mean matrix. But
  the RF also wins on single pixels, where neither has texture.

## Second test (6 Dec, same day): tangent-space QDA, step 1 of `../proposals/tc_rcm_review.md`
**Idea.** Wishart treats all variation inside a class as speckle. Here each forest type gets its own natural spread in
every direction.

**Method:**
1. Take the log of each pixel matrix relative to one common average matrix (AIRM Karcher mean of all training
   matrices).
2. Fit one Gaussian per class, with Ledoit-Wolf shrinkage and equal priors.

It is still one centre per class and uses no terrain.

**Pass test**, written in the code before running: on L+S with the 7×7 window, tangent-space QDA minus Wishart must
have its paired 95 % interval above zero.

**Check:** for L-band dual-pol the tangent coordinates are just ln HH and ln HV. scikit-learn's QDA on those gives
macro-F1 0.0446; the Rust code gives 0.0445. The tiny gap comes from the 1e-6 ridge and the shrinkage.

| Channels | Tangent QDA, 7×7 | minus Wishart, 7×7 | minus RF, 7×7 |
|---|---|---|---|
| L_DP_0902 | 0.084 (0.069–0.095) | −0.001 (−0.011 to +0.008) | −0.068 (−0.078 to −0.054) |
| S_DP_0902 | 0.148 (0.121–0.165) | +0.025 (+0.011 to +0.038) | **−0.009 (−0.026 to +0.009): tie** |
| LS_DP_0902 | **0.201 (0.169–0.221)** | **+0.036 (+0.019 to +0.055): pass** | −0.071 (−0.085 to −0.048) |
| L_DPfromFP_0918 | 0.121 (0.101–0.136) | +0.018 (+0.007 to +0.028) | −0.042 (−0.054 to −0.027) |
| L_FP_0918 | 0.171 (0.140–0.191) | +0.033 (+0.020 to +0.044) | −0.073 (−0.085 to −0.055) |

**On single 80 m pixels**, tangent QDA is slightly below Wishart: between −0.004 and −0.010; the L+S and S_DP intervals
include zero.

**What it means:**
- **Pass.** Giving each class its own spread beats Wishart by +0.036 on L+S. It also beats Wishart for S-DP, L-FP and
  L-DP-from-FP. L-DP alone is a tie; it has only 2 numbers per pixel.
- **It is the first matrix method that ties the RF anywhere:** S-band dual-pol, 0.148 vs 0.157, interval −0.026 to
  +0.009.
- **The RF is still clearly best overall.** Across all 55 matrix-vs-RF comparisons, the RF is better in 54, with 1 tie
  and 0 losses.
- **The gain appears only with the 7×7 window.** Averaging first removes speckle, so what is left is mostly natural
  variation, which is what this model describes. This is consistent with the speckle estimate in the review, but it is
  not proven by this test.
- **Next step:** the terrain-conditioned version (TC-RCM, the class centre moves with slope). It needs a DEM or the
  GCOV `rtcGammaToSigmaFactor` layer.

## Third test (6 Dec, overnight): can anything beat the random forest? `beat_rf/`
27 methods were chosen on validation, with no test squares involved. A small neural network (MLP) on multi-scale radar
features then beat the hackathon random forest in a **leak-proof** test:
- 20 km blocks, training at least 2.6 km from every test block, everything retrained on the same pixels.
- Two block layouts:

| Layout | MLP | Hackathon RF | Difference (95 %) |
|---|---|---|---|
| Blocks as made | 0.256 | 0.199 | +0.057 (+0.017 to +0.079) |
| Blocks shifted by 2 squares | 0.224 | 0.174 | +0.049 (+0.018 to +0.065) |

- An RF with the same features only ties.
- On the hackathon chessboard the gains looked much bigger (0.55 vs 0.27). That was mostly spatial leakage from wide
  windows next to training squares, so it is not the result.
- Details: `beat_rf/README.md`.

## Honest limits of this test
- Gemini's plan was written for the 24 m reference grid and in more detail (roll-invariant MF3CC/MF3CF features, OAS
  covariance of physical features). This test is its geometric core at 80 m on the same pixels as our RF, not every line
  of the plan.
- One season and one reference map, as at the hackathon. A dry-season pass could change the ranking.
