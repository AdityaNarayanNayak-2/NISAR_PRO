"""Overture buildings inside the flood extent, by estimated water depth (Depth & 3D tab).

    ~/.venvs/overture/bin/python scripts/impact_overture/build_depth_buildings.py

Same buildings and same rule as build_overture_impact.py ("inside" = footprint bounding-box centre
on a class 2 or 3 pixel), then the depth estimate of that pixel from the gateway run's
depth/depth_m.tif (nisar_hydro depth, made by POST /jobs/<id>/depth). Bands as nisar_hydro.
Writes `overture_by_depth` into public/demo/runs/<run>/buildings.json and checks that the total
equals the existing `overture.inside` count. Exposure by estimated depth, not damage.
"""
import json
import os
import sys

import duckdb
import numpy as np
import rasterio
from pyproj import Transformer

sys.path.insert(0, os.path.dirname(__file__))
from build_overture_impact import DATA, DEMO, JOBS, RELEASE, RUNS  # noqa: E402

BANDS = [(0.0, 0.5, "0-0.5 m"), (0.5, 1.0, "0.5-1 m"), (1.0, 2.0, "1-2 m"), (2.0, 3.0, "2-3 m"), (3.0, np.inf, "over 3 m")]


def by_depth(con, job):
    with rasterio.open(os.path.join(JOBS, job, f"{job}_flood_class.tif")) as src:
        cls, tr, crs = src.read(1), src.transform, src.crs
    with rasterio.open(os.path.join(JOBS, job, "depth", "depth_m.tif")) as src:
        dep = src.read(1)
        assert src.transform == tr and dep.shape == cls.shape, "depth grid differs from the class grid"
    to_utm = Transformer.from_crs("EPSG:4326", crs, always_xy=True)
    rows = con.sql(f"SELECT x, y FROM '{DATA}_buildings.parquet'").fetchnumpy()
    ex, ny = to_utm.transform(rows["x"], rows["y"])
    col = np.floor((ex - tr.c) / tr.a).astype(np.int64)
    row = np.floor((ny - tr.f) / tr.e).astype(np.int64)
    ok = (col >= 0) & (row >= 0) & (col < cls.shape[1]) & (row < cls.shape[0])
    col, row = col[ok], row[ok]
    c = cls[row, col]
    inside = (c == 2) | (c == 3)
    d = dep[row[inside], col[inside]]
    est = np.isfinite(d)
    bands = [{"band": name, "buildings": int(((d >= lo) & (d < hi) & est).sum())} for lo, hi, name in BANDS]
    return {
        "source": f"Overture Maps Foundation buildings, release {RELEASE} (ODbL); depth: nisar_hydro depth (FwDET) with Copernicus DEM GLO-30",
        "counted_at": "footprint bounding-box centre, depth of its 80 m pixel",
        "inside": int(inside.sum()), "no_depth_estimate": int((~est).sum()), "bands": bands,
        "note": "Buildings in the flood extent by estimated water depth. Exposure, not damage; depth is an estimate, not measured.",
    }


def main():
    con = duckdb.connect()
    for run, job in RUNS.items():
        if not os.path.exists(os.path.join(JOBS, job, "depth", "depth_m.tif")):
            print(f"{run}: no depth estimate for {job} yet (POST /jobs/{job}/depth), skipped")
            continue
        p = os.path.join(DEMO, run, "buildings.json")
        bj = json.load(open(p))
        b = by_depth(con, job)
        if bj.get("overture") and bj["overture"]["inside"] != b["inside"]:
            sys.exit(f"{run}: {b['inside']} buildings inside, buildings.json says {bj['overture']['inside']}")
        assert sum(x["buildings"] for x in b["bands"]) + b["no_depth_estimate"] == b["inside"]
        bj["overture_by_depth"] = b
        json.dump(bj, open(p, "w"))
        print(run, "inside", b["inside"], [(x["band"], x["buildings"]) for x in b["bands"]], "no estimate", b["no_depth_estimate"])


if __name__ == "__main__":
    main()
