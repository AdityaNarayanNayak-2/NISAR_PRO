"""Score nisar_hydro water maps against the Sen1Floods11 hand labels (agreement, not accuracy).

Usage: python3 -P score.py DATA_DIR WORK_DIR OUT_DIR

Pixels scored: hand label 0 or 1 (label -1 = not labelled is skipped) and our map 0 or 1 (255 = no radar data
is skipped and counted as "not mapped"). Pooled scores add TP/FP/FN over all chips of a set; per-chip means
skip chips without any labelled water (IoU undefined there).

Bimodality: Ashman D of the whole-chip Otsu split, read from nisar_hydro's water_summary.json. The cut D >= 2
is the rule nisar_hydro already uses for its tiles; it was fixed before this scoring, not fitted here.
"""
import csv, glob, json, os, sys
import numpy as np, rasterio

DATA, WORK, OUT = sys.argv[1:4]
os.makedirs(OUT, exist_ok=True)
RUNS = [f"{p}_{t}" for p in ("VV", "VH") for t in ("auto", "otsu", "ki")]


def read(path):
    with rasterio.open(path) as s:
        return s.read(1)


def split(name):
    with open(os.path.join(DATA, f"splits_flood_{name}_data.csv")) as f:
        return [r[0].replace("_S1Hand.tif", "") for r in csv.reader(f) if r]


chips = sorted(os.path.basename(f).replace("_LabelHand.tif", "")
               for f in glob.glob(os.path.join(DATA, "LabelHand", "*_LabelHand.tif")))
sets = {"test": split("test"), "train_valid": split("train") + split("valid"), "all_446": chips, "bolivia_holdout": split("bolivia")}

# per chip counts
rows = []
for c in chips:
    lab = read(os.path.join(DATA, "LabelHand", f"{c}_LabelHand.tif"))
    lv = (lab == 0) | (lab == 1)
    rec = {"chip": c, "event": c.split("_")[0], "label_px": int(lv.sum()), "label_water_px": int((lab == 1).sum())}
    refs = {"dataset_otsu": os.path.join(DATA, "S1OtsuLabelHand", f"{c}_S1OtsuLabelHand.tif"),
            "jrc_permanent": os.path.join(DATA, "JRCWaterHand", f"{c}_JRCWaterHand.tif")}
    maps = {r: os.path.join(WORK, "out", r, c, f"water_{c}.tif") for r in RUNS}
    for name, path in list(maps.items()) + list(refs.items()):
        if not os.path.exists(path):
            continue
        m = read(path)
        mv = (m == 0) | (m == 1)
        v = lv & mv
        p, t = (m == 1) & v, (lab == 1) & v
        rec[name] = {"tp": int((p & t).sum()), "fp": int((p & ~t).sum()), "fn": int((~p & t).sum()),
                     "tn": int((~p & ~t & v).sum()), "unmapped": int((lv & ~mv).sum())}
        if name in maps:
            s = json.load(open(os.path.join(os.path.dirname(path), "water_summary.json")))["dates"][0]
            rec[name]["thr_db"] = s.get("threshold_db")
            rec[name]["source"] = s.get("threshold_source")
            rec[name]["ashman_d"] = (s.get("two_class_split") or {}).get("ashman_d")
    rows.append(rec)


def scores(cs):
    tp, fp, fn, tn, un = (sum(x[k] for x in cs) for k in ("tp", "fp", "fn", "tn", "unmapped"))
    iou = tp / (tp + fp + fn) if tp + fp + fn else None
    pr = tp / (tp + fp) if tp + fp else None
    rc = tp / (tp + fn) if tp + fn else None
    f1 = 2 * tp / (2 * tp + fp + fn) if tp + fp + fn else None
    per = [x["tp"] / (x["tp"] + x["fp"] + x["fn"]) for x in cs if x["tp"] + x["fn"] > 0]
    return {"chips": len(cs), "iou": iou, "f1": f1, "precision": pr, "recall": rc,
            "mean_chip_iou": float(np.mean(per)) if per else None, "chips_with_water": len(per),
            "scored_px": tp + fp + fn + tn, "unmapped_px": un}


byname = {r["chip"]: r for r in rows}
res = {"sets": {}, "by_event_test": {}, "bimodality": {}}
for sname, cl in sets.items():
    cl = [c for c in cl if c in byname]
    res["sets"][sname] = {k: scores([byname[c][k] for c in cl if k in byname[c]])
                          for k in RUNS + ["dataset_otsu", "jrc_permanent"]}
events = sorted({byname[c]["event"] for c in sets["test"] if c in byname})
for e in events:
    cl = [c for c in sets["test"] if c in byname and byname[c]["event"] == e]
    res["by_event_test"][e] = {k: scores([byname[c][k] for c in cl if k in byname[c]]) for k in RUNS}

# bimodality: does Ashman D >= 2 (fixed beforehand) separate chips where a global threshold works?
for k in ("VV_otsu", "VH_otsu", "VV_auto", "VH_auto"):
    pts = [(byname[c][k]["ashman_d"], byname[c][k]) for c in chips if k in byname[c] and byname[c][k]["ashman_d"] is not None]
    hi = [x for d, x in pts if d >= 2]
    lo = [x for d, x in pts if d < 2]
    res["bimodality"][k] = {"d_ge_2": scores(hi), "d_lt_2": scores(lo)}

res["note"] = ("Agreement with Sen1Floods11 hand labels (Bonafilia et al. 2020), single-date Sentinel-1 chips, "
               "all water (permanent + flood). nisar_hydro water, 10 m (--looks 1), no edge cut. Not accuracy.")
json.dump(res, open(os.path.join(OUT, "results.json"), "w"), indent=1)
json.dump(rows, open(os.path.join(OUT, "per_chip.json"), "w"))
print(json.dumps(res["sets"]["test"], indent=1))
print(json.dumps(res["bimodality"], indent=1))
