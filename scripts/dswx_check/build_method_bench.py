#!/usr/bin/env python3
"""Build a method_bench JSON for the dashboard (Evaluation Hub > Compare algorithms, Processing > Algorithm)
from engine reports and eval_methods.py outputs. Agreement with other products, not accuracy.
Usage: build_method_bench.py <out.json> <band L|S> <summary text> <method>=<report.json>:<eval.json> ...
Every number is copied from those files; nothing is typed in by hand."""
import json, sys
from datetime import date

ACRE_KM2 = 0.004046856
out_path, band, summary = sys.argv[1], sys.argv[2].upper(), sys.argv[3]
bench = {"pair": None, "track": 98, "frame": 14, "band": band, "baseline": "2026-08-31", "active": "2026-09-12",
         "note": "Agreement with other products, not accuracy. Same pixels for every method. Sentinel-2 13 Sep (NDWI >= 0, cloud-free, common L/S support); Sentinel-2 change 29 Aug -> 13 Sep; NASA OPERA DSWx-S1 12 Sep.",
         "made_by": f"scripts/dswx_check/eval_methods.py + build_method_bench.py, run {date.today().isoformat()}",
         "summary": summary, "scored_km2": None, "methods": {}}
bench["pair"] = f"NISAR {band}-band HH, track 98 frame 14, 31 Aug -> 12 Sep 2026, full scene, erosion 40"
for arg in sys.argv[4:]:
    name, files = arg.split("=", 1)
    rep_path, ev_path = files.split(":")
    rep, ev = json.load(open(rep_path)), json.load(open(ev_path))
    a, m = rep["areas"], rep.get("method", {})
    e = ev[name] if name in ev else ev["v1"]
    bench["scored_km2"] = ev["scored_km2"]
    row = {"flood_extent_km2": round(a["total_flood_km2"], 2), "flood_extent_acres": round(round(a["total_flood_km2"], 2) / ACRE_KM2),  # same rule as method_bench.json (L)
           "high_km2": round(a["new_inundation_high_km2"], 2), "medium_km2": round(a["new_inundation_medium_km2"], 2),
           "seed_applied_db": m.get("seed_applied_db", m.get("seed_threshold_db")), "regions": rep.get("flood_regions"),
           "water_12sep_vs_s2": e["water_12sep_vs_s2"], "flood_vs_s2_change": e["gain_vs_s2_change"], "water_12sep_vs_dswx": e["water_12sep_vs_dswx"]}
    if "ising" in m:
        row["ising"] = m["ising"]
    bench["methods"][name] = row
json.dump(bench, open(out_path, "w"), indent=1)
print(out_path, list(bench["methods"]))
