#!/usr/bin/env python3
"""Can a small learned model map water on 12 Sep 2026 (Bihar) better than the NISAR Pro threshold engine?

Written before any result (7 Dec 2026). Nothing below is changed after seeing scores; any later change is added at
the end of the README with its reason.

Data (all on the 80 m grid of the L-band reference run run-8fc6be56, EPSG:32645, 4212 x 4293):
  * radar: NISAR L-band HH/HV on 31 Aug and 12 Sep (cache l_db.npz from scripts/dswx_check/l_backscatter.py);
    NISAR S-band HH/HV on the same dates (8 x 8 mean of linear power from the GCOV files, then dB, moved onto the
    L grid by its whole-pixel offset: 36 rows, 9 columns);
  * teacher / judge 1: NASA OPERA DSWx-S1 water, Sentinel-1D pass of 12 Sep 00:11 UTC (masks_nisar_l_hh.npz 'ref');
  * judge 2 (independent of radar): Sentinel-2 L2A 13 Sep 04:47 UTC, NDWI > 0 on cloud-free pixels
    (context/s2_20260913_nisar_l_hh.npz, the package method);
  * engine maps: NISAR Pro v1 water on 12 Sep (stable + new water) of the L run (run-8fc6be56) and S run
    (run-cbdd2efd), from masks_nisar_*.npz 'pred'.
  * scored pixels: 'ok' of masks_nisar_l_hh.npz (valid in DSWx, inside the Sentinel-1 footprint, inside the common
    NISAR L/S support): the same 35,326 km2 as the DSWx check.

Features per pixel (radar only, no coordinates): for each of the 8 layers (band x pol x date) its dB, and for each of
the 4 band x pol its change (12 Sep minus 31 Aug); the mean of each of these 12 over 3, 7, 15 and 31 px windows;
the 7 x 7 spread of the 8 dB layers. Missing radar (NaN) is left out of window means; a pixel needs all 8 layers.

Split (leak-proof, as in research/forest_type_ingarss2026/beat_rf/leakcheck.py): blocks of 250 x 250 px (20 km) in a
chessboard. Test = dark blocks. Training pixels come from light blocks and are >= 32 px (2.6 km) from any test
block, so no 31 px window reaches a test block. Two layouts: as made, and shifted by 125 px (10 km).
Training sample: up to 40,000 water + 40,000 not-water pixels of the teacher, numpy seed 0, same pixels for every
learned method in a layout.

Methods (fixed list):
  engine_L, engine_S   - the NISAR Pro v1 maps (not trained here)
  rf_L, mlp_L          - learned, L-band features only
  rf_LS, mlp_LS        - learned, L + S features
  RF: 300 trees, sqrt features, leaf >= 2, balanced. MLP: scaler + MLPClassifier(256, 128), alpha 1e-3, early
  stopping, seed 0 (the forest-study network).
Teachers: 'dswx' (main) and 's2' (Sentinel-2 13 Sep, cloud-free pixels only).

Scores: F1 of water on test-block pixels, against DSWx (all scored pixels) and against Sentinel-2 (cloud-free scored
pixels). Paired block bootstrap over test blocks (1000 replicates, splitmix64 seed 0). Win = 95 % interval of
(method minus engine) above 0. A model is never judged by its own teacher alone: the main claim is
  mlp_LS taught by DSWx, judged by Sentinel-2, against engine_L and engine_S, in both layouts.
These are agreement scores with other products, not accuracy on the ground.

Run (h5py rule for downloaded files): cd /tmp && python3 -E -P ~/Desktop/sar_analyzer/research/flood_ml_bihar/flood_ml.py
"""
import json
import sys
import time
from pathlib import Path

import numpy as np
from scipy.ndimage import distance_transform_cdt, uniform_filter

HERE = Path(__file__).resolve().parent
OUT = HERE / "outputs"
OUT.mkdir(exist_ok=True)
DS = Path.home() / "Desktop/nisar_data/dswx_s1"
NDATA = Path.home() / "Desktop/nisar_data"
CACHE = NDATA / "flood_ml"
CACHE.mkdir(exist_ok=True)
S_FILES = {"d1": NDATA / "NISAR_S2_UR_GCOV_029_098_A_014_3700_DHNA_A_20260831T233810_20260831T233846_P00500_M_F_I_001.h5",
           "d2": NDATA / "NISAR_S2_UR_GCOV_030_098_A_014_3700_DHNA_A_20260912T233809_20260912T233846_P00500_N_F_I_001.h5"}
BLOCK, BUFFER, PER_CLASS = 250, 32, 40000
SCALES = [3, 7, 15, 31]
ACRE_KM2 = 0.004046856
PX_KM2 = 0.0064
T0 = time.time()


def log(*a):
    print(f"[{time.time() - T0:6.0f} s]", *a, flush=True)


# ------------------------------------------------------------------ inputs
ML = np.load(DS / "masks_nisar_l_hh.npz")
MS = np.load(DS / "masks_nisar_s_hh.npz")
H, W = ML["ok"].shape
OK = ML["ok"]
DSWX = ML["ref"]
ENG_L = ML["pred"]
TL, TS = ML["transform"], MS["transform"]
R_OFF, C_OFF = int(round((TL[5] - TS[5]) / 80)), int(round((TS[2] - TL[2]) / 80))
assert (R_OFF, C_OFF) == (36, 9), (R_OFF, C_OFF)


def s_on_l(a, fill):
    """S-grid array -> L grid (S pixel r, c sits at L pixel r + 36, c + 9)."""
    out = np.full((H, W), fill, a.dtype)
    h, w = min(a.shape[0], H - R_OFF), min(a.shape[1], W - C_OFF)
    out[R_OFF:R_OFF + h, C_OFF:C_OFF + w] = a[:h, :w]
    return out


ENG_S = s_on_l(MS["pred"], False)
S2 = np.load(DS / "context/s2_20260913_nisar_l_hh.npz")
S2_CLEAR = S2["clear"] & OK
S2_WATER = S2["ndwi"] > 0.0


def s_db():
    f = CACHE / "s_db.npz"
    if f.exists():
        z = np.load(f)
        return {k: z[k] for k in z.files}
    import h5py
    out = {}
    for d, path in S_FILES.items():
        with h5py.File(path, "r") as h5:
            for pol in ("HHHH", "HVHV"):
                ds = h5[f"science/SSAR/GCOV/grids/frequencyA/{pol}"]
                Hs, Ws = ds.shape
                k = 8
                acc = np.full((Hs // k, Ws // k), np.nan, np.float32)
                for r0 in range(0, Hs, 1024):
                    a = ds[r0:r0 + 1024].astype(np.float32)
                    a[~(a > 0)] = np.nan
                    h = a.shape[0] // k
                    b = a[:h * k, :(Ws // k) * k].reshape(h, k, Ws // k, k)
                    with np.errstate(all="ignore"):
                        acc[r0 // k:r0 // k + h] = np.nanmean(b, axis=(1, 3))
                with np.errstate(divide="ignore", invalid="ignore"):
                    out[f"{d}_{pol[:2]}"] = 10 * np.log10(acc)
                log("S", d, pol, "read")
    np.savez(f, **out)
    return out


def layers():
    L = np.load(DS / "l_db.npz")
    S = s_db()
    lay = {}
    for d in ("d1", "d2"):
        for p in ("HH", "HV"):
            lay[f"L_{d}_{p}"] = L[f"{d}_{p}"].astype(np.float32)
            lay[f"S_{d}_{p}"] = s_on_l(S[f"{d}_{p}"].astype(np.float32), np.float32(np.nan))
    for b in ("L", "S"):
        for p in ("HH", "HV"):
            lay[f"{b}_chg_{p}"] = lay[f"{b}_d2_{p}"] - lay[f"{b}_d1_{p}"]
    return lay


def wmean(a, w):
    v = np.isfinite(a)
    s = uniform_filter(np.where(v, a, 0).astype(np.float64), w, mode="constant")
    n = uniform_filter(v.astype(np.float64), w, mode="constant")
    with np.errstate(invalid="ignore", divide="ignore"):
        return (s / n).astype(np.float32)


def wstd(a, w):
    m = wmean(a, w)
    m2 = wmean(a * a, w)
    return np.sqrt(np.maximum(m2 - m * m, 0)).astype(np.float32)


def features(idx):
    """Feature matrices (L-only column list, L+S column list) for flat pixel indices idx."""
    lay = layers()
    db8 = [k for k in lay if "_d" in k]
    cols, X = [], []
    for k, a in lay.items():
        cols.append(k)
        X.append(a.ravel()[idx])
        for w in SCALES:
            cols.append(f"{k}_m{w}")
            X.append(wmean(a, w).ravel()[idx])
        if k in db8:
            cols.append(f"{k}_s7")
            X.append(wstd(a, 7).ravel()[idx])
        log("features", k)
    X = np.stack(X, 1)
    good = np.isfinite(X[:, [cols.index(k) for k in db8]]).all(1)
    X = np.nan_to_num(X, nan=0.0)  # window stats near the edge of the data; the pixel itself is required to be valid
    lcols = [i for i, c in enumerate(cols) if c.startswith("L_")]
    return X, good, cols, lcols


# ------------------------------------------------------------------ split
def blocks(shift):
    r = (np.arange(H)[:, None] + shift) // BLOCK
    c = (np.arange(W)[None, :] + shift) // BLOCK
    test = ((r + c) % 2) == 0
    dist = distance_transform_cdt(~test, metric="chessboard")
    bid = (r * 1000 + c)
    return test, (~test) & (dist >= BUFFER), np.broadcast_to(bid, (H, W))


class Rng:  # splitmix64, as in covclass and beat_rf
    def __init__(self, s):
        self.s = s & 0xFFFFFFFFFFFFFFFF

    def next(self):
        self.s = (self.s + 0x9E3779B97F4A7C15) & 0xFFFFFFFFFFFFFFFF
        z = self.s
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & 0xFFFFFFFFFFFFFFFF
        return z ^ (z >> 31)

    def below(self, n):
        return self.next() % n


def models():
    from sklearn.ensemble import RandomForestClassifier
    from sklearn.neural_network import MLPClassifier
    from sklearn.pipeline import make_pipeline
    from sklearn.preprocessing import StandardScaler
    return {
        "rf": lambda: RandomForestClassifier(300, max_features="sqrt", min_samples_leaf=2, class_weight="balanced_subsample",
                                             n_jobs=4, random_state=0),
        "mlp": lambda: make_pipeline(StandardScaler(), MLPClassifier((256, 128), alpha=1e-3, max_iter=300,
                                                                     early_stopping=True, random_state=0)),
    }


def main():
    sel = np.flatnonzero(OK.ravel())
    X, good, cols, lcols = features(sel)
    sel, X = sel[good], X[good]
    log(f"{len(sel):,} scored pixels with all 8 radar layers, {X.shape[1]} features ({len(lcols)} L-only)")
    flat = {"dswx": DSWX.ravel()[sel], "s2": S2_WATER.ravel()[sel], "s2_clear": S2_CLEAR.ravel()[sel],
            "engine_L": ENG_L.ravel()[sel], "engine_S": ENG_S.ravel()[sel]}
    M = models()
    result = {"design": __doc__, "scored_pixels": int(len(sel)), "n_features": {"L": len(lcols), "LS": X.shape[1]},
              "scored_km2": len(sel) * PX_KM2, "scored_acres": len(sel) * PX_KM2 / ACRE_KM2, "layouts": {}}
    maps = {}
    for shift in (0, BLOCK // 2):
        test_g, pool_g, bid_g = blocks(shift)
        te = test_g.ravel()[sel]
        pool = pool_g.ravel()[sel]
        bid = bid_g.ravel()[sel]
        preds = {"engine_L": flat["engine_L"], "engine_S": flat["engine_S"]}
        info = {}
        for teacher in ("dswx", "s2"):
            y = flat[teacher]
            can = pool & (flat["s2_clear"] if teacher == "s2" else True)
            rng = np.random.default_rng(0)
            tr = []
            for v in (True, False):
                ii = np.flatnonzero(can & (y == v))
                tr.append(rng.choice(ii, min(len(ii), PER_CLASS), replace=False))
            tr = np.concatenate(tr)
            info[teacher] = {"train_water": int(y[tr].sum()), "train_dry": int((~y[tr]).sum())}
            for fam in ("rf", "mlp"):
                for bands, ci in (("L", lcols), ("LS", slice(None))):
                    name = f"{fam}_{bands}__{teacher}"
                    m = M[fam]()
                    m.fit(X[tr][:, ci], y[tr])
                    p = np.zeros(len(sel), bool)
                    for a in range(0, len(sel), 500_000):
                        p[a:a + 500_000] = m.predict(X[a:a + 500_000][:, ci]).astype(bool)
                    preds[name] = p
                    log(f"shift {shift}: {name} done")
        # scores
        ub, bi = np.unique(bid[te], return_inverse=True)
        nb = len(ub)
        rr = Rng(0)
        Wt = np.zeros((1000, nb))
        for r in range(1000):
            for _ in range(nb):
                Wt[r, rr.below(nb)] += 1
        judges = {"dswx": (np.ones(te.sum(), bool), flat["dswx"][te]),
                  "s2": (flat["s2_clear"][te], flat["s2"][te])}
        lay = {"test_blocks": int(nb), "test_pixels": int(te.sum()), "train": info, "judges": {}}
        for jn, (jm, jy) in judges.items():
            J = {"pixels": int(jm.sum()), "km2": float(jm.sum() * PX_KM2), "acres": float(jm.sum() * PX_KM2 / ACRE_KM2),
                 "water_share": float(jy[jm].mean()), "runs": {}}
            cnt = {}
            for k, p in preds.items():
                pt = p[te]
                C = np.zeros((nb, 3))
                np.add.at(C, (bi[jm], 0), pt[jm] & jy[jm])
                np.add.at(C, (bi[jm], 1), pt[jm] & ~jy[jm])
                np.add.at(C, (bi[jm], 2), ~pt[jm] & jy[jm])
                cnt[k] = C
            f1 = lambda C: 2 * C[..., 0] / np.maximum(2 * C[..., 0] + C[..., 1] + C[..., 2], 1e-12)  # noqa: E731
            for k, C in cnt.items():
                tot = C.sum(0)
                b = f1(Wt @ C)
                row = {"f1": round(float(f1(tot)), 4), "ci95": [round(float(np.percentile(b, q)), 4) for q in (2.5, 97.5)],
                       "precision": round(float(tot[0] / max(tot[0] + tot[1], 1)), 4),
                       "recall": round(float(tot[0] / max(tot[0] + tot[2], 1)), 4),
                       "water_km2": float((preds[k][te][jm]).sum() * PX_KM2)}
                row["water_acres"] = row["water_km2"] / ACRE_KM2
                for e in ("engine_L", "engine_S"):
                    if k == e:
                        continue
                    d = b - f1(Wt @ cnt[e])
                    row[f"minus_{e}"] = round(float(f1(tot) - f1(cnt[e].sum(0))), 4)
                    row[f"minus_{e}_ci95"] = [round(float(np.percentile(d, q)), 4) for q in (2.5, 97.5)]
                J["runs"][k] = row
            lay["judges"][jn] = J
        result["layouts"][f"shift{shift}"] = lay
        for k in ("engine_L", "engine_S", "mlp_LS__dswx", "rf_LS__dswx"):
            g = np.full(H * W, 255, np.uint8)
            g[sel] = preds[k]
            g[sel[~te]] = np.where(preds[k][~te], 3, 2)  # 2/3 = training side (not scored), 0/1 = test side
            maps[f"shift{shift}_{k}"] = g.reshape(H, W)
        log(f"shift {shift} scored")
    np.savez_compressed(CACHE / "maps.npz", **maps)
    json.dump(result, open(OUT / "flood_ml.json", "w"), indent=1)
    for sh, lay in result["layouts"].items():
        for jn, J in lay["judges"].items():
            print(f"\n{sh} judge {jn} ({J['km2']:,.0f} km2, water {J['water_share']:.1%})")
            for k, r in J["runs"].items():
                ex = "  ".join(f"vs {e[7:]} {r[f'minus_{e}']:+.3f} {r[f'minus_{e}_ci95']}" for e in ("engine_L", "engine_S") if f"minus_{e}" in r)
                print(f"  {k:16} F1 {r['f1']:.3f} {r['ci95']}  P {r['precision']:.3f} R {r['recall']:.3f}  {ex}")


if __name__ == "__main__":
    sys.exit(main())
