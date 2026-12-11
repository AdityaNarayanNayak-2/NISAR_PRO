#!/usr/bin/env python3
"""Can any method beat the hackathon random forest (L+S dual-pol, 2 Sep, 7x7 context, macro-F1 0.272)?

Rules (fixed before any test score was looked at):
  * Inputs: only the L-band and S-band dual-pol GCOV of 2 Sep 2026 (the RF's inputs), on the frozen 80 m grid.
    No coordinates, no other dates, no outside data.
  * Labels: only the hackathon's 36,380 training pixels (inputs/train_idx.u32). Test squares are never used to choose
    anything.
  * Choosing: 2-fold spatial validation inside the light (training) squares. Fold = square row parity. Fit on the
    training pixels of one fold, score macro-F1 on ALL labelled valid pixels of the light squares of the other fold.
    Every setting (smoothing window etc.) is chosen there.
  * Smoothing never sees a training label: the posteriors of the pixels the model was fitted on are left out of every
    window (otherwise a memorised training pixel would leak its label to its neighbours).
  * Test: the method with the best validation score is named in outputs/beat_rf/selection.json BEFORE the test run.
    Every method is still scored on test and reported, so nothing is hidden.
  * Win = paired block-bootstrap 95 % interval (276 test squares, 1000 replicates, splitmix64 seed 0, the same
    scheme as covclass) of (method minus RF ctx7) entirely above 0.

Commands: bank | cv [--only a,b] | select | test [--only a,b] | boot
"""
import argparse
import json
import sys
import time
from pathlib import Path

import numpy as np
from scipy.ndimage import uniform_filter

AH = Path.home() / "Desktop/ingarss_finals/after_hackathon"
INP = AH / "inputs"
FEAT = Path.home() / "Desktop/ingarss_finals/submission/TEAM/outputs/features"
OUT = AH / "outputs/beat_rf"
CACHE = OUT / "cache"
ELIG = [5, 14, 16, 29, 33, 34, 36, 37, 83, 85, 90, 93, 126, 127]
K = len(ELIG)
G = json.load(open(INP / "grid.json"))
H, W = G["height"], G["width"]
N = H * W
SCALES = [3, 7, 15, 31, 61]
BANDS = ["L0902_HH_dB", "L0902_HV_dB", "L0902_HVHH_ratio_dB", "S0902_HH_dB", "S0902_HV_dB", "S0902_HVHH_ratio_dB"]
POW = [b for b in BANDS if "ratio" not in b]


def rd(name, dt):
    return np.fromfile(INP / name, dt)


LAB = rd("labels.u8", np.uint8)
TEST = rd("test.u8", np.uint8)
SQ = rd("square.i32", np.int32)
VALID = rd("valid.u8", np.uint8) == 1
TR = rd("train_idx.u32", np.uint32).astype(np.int64)
CI = np.full(256, 255, np.uint8)
CI[ELIG] = np.arange(K)
POOL = VALID & (CI[LAB] != 255)
FOLD = np.where(SQ >= 0, (SQ // 1000) % 2, -1)
TEST_IDX = np.flatnonzero(POOL & (TEST == 1))
VI = np.flatnonzero(VALID)  # every pixel we predict


def tif(name):
    import rasterio
    with rasterio.open(FEAT / f"{name}.tif") as s:
        return s.read(1).ravel().astype(np.float32)


def nanbox(x, w):
    ok = np.isfinite(x)
    x0 = np.where(ok, x, 0).astype(np.float64).reshape(H, W)
    n = uniform_filter(ok.astype(np.float64).reshape(H, W), w, mode="constant")
    with np.errstate(all="ignore"):
        mu = uniform_filter(x0, w, mode="constant") / n
        sd = np.sqrt(np.maximum(uniform_filter(x0 ** 2, w, mode="constant") / n - mu ** 2, 0))
    return np.where(ok, mu.ravel(), np.nan).astype(np.float32), np.where(ok, sd.ravel(), np.nan).astype(np.float32)


# ---------------------------------------------------------------- feature bank
def cmd_bank(_):
    CACHE.mkdir(parents=True, exist_ok=True)
    cols = {}
    for b in BANDS:  # exact hackathon arrays (pixel and its cached 7x7 mean / std)
        cols[f"{b}"] = tif(b)
        cols[f"{b}_m7h"] = tif(f"{b}_m7")
        if b in POW:
            cols[f"{b}_s7h"] = tif(f"{b}_s7")
    # S-band HH-HV coherence (the RF never used this term)
    hh = rd("S0902_HHHH_power.f32", np.float32); hv = rd("S0902_HVHV_power.f32", np.float32)
    re = rd("S0902_HHHV_re.f32", np.float32); im = rd("S0902_HHHV_im.f32", np.float32)
    for w in [1] + SCALES:
        if w == 1:
            a, b_, c, d = hh, hv, re, im
        else:
            a, b_, c, d = (nanbox(z, w)[0] for z in (hh, hv, re, im))
        with np.errstate(all="ignore"):
            cols[f"S_coh_mag_w{w}"] = (np.hypot(c, d) / np.sqrt(a * b_)).astype(np.float32)
            cols[f"S_coh_re_w{w}"] = (c / np.sqrt(a * b_)).astype(np.float32)
    for b in BANDS:
        for w in SCALES:
            m, s = nanbox(cols[b], w)
            cols[f"{b}_m{w}"] = m
            if b in POW:
                cols[f"{b}_s{w}"] = s
    # local contrast: pixel minus 31x31 mean, 7x7 mean minus 61x61 mean (texture / position in the landscape)
    for b in BANDS:
        cols[f"{b}_dev31"] = cols[b] - cols[f"{b}_m31"]
        cols[f"{b}_m7m61"] = cols[f"{b}_m7"] - cols[f"{b}_m61"]
    names = sorted(cols)
    X = np.lib.format.open_memmap(CACHE / "bank.npy", "w+", np.float32, (len(VI), len(names)))
    for j, nm in enumerate(names):
        X[:, j] = cols[nm][VI]
    X.flush()
    json.dump(names, open(CACHE / "bank_names.json", "w"), indent=0)
    print(f"bank: {len(names)} columns x {len(VI)} valid pixels")


def bank():
    X = np.load(CACHE / "bank.npy", mmap_mode="r")
    names = json.load(open(CACHE / "bank_names.json"))
    return X, {n: j for j, n in enumerate(names)}


# position of each grid pixel in the bank rows
ROW = np.full(N, -1, np.int64)
ROW[VI] = np.arange(len(VI))


# ---------------------------------------------------------------- feature sets
def fs_ctx7h():  # the hackathon RF, same column order as forest_exp.feature_matrix
    out = []
    for b in BANDS:
        out.append(f"{b}_m7h")
        if b in POW:
            out.append(f"{b}_s7h")
    return out


def fs_ms(scales, std=True, pixel=True, coh=False, extra=False):
    out = list(BANDS) if pixel else []
    for w in scales:
        for b in BANDS:
            out.append(f"{b}_m{w}")
            if std and b in POW:
                out.append(f"{b}_s{w}")
        if coh:
            out += [f"S_coh_mag_w{w}", f"S_coh_re_w{w}"]
    if coh:
        out += ["S_coh_mag_w1", "S_coh_re_w1"]
    if extra:
        out += [f"{b}_dev31" for b in BANDS] + [f"{b}_m7m61" for b in BANDS]
    return out


FS = {
    "ctx7h": fs_ctx7h(),
    "px_ctx7": fs_ms([7]),
    "ms3": fs_ms([3, 7, 15]),
    "ms4": fs_ms([3, 7, 15, 31]),
    "ms5": fs_ms([3, 7, 15, 31, 61]),
    "ms5coh": fs_ms([3, 7, 15, 31, 61], coh=True),
    "ms5all": fs_ms([3, 7, 15, 31, 61], coh=True, extra=True),
    "ms5mean": fs_ms([3, 7, 15, 31, 61], std=False),
}


# ---------------------------------------------------------------- models
def rf(**kw):
    from sklearn.ensemble import RandomForestClassifier
    p = dict(n_estimators=300, max_features="sqrt", min_samples_leaf=2, class_weight="balanced_subsample", n_jobs=4, random_state=0)
    p.update(kw)
    return RandomForestClassifier(**p)


def et(**kw):
    from sklearn.ensemble import ExtraTreesClassifier
    p = dict(n_estimators=300, max_features="sqrt", min_samples_leaf=2, class_weight="balanced_subsample", n_jobs=4, random_state=0)
    p.update(kw)
    return ExtraTreesClassifier(**p)


def hgb(**kw):
    from sklearn.ensemble import HistGradientBoostingClassifier
    p = dict(max_iter=300, learning_rate=0.08, max_leaf_nodes=31, l2_regularization=1.0, class_weight="balanced",
             early_stopping=False, random_state=0)
    p.update(kw)
    return HistGradientBoostingClassifier(**p)


def scaled(est):
    from sklearn.pipeline import make_pipeline
    from sklearn.impute import SimpleImputer
    from sklearn.preprocessing import StandardScaler
    return make_pipeline(SimpleImputer(strategy="median"), StandardScaler(), est)


def lda():
    from sklearn.discriminant_analysis import LinearDiscriminantAnalysis
    return scaled(LinearDiscriminantAnalysis(solver="lsqr", shrinkage="auto", priors=np.full(K, 1 / K)))


def qda():
    from sklearn.discriminant_analysis import QuadraticDiscriminantAnalysis
    return scaled(QuadraticDiscriminantAnalysis(solver="eigen", shrinkage=0.3, priors=np.full(K, 1 / K)))  # 22 px of class 29 in one fold < 80 features


def logreg():
    from sklearn.linear_model import LogisticRegression
    return scaled(LogisticRegression(C=1.0, max_iter=2000, class_weight="balanced"))


def knn(k=30):
    from sklearn.neighbors import KNeighborsClassifier
    return scaled(KNeighborsClassifier(n_neighbors=k, weights="distance", n_jobs=4))


def mlp():
    from sklearn.neural_network import MLPClassifier
    return scaled(MLPClassifier(hidden_layer_sizes=(128, 64), alpha=1e-3, max_iter=300, early_stopping=True, random_state=0))


def mlp_v(hidden=(128, 64), alpha=1e-3, seed=0):
    from sklearn.neural_network import MLPClassifier
    return MLPClassifier(hidden_layer_sizes=hidden, alpha=alpha, max_iter=400, early_stopping=True, random_state=seed)


def mlp_ens(n=5, **kw):
    from sklearn.ensemble import VotingClassifier
    return scaled(VotingClassifier([(f"m{i}", mlp_v(seed=i, **kw)) for i in range(n)], voting="soft"))


def svm():
    from sklearn.kernel_approximation import Nystroem
    from sklearn.linear_model import LogisticRegression
    from sklearn.pipeline import make_pipeline
    return scaled(make_pipeline(Nystroem(gamma=0.02, n_components=1500, random_state=0),
                                LogisticRegression(C=1.0, max_iter=3000, class_weight="balanced")))


# name -> (feature set, model factory)
METHODS = {
    "rf_ctx7h": ("ctx7h", rf),            # the hackathon RF itself
    "et_ctx7h": ("ctx7h", et),
    "hgb_ctx7h": ("ctx7h", hgb),
    "rf_px_ctx7": ("px_ctx7", rf),
    "rf_ms3": ("ms3", rf),
    "rf_ms4": ("ms4", rf),
    "rf_ms5": ("ms5", rf),
    "et_ms5": ("ms5", et),
    "hgb_ms5": ("ms5", hgb),
    "rf_ms5coh": ("ms5coh", rf),
    "hgb_ms5coh": ("ms5coh", hgb),
    "rf_ms5all": ("ms5all", rf),
    "hgb_ms5all": ("ms5all", hgb),
    "et_ms5all": ("ms5all", et),
    "rf_ms5mean": ("ms5mean", rf),
    "lda_ms5all": ("ms5all", lda),
    "qda_ms5all": ("ms5all", qda),
    "logreg_ms5all": ("ms5all", logreg),
    "knn_ms5all": ("ms5all", knn),
    "mlp_ms5all": ("ms5all", mlp),
    "svm_ms5all": ("ms5all", svm),
    # round 2 (added after round-1 validation, still before any test score)
    "hgb_ms5all_big": ("ms5all", lambda: hgb(max_iter=600, learning_rate=0.05, max_leaf_nodes=63)),
    "rf_ms5all_600": ("ms5all", lambda: rf(n_estimators=600, min_samples_leaf=1)),
    # round 3 (after the MLP led round 1 on validation; still before any test score)
    "mlp_big": ("ms5all", lambda: scaled(mlp_v((256, 128)))),
    "mlp_deep": ("ms5all", lambda: scaled(mlp_v((256, 256, 128), alpha=1e-2))),
    "mlp_reg": ("ms5all", lambda: scaled(mlp_v((128, 64), alpha=1e-1))),
    "mlp_ens5": ("ms5all", lambda: mlp_ens(5)),
}
SMOOTH = [0, 5, 9, 15, 25]  # posterior box smoothing windows tried for every method (0 = none)


# ---------------------------------------------------------------- scoring
def macro_f1(y, p):
    M = np.zeros((K, K + 1), np.int64)
    np.add.at(M, (CI[y], np.where(CI[p] == 255, K, CI[p])), 1)
    tp = np.diag(M[:, :K]).astype(float)
    den = M.sum(1) + M[:, :K].sum(0)
    return float(np.where(den > 0, 2 * tp / np.maximum(den, 1), 0).mean())


def predict_proba_all(model, X, cols):
    P = np.empty((len(VI), len(model.classes_)), np.float32)
    for i in range(0, len(VI), 100000):  # small chunks: Nystroem maps 100k rows to 1,500 columns (1.2 GB)
        P[i:i + 100000] = model.predict_proba(np.asarray(X[i:i + 100000][:, cols]))
    return P


def smooth(P, fitted_rows, w):
    """Box-average the class posteriors over w x w valid pixels, leaving out the pixels the model was fitted on."""
    if w == 0:
        return P
    m = np.zeros(N, np.float64)
    m[VI] = 1.0
    m[fitted_rows] = 0.0
    m2 = m.reshape(H, W)
    den = uniform_filter(m2, w, mode="constant").ravel()[VI]
    out = np.empty_like(P)
    for k in range(K):
        g = np.zeros(N, np.float64)
        g[VI] = P[:, k]
        num = uniform_filter((g * m).reshape(H, W), w, mode="constant").ravel()[VI]
        with np.errstate(all="ignore"):
            out[:, k] = np.where(den > 0, num / den, P[:, k])
    return out


def classes(P):
    return np.asarray(ELIG, np.uint8)[P.argmax(1)]


def fit_predict(name, train_pix):
    fsn, fac = METHODS[name]
    X, ix = bank()
    cols = [ix[c] for c in FS[fsn]]
    Xtr = np.asarray(X[ROW[train_pix]][:, cols])
    y = LAB[train_pix]
    m = fac()
    m.fit(Xtr, y)
    P = predict_proba_all(m, X, cols)
    if list(m.classes_) == ELIG:
        return P
    # a class with no training pixels (possible in leakcheck.py's buffered blocks) gets probability 0
    full = np.zeros((len(VI), K), np.float32)
    full[:, [ELIG.index(int(c)) for c in m.classes_]] = P
    return full


# ---------------------------------------------------------------- commands
def cmd_cv(a):
    OUT.mkdir(parents=True, exist_ok=True)
    f = OUT / (a.out or "cv.json")
    res = json.load(open(f)) if f.exists() else {}
    names = a.only.split(",") if a.only else list(METHODS)
    for nm in names:
        if nm in res and not a.redo:
            continue
        t = time.time()
        sc = {w: [] for w in SMOOTH}
        for fold in (0, 1):
            fit_pix = TR[FOLD[TR] == fold]
            val = np.flatnonzero(POOL & (TEST == 0) & (FOLD == 1 - fold))
            P = fit_predict(nm, fit_pix)
            np.save(CACHE / f"cvprob_{nm}_f{fold}.npy", P.astype(np.float16))
            for w in SMOOTH:
                Ps = smooth(P, ROW[fit_pix], w)
                sc[w].append(macro_f1(LAB[val], classes(Ps)[ROW[val]]))
        res[nm] = {f"smooth{w}": {"folds": [round(v, 4) for v in sc[w]], "mean": round(float(np.mean(sc[w])), 4)} for w in SMOOTH}
        cur = json.load(open(f)) if f.exists() else {}  # merge: another process may have written meanwhile
        cur[nm] = res[nm]
        res = cur
        json.dump(res, open(f, "w"), indent=1)
        best = max(SMOOTH, key=lambda w: np.mean(sc[w]))
        print(f"{nm:16} val macro-F1 raw {np.mean(sc[0]):.4f}  best smooth{best} {np.mean(sc[best]):.4f}  ({time.time() - t:.0f} s)", flush=True)


def cmd_select(_):
    res = json.load(open(OUT / "cv.json"))
    rows = sorted(((v[s]["mean"], nm, s) for nm, v in res.items() for s in v), reverse=True)
    base = res["rf_ctx7h"]["smooth0"]["mean"]
    sel = {"rule": "highest mean validation macro-F1 over the 2 spatial folds (light squares only); chosen before any test score",
           "baseline_rf_ctx7h_validation": base, "selected": {"method": rows[0][1], "setting": rows[0][2], "validation": rows[0][0]},
           "ranking": [{"method": n, "setting": s, "validation": v} for v, n, s in rows[:40]],
           "made": time.strftime("%Y-%m-%d %H:%M:%S")}
    json.dump(sel, open(OUT / "selection.json", "w"), indent=1)
    print(json.dumps(sel["selected"]), "baseline", base)


def cmd_test(a):
    (OUT / "maps").mkdir(parents=True, exist_ok=True)
    res = json.load(open(OUT / "cv.json"))
    f = OUT / "test.json"
    tres = json.load(open(f)) if f.exists() else {}
    names = a.only.split(",") if a.only else list(res)
    for nm in names:
        t = time.time()
        P = fit_predict(nm, TR)
        np.save(CACHE / f"testprob_{nm}.npy", P.astype(np.float16))
        tres[nm] = {}
        # raw, and the smoothing window chosen on validation for this method
        wsel = max(SMOOTH, key=lambda w: res[nm][f"smooth{w}"]["mean"])
        for w in sorted({0, wsel}):
            mp = np.full(N, 255, np.uint8)
            mp[VI] = classes(smooth(P, ROW[TR], w))
            key = nm if w == 0 else f"{nm}_sm{w}"
            mp.tofile(OUT / "maps" / f"{key}.u8")
            tres[nm][f"smooth{w}"] = round(macro_f1(LAB[TEST_IDX], mp[TEST_IDX]), 4)
        json.dump(tres, open(f, "w"), indent=1)
        print(f"{nm:16} test {tres[nm]}  ({time.time() - t:.0f} s)", flush=True)


class Rng:  # splitmix64, identical to covclass
    def __init__(self, s):
        self.s = s

    def below(self, n):
        self.s = (self.s + 0x9E3779B97F4A7C15) & 0xFFFFFFFFFFFFFFFF
        z = self.s
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & 0xFFFFFFFFFFFFFFFF
        return (z ^ (z >> 31)) % n


def cmd_boot(_):
    sqs, sqi = np.unique(SQ[TEST_IDX], return_inverse=True)
    ns = len(sqs)
    rng = Rng(0)
    Wt = np.zeros((1000, ns))
    for r in range(1000):
        for _ in range(ns):
            Wt[r, rng.below(ns)] += 1
    yi = CI[LAB[TEST_IDX]].astype(np.int64)

    def sqconf(mp):
        p = CI[mp[TEST_IDX]].astype(np.int64)
        p[p == 255] = K
        C = np.zeros((ns, K, K + 1))
        np.add.at(C, (sqi, yi, p), 1)
        return C.reshape(ns, -1)

    def mf1(C):  # C: (..., K*(K+1))
        C = C.reshape(*C.shape[:-1], K, K + 1)
        tp = np.diagonal(C[..., :K], axis1=-2, axis2=-1)
        den = C.sum(-1) + C[..., :K].sum(-2)
        return np.where(den > 0, 2 * tp / np.maximum(den, 1e-12), 0).mean(-1)

    maps = {"RF.LS_DP_0902_ctx7": np.fromfile(INP / "rf_LS_DP_0902_ctx7.u8", np.uint8)}
    for p in sorted((OUT / "maps").glob("*.u8")):
        maps[p.stem] = np.fromfile(p, np.uint8)
    boot = {}
    for nm, mp in maps.items():
        C = sqconf(mp)
        boot[nm] = (float(mf1(C.sum(0))), mf1(Wt @ C))
    ref = boot["RF.LS_DP_0902_ctx7"]
    out = {"method": f"block bootstrap over {ns} test squares, 1000 replicates, splitmix64 seed 0 (same as covclass)", "runs": {}}
    for nm, (p, b) in sorted(boot.items(), key=lambda kv: -kv[1][0]):
        d = b - ref[1]
        out["runs"][nm] = {"macro_f1": round(p, 4), "ci95": [round(float(np.percentile(b, 2.5)), 4), round(float(np.percentile(b, 97.5)), 4)],
                           "minus_RF_ctx7": round(p - ref[0], 4),
                           "minus_RF_ci95": [round(float(np.percentile(d, 2.5)), 4), round(float(np.percentile(d, 97.5)), 4)],
                           "share_above_0": round(float((d > 0).mean()), 3)}
    json.dump(out, open(OUT / "bootstrap.json", "w"), indent=1)
    for nm, v in out["runs"].items():
        tag = "WIN" if v["minus_RF_ci95"][0] > 0 else ("tie" if v["minus_RF_ci95"][1] >= 0 else "")
        print(f"{nm:28} {v['macro_f1']:.4f} {v['ci95']}  minus RF {v['minus_RF_ctx7']:+.4f} {v['minus_RF_ci95']} {tag}")


def main():
    ap = argparse.ArgumentParser()
    sp = ap.add_subparsers(dest="cmd", required=True)
    sp.add_parser("bank")
    for c in ("cv", "test"):
        p = sp.add_parser(c)
        p.add_argument("--only")
        p.add_argument("--redo", action="store_true")
        p.add_argument("--out", help="cv results file in outputs/beat_rf (default cv.json)")
    sp.add_parser("select")
    sp.add_parser("boot")
    a = ap.parse_args()
    {"bank": cmd_bank, "cv": cmd_cv, "select": cmd_select, "test": cmd_test, "boot": cmd_boot}[a.cmd](a)


if __name__ == "__main__":
    main()
