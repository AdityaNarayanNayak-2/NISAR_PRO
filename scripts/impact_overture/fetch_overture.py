"""Download Overture Maps buildings (centre points only) and places for a lon/lat box.

Overture Maps Foundation open data, public S3 bucket, no account or key.
Buildings: ODbL (merged from OpenStreetMap, Microsoft and Google Open Buildings and others).
Places: CDLA-Permissive-2.0 (Meta, Microsoft, Foursquare and others).

    ~/.venvs/overture/bin/python scripts/impact_overture/fetch_overture.py \
        --bbox 84.44 23.21 87.89 26.28 --out ~/Desktop/nisar_data/overture/bihar

Writes <out>_buildings.parquet (id, x, y, dataset) and <out>_places.parquet
(id, x, y, name, basic_category, primary, confidence, dataset). Needs: duckdb.
"""
import argparse
import os
import time

import duckdb

RELEASE = "2026-11-18.0"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bbox", nargs=4, type=float, required=True, metavar=("W", "S", "E", "N"))
    ap.add_argument("--out", required=True)
    ap.add_argument("--release", default=RELEASE)
    ap.add_argument("--only", choices=["buildings", "places"])
    a = ap.parse_args()
    w, s, e, n = a.bbox
    out = os.path.expanduser(a.out)
    os.makedirs(os.path.dirname(out), exist_ok=True)
    root = f"s3://overturemaps-us-west-2/release/{a.release}"
    c = duckdb.connect()
    c.sql("INSTALL httpfs; LOAD httpfs; SET s3_region='us-west-2';")
    box = f"bbox.xmin < {e} AND bbox.xmax > {w} AND bbox.ymin < {n} AND bbox.ymax > {s}"

    if a.only in (None, "buildings"):
        t = time.time()
        c.sql(f"""COPY (
            SELECT id, (bbox.xmin + bbox.xmax) / 2 AS x, (bbox.ymin + bbox.ymax) / 2 AS y,
                   sources[1].dataset AS dataset
            FROM read_parquet('{root}/theme=buildings/type=building/*', hive_partitioning=1)
            WHERE {box}
        ) TO '{out}_buildings.parquet' (FORMAT parquet)""")
        k = c.sql(f"SELECT count(*) FROM '{out}_buildings.parquet'").fetchall()[0][0]
        print(f"buildings: {k:,} in {time.time() - t:.0f} s")

    if a.only in (None, "places"):
        t = time.time()
        c.sql(f"""COPY (
            SELECT id, (bbox.xmin + bbox.xmax) / 2 AS x, (bbox.ymin + bbox.ymax) / 2 AS y,
                   names."primary" AS name, basic_category, taxonomy."primary" AS "primary",
                   taxonomy.hierarchy AS hierarchy, confidence, sources[1].dataset AS dataset
            FROM read_parquet('{root}/theme=places/type=place/*', hive_partitioning=1)
            WHERE {box}
        ) TO '{out}_places.parquet' (FORMAT parquet)""")
        k = c.sql(f"SELECT count(*) FROM '{out}_places.parquet'").fetchall()[0][0]
        print(f"places: {k:,} in {time.time() - t:.0f} s")


if __name__ == "__main__":
    main()
