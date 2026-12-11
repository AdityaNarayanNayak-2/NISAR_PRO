#!/usr/bin/env python3
"""Spatial post-processing of saved class posteriors (beat_rf.py writes them), chosen on validation folds only.

Ideas taken from the Chinese PolSAR literature (see README): superpixel voting (Xu et al. 2019, Dong et al. 2018,
Fang et al. 2018) and probabilistic label relaxation (PLR, Xu et al. 2019), plus plain box / Gaussian averaging.
Strict mode (--strict): smoothing sources are only the pixels of the squares being scored, so no prediction made
inside a training square (where the model is helped by nearby training pixels) reaches a scored pixel. A win must hold
in strict mode.

Every operator leaves out the posteriors of the pixels the model was fitted on, at every step, so no training label
reaches a neighbour.

Superpixels are made from the radar only (Felzenszwalb segmentation of the six 7x7-mean dB bands, standardised).

Commands:
  cv   --probs a[+b+...]   score every post-processor on the 2 validation folds (a+b = average of the posteriors)
  test --probs a[+b+...] --post NAME   apply one post-processor to the test posteriors, write map
"""
import argparse
import json
import sys
import time
from pathlib import Path

import numpy as np
from scipy.ndimage import uniform_filter, gaussian_filter

sys.path.insert(0, str(Path(__file__).resolve().parent))
import beat_rf as B  # noqa: E402

H, W, N, K, VI = B.H, B.W, B.N, B.K, B.VI


def masked_filter(P, src_mask, f):
    """f-filter each class plane using only source pixels in src_mask; normalise by the filtered mask."""
    m = np.zeros(N, np.float64)
    m[VI] = src_mask
    den = f(m.reshape(H, W)).ravel()[VI]
    out = np.empty_like(P)
    for k in range(K):
        g = np.zeros(N, np.float64)
        g[VI] = P[:, k] * src_mask
        num = f(g.reshape(H, W)).ravel()[VI]
        with np.errstate(all="ignore"):
            out[:, k] = np.where(den > 1e-9, num / den, P[:, k])
    return out


def box(w):
    return lambda P, s: masked_filter(P, s, lambda a: uniform_filter(a, w, mode="constant"))


def gauss(sig):
    return lambda P, s: masked_filter(P, s, lambda a: gaussian_filter(a, sig, mode="constant", truncate=3.0))


def plr(rho, iters, w=3):
    """Probabilistic label relaxation with one compatibility value: same class rho, other classes (1-rho)/(K-1)."""
    def run(P, s):
        P = P.astype(np.float64).copy()
        for _ in range(iters):
            Q = masked_filter(P, s, lambda a: uniform_filter(a, w, mode="constant"))
            sup = rho * Q + (1 - rho) / (K - 1) * (1 - Q)
            P = P * sup
            P /= P.sum(1, keepdims=True)
        return P.astype(np.float32)
    return run


SEG = {}


def segments(size):
    """Superpixels from the radar only: Felzenszwalb graph segmentation of the six 7x7-mean dB bands
    (standardised), minimum segment size size^2/2 pixels. (SLIC took over an hour per setting here; this takes ~20 s.)"""
    f = B.CACHE / f"fz_{size}.npy"
    if f.exists():
        return np.load(f)
    from skimage.segmentation import felzenszwalb
    X, ix = B.bank()
    img = np.zeros((N, 6), np.float32)
    for j, b in enumerate(B.BANDS):
        v = np.asarray(X[:, ix[f"{b}_m7h"]])
        img[VI, j] = (v - v.mean()) / v.std()
    ms = size * size // 2
    lab = felzenszwalb(img.reshape(H, W, 6), scale=2 * ms, sigma=0, min_size=ms, channel_axis=-1)
    seg = lab.ravel()[VI].astype(np.int32)
    np.save(f, seg)
    print(f"  superpixels size {size}: {len(np.unique(seg))} segments", flush=True)
    return seg


def spvote(size, then=None):
    def run(P, s):
        seg = segments(size)
        ns = seg.max() + 1
        den = np.bincount(seg, weights=s, minlength=ns)
        out = np.empty_like(P)
        for k in range(K):
            num = np.bincount(seg, weights=P[:, k] * s, minlength=ns)
            with np.errstate(all="ignore"):
                out[:, k] = np.where(den[seg] > 0, num[seg] / den[seg], P[:, k])
        return then(out, s) if then else out
    return run


POST = {"none": lambda P, s: P}
for w in (15, 25, 35, 45, 61, 81):
    POST[f"box{w}"] = box(w)
for sg in (5, 8, 12, 16, 24, 32):
    POST[f"gauss{sg}"] = gauss(sg)
for rho in (0.6, 0.8):
    for it in (10, 30):
        POST[f"plr{rho}_{it}"] = plr(rho, it)
for sz in (8, 15, 25):
    POST[f"sp{sz}"] = spvote(sz)
    POST[f"sp{sz}_gauss8"] = spvote(sz, gauss(8))
    POST[f"sp{sz}_gauss16"] = spvote(sz, gauss(16))
POST["gauss12_plr0.8_10"] = lambda P, s: plr(0.8, 10)(gauss(12)(P, s), s)


def load_probs(spec, kind):
    parts = spec.split("+")
    acc = None
    for p in parts:
        f = B.CACHE / (f"cvprob_{p}_f{kind}.npy" if kind in (0, 1) else f"testprob_{p}.npy")
        a = np.load(f).astype(np.float32)
        acc = a if acc is None else acc + a
    return acc / len(parts)


def cmd_cv(a):
    f = B.OUT / ("post_cv_strict.json" if a.strict else "post_cv.json")
    res = json.load(open(f)) if f.exists() else {}
    for spec in a.probs.split(","):
        res.setdefault(spec, {})
        names = a.post.split(",") if a.post else list(POST)
        P = [load_probs(spec, fold) for fold in (0, 1)]
        for nm in names:
            if nm in res[spec]:
                continue
            t = time.time()
            sc = []
            for fold in (0, 1):
                fit = B.TR[B.FOLD[B.TR] == fold]
                s = np.ones(len(VI))
                s[B.ROW[fit]] = 0
                if a.strict:  # sources only inside the squares being scored (light squares of the other fold)
                    s *= ((B.TEST == 0) & (B.FOLD == 1 - fold))[VI]
                val = np.flatnonzero(B.POOL & (B.TEST == 0) & (B.FOLD == 1 - fold))
                Q = POST[nm](P[fold], s)
                sc.append(B.macro_f1(B.LAB[val], B.classes(Q)[B.ROW[val]]))
            res[spec][nm] = {"folds": [round(v, 4) for v in sc], "mean": round(float(np.mean(sc)), 4)}
            json.dump(res, open(f, "w"), indent=1)
            print(f"{spec:30} {nm:22} {np.mean(sc):.4f}  ({time.time() - t:.0f} s)", flush=True)


def cmd_test(a):
    P = load_probs(a.probs, "test")
    s = np.ones(len(VI))
    s[B.ROW[B.TR]] = 0
    if a.strict:  # sources only inside the test squares: nothing from the training squares reaches a test pixel
        s *= (B.TEST == 1)[VI]
    Q = POST[a.post](P, s)
    mp = np.full(N, 255, np.uint8)
    mp[VI] = B.classes(Q)
    key = f"{a.probs}__{a.post}" + ("__strict" if a.strict else "")
    (B.OUT / "maps").mkdir(parents=True, exist_ok=True)
    mp.tofile(B.OUT / "maps" / f"{key}.u8")
    sc = B.macro_f1(B.LAB[B.TEST_IDX], mp[B.TEST_IDX])
    f = B.OUT / "post_test.json"
    res = json.load(open(f)) if f.exists() else {}
    res[key] = round(sc, 4)
    json.dump(res, open(f, "w"), indent=1)
    print(f"{key} test macro-F1 {sc:.4f}")


def main():
    ap = argparse.ArgumentParser()
    sp = ap.add_subparsers(dest="cmd", required=True)
    p = sp.add_parser("cv"); p.add_argument("--probs", required=True); p.add_argument("--post"); p.add_argument("--strict", action="store_true")
    p = sp.add_parser("test"); p.add_argument("--probs", required=True); p.add_argument("--post", required=True); p.add_argument("--strict", action="store_true")
    a = ap.parse_args()
    {"cv": cmd_cv, "test": cmd_test}[a.cmd](a)


if __name__ == "__main__":
    main()
