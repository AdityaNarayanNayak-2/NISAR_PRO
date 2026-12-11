# Overture Maps buildings and places for the Impact tab

Free, no account or key. Overture Maps Foundation open data on a public S3 bucket.
Buildings ODbL (Google Open Buildings, Microsoft, OpenStreetMap merged); places CDLA-Permissive-2.0.

```bash
python3 -m venv ~/.venvs/overture
~/.venvs/overture/bin/pip install duckdb rasterio scipy pyproj shapely numpy
# 1. Download for the Bihar scene box (about 1.3 GB buildings, 13 MB places; 11 min here)
~/.venvs/overture/bin/python scripts/impact_overture/fetch_overture.py --bbox 84.44 23.21 87.89 26.28 \
    --out ~/Desktop/nisar_data/overture/bihar
# 2. Count on the demo runs (needs the gateway reference runs' class GeoTIFFs)
~/.venvs/overture/bin/python scripts/impact_overture/build_overture_impact.py
```

Result (release 2026-11-18.0, run 2026-12-03), buildings inside the flood extent (Microsoft-only count before):

| Run | Overture | Microsoft only | Facilities OSM + Overture |
|---|---|---|---|
| L 26 Jul → 31 Aug | 9,802 | 2,614 | 86 + 527 |
| L 31 Aug → 12 Sep | 17,846 | 6,186 | 66 + 307 |
| L 12 Sep → 18 Oct | 8,450 | 2,707 | 23 + 115 |
| S 31 Aug → 12 Sep | 24,159 | 9,168 | 99 + 427 |

29,520,344 buildings in the box (Google 22,820,592, Microsoft 6,611,041, OpenStreetMap 88,711).
Places: only confidence ≥ 0.5, schools / health / police and fire / community centres. They come from business
listings, so some are closed, misplaced or coaching centres. Exposure, not damage; not confirmed on the ground.

## Buildings by estimated water depth (Depth & 3D tab)

After the gateway made a depth estimate for each reference run (`POST /jobs/<id>/depth`):
`~/.venvs/overture/bin/python -I scripts/impact_overture/build_depth_buildings.py` writes `overture_by_depth` into
each demo `buildings.json` (same buildings and "inside" rule, depth of the building's 80 m pixel). Run 2026-12-07:

| Run | under 0.5 m | 0.5–1 m | 1–2 m | 2–3 m | over 3 m | no estimate | inside |
|---|---|---|---|---|---|---|---|
| L 26 Jul → 31 Aug | 8,955 | 537 | 266 | 32 | 9 | 3 | 9,802 |
| L 31 Aug → 12 Sep | 16,605 | 765 | 337 | 78 | 54 | 7 | 17,846 |
| L 12 Sep → 18 Oct | 7,809 | 425 | 189 | 17 | 9 | 1 | 8,450 |
| S 31 Aug → 12 Sep | 21,335 | 1,321 | 906 | 429 | 132 | 36 | 24,159 |

Depth is an estimate (flood edge + Copernicus DEM surface model), not measured; exposure, not damage.
