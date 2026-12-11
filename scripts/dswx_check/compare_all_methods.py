"""One table: NISAR Pro engine (v1) vs nisar_hydro (Otsu, KI, Otsu-tiles + KI) on L, S and Sentinel-1,
scored against NASA OPERA DSWx-S1 on the same pixels. Agreement, not accuracy.

Inputs (not in git):
  $DSWX_DIR/masks_<map>.npz          from compare_dswx.py: engine class map (cls), DSWx water (ref),
                                      scored pixels (ok, the common area), grid (transform)
  $RUNS/<C>_<water|change>_<otsu|ki|auto>/   nisar_hydro outputs (compare_methods/run_all.sh)

Everything is put on the L-band 80 m grid (nearest). Scored pixels: the DSWx comparison area of
compare_dswx.py (valid in DSWx-S1, inside the Sentinel-1 footprint and the NISAR L/S support) where
every map has data. Tests:
  water_12sep_vs_dswx   water on 12 Sep vs DSWx-S1 12 Sep 00:11 UTC open water
Writes Docs/method_comparison_bihar.json.
"""
import json
import os

import numpy as np
import rasterio
from affine import Affine
from rasterio.enums import Resampling
from rasterio.warp import reproject

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
HERE = os.environ.get("DSWX_DIR", os.path.expanduser("~/Desktop/nisar_data/dswx_s1"))
RUNS = os.environ.get("RUNS", os.path.expanduser("~/Desktop/nisar_data/compare_methods"))
OUT = os.path.join(ROOT, "Docs/method_comparison_bihar.json")
ACRE_KM2 = 0.004046856
CRS = "EPSG:32645"
SENSORS = {"L": ("nisar_l_hh", "NISAR L-band HH"), "S": ("nisar_s_hh", "NISAR S-band HH"), "C": ("sentinel1_vv", "Sentinel-1 VV")}
THR = {"otsu": "Otsu, whole image", "ki": "Kittler-Illingworth (KI), whole image", "auto": "Otsu picks two-class tiles, KI sets the threshold (default)"}

z = np.load(f"{HERE}/masks_nisar_l_hh.npz")
SHAPE, T = z["ok"].shape, Affine(*z["transform"])
PX_KM2 = abs(T.a * T.e) / 1e6
common = z["ok"].copy()
dswx = z["ref"].astype(bool)


def to_grid(arr, transform, nodata=255):
    dst = np.full(SHAPE, nodata, np.uint8)
    reproject(arr.astype(np.uint8), dst, src_transform=transform, src_crs=CRS, dst_transform=T, dst_crs=CRS,
              resampling=Resampling.nearest, src_nodata=None, dst_nodata=nodata)
    return dst


def read_tif(path):
    with rasterio.open(path) as s:
        dst = np.full(SHAPE, 255, np.uint8)
        reproject(s.read(1), dst, src_transform=s.transform, src_crs=s.crs, dst_transform=T, dst_crs=CRS,
                  resampling=Resampling.nearest, src_nodata=255, dst_nodata=255)
    return dst


def km(n):
    return {"km2": round(int(n) * PX_KM2, 2), "acres": round(int(n) * PX_KM2 / ACRE_KM2)}


def metrics(pred, ref, m):
    p, r = pred[m], ref[m]
    tp = int((p & r).sum()); fp = int((p & ~r).sum()); fn = int((~p & r).sum())
    sd = lambda a, b: round(a / b, 4) if b else None
    return {"f1": sd(2 * tp, 2 * tp + fp + fn), "iou": sd(tp, tp + fp + fn), "precision": sd(tp, tp + fp),
            "recall": sd(tp, tp + fn), "mapped": km(p.sum()), "reference": km(r.sum())}


# Maps: name -> (water 12 Sep bool, new water bool, valid bool, info)
maps = {}
for s, (npz, label) in SENSORS.items():
    m = np.load(f"{HERE}/masks_{npz}.npz")
    cls = m["cls"] if npz == "nisar_l_hh" else to_grid(m["cls"], Affine(*m["transform"]))
    valid = cls != 255
    maps[f"{s}_engine_v1"] = {"sensor": label, "method": "NISAR Pro engine v1 (flood classes; water on 12 Sep = classes 1, 2, 3)",
                              "water": np.isin(cls, (1, 2, 3)), "new": np.isin(cls, (2, 3)), "valid": valid}
    for t, tl in THR.items():
        w = read_tif(f"{RUNS}/{s}_water_{t}/water_20260912.tif")
        c = read_tif(f"{RUNS}/{s}_change_{t}/change_classes.tif")
        ws = json.load(open(f"{RUNS}/{s}_water_{t}/water_summary.json"))
        cs = json.load(open(f"{RUNS}/{s}_change_{t}/change_summary.json"))
        d12 = next(d for d in ws["dates"] if d["date"] == "20260912")
        maps[f"{s}_hydro_{t}"] = {"sensor": label, "method": f"nisar_hydro, {tl}",
                                  "water": w == 1, "new": c == 2, "valid": (w != 255) & (c != 255),
                                  "threshold_db_12sep": round(d12["threshold_db"], 2),
                                  "threshold_db_change": [round(cs["threshold_before"]["threshold_db"], 2), round(cs["threshold_after"]["threshold_db"], 2)]}

scored = common.copy()
for v in maps.values():
    scored &= v["valid"]

out = {
    "what": "Bihar track 98 frame 14. Water on 12 Sep 2026 and new water 31 Aug -> 12 Sep, every map on the L-band 80 m grid (EPSG:32645), scored on the same pixels.",
    "caution": "Agreement with other products (NASA OPERA DSWx-S1), not accuracy. Nothing checked on the ground. "
               "Times: Sentinel-1 and DSWx-S1 12 Sep 00:11 UTC, NISAR 12 Sep 23:38 UTC.",
    "scored_area": km(scored.sum()),
    "tests": {
        "water_12sep_vs_dswx": {"reference": "NASA OPERA DSWx-S1 B01_WTR open water, 12 Sep 2026", "scored": km(scored.sum()), "maps": {}},
    },
    "maps": {},
}
for name, v in maps.items():
    out["maps"][name] = {k: v[k] for k in ("sensor", "method", "threshold_db_12sep", "threshold_db_change") if k in v}
    out["maps"][name]["water_12sep"] = km((v["water"] & scored).sum())
    out["maps"][name]["new_water"] = km((v["new"] & scored).sum())
    out["tests"]["water_12sep_vs_dswx"]["maps"][name] = metrics(v["water"], dswx, scored)
os.makedirs(os.path.dirname(OUT), exist_ok=True)
json.dump(out, open(OUT, "w"), indent=1)

print("scored", out["scored_area"])
for name, v in out["maps"].items():
    a = out["tests"]["water_12sep_vs_dswx"]["maps"][name]
    print(f"{name:16} {str(v.get('threshold_db_12sep', '')):>6} {v['water_12sep']['km2']:>10} F1 {a['f1']} IoU {a['iou']} new {v['new_water']['km2']}")
print("wrote", OUT)
