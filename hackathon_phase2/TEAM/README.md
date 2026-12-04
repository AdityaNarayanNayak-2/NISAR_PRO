# Forest type classification with NISAR L- and S-band GCOV: what frequency and polarisation add

InGARSS 2026 YP Hackathon, Phase II, Central Western Ghats. Team: TEAM (rename the folder to the team name).

**Question:** how do NISAR frequency (L, S) and polarisation (DP, FP, CP) affect forest-type classification?

**Method:** one fixed workflow for every run.
- Same grid, labels and chessboard squares.
- Same training pixels and the same 434,447 test pixels.
- Same model and settings, with no tuning.

Only the input channels change.

## 1. Data and covariance terms used (`outputs/product_inventory.txt`)

| Product | Date, track / frame, pass | Pixel | Covariance terms in the file | Terms used |
|---|---|---|---|---|
| L-DP `..._029_113_A_008_4005_DHDH_...` | 2 Sep 2026, 113 / 8, ascending | 10 m (frequencyA) | HHHH, HVHV | HHHH, HVHV, mask |
| S-DP `..._029_113_A_008_3700_DHNA_...` | 2 Sep 2026, 113 / 8, ascending | 10 m | HHHH, HVHV, HHHV (complex) | HHHH, HVHV, mask |
| L-FP `..._031_005_D_082_2005_QPDH_...` | 18 Sep 2026, 5 / 82, descending | 20 m | all 10: HHHH, HVHV, VHVH, VVVV, HHHV, HHVH, HHVV, HVVH, HVVV, VHVV | HHHH, HVHV, VHVH, VVVV, HHVV; full T3 for H/A/alpha; mask |
| S-CP `..._031_005_D_082_2500_CRNA_...` | 18 Sep 2026, 5 / 82, descending | — | — | **not available on our machine in time**, see 6 |

- All products are γ0, radiometric terrain corrected, in EPSG:32643.
- The L-DP file also has an 80 m frequencyB. It was **not** used; we multilooked frequencyA ourselves, the same way for every product.

## 2. Common grid, labels, chessboard (`scripts/forest_exp.py prepare`)

**Grid:** EPSG:32643 (UTM 43N, the CRS of all NISAR products), 80 m pixels, 1861 × 2547. It covers the reference raster.

**SAR channels:**
1. Multilooked to 80 m in the product's own grid: block mean of linear power, 8 × 8 looks for the 10 m products and 4 × 4 for the 20 m FP.
2. Pixels the NISAR `mask` marks invalid (0 or 255) are dropped.
3. Each channel is resampled to the common grid **bilinearly in linear power**, then converted to dB.

**Labels:**
- `Forest_Type_20201.tif` is EPSG:32644 at 24 m. It is moved to the common grid with **nearest neighbour**, and the original codes are kept.
- 14 eligible classes. Masked out:
  - 0, 201 (TOF/Plantation), 202 (Water), 203 (Non-forest), 255;
  - the 7 classes under 10,000 pixels: 11, 12, 35, 67, 101, 110, 112.

**Chessboard:**
- 208 × 208 reference pixels (5 km) from the reference's top-left corner. Square IDs are built on the reference grid, then moved to the common grid with nearest neighbour.
- **Test (dark) = square row + square column is even.** This is the parity that gives every class 43.3–61.6 % of its pixels in test, as the briefing states ("43–62 %"). The other parity gives 38.4–56.7 %.

**Same pixels for every run:** a pixel is used only if it is valid in all three products. That leaves 872,780 eligible pixels, 434,447 of them in test squares.
- The 18 Sep L-FP pass has three no-data stripes (an acquisition gap, marked in its `mask`). They remove 17.4 % of the eligible pixels from **all** runs.

**Training:**
- Up to 3,000 random pixels per class, from light squares only.
- The same pixel IDs (seed 0) are used for every run.
- Dark squares are never used for training, tuning or feature choice.

| Code | Class | Train pool (light) | Train used | Test (dark) |
|---|---|---|---|---|
| 5 | West Coast tropical evergreen | 133,132 | 3,000 | 133,764 |
| 14 | West Coast semi-evergreen | 70,479 | 3,000 | 66,032 |
| 16 | Secondary evergreen Dipterocarp | 18,408 | 3,000 | 15,966 |
| 29 | Lateritic semi-evergreen | 451 | 451 | 586 |
| 33 | Very moist teak | 7,810 | 3,000 | 6,008 |
| 34 | Moist teak | 19,264 | 3,000 | 16,057 |
| 36 | Southern moist mixed deciduous | 115,202 | 3,000 | 119,178 |
| 37 | Secondary moist mixed deciduous | 27,772 | 3,000 | 28,100 |
| 83 | Dry teak | 8,951 | 3,000 | 8,704 |
| 85 | Southern dry mixed deciduous | 7,140 | 3,000 | 10,063 |
| 90 | Dry deciduous scrub | 797 | 797 | 1,050 |
| 93 | Dry grassland | 6,598 | 3,000 | 6,758 |
| 126 | Nilgiri subtropical hill | 20,197 | 3,000 | 19,824 |
| 127 | Sub-tropical hill savannah | 2,132 | 2,132 | 2,357 |

Counts are 80 m pixels (`outputs/metrics/sample_counts.csv`). Classes 29, 90 and 127 have few independent samples (586, 1,050 and 2,357 test pixels in a few squares), so their F1 is not reliable.

## 3. Features and model

**Features** (all dB values are 10·log10 of linear γ0 after multilooking):

| Run | Exp. | Features |
|---|---|---|
| `L_DP_0902` | 1 | L HH, L HV, L HV−HH (dB) |
| `S_DP_0902` | 1, 3 | S HH, S HV, S HV−HH |
| `LS_DP_0902` | 1 | both stacked on the common grid (feature-level fusion, 6 features) |
| `L_DPfromFP_0918` | 2 | HH, HV, HV−HH from the FP product |
| `L_FP_0918` | 2 | HH, HV, VH, VV, HV−HH, VV−HH, \|ρHHVV\| = \|⟨S_HH S_VV*⟩\| / √(⟨\|S_HH\|²⟩⟨\|S_VV\|²⟩), and Cloude–Pottier H, A, α from T3 |
| `L_FP4pow_0918` | 2, extra | HH, HV, VH, VV, HV−HH, VV−HH (no phase terms): separates "more channels" from "phase information" |
| `S_CP_0918` | 3 | RH, RV, RV−RH, and from the Stokes vector g0 = ⟨\|E_H\|²⟩+⟨\|E_V\|²⟩, g1 = ⟨\|E_H\|²⟩−⟨\|E_V\|²⟩, g2 = 2Re⟨E_H E_V*⟩, g3 = −2Im⟨E_H E_V*⟩: degree of polarisation m = √(g1²+g2²+g3²)/g0; m-χ shares odd = m(1+sin2χ)/2, even = m(1−sin2χ)/2, vol = 1−m with sin2χ = ±g3/(m g0); CPR |

**Two feature versions, the same for every run:**
- **pixel:** the values above.
- **ctx7:** for every feature, the mean over a 7 × 7 window (560 m), plus the standard deviation of each dB power channel in that window. The window was fixed before any test result; no other size was tried.

**Model:** random forest, 300 trees, `max_features=sqrt`, `min_samples_leaf=2`, `class_weight=balanced_subsample`, `random_state=0`. The same model and settings for every run; no tuning.

## 4. Results on the test squares (the same 434,447 pixels for every run)

Macro-F1 is the lead metric. The 95 % intervals come from a bootstrap over the 276 test squares that hold eligible pixels (whole 5 km squares resampled, 1,000 times, `bootstrap_macroF1.json`). Per-class producer's and user's accuracy, F1, test counts and the confusion matrices are in `outputs/metrics/<run>_metrics.json` and `<run>_confusion.csv`.

| Run | Exp. | Macro-F1 (95 % CI) | Weighted-F1 | OA | Kappa |
|---|---|---|---|---|---|
| L_DP_0902 ctx7 | 1 | 0.152 (0.131–0.168) | 0.252 | 0.224 | 0.128 |
| S_DP_0902 ctx7 | 1, 3 | 0.157 (0.133–0.174) | 0.223 | 0.199 | 0.117 |
| **LS_DP_0902 ctx7** | 1 | **0.272 (0.229–0.296)** | 0.370 | 0.352 | 0.255 |
| L_DPfromFP_0918 ctx7 | 2 | 0.163 (0.136–0.180) | 0.274 | 0.246 | 0.151 |
| **L_FP_0918 ctx7** | 2 | **0.244 (0.205–0.268)** | 0.344 | 0.328 | 0.229 |
| L_FP4pow_0918 ctx7 | 2, extra | 0.210 (0.176–0.231) | 0.322 | 0.299 | 0.201 |
| L_DP_0902 pixel | 1 | 0.067 (0.060–0.072) | 0.128 | 0.102 | 0.021 |
| S_DP_0902 pixel | 1, 3 | 0.068 (0.061–0.074) | 0.117 | 0.097 | 0.019 |
| LS_DP_0902 pixel | 1 | 0.097 (0.085–0.107) | 0.152 | 0.133 | 0.056 |
| L_DPfromFP_0918 pixel | 2 | 0.072 (0.064–0.079) | 0.142 | 0.113 | 0.030 |
| L_FP_0918 pixel | 2 | 0.091 (0.079–0.101) | 0.165 | 0.139 | 0.057 |
| L_FP4pow_0918 pixel | 2, extra | 0.082 (0.072–0.090) | 0.154 | 0.126 | 0.044 |

Chance level for 14 balanced classes is macro-F1 ≈ 0.071. Plots: `outputs/metrics/summary_macroF1_OA.png` and `summary_perclass_F1.png`.

**Paired differences in macro-F1** (same test pixels; 95 % block-bootstrap interval):

| Comparison | ctx7 | pixel |
|---|---|---|
| Exp 1: L+S − L | +0.120 (+0.094 to +0.133) | +0.030 (+0.023 to +0.036) |
| Exp 1: L+S − S | +0.116 (+0.095 to +0.126) | +0.029 (+0.022 to +0.034) |
| Exp 1: S − L | +0.004 (−0.010 to +0.018) | +0.002 (−0.001 to +0.005) |
| Exp 2: FP − DP (same acquisition) | +0.082 (+0.065 to +0.091) | +0.019 (+0.014 to +0.022) |
| Exp 2 extra: 4 powers − DP (adds VH, VV) | +0.047 (+0.037 to +0.053) | +0.010 (+0.007 to +0.012) |
| Exp 2 extra: FP − 4 powers (adds \|ρHHVV\|, H/A/α) | +0.035 (+0.026 to +0.041) | +0.009 (+0.007 to +0.011) |

## 5. What the results say

**Experiment 1 (frequency synergy, controlled: same date, same geometry):**
- L alone and S alone are **not different** (S − L = +0.004, interval crosses 0).
- Together they are clearly better (+0.12 macro-F1 over either).
- The two bands carry **complementary** information: S (≈ 12 cm) mostly sees the top of the canopy, L (≈ 24 cm) the branches and trunks.
- In the fused model the most used features are S HH, S HV, L HV texture and the L HV/HH ratio.
- Per class, fusion helps most on evergreen (5: F1 0.57 vs 0.43 for L and 0.31 for S), dry teak (83) and dry mixed deciduous (85).

**Experiment 2 (polarimetric contribution, controlled: same acquisition):**
- Full polarimetry beats HH+HV from the same file by +0.082.
- About half of that comes from the extra channels VV and VH (+0.047). The rest comes from the phase-based descriptors |ρHHVV| and H/A/α (+0.035). Both parts are above zero.

**Experiment 3:** pending the S-CP file (see 6). S-DP alone gives macro-F1 0.157 (0.133–0.174).

**All runs:**
- Spatial context matters more than any single channel. Every run gains about 2–3× from the 7 × 7 mean and texture, and the ranking of the runs stays the same with or without it.
- Even the best run is weak in absolute terms (macro-F1 0.272, OA 0.352).

## 6. Limits (stated honestly)

- **One season.** Both dates are in the monsoon (2 and 18 Sep). Deciduous and evergreen canopies are both in leaf and wet. The HV medians of the main classes span only about 0.9 dB on 2 Sep (L and S) and 1.6 dB on 18 Sep (L, including grassland), against water at about −20 dB, so the labels and the radar do line up. A dry-season NISAR pass (Feb–Apr) is the expected key for these classes.
- **Reference.** The reference (`Forest_Type_20201`) is a forest-type map, not field plots.
  - Type boundaries are broad zones; we used nearest neighbour to 80 m, so mixed pixels at the boundaries remain.
  - Classes 29, 90 and 127 have few test squares.
- **Exp 1 vs Exp 2 are different acquisitions:** 2 Sep ascending vs 18 Sep descending, with different incidence and layover/shadow on the Ghats slopes. Compare within an experiment, not across them.
- **Exp 3 (when run):** 16 days apart, ascending vs descending look, 10 m vs 20 m source pixels. Both go onto the same 80 m grid.
- **The S-CP product (`..._2500_CRNA_...`) was not on our machine** in time. The browser download we were given turned out to be the S-DP file again. The code path for it is ready and tested on a CP file simulated from the L-FP data (`scripts/nisar_pol.py cp --from-fp`).
- **No DEM or any outside data** was used: only the four fixed acquisitions (three, see above).

## 7. Reproduce

```
pip install -r requirements.txt
export NISAR_DATA=/path/to/folder/with/the/h5/files      # must contain organiser_ref/Forest_Type_20201.tif
python scripts/forest_exp.py prepare                      # grid, labels, chessboard, features (outputs/features)
python scripts/forest_exp.py run                          # pixel version of every run
python scripts/forest_exp.py run --ctx 7                  # 7 x 7 context version
python scripts/forest_exp.py summary                      # summary_all_runs.csv + plots
python scripts/forest_exp.py bootstrap                    # 95 % intervals and paired differences
```

- `scripts/nisar_pol.py` reads and multilooks the NISAR HDF5 layers with h5py (no GDAL needed for HDF5) and caches GeoTIFFs.
- For S-CP, one command does everything: `bash scripts/run_exp3_scp.sh`. It runs `nisar_pol.py cp` (Stokes and m-χ), then `prepare` and the `S_CP_0918` run (pixel and ctx7), then the summary and bootstrap. The common pixel set is frozen in `outputs/features/common_valid.tif`, so S-CP is scored on the same 434,447 test pixels as every other run. By hand, the first step is `python scripts/nisar_pol.py cp S_CP.h5 --water-ref <18 Sep water.tif>`. It checks the receive phase on calm water and the odd-bounce sense on open water. Then run `prepare` and `run --only S_CP_0918`.
- Run times on a 4-core PC with 16 GB: `prepare` takes under 1 min with cached layers; each run takes about 2 min (300 trees plus a full-map prediction).

## 8. Files

- **Maps:** `outputs/maps/<run>_forest_type.png` (map and reference with legend) and `<run>_forest_type.tif` (EPSG:32643, 80 m, original class codes, 255 = no data).
- **Metrics:** `outputs/metrics/`:
  - `<run>_metrics.json`: confusion matrix, OA, producer's and user's accuracy, F1 per class, macro- and weighted-F1, kappa, balanced accuracy, test counts, feature importance;
  - `<run>_confusion.csv`;
  - `summary_all_runs.csv`;
  - `bootstrap_macroF1.json`;
  - `sample_counts.csv`.
- **Features:** `outputs/features/` holds the common-grid labels, the chessboard and every feature (not needed to read the results).
