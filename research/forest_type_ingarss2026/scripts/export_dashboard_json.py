#!/usr/bin/env python3
"""Numbers for the dashboard Forest tab (sar-dashboard-v3/public/reference/forest_karnataka.json).

Read only from result files, nothing typed by hand:
  research/forest_type_ingarss2026/outputs/bootstrap.json            covariance methods vs RF (block bootstrap)
  ~/Desktop/ingarss_finals/submission/TEAM/outputs/metrics/*.json    hackathon RF per-class scores, sample counts
  ~/Desktop/ingarss_finals/after_hackathon/outputs/beat_rf/leakcheck_*.json  leak-proof block test (if run)
"""
import json
from pathlib import Path

HERE = Path(__file__).resolve().parents[1]
TEAM = Path.home() / "Desktop/ingarss_finals/submission/TEAM/outputs/metrics"
BEAT = Path.home() / "Desktop/ingarss_finals/after_hackathon/outputs/beat_rf/bootstrap.json"  # its folder holds leakcheck_*.json
OUT = HERE.parents[1] / "sar-dashboard-v3/public/reference/forest_karnataka.json"
COLORS = {5: "#00441b", 14: "#238b45", 16: "#74c476", 29: "#c7e9c0", 33: "#8c510a", 34: "#bf812d", 36: "#dfc27d",
          37: "#f6e8c3", 83: "#e31a1c", 85: "#fb9a99", 90: "#ff7f00", 93: "#ffff99", 126: "#1f78b4", 127: "#a6cee3"}

b = json.load(open(HERE / "outputs/bootstrap.json"))["runs"]
run = lambda k: {"macro_f1": b[k]["macro_f1"], "ci95": b[k]["ci95"]}
chan = [("L_DP_0902", "L-band HH+HV, 2 Sep"), ("S_DP_0902", "S-band HH+HV, 2 Sep"), ("LS_DP_0902", "L + S, 2 Sep"),
        ("L_DPfromFP_0918", "L-band HH+HV from full-pol, 18 Sep"), ("L_FP_0918", "L-band full-pol, 18 Sep")]
m = json.load(open(TEAM / "LS_DP_0902_ctx7_metrics.json"))
sc = json.load(open(TEAM / "sample_counts.json"))
out = {
    "source": "InGARSS 2026 Phase II hackathon (4 Dec 2026) and after-hackathon tests; research/forest_type_ingarss2026",
    "area": "Western Ghats, Karnataka", "grid_m": 80, "classes_n": len(m["labels"]),
    "train_pixels": m["train_pixels"], "test_pixels": m["test_pixels"],
    "split": "chessboard of about 5 km squares: training pixels only from light squares, scores only on dark squares",
    "score": "macro-F1 agreement with the organisers' forest-type map (not a field survey); 95 % interval from 1,000 resamples of the 276 test squares",
    "channels_rf": [{"key": k, "label": lab, **run(f"RF.{k}_ctx7")} for k, lab in chan],
    "methods_ls": [
        {"key": "rf", "label": "Random forest, 7×7 window (hackathon)", **run("RF.LS_DP_0902_ctx7")},
        {"key": "tsqda", "label": "Tangent-space QDA (covariance matrix)", **run("LS_DP_0902.tsqda_box7")},
        {"key": "wishart", "label": "Wishart classifier (covariance matrix)", **run("LS_DP_0902.wishart_box7")},
        {"key": "bw", "label": "Bures-Wasserstein nearest centre", **run("LS_DP_0902.bw_box7")},
        {"key": "gemini", "label": "Geometric median + MRF pipeline", **run("LS_DP_0902.bwgauss_gm5_mrf")},
    ],
    "classes_rf_ls": [{"code": int(c), "name": v["name"], "colour": COLORS[int(c)], "f1": round(v["f1"], 3),
                       "test_pixels": v["test_pixels"], "train_pixels": sc["per_class"][str(c)]["train_used"]}
                      for c, v in m["per_class"].items()],
    "after_hackathon": None,
}
# After the hackathon: only the leak-proof block test (beat_rf/leakcheck.py). The chessboard test of beat_rf is leaky for
# wide windows (see beat_rf/README.md) and is not shown.
LEAK = sorted(BEAT.parent.glob("leakcheck_shift*_rf_ctx7h_rf_ms5all_mlp_big_mlp_ens5_mlp_reg.json"))
if LEAK:
    lay = []
    for f in LEAK:
        d = json.load(open(f))
        r = d["runs"]
        lay.append({"layout": "blocks shifted by 2 squares" if "shift2" in f.name else "blocks as made",
                    "train_pixels": d["train_pixels"], "test_pixels": d["test_pixels"], "test_blocks": d["test_blocks"],
                    "rows": [{"key": "rf", "label": "Random forest, 7×7 window (hackathon)", **{k: r["rf_ctx7h__raw"][k] for k in ("macro_f1", "ci95")}},
                             {"key": "rfms", "label": "Random forest, multi-scale features", **{k: r["rf_ms5all__raw"][k] for k in ("macro_f1", "ci95")},
                              "minus_rf": r["rf_ms5all__raw"]["minus_rf_raw"], "minus_rf_ci95": r["rf_ms5all__raw"]["minus_rf_raw_ci95"]},
                             {"key": "mlp", "label": "Neural network (MLP), multi-scale features", **{k: r["mlp_big__raw"][k] for k in ("macro_f1", "ci95")},
                              "minus_rf": r["mlp_big__raw"]["minus_rf_raw"], "minus_rf_ci95": r["mlp_big__raw"]["minus_rf_raw_ci95"]}]})
    out["after_hackathon"] = {"test": "20 km blocks; training pixels at least 2.6 km from every test block; all methods retrained on the same pixels",
                              "layouts": lay}
OUT.write_text(json.dumps(out, indent=1))
print("wrote", OUT, "after_hackathon:", out["after_hackathon"] is not None)
