# Methods, algorithms and environment: what we used and why

This file explains every choice in `scripts/forest_exp.py`. Numbers come from `outputs/metrics/`; `README.md` has the result tables.

## 1. The main idea: a controlled experiment

The question is how frequency (L, S) and polarisation (DP, FP, CP) change forest-type classification. To answer it, only one thing may change between two runs: the radar channels. Everything else is fixed:

| Fixed for every run | Value |
|---|---|
| Grid | EPSG:32643, 80 m, 1861 × 2547 pixels |
| Labels | Organisers' `Forest_Type_20201.tif`, 14 classes, nearest neighbour |
| Train / test split | Organisers' 5 km chessboard (light squares train, dark squares test) |
| Training pixels | The same pixel IDs in every run (up to 3,000 per class, seed 0) |
| Test pixels | The same 434,447 pixels in every run |
| Model | The same random forest with the same settings, no tuning |
| Metrics | The same list, computed only on the dark squares |

If a run scores better, the reason can only be its input channels. That is what makes the comparison fair, and it is what the organisers asked for ("a working, reproducible workflow with honest comparisons beats a complex model").

## 2. Environment and why

| Part | What | Why |
|---|---|---|
| Computer | 4-core PC, 15 GB RAM, Red Hat Enterprise Linux 10.3 | It is what we had. Everything runs on a normal laptop with no GPU, so the judges can rerun it. |
| Python 3.12 | Scripts only, no notebook | Two plain scripts are easier to rerun and check than a notebook with a hidden run order. |
| h5py | Reads the NISAR HDF5 directly | GCOV files are HDF5 with complex covariance terms. h5py reads any layer without needing GDAL's HDF5 driver. |
| numpy | All the maths | Covariance terms, dB, ratios, Stokes parameters, masks. |
| rasterio + pyproj | Reprojection and GeoTIFF writing | The reference is in UTM 44N and the NISAR data in UTM 43N. They handle the CRS change and resampling correctly. |
| scipy | `uniform_filter` for the 7 × 7 window statistics | Fast, exact moving mean and standard deviation. |
| scikit-learn | Random forest | Standard, tested implementation. It gives feature importance and the results are reproducible with a fixed seed. |
| matplotlib | Maps with legends and the summary plots | Required outputs: maps with class names and legends. |
| `nisar_pol.py` (our kit) | NISAR reader: multilook, NISAR mask, compact-pol Stokes and m-χ with phase check | Written and tested before the event, and checked against our Rust engine on the Bihar data. It caches 80 m layers, so reruns take seconds. |

**Why no deep learning or GPU:**
- There were 2.5 hours.
- The labels are a coarse type map, not field plots.
- A deep network would add many tuning choices, which would make the run-to-run comparison less fair.
- The briefing says a simple, honest workflow is preferred.

## 3. From the HDF5 file to features

### 3.1 Multilooking to 80 m (block mean of linear power)
- **What:** average 8 × 8 pixels of the 10 m products (L-DP, S-DP) and 4 × 4 of the 20 m product (L-FP) into one 80 m pixel.
- **Why:**
  - **Speckle.** A single SAR pixel is very noisy, and averaging many pixels makes the backscatter stable.
  - **Forest types are stands.** They are areas of hundreds of metres, not single trees.
  - **Same lattice.** 80 m is a whole number of pixels for both products, so the blocks line up exactly.
  - **Speed.** The full area fits in memory and every run takes about 2 minutes.
- **Why average linear power, not dB:** the mean of dB values is biased low. We average power first, then take 10·log10.
- **Residual difference:** an 80 m pixel holds 64 product pixels for the 10 m products and 16 for the 20 m FP. Inside Experiment 1 (both 64) and Experiment 2 (both 16) this is equal. In Experiment 3 it is 64 (S-DP) vs 16 (S-CP), and we say so.

### 3.2 Validity mask
- **What:** drop pixels where the NISAR `mask` layer is 0 (not fully focused) or 255 (outside the swath).
- **Why:** the organisers asked for this ("apply HDF5 validity layers"). It also removes the three no-data stripes of the 18 Sep pass.

### 3.3 One common grid
- **What:** EPSG:32643 (UTM 43N) at 80 m, covering the reference raster.
- **Why UTM 43N and not the reference's UTM 44N:**
  - All four NISAR products are in UTM 43N, and the area lies in zone 43, which is why the reference has negative eastings in zone 44.
  - Keeping the radar in its own CRS means only the labels change CRS. The radar is not warped across zones.

### 3.4 Resampling
- **Radar values:** **bilinear on linear power**. They are continuous, so smooth interpolation is right.
- **Labels and chessboard square IDs:** **nearest neighbour**. They are categories: interpolating class codes (for example between 5 and 36) would create codes that don't exist. The briefing forbids it.

### 3.5 Same pixels for every run
- **What:** a pixel is used only if it is valid in every product. That leaves 872,780 eligible pixels, 434,447 of them in test squares.
- **Why:** comparisons are paired, so a run can't look better just because it was scored on easier pixels. The set is saved (`common_valid.tif`), so the S-CP run added later uses exactly the same pixels.

## 4. Labels, classes and the chessboard
- **Classes:**
  - 14 eligible classes, original codes kept.
  - Masked out: 0, 201 (TOF/Plantation), 202 (Water), 203 (Non-forest), 255, and the 7 classes under 10,000 pixels.
  - No class merging: the briefing forbids merging just to raise scores.
- **Chessboard:**
  - 208 × 208 reference pixels (5 km) from the top-left corner, built on the reference grid, then carried to our grid with nearest neighbour.
  - Test squares are those where square row + square column is even. This is the parity that gives every class 43.3–61.6 % of its pixels in test, as the briefing states (43–62 %); the other parity would give 38.4–56.7 %.
- **Why squares and not random pixels:**
  - Neighbouring pixels are almost the same, so random pixels would put near-copies of the test pixels into training and inflate the scores.
  - 5 km squares keep training and test apart.
- **Training sample:**
  - Up to 3,000 random pixels per class, light squares only, seed 0.
  - **Why a cap:** three classes (5, 36 and 14) hold 74.5 % of the eligible pixels. Without a cap the model would learn mostly those three. The cap also keeps every run fast.
  - **Small classes:** 29, 90 and 127 have fewer than 3,000 training pixels (451, 797 and 2,132), so all of them are used.

## 5. Features and why each one

| Feature | Used in | Why |
|---|---|---|
| HH, HV in dB | all DP runs, FP | Calibrated backscatter (γ0). HV comes mostly from volume scattering in the canopy, so it relates to biomass and structure. dB makes the values roughly Gaussian and turns ratios into differences. |
| HV − HH (dB), the cross-pol ratio | DP and FP runs | It cancels part of the effect of slope and soil moisture, which change HH and HV together, and keeps the share of volume scattering. |
| VV, VH (dB), VV − HH | L-FP | The extra channels of full polarimetry. VV vs HH differs for vertical structures (trunks) and for surfaces. |
| \|ρHHVV\| = \|⟨S_HH S_VV*⟩\| / √(⟨\|S_HH\|²⟩⟨\|S_VV\|²⟩) | L-FP | Correlation between the two co-pol channels: high for simple surfaces, low for random canopy volume. It uses **phase**, which DP does not have. |
| Cloude–Pottier H, A, α (from the 3 × 3 coherency matrix) | L-FP | Standard full-pol descriptors: H = how random the scattering is, α = the main mechanism (surface, volume, double bounce), A = the second mechanism. |
| RH, RV (dB), RV − RH | S-CP | The two received channels of compact-pol (transmit right-circular, receive H and V). |
| Stokes g0–g3, degree of polarisation m, m-χ odd / even / volume shares, CPR | S-CP | Standard compact-pol descriptors (Raney). m is low for random canopy and high for surfaces. χ gives the sense: odd bounce (surface) or even bounce (trunk–ground). CPR = same-sense / opposite-sense power. The organisers allowed these "with formulas"; the formulas are in the README. |

**Phase check for compact-pol:** over calm water, the H–V phase of a circular transmit must be ±90°.
- The kit measures it and removes any offset.
- It also decides which circular sense is odd bounce, using open water (the 18 Sep L-band water map).
- Without this check, odd and even bounce could come out swapped.

**Extra ablation run, `L_FP4pow_0918`:** the four FP powers without the phase descriptors. It splits the FP gain into "more channels" (VV, VH) and "phase information" (\|ρ\|, H/A/α).

## 6. Spatial context (7 × 7 window)
- **What:** for every feature, the mean over a 7 × 7 pixel window (560 m), plus the standard deviation of each dB power channel in that window (texture).
- **Why:**
  - Forest types are stands of hundreds of metres.
  - Texture (how much the backscatter varies) differs between closed evergreen canopy, open deciduous stands and grassland.
  - With pixel values alone, every run was close to chance (macro-F1 0.067–0.097).
- **How we kept it fair:**
  - The window size was chosen once, before any test result. No other size was tried.
  - It is applied identically to every run.
  - It uses only radar values, never labels, so it does not leak test labels.
- We report **both** versions (pixel and ctx7). The ranking of the runs is the same in both, which shows the conclusions do not depend on this choice.

## 7. The classifier: random forest
- **What:** 300 trees, `max_features = sqrt`, `min_samples_leaf = 2`, `class_weight = balanced_subsample`, `random_state = 0`.
- **Why a random forest:**
  - **Non-linear:** it handles class boundaries that are not straight lines.
  - **No normalisation needed:** dB values, shares and angles all work as they are.
  - **Robust:** it copes with outliers and correlated features.
  - **Few settings:** the defaults work well, so no tuning is needed, which keeps every run equal.
  - **Explains itself:** it gives feature importance. For example, in the fused L+S run the top features are S HH mean, S HV mean, L HV texture and the L HV/HH ratio.
  - **Fast:** it runs on a CPU in about 2 minutes per run, including the full map.
- **Why `balanced_subsample`:** inside each tree, rare classes weigh as much as common ones. That favours macro-F1, which is the lead metric.
- **Why no tuning:** tuning on test squares is forbidden. Tuning each run separately on training data would also make the comparison depend on how much effort went into each run. The briefing asks for the same tuning effort for every run, so the simplest fair choice is none.
- **Earlier attempt:** before the brief was released, we tried a Gaussian maximum-likelihood classifier against ESA CCI with a DEM. That work was dropped: the brief allows only the four NISAR products and their own reference.

## 8. Metrics: what each one says and how we used it

All metrics are computed **only on the dark (test) squares**, on the same 434,447 pixels for every run.

| Metric | What it means | How we used it |
|---|---|---|
| Confusion matrix (rows = reference, columns = map) | Every count of "reference class X mapped as Y" | Required. Shows which types get confused, for example evergreen vs semi-evergreen. |
| Overall accuracy (OA) | Share of test pixels that are correct | Reported, but **not** used to rank runs. Three classes hold about 74 % of the pixels, so OA mostly rewards getting those three right. |
| Producer's accuracy = recall | Of the reference pixels of a class, the share the map found | Per class: are we missing a type? |
| User's accuracy = precision | Of the pixels the map calls a class, the share that are right | Per class: can a user trust the map's label? |
| F1 per class | Harmonic mean of precision and recall | One number per class, used to see which types gain from L+S or from FP. |
| **Macro-F1** | Plain mean of the 14 class F1s | **The lead metric, used to rank runs.** Every class counts equally, so weak minority classes are not hidden. The briefing asks to lead with it. Chance level ≈ 0.071 (1/14). |
| Weighted-F1 | Mean of class F1s weighted by test pixels | Reported next to macro-F1; it shows how the common classes do. |
| Kappa | Agreement corrected for chance | Optional, reported. |
| Balanced accuracy | Mean recall over the classes | Optional, reported. |
| Per-class test counts | Test pixels per class | Required. They show which F1 values rest on few samples (29: 586, 90: 1,050, 127: 2,357 test pixels). |

### Confidence intervals: block bootstrap over test squares
- **What:**
  1. Draw the 276 test squares at random, with replacement, 1,000 times (seed 0).
  2. Recompute macro-F1 for each draw.
  3. The middle 95 % of the results gives the interval.
- **Why whole squares and not pixels:** pixels inside a square are not independent. Resampling pixels would give intervals that look far too narrow. The square is the true independent unit.
- **Paired differences:** every run uses the same test pixels, so we resample the same squares for both runs and look at the difference. If the 95 % interval of the difference does not include 0, the difference is real at this level.
- **How we used it, for example:**
  - L+S − L = +0.120 (+0.094 to +0.133): a real gain.
  - S − L = +0.004 (−0.010 to +0.018): **not** different. We say "the same", not "S is better".

## 9. What we did not do, and why

| Not done | Why |
|---|---|
| DEM, optical data or any other outside data | Rule: only the four fixed acquisitions. |
| Merging classes | Rule: do not merge just to raise scores. |
| Using test squares for any choice | Rule, and it would make the scores too good. |
| Tuning the model per run | Keeps the runs equal. |
| Deep learning | Not enough time, labels or fairness for this question. |
| Comparing across experiments as if controlled | Exp 1 (2 Sep, ascending) and Exp 2 (18 Sep, descending) differ in date, look direction and incidence. We compare only inside each experiment. |

## 10. How to reread the results in one minute
1. Open `outputs/metrics/summary_macroF1_OA.png`: macro-F1 and OA for every run.
2. Open `outputs/metrics/bootstrap_macroF1.json`: intervals and paired differences.
3. Open `outputs/metrics/summary_perclass_F1.png`: which forest types each configuration helps.
4. Open `outputs/maps/<run>_forest_type.png`: map next to the reference, with the test squares shaded.
