#!/usr/bin/env python3
"""Choose on validation, then score on test once, then bootstrap against the hackathon RF.

  rank    candidates = top 5 single methods by validation (cv.json) + averages of the top 2 and top 3 + the RF itself
  postcv  every candidate x every post-processor, on the 2 validation folds, normal and strict
  select  the (candidate, post-processor) with the best STRICT validation score -> selection.json (written before test)
  test    fit every candidate on all 36,380 training pixels, write test maps (raw, best normal post, best strict post)
  boot    paired block bootstrap of every map against RF ctx7, on all test pixels and on test-square interiors
          (pixels >= 8 and >= 15 px from any non-test pixel), where no window reaches far into a training square
"""
import json
import subprocess
import sys
import time
from pathlib import Path

import numpy as np
from scipy.ndimage import distance_transform_cdt

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import beat_rf as B  # noqa: E402
import post as PO  # noqa: E402

POSTS = ["none", "box25", "box45", "box61", "box81", "gauss8", "gauss12", "gauss16", "gauss24", "gauss32",
         "sp15", "sp25", "sp15_gauss16", "sp25_gauss16"]


def jl(f, d=None):
    f = B.OUT / f
    return json.load(open(f)) if f.exists() else d


def best_of(entry):
    return max(v["mean"] for v in entry.values())


def cv_all():
    cv = dict(jl("cv_extra.json", {}))
    cv.update(jl("cv.json", {}))
    return cv


def cmd_rank():
    # wait for a side run of extra methods (beat_rf.py cv --out cv_extra.json) to finish
    while subprocess.run(["pgrep", "-f", "out cv_extra.json"], capture_output=True).stdout.strip():
        time.sleep(30)
    cv = cv_all()
    singles = sorted(cv, key=lambda n: -best_of(cv[n]))
    top = singles[:5]
    cands = list(dict.fromkeys(top + ["+".join(singles[:2]), "+".join(singles[:3]), "rf_ctx7h"]))
    json.dump({"ranking": [(n, best_of(cv[n])) for n in singles], "candidates": cands}, open(B.OUT / "candidates.json", "w"), indent=1)
    print("candidates:", cands)


def cmd_postcv():
    cands = jl("candidates.json")["candidates"]
    for strict in (False, True):
        for c in cands:
            a = type("A", (), {"probs": c, "post": ",".join(POSTS), "strict": strict})
            PO.cmd_cv(a)


def cmd_select():
    st = jl("post_cv_strict.json")
    nm = jl("post_cv.json")
    cands = jl("candidates.json")["candidates"]
    rows = sorted(((st[c][p]["mean"], c, p) for c in cands for p in POSTS if p in st.get(c, {})), reverse=True)
    rown = sorted(((nm[c][p]["mean"], c, p) for c in cands for p in POSTS if p in nm.get(c, {})), reverse=True)
    sel = {"rule": "highest STRICT validation macro-F1 (2 spatial folds, light squares only; smoothing sources only inside "
                   "the scored squares). Chosen before any test score of these candidates was computed.",
           "selected": {"probs": rows[0][1], "post": rows[0][2], "strict_validation": rows[0][0],
                        "normal_validation": nm[rows[0][1]][rows[0][2]]["mean"]},
           "rf_ctx7h_validation": {"raw": nm["rf_ctx7h"]["none"]["mean"]},
           "strict_ranking": [{"probs": c, "post": p, "validation": v} for v, c, p in rows[:30]],
           "normal_ranking": [{"probs": c, "post": p, "validation": v} for v, c, p in rown[:30]],
           "made": time.strftime("%Y-%m-%d %H:%M:%S")}
    json.dump(sel, open(B.OUT / "selection.json", "w"), indent=1)
    print("selected:", sel["selected"])


def ensure_testprob(name):
    if (B.CACHE / f"testprob_{name}.npy").exists():
        return
    if name.startswith("fcn"):
        subprocess.run([sys.executable, str(HERE / "fcn.py"), "test", "--name", name] + FCN_ARGS.get(name, []), check=True)
    else:
        P = B.fit_predict(name, B.TR)
        np.save(B.CACHE / f"testprob_{name}.npy", P.astype(np.float16))
        print(f"  test posteriors {name}", flush=True)


FCN_ARGS = {"fcn": ["--seeds", "1", "--steps", "2500"]}  # same as the cv run in night.sh


def cmd_test():
    assert (B.OUT / "selection.json").exists(), "select first"
    cands = jl("candidates.json")["candidates"]
    st, nm = jl("post_cv_strict.json"), jl("post_cv.json")
    for c in cands:
        for part in c.split("+"):
            ensure_testprob(part)
    sel = jl("selection.json")["selected"]
    for c in cands:
        bn = max((p for p in POSTS if p in nm[c]), key=lambda p: nm[c][p]["mean"])
        bs = max((p for p in POSTS if p in st[c]), key=lambda p: st[c][p]["mean"])
        jobs = {("none", False), (bn, False), (bs, True), (bs, False)}
        if c == "rf_ctx7h" or c == sel["probs"]:
            jobs |= {(sel["post"], True), (sel["post"], False)}
        for p, strict in sorted(jobs):
            a = type("A", (), {"probs": c, "post": p, "strict": strict})
            PO.cmd_test(a)


def cmd_boot():
    rng = B.Rng(0)
    test_idx = B.TEST_IDX
    sqs, sqi = np.unique(B.SQ[test_idx], return_inverse=True)
    ns = len(sqs)
    Wt = np.zeros((1000, ns))
    for r in range(1000):
        for _ in range(ns):
            Wt[r, rng.below(ns)] += 1
    dist = distance_transform_cdt((B.TEST == 1).reshape(B.H, B.W), metric="chessboard").ravel()
    subsets = {"all": np.ones(len(test_idx), bool), "interior8": dist[test_idx] > 8, "interior15": dist[test_idx] > 15}
    yi = B.CI[B.LAB[test_idx]].astype(np.int64)
    K = B.K

    def mf1(C):
        C = C.reshape(*C.shape[:-1], K, K + 1)
        tp = np.diagonal(C[..., :K], axis1=-2, axis2=-1)
        den = C.sum(-1) + C[..., :K].sum(-2)
        return np.where(den > 0, 2 * tp / np.maximum(den, 1e-12), 0).mean(-1)

    maps = {"RF.LS_DP_0902_ctx7": np.fromfile(B.INP / "rf_LS_DP_0902_ctx7.u8", np.uint8)}
    for p in sorted((B.OUT / "maps").glob("*.u8")):
        maps[p.stem] = np.fromfile(p, np.uint8)
    out = {"method": f"paired block bootstrap over {ns} test squares, 1000 replicates, splitmix64 seed 0 (same as covclass)",
           "selection": jl("selection.json"), "subsets": {}}
    for sub, m in subsets.items():
        boot = {}
        for nmp, mp in maps.items():
            p = B.CI[mp[test_idx]].astype(np.int64)
            p[p == 255] = K
            C = np.zeros((ns, K, K + 1))
            np.add.at(C, (sqi[m], yi[m], p[m]), 1)
            C = C.reshape(ns, -1)
            boot[nmp] = (float(mf1(C.sum(0))), mf1(Wt @ C))
        ref = boot["RF.LS_DP_0902_ctx7"]
        runs = {}
        for nmp, (pt, b) in sorted(boot.items(), key=lambda kv: -kv[1][0]):
            d = b - ref[1]
            runs[nmp] = {"macro_f1": round(pt, 4), "ci95": [round(float(np.percentile(b, 2.5)), 4), round(float(np.percentile(b, 97.5)), 4)],
                         "minus_RF": round(pt - ref[0], 4),
                         "minus_RF_ci95": [round(float(np.percentile(d, 2.5)), 4), round(float(np.percentile(d, 97.5)), 4)],
                         "share_above_0": round(float((d > 0).mean()), 3)}
        out["subsets"][sub] = {"test_pixels": int(m.sum()), "runs": runs}
    json.dump(out, open(B.OUT / "bootstrap.json", "w"), indent=1)
    for sub, v in out["subsets"].items():
        print(f"== {sub} ({v['test_pixels']} test pixels)")
        for nmp, r in v["runs"].items():
            tag = "WIN" if r["minus_RF_ci95"][0] > 0 else ("tie" if r["minus_RF_ci95"][1] >= 0 else "loss")
            print(f"  {nmp:55} {r['macro_f1']:.4f} {r['ci95']}  vs RF {r['minus_RF']:+.4f} {r['minus_RF_ci95']} {tag}")


if __name__ == "__main__":
    {"rank": cmd_rank, "postcv": cmd_postcv, "select": cmd_select, "test": cmd_test, "boot": cmd_boot}[sys.argv[1]]()
