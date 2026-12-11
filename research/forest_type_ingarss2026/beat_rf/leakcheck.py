#!/usr/bin/env python3
"""Leak-proof check of the selected method against the hackathon random forest.

Why: on the hackathon chessboard every 5 km test square touches training squares on all four sides. With windows up to
61 px (4.9 km) a test pixel near an edge sees almost the same landscape as training pixels just across it, so a model
can partly copy a nearby training label. The selected method scored 0.344 raw on validation (squares that touch only at
corners) but 0.498 raw on test, a much bigger jump than the RF's (0.209 -> 0.272).

Design (fixed before running):
  * Blocks of 4 x 4 hackathon squares (about 20 km). Test = dark blocks; training pool = light-block pixels at least
    BUFFER px (chessboard distance) from any test-block pixel, so no window of up to 61 px reaches a test block.
  * Up to 3,000 training pixels per class, numpy seed 0, the same pixels for every method.
  * Methods: hackathon RF (ctx7h) raw; RF + Gaussian 12 strict; selected MLP (mlp_big) raw; selected MLP + Gaussian 12
    strict (the selected post-processing). Strict = smoothing sources only inside test blocks.
  * Score: macro-F1 on all labelled valid test-block pixels; paired block bootstrap over test blocks (1000 replicates,
    splitmix64 seed 0). Win = interval of (method minus RF raw) above 0.
"""
import json
import sys
import time
from pathlib import Path

import numpy as np
from scipy.ndimage import distance_transform_cdt

sys.path.insert(0, str(Path(__file__).resolve().parent))
import beat_rf as B  # noqa: E402
import post as PO  # noqa: E402

import argparse
ap = argparse.ArgumentParser()
ap.add_argument("--shift", type=int, default=0, help="move the block grid by this many squares (robustness)")
ap.add_argument("--methods", default="rf_ctx7h,mlp_big")
ap.add_argument("--save-maps", default="", help="also write each class map (full grid, u8, 255 = none) and the JSON to this folder")
A = ap.parse_args()
BLOCK = 4
BUFFER = 32
OUTF = B.OUT / (f"leakcheck_shift{A.shift}_" + A.methods.replace(",", "_") + ".json" if (A.shift or A.methods != "rf_ctx7h,mlp_big") else "leakcheck.json")


def main():
    t0 = time.time()
    sq = B.SQ
    has = sq >= 0
    br, bc = (sq // 1000 + A.shift) // BLOCK, (sq % 1000 + A.shift) // BLOCK
    test_blk = has & (((br + bc) % 2) == 0)
    light_blk = has & ~test_blk
    dist = distance_transform_cdt(~test_blk.reshape(B.H, B.W), metric="chessboard").ravel()
    pool = B.POOL & light_blk & (dist >= BUFFER)
    te = np.flatnonzero(B.POOL & test_blk)
    rng = np.random.default_rng(0)
    tr = []
    counts = {}
    for c in B.ELIG:
        ii = np.flatnonzero(pool & (B.LAB == c))
        take = rng.choice(ii, min(len(ii), 3000), replace=False) if len(ii) else ii
        tr.append(take)
        counts[c] = {"train": int(len(take)), "test": int((B.LAB[te] == c).sum())}
    tr = np.sort(np.concatenate(tr))
    print(f"blocks {BLOCK}x{BLOCK} squares, buffer {BUFFER} px: {len(tr)} training px, {len(te)} test px", flush=True)
    print(" per class (train, test):", {c: (v["train"], v["test"]) for c, v in counts.items()}, flush=True)
    s_strict = np.ones(len(B.VI))
    s_strict[B.ROW[tr]] = 0
    s_strict *= test_blk[B.VI]
    maps = {}
    for nm in A.methods.split(","):
        P = B.fit_predict(nm, tr)
        maps[f"{nm}__raw"] = B.classes(P)
        maps[f"{nm}__gauss12_strict"] = B.classes(PO.POST["gauss12"](P, s_strict))
        print(f"  {nm} done ({time.time() - t0:.0f} s)", flush=True)
    # paired block bootstrap over test blocks
    blk = (br * 1000 + bc)[te]
    ub, bi = np.unique(blk, return_inverse=True)
    nb = len(ub)
    rr = B.Rng(0)
    Wt = np.zeros((1000, nb))
    for r in range(1000):
        for _ in range(nb):
            Wt[r, rr.below(nb)] += 1
    K = B.K
    yi = B.CI[B.LAB[te]].astype(np.int64)

    def mf1(C):
        C = C.reshape(*C.shape[:-1], K, K + 1)
        tp = np.diagonal(C[..., :K], axis1=-2, axis2=-1)
        den = C.sum(-1) + C[..., :K].sum(-2)
        return np.where(den > 0, 2 * tp / np.maximum(den, 1e-12), 0).mean(-1)

    boot = {}
    for k, cl in maps.items():
        p = B.CI[cl[B.ROW[te]]].astype(np.int64)
        C = np.zeros((nb, K, K + 1))
        np.add.at(C, (bi, yi, p), 1)
        C = C.reshape(nb, -1)
        boot[k] = (float(mf1(C.sum(0))), mf1(Wt @ C))
    ref = boot["rf_ctx7h__raw"]
    out = {"design": __doc__, "block_squares": BLOCK, "buffer_px": BUFFER, "train_pixels": int(len(tr)), "test_pixels": int(len(te)),
           "test_blocks": int(nb), "per_class": {str(c): v for c, v in counts.items()}, "runs": {}}
    for k, (pt, b) in boot.items():
        d = b - ref[1]
        out["runs"][k] = {"macro_f1": round(pt, 4), "ci95": [round(float(np.percentile(b, 2.5)), 4), round(float(np.percentile(b, 97.5)), 4)],
                          "minus_rf_raw": round(pt - ref[0], 4),
                          "minus_rf_raw_ci95": [round(float(np.percentile(d, 2.5)), 4), round(float(np.percentile(d, 97.5)), 4)]}
        v = out["runs"][k]
        tag = "WIN" if v["minus_rf_raw_ci95"][0] > 0 else ("tie" if v["minus_rf_raw_ci95"][1] >= 0 else "loss")
        print(f"  {k:28} {v['macro_f1']:.4f} {v['ci95']}  vs RF {v['minus_rf_raw']:+.4f} {v['minus_rf_raw_ci95']} {tag}", flush=True)
    if A.save_maps:
        d = Path(A.save_maps)
        d.mkdir(parents=True, exist_ok=True)
        for k, cl in maps.items():
            g = np.full(B.N, 255, np.uint8)
            g[B.VI] = cl
            g.tofile(d / f"leak_shift{A.shift}_{k}.u8")
        np.packbits(test_blk).tofile(d / f"leak_shift{A.shift}_testblocks.bits")
        np.packbits(np.isin(np.arange(B.N), tr)).tofile(d / f"leak_shift{A.shift}_train.bits")
    json.dump(out, open(Path(A.save_maps) / "leakcheck.json" if A.save_maps else OUTF, "w"), indent=1)


if __name__ == "__main__":
    main()
