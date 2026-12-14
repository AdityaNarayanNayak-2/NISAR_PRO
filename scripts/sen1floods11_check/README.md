# Sen1Floods11 check: nisar_hydro water vs hand labels

Run 2026-12-12. One command rebuilds everything: `scripts/sen1floods11_check/run.sh [DATA_DIR] [WORK_DIR]`
(downloads ~705 MB from the public Sen1Floods11 bucket, no account; ~2.5 min of processing on 4 cores).

## What was tested
- Data: Sen1Floods11 hand-labelled set (Bonafilia et al. 2020): 446 Sentinel-1 chips, 512 × 512 px at 10 m, 11 flood
  events (India 68 chips). Labels mark all water (permanent + flood). Official test split: 90 chips.
- Tool: `nisar_hydro water` (single date), 10 m (`--looks 1`), no edge cut, VV and VH, thresholds `auto` (default:
  KI on bimodal water-like 64 px tiles; before the fix, else whole-image Otsu), `otsu`, `ki`. One threshold per chip.
- NOT the flood engine: Sen1Floods11 has no "before" image, so change detection cannot run on it.
- Scores are agreement with the hand labels, pooled over all pixels of a set (not accuracy).
- Chips are split into one file per band first (`split_bands.py`), so VV and VH are separate inputs.

## Results, official test split (90 chips), before and after the 2026-12-12 fix

| Map | IoU before | IoU after | F1 after | Precision after | Recall after |
|---|---|---|---|---|---|
| nisar_hydro VH auto (default) | 0.314 | **0.492** | 0.660 | 0.601 | 0.731 |
| nisar_hydro VV auto | 0.232 | **0.409** | 0.581 | 0.562 | 0.601 |
| nisar_hydro VH ki | 0.377 | 0.437 | 0.608 | 0.551 | 0.678 |
| nisar_hydro VH otsu | 0.247 | 0.240 | 0.387 | 0.257 | 0.777 |
| Dataset's own Otsu labels (S1OtsuLabelHand, one threshold per event) | 0.546 | | 0.706 | 0.681 | 0.733 |
| JRC permanent water only | 0.345 | | 0.513 | 0.954 | 0.350 |

Bolivia hold-out (15 chips, an event no method was tuned on): VH auto IoU 0.430 -> 0.669, VV auto 0.383 -> 0.663.
All sets (`test`, `train_valid`, `all_446`, `bolivia_holdout`) and per event: `results/results.json`. Scores before
the fix: `results/results_before_fix.json`. Our map is still below the dataset's per-event Otsu labels on the test split.

## What was wrong, and the fix (nisar_hydro, `src/hydro/algo.rs`)
1. **Per-chip cuts split land from land when there is no water.** The median chip is 1.9% water. When `auto` found no
   water-like tile it fell back to whole-image Otsu (median VV cut -11.25 dB). Those chips held 3% of the labelled
   water and scored IoU 0.02. **Fix:** no water-like tile -> no water mapped, threshold empty, the summary says so
   (`--thr` still forces a cut).
2. **A few extreme dark pixels pulled Otsu, KI and Ashman's D.** India_747992 (45% water): 0.06% of pixels near
   -39 dB became the "dark class", D = 5.7, cut -36.3 dB, nothing found (IoU 0.00). **Fix:** every threshold and D
   ignore the darkest and brightest 0.5% of pixels (`trim_tails`). That chip now: -20.4 dB, IoU 0.56.
3. **KI can pick a cut in a histogram tail.** **Fix, tiled rule only:** if the pooled KI cut is not between the two
   Otsu class means, the Otsu cut is used (`ki_checked`). Decided on the 356 train + valid chips (the test scores of a first version
   that used the check everywhere had already been seen): VH auto 0.370 without this check, 0.418 with it; for plain `--thr ki` the check hurt (0.341 -> 0.200),
   so plain KI does not use it.
4. **Band-separate GeoTIFFs were misread** (PlanarConfiguration 2). `raster.rs` now reads band 1 of those correctly.

Bihar check after the fix (`scripts/dswx_check/score_hydro_water.py`, 12 Sep 2026 vs DSWx-S1): unchanged, L-band
-13.40 dB F1 0.7789, S-band -13.80 dB F1 0.8615 (Sentinel-1 not re-run: its files are no longer on this PC).
The flood engine does not use this code; its output is unchanged.

## Still open
- **Ashman D >= 2 (fixed before scoring) does not predict failure** on these chips: 443 of 445 VH chips pass it. The
  real warning signal is "no water-like tile". For the IGARSS pre-check idea, use the water-like-tile test, not D alone.
- VH is better than VV for open water here in every mode.

Data: Sen1Floods11, Cloud to Street / Bonafilia et al., CVPR Workshops 2020, gs://sen1floods11 (check its licence
before redistributing any chip; this folder stores only our scores and one figure).
