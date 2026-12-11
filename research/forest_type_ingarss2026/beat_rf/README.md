# Can anything beat the hackathon random forest? (6 Dec 2026)

Same data as the hackathon: L-band and S-band dual-pol GCOV of 2 Sep 2026, 80 m grid, the organisers' 14 forest types,
and the same 36,380 training pixels (≤ 3,000 per class). No coordinates, no other dates, no outside data.

**Answer: yes, a small neural network (MLP) on multi-scale radar features.** It beats the hackathon random forest in a
leak-proof test, with the 95 % interval above zero in two different block layouts. The very large gains on the
hackathon chessboard (0.55 vs 0.27) were mostly spatial leakage and are **not** the result.

## The result that counts: leak-proof test (`leakcheck.py`)

The test area is split into blocks of 4 × 4 hackathon squares (about 20 km). Test = dark blocks. Training pixels come
from the light blocks, and must be at least 32 px (2.6 km) from any test block, so no feature window (61 px at most)
reaches a test block. Every method is retrained on the same pixels (≤ 3,000 per class, seed 0). Paired block bootstrap
over the test blocks (1,000 replicates).

| Macro-F1, minus the hackathon RF (95 % interval) | Blocks as made | Blocks shifted by 2 squares |
|---|---|---|
| Hackathon RF (7×7 features), score | 0.199 | 0.174 |
| **MLP 256-128, multi-scale features** (the network chosen on validation) | **0.256: +0.057 (+0.017 to +0.079)** | **0.224: +0.049 (+0.018 to +0.065)** |
| MLP, 5 seeds averaged | 0.272: +0.072 (+0.029 to +0.101) | 0.231: +0.057 (+0.020 to +0.070) |
| MLP, strong weight decay | 0.266: +0.067 (+0.021 to +0.089) | 0.223: +0.048 (+0.015 to +0.065) |
| RF on the same multi-scale features | 0.206: +0.007 (−0.019 to +0.047), tie | 0.195: +0.021 (−0.008 to +0.040), tie |

- **The network makes the difference.** A random forest given the same multi-scale features ties with the hackathon
  RF. The MLP wins in both block layouts, and so do all three MLP variants.
- **Smoothing the class probabilities does not hold up.** With the strict rule it helps the RF in one layout, and
  helps or hurts the MLP depending on the layout. Do not claim it.
- **The scores are lower than at the hackathon** (0.17–0.27 instead of 0.27) because training is now 2.6 km away from
  every test pixel. Only the paired differences compare methods.
- In the shifted layout, class 29 (lateritic semi-evergreen) had no training pixel left after the buffer, which costs
  every method the same.

## How we got there

1. **Validation, to choose** (`beat_rf.py cv`). 2 spatial folds inside the light squares: fit on the training pixels of
   one square row parity, score on all labelled pixels of the other. 27 methods, each with 5 probability-smoothing
   windows. All tables: `../outputs/beat_rf/results_tables.md`.
   - Changing only the classifier on the hackathon features does little: RF 0.209, gradient boosting 0.211, extra
     trees 0.208.
   - Multi-scale features help a lot: pixel plus 3, 7, 15, 31, 61 px window means, and the window spread of the dB
     powers. RF 0.309 → 0.323 with S-band HH–HV coherence and contrast features.
   - MLPs are best on validation: 0.336 to 0.359 raw. The spread features matter: means only gives 0.264.
   - Weak here: U-Net style network trained on CPU (0.207), LDA 0.284, logistic regression 0.285, SVM (Nyström) 0.297,
     QDA 0.159. Label relaxation from Xu et al. 2019 gave 0.231 on top of the RF.
2. **Post-processing, chosen on validation** (`post.py`, `final.py postcv`): box/Gaussian averaging of class
   probabilities, and superpixel voting (Felzenszwalb, radar only). Training pixels are never a source. "Strict" means
   sources only inside the squares being scored.
3. **Selection written before the test** (`../outputs/beat_rf/selection.json`): `mlp_big` + Gaussian σ 12 px, strict
   validation 0.377.
4. **Hackathon chessboard test** (`final.py test`, `boot`). The selected method scored 0.550 (strict 0.528) against
   0.272. The RF itself with smoothing went to 0.427. **These are leaky.** Every 5 km test square touches training
   squares on all four sides, and the MLP jumped from 0.344 (validation, squares touch only at corners) to 0.498 (test).
   A 4.9 km window near an edge sees almost the same landscape as training pixels across it. That is why the
   leak-proof test was made, and it decides.

## Honest limits

- The leak-proof test was designed after the chessboard test looked too good. It is stricter for every method alike,
  and its rules were fixed before it ran. Choosing "MLP without smoothing" as the claim was made after seeing it. The
  network chosen on validation (`mlp_big`) wins in both layouts, as do the other two MLP variants.
- One season (monsoon), one reference map (source not named by the organisers), one area.
- The comparison is with the hackathon RF setup (7×7 window features). An RF with any feature set we tried did not win.

## Run

```
python3 beat_rf.py bank                     # feature bank, ~1 min (uses the hackathon feature GeoTIFFs)
./night.sh                                  # validation of all methods, post-processing, selection, chessboard test (~4 h on 4 cores)
python3 leakcheck.py --methods rf_ctx7h,rf_ms5all,mlp_big,mlp_ens5,mlp_reg            # leak-proof test
python3 leakcheck.py --shift 2 --methods rf_ctx7h,rf_ms5all,mlp_big,mlp_ens5,mlp_reg  # shifted blocks
python3 tables.py                           # outputs/beat_rf/results_tables.md
```
Large files (feature bank 1.3 GB, probabilities, maps) stay in `~/Desktop/ingarss_finals/after_hackathon/outputs/beat_rf`.
The JSON results are copied to `../outputs/beat_rf/`.

## Sources of ideas (Chinese PolSAR literature)

- Xu et al. 2019, 遥感学报 23(4): RF + superpixels + label relaxation (random pixel splits, so their gains are optimistic).
- Dong et al. 2018, Sensors: XGBoost + superpixel voting on GF-3 (+0.6 to +1.5 points over RF).
- Wang et al. 2014, 林业科学 50(3): multi-temporal dual-pol + coherence for forest types (+14 points from adding dates).
- Fang et al. 2018, Sensors: GF-3 RF with fast superpixels.
