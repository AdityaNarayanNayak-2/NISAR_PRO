"""Add Overture Maps buildings and places to the Impact data of the Bihar demo runs.

Inputs (made by fetch_overture.py, not in git): <data>_buildings.parquet, <data>_places.parquet.
For each demo run (public/demo/runs/<id>/):
  buildings.json  adds `overture`: building centres counted on the run's 80 m class GeoTIFF
                  (class 2 high, 3 medium; within 80 m / 240 m = flood mask grown by 1 / 3 pixels),
                  same rule as the Microsoft count already in the file, plus a count by source.
  facilities.json adds Overture places (schools, health, police and fire, community) inside or
                  within 1 km of a flood area, same distance rule as the OpenStreetMap list
                  (lib/impact.js). Places with confidence < 0.5 are left out; a place within 100 m
                  of an OpenStreetMap facility of the same kind is taken as the same place.

    ~/.venvs/overture/bin/python scripts/impact_overture/build_overture_impact.py

Needs duckdb, numpy, scipy, rasterio, pyproj, shapely.
"""
import json
import os
import sys

import duckdb
import numpy as np
import rasterio
from pyproj import Transformer
from scipy import ndimage
from shapely import STRtree, points
from shapely.geometry import shape
from shapely.ops import transform as shp_transform  # noqa: deprecated alias, same result

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
DEMO = os.path.join(ROOT, "sar-dashboard-v3/public/demo/runs")
JOBS = os.path.join(ROOT, "sar-gateway/results/jobs")
DATA = os.path.expanduser(os.environ.get("OVERTURE_DATA", "~/Desktop/nisar_data/overture/bihar"))
RELEASE = "2026-11-18.0"

# Demo run -> gateway reference run with the same flood extent (checked below by area).
RUNS = {
    "bihar-l-2026-07-26-2026-08-31": "run-a7a6d672",
    "bihar-l-2026-08-31-2026-09-12": "run-8fc6be56",
    "bihar-l-2026-09-12-2026-10-18": "run-228ab887",
    "bihar-s-2026-08-31-2026-09-12": "run-a3496444",  # re-run of run-cbdd2efd on 7 Dec 2026, byte-identical class map
}

# Overture basic_category -> Impact facility kind (same four kinds as the OpenStreetMap list).
KINDS = {
    "health": {"hospital", "health_care", "dental_clinic", "pharmacy_and_drug_store", "specialized_health_care",
               "medical_service", "vision_or_eye_care_clinic", "specialized_medical_facility",
               "behavioral_or_mental_health_clinic", "pediatric_clinic", "emergency_or_urgent_care_facility",
               "primary_care_or_general_clinic", "emergency_department", "specialty_hospital"},
    "school": {"education", "college_university", "high_school", "elementary_school", "preschool",
               "middle_school", "educational_facility"},
    "emergency": {"police_station", "fire_station"},
    "shelter": {"community_center"},  # social_or_community_service left out: mostly villages and offices
}
KIND_OF = {c: k for k, cs in KINDS.items() for c in cs}
MIN_CONF = 0.5
NEAR_M = 1000
SAME_M = 100


def buildings_counts(con, tif):
    with rasterio.open(tif) as src:
        cls = src.read(1)
        tr = src.transform
        crs = src.crs
    to_utm = Transformer.from_crs("EPSG:4326", crs, always_xy=True)
    rows = con.sql(f"SELECT x, y, dataset FROM '{DATA}_buildings.parquet'").fetchnumpy()
    ex, ny = to_utm.transform(rows["x"], rows["y"])
    col = np.floor((ex - tr.c) / tr.a).astype(np.int64)
    row = np.floor((ny - tr.f) / tr.e).astype(np.int64)
    ok = (col >= 0) & (row >= 0) & (col < cls.shape[1]) & (row < cls.shape[0])
    col, row, ds = col[ok], row[ok], np.asarray(rows["dataset"], dtype=object)[ok]
    flood = (cls == 2) | (cls == 3)
    g80 = ndimage.binary_dilation(flood, structure=np.ones((3, 3), bool))
    g240 = ndimage.binary_dilation(flood, structure=np.ones((7, 7), bool))
    c = cls[row, col]
    inside = (c == 2) | (c == 3)
    by_source = {}
    for name in sorted(set(ds[inside].tolist())):
        by_source[name or "unknown"] = int((ds[inside] == name).sum())
    km2 = float(flood.sum()) * abs(tr.a * tr.e) / 1e6
    return {
        "source": f"Overture Maps Foundation buildings, release {RELEASE} (ODbL)",
        "counted_at": "footprint bounding-box centre",
        "high": int((c == 2).sum()), "medium": int((c == 3).sum()), "inside": int(inside.sum()),
        "within_80m": int(g80[row, col].sum()), "within_240m": int(g240[row, col].sum()),
        "scene": int(ok.sum()), "inside_by_source": by_source, "flood_km2": round(km2, 4),
    }


def facilities(con, regions, osm_items):
    to_m = Transformer.from_crs("EPSG:4326", "EPSG:32645", always_xy=True).transform
    feats = [f for f in regions["features"] if f.get("geometry")]
    polys = [shp_transform(to_m, shape(f["geometry"])) for f in feats]
    tree = STRtree(polys)
    cats = ",".join(f"'{c}'" for c in KIND_OF)
    rows = con.sql(f"""SELECT id, x, y, name, basic_category, confidence, dataset FROM '{DATA}_places.parquet'
                       WHERE basic_category IN ({cats}) AND confidence >= {MIN_CONF}""").fetchall()
    scanned = len(rows)
    xs, ys = to_m(np.array([r[1] for r in rows]), np.array([r[2] for r in rows]))
    pts = points(xs, ys)
    pi, gi = tree.query(pts, predicate="dwithin", distance=NEAR_M)
    best = {}
    for p, g in zip(pi.tolist(), gi.tolist()):
        d = polys[g].distance(pts[p])
        if p not in best or d < best[p][1]:
            best[p] = (g, d)
    osm_xy = {}
    for it in osm_items:
        ox, oy = to_m(it["lon"], it["lat"])
        osm_xy.setdefault(it["kind"], []).append((ox, oy))
    items, dup = [], 0
    for p, (g, d) in best.items():
        r = rows[p]
        kind = KIND_OF[r[4]]
        if any((xs[p] - ox) ** 2 + (ys[p] - oy) ** 2 <= SAME_M ** 2 for ox, oy in osm_xy.get(kind, [])):
            dup += 1
            continue
        props = feats[g].get("properties", {})
        items.append({
            "id": f"overture/{r[0]}", "src": "overture", "kind": kind, "amenity": r[4],
            "lat": round(r[2], 7), "lon": round(r[1], 7), "name": r[3] or "",
            "regionId": props.get("region_id"), "regionAcres": float(props.get("area_acres") or 0),
            "distM": int(round(d)), "confidence": round(r[5], 2), "dataset": r[6],
        })
    return items, scanned, dup


def main():
    con = duckdb.connect()
    for run, job in RUNS.items():
        d = os.path.join(DEMO, run)
        rep = json.load(open(os.path.join(d, "report.json")))
        b = buildings_counts(con, os.path.join(JOBS, job, f"{job}_flood_class.tif"))
        if abs(b["flood_km2"] - rep["areas"]["total_flood_km2"]) > 0.01:
            sys.exit(f"{run}: class GeoTIFF of {job} is {b['flood_km2']} km2, demo run {rep['areas']['total_flood_km2']} km2")
        bj_path = os.path.join(d, "buildings.json")
        bj = json.load(open(bj_path))
        bj["overture"] = b
        json.dump(bj, open(bj_path, "w"))

        fj_path = os.path.join(d, "facilities.json")
        fj = json.load(open(fj_path))
        osm = [i for i in fj["items"] if i.get("src", "osm") == "osm"]
        regions = json.load(open(os.path.join(d, "regions.geojson")))
        ov, scanned, dup = facilities(con, regions, osm)
        items = sorted(osm + ov, key=lambda i: (i["distM"], -i["regionAcres"]))
        kinds = ["health", "school", "emergency", "shelter"]
        fj.update({
            "items": items,
            "counts": {k: sum(1 for i in items if i["kind"] == k) for k in kinds},
            "inside": sum(1 for i in items if i["distM"] == 0),
            "sources": {
                "osm": {"label": fj["source"], "fetched": fj.get("fetched"), "scanned": fj.get("scanned"), "items": len(osm)},
                "overture": {"label": f"Overture Maps Foundation places, release {RELEASE} (CDLA-Permissive-2.0)",
                             "scanned": scanned, "items": len(ov), "same_as_osm": dup, "min_confidence": MIN_CONF},
            },
        })
        json.dump(fj, open(fj_path, "w"))
        print(run, "buildings inside", b["inside"], "(Microsoft", bj["inside"], ")",
              "facilities osm", len(osm), "+ overture", len(ov), "dup", dup)


if __name__ == "__main__":
    main()
