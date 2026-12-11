"""Add the depth estimate and the 3D terrain to the website demo data (Depth & 3D tab).

    python3 sar-dashboard-v3/scripts/build_demo_depth.py [--gateway http://localhost:3000] [--maxzoom 10]

Needs a running gateway whose study runs already have a depth estimate (Depth & 3D tab ->
"Estimate depth", or POST /jobs/<id>/depth). For each run in public/demo/runs.json it finds the
gateway run with the same band and dates, copies depth_cm.png as lossless WebP (values exact) and
puts the depth state (summary, file URL) into runs.json as `depth`. Terrain tiles from the gateway's
results/terrain/ are copied up to --maxzoom (MapLibre over-zooms past it) with a meta.json.
Nothing is recomputed. Other demo files (buildings.json, facilities.json) are left alone.
"""
import argparse
import json
import shutil
import urllib.request
from io import BytesIO
from pathlib import Path

from PIL import Image

DEMO = Path(__file__).resolve().parents[1] / "public" / "demo"
TERRAIN = Path(__file__).resolve().parents[2] / "sar-gateway" / "results" / "terrain"


def get(base, path):
    with urllib.request.urlopen(base + path) as r:
        return r.read()


def add_depth(gateway, maxzoom=10):
    runs_p = DEMO / "runs.json"
    demo_runs = json.loads(runs_p.read_text())
    live = [r for r in json.loads(get(gateway, "/jobs")) if r.get("status") == "completed" and r.get("summary")]
    for dr in demo_runs:
        s = dr["summary"]
        twin = [r for r in live if r["summary"].get("band") == s.get("band") and r["summary"].get("baseline_date") == s.get("baseline_date")
                and r["summary"].get("active_date") == s.get("active_date") and r["summary"].get("crop_preset") == "full"
                # newer gateways append fields (e.g. "|-|-"), so the demo fingerprint is a prefix
                and (r.get("fingerprint") or "").split("|")[:len((dr.get("fingerprint") or "").split("|"))] == (dr.get("fingerprint") or "").split("|")]
        if not twin:
            print(f"{dr['id']}: no matching gateway run, skipped")
            continue
        st = json.loads(get(gateway, f"/jobs/{twin[0]['id']}/depth"))
        if st.get("status") != "completed":
            print(f"{dr['id']}: depth not estimated yet on the gateway ({st.get('status')}), skipped")
            dr.pop("depth", None)
            continue
        d = DEMO / "runs" / dr["id"]
        Image.open(BytesIO(get(gateway, st["files"]["value_png"]))).save(d / "depth_cm.webp", lossless=True, method=6)
        dr["depth"] = {"status": "completed", "summary": st["summary"], "files": {"value_png": f"/demo/runs/{dr['id']}/depth_cm.webp"}}
        print(f"{dr['id']}: depth for {st['summary']['depth_estimated']['km2']} km², {(d / 'depth_cm.webp').stat().st_size / 2**20:.1f} MB")
    runs_p.write_text(json.dumps(demo_runs, indent=1))

    meta = json.loads((TERRAIN / "meta.json").read_text()) if (TERRAIN / "meta.json").exists() else None
    out = DEMO / "terrain"
    if out.exists():
        shutil.rmtree(out)
    if not meta:
        print("no terrain tiles on the gateway (results/terrain), 3D uses the internet SRTM tiles")
        return
    n = 0
    for z in range(int(meta["minzoom"]), min(int(meta["maxzoom"]), maxzoom) + 1):
        for f in (TERRAIN / str(z)).rglob("*.png"):
            dst = out / f.relative_to(TERRAIN)
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(f, dst)
            n += 1
    meta["maxzoom"] = min(int(meta["maxzoom"]), maxzoom)
    (out / "meta.json").write_text(json.dumps(meta, indent=1))
    size = sum(p.stat().st_size for p in out.rglob("*") if p.is_file()) / 2**20
    print(f"terrain: {n} tiles, zoom {meta['minzoom']}-{meta['maxzoom']}, {size:.1f} MB in {out}")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--gateway", default="http://localhost:3000")
    ap.add_argument("--maxzoom", type=int, default=10)
    a = ap.parse_args()
    add_depth(a.gateway, a.maxzoom)
