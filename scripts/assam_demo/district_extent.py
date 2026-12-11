"""Flood extent of one gateway run per district (Assam demo, comparison with ASDMA reports).

    ~/.venvs/overture/bin/python -I scripts/assam_demo/district_extent.py --job run-xxxxxxxx \
        --districts /path/to/geoBoundaries-IND-ADM2_simplified.geojson --out scripts/assam_demo/<name>.json

Flood extent = class 2 + class 3 pixels of <job>_flood_class.tif (same as the dashboard), counted
in the district whose polygon holds the pixel centre (district polygons rasterised onto the run's
UTM grid). Districts: geoBoundaries IND ADM2 (Pathways / lgdirectory.gov.in, 2021, ODbL); this is
an analysis input only, the product itself has no district boundaries. Water detected by radar,
not confirmed on the ground; a district total is not "area flooded" in the ASDMA sense (ASDMA
counts villages, people and crop area reported by the districts).
"""
import argparse
import json
import os

import numpy as np
import rasterio
from rasterio import features
from pyproj import Transformer
from shapely.geometry import shape, mapping
from shapely.ops import transform as shp_transform

ACRE_KM2 = 0.004046856
JOBS = os.path.join(os.path.dirname(__file__), "..", "..", "sar-gateway", "results", "jobs")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--job", required=True)
    ap.add_argument("--districts", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    tif = os.path.join(JOBS, a.job, f"{a.job}_flood_class.tif")
    with rasterio.open(tif) as src:
        cls, tr, crs = src.read(1), src.transform, src.crs
        bounds = src.bounds
    px_km2 = abs(tr.a * tr.e) / 1e6
    to_utm = Transformer.from_crs("EPSG:4326", crs, always_xy=True)
    to_ll = Transformer.from_crs(crs, "EPSG:4326", always_xy=True)
    w, s = to_ll.transform(bounds.left, bounds.bottom)
    e, n = to_ll.transform(bounds.right, bounds.top)
    feats = json.load(open(a.districts))["features"]
    shapes, names = [], []
    for f in feats:
        g = shape(f["geometry"])
        if not g.intersects(shape({"type": "Polygon", "coordinates": [[[w - 1, s - 1], [e + 1, s - 1], [e + 1, n + 1], [w - 1, n + 1], [w - 1, s - 1]]]})):
            continue
        names.append(f["properties"]["shapeName"])
        shapes.append((mapping(shp_transform(lambda x, y, z=None: to_utm.transform(x, y), g)), len(names)))
    lab = features.rasterize(shapes, out_shape=cls.shape, transform=tr, fill=0, dtype="int32")
    flood = (cls == 2) | (cls == 3)
    valid = np.ones(cls.shape, bool)  # the class map has no nodata value; outside the swath is class 0
    rows = []
    for i, name in enumerate(names, start=1):
        m = lab == i
        k = int((flood & m).sum())
        seen = int((valid & m).sum())
        if seen == 0:
            continue
        km2 = k * px_km2
        rows.append({"district": name, "flood_km2": round(km2, 2), "flood_acres": round(km2 / ACRE_KM2), "pixels": k,
                     "seen_km2": round(seen * px_km2, 2), "share_of_seen_pct": round(100 * k / seen, 2)})
    rows.sort(key=lambda r: -r["flood_km2"])
    total = int(flood.sum()) * px_km2
    out = {
        "job": a.job, "class_tif": os.path.basename(tif), "pixel_km2": px_km2,
        "flood_total_km2": round(total, 2), "flood_total_acres": round(total / ACRE_KM2),
        "outside_listed_districts_km2": round(total - sum(r["flood_km2"] for r in rows), 2),
        "districts_source": "geoBoundaries IND ADM2 (Pathways Data / lgdirectory.gov.in, 2021), ODbL",
        "rule": "class 2 + 3 pixels, counted in the district holding the pixel centre",
        "note": "Water detected by radar between the two passes; not confirmed on the ground. seen_km2 = district area inside the run grid (may include strips outside the radar swath).",
        "districts": rows,
    }
    json.dump(out, open(a.out, "w"), indent=1)
    for r in rows[:15]:
        print(f"{r['district']:<22} {r['flood_km2']:>9.2f} km2 {r['flood_acres']:>9} ac  {r['share_of_seen_pct']:>5.2f}% of {r['seen_km2']:.0f} km2 seen")
    print(f"total {total:.2f} km2")


if __name__ == "__main__":
    main()
