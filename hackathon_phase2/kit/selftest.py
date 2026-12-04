#!/usr/bin/env python3
"""Two-minute check that the kit works on THIS computer with THESE files (run it first on the laptop).

  python selftest.py D:\\nisar\\karnataka            (folder with the .h5 files; dem\\ inside it is used if present)
  python selftest.py ~/Desktop/nisar_data/karnataka --km 10

Runs every nisar_pol.py command on a small crop at the centre of each file's footprint and prints PASS / FAIL per step.
Outputs go to <folder>/selftest_out (delete it afterwards). Nothing here is a result to quote.
"""
import argparse
import glob
import json
import os
import subprocess
import sys
import time
from pathlib import Path
for _s in (sys.stdout, sys.stderr):  # Windows: pipes and redirects default to cp1252, which cannot print some signs
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:  # noqa: BLE001
        pass

HERE = Path(__file__).resolve().parent
POL = str(HERE / "nisar_pol.py")


def run(name, args, results, cwd):
    t = time.time()
    r = subprocess.run([sys.executable, POL] + args, capture_output=True, encoding="utf-8", errors="replace", cwd=cwd,
                       env={**os.environ, "PYTHONIOENCODING": "utf-8"})
    ok = r.returncode == 0
    dt = time.time() - t
    last = (r.stdout.strip().splitlines() or [""])[-1][:90]
    err = (r.stderr.strip().splitlines() or r.stdout.strip().splitlines() or [""])[-1][:160]
    print(f"  {'PASS' if ok else 'FAIL'}  {name:34} {dt:6.1f} s   {last if ok else err}", flush=True)
    results.append({"step": name, "ok": ok, "seconds": round(dt, 1), "error": None if ok else (r.stderr or r.stdout)[-1500:]})
    return ok


def centre(h5):
    import h5py
    import re
    with h5py.File(h5, "r") as h:
        band = [k for k in h["science"].keys() if k.endswith("SAR")][0]
        wkt = h["science"][band]["identification"]["boundingPolygon"][()]
        wkt = wkt.decode() if isinstance(wkt, bytes) else str(wkt)
    pts = [tuple(map(float, v.split()[:2])) for grp in re.findall(r"\(([^()]+)\)", wkt) for v in grp.split(",") if len(v.split()) >= 2]
    lo = [p[0] for p in pts]; la = [p[1] for p in pts]
    return (min(la) + max(la)) / 2, (min(lo) + max(lo)) / 2


def mode(h5):
    n = Path(h5).name
    return "FP" if "_QP" in n else "CP" if "_CR" in n or "_CL" in n else "DP"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("folder")
    ap.add_argument("--km", type=float, default=15)
    ap.add_argument("--center", help="LAT,LON for every file (default: centre of each footprint)")
    a = ap.parse_args()
    folder = Path(a.folder).expanduser().resolve()
    files = sorted(glob.glob(str(folder / "*.h5")))
    print(f"python {sys.version.split()[0]} on {sys.platform}; kit {HERE}")
    for mod in ("numpy", "h5py", "scipy", "matplotlib", "rasterio", "pyproj", "shapely"):
        try:
            __import__(mod)
            print(f"  ok    import {mod}")
        except Exception as e:  # noqa: BLE001
            print(f"  FAIL  import {mod}: {e}   -> run setup_windows_offline.bat (or pip install -r requirements.txt)")
            sys.exit(1)
    if not files:
        sys.exit(f"no .h5 files in {folder}")
    out = folder / "selftest_out"
    out.mkdir(exist_ok=True)
    dem = folder / "dem"
    res = []
    print(f"{len(files)} files; crop {a.km} km; outputs in {out}")
    run("layers (all files)", ["layers"] + files, res, folder)
    water_maps = {}
    for f in files:
        c = a.center or "%.4f,%.4f" % centre(f)
        crop = ["--center", c, "--km", str(a.km), "--out", str(out)]
        m = mode(f)
        tag = Path(f).name[:30]
        print(f"- {Path(f).name}  ({m}, crop centre {c})")
        wargs = ["water", f, "--pol", "HH" if m != "CP" else "RH", "--inc-norm", "--open", "3"] + (["--dem", str(dem)] if dem.is_dir() else []) + crop
        if run(f"water {tag}", wargs, res, folder):
            got = sorted(out.glob(Path(f).stem[:48] + "_water_*" + "/water.tif"), key=os.path.getmtime)
            if got:
                water_maps[f] = str(got[-1])
        run(f"geometry {tag}", ["geometry", f] + crop, res, folder)
        if m == "FP":
            run(f"fp {tag}", ["fp", f] + crop, res, folder)
            run(f"cp --from-fp {tag}", ["cp", f, "--from-fp"] + crop, res, folder)
        elif m == "CP":
            run(f"cp {tag}", ["cp", f] + crop, res, folder)
        else:
            run(f"dp {tag}", ["dp", f] + crop, res, folder)
    L = [f for f in files if "_L2_" in Path(f).name]; S = [f for f in files if "_S2_" in Path(f).name]
    for lf in L:
        for sf in S:
            if Path(lf).name.split("_")[11][:8] == Path(sf).name.split("_")[11][:8]:
                c = a.center or "%.4f,%.4f" % centre(lf)
                run("ls (L vs S same date)", ["ls", lf, sf, "--center", c, "--km", str(a.km), "--out", str(out)], res, folder)
    if water_maps:
        w = list(water_maps.values())[0]
        run("bodies", ["bodies", w, "--out", str(out / "bodies")], res, folder)
        run("vectorize --shp", ["vectorize", w, "--codes", "1", "--shp", "-o", str(out / "water_polygons.geojson")], res, folder)
        run("score (map vs itself)", ["score", w, w, "--ignore", "255", "--out", str(out / "score")], res, folder)
        run("zonal (own polygons)", ["zonal", str(out / "water_polygons.shp"), w, "--codes", "all", "--out", str(out / "zonal")], res, folder)
        if len(water_maps) > 1:
            w2 = list(water_maps.values())[1]
            run("compare (two maps)", ["compare", w, w2, "--out", str(out / "compare")], res, folder)
    run("report", ["report", str(out), "-o", str(out / "results_selftest.md")], res, folder)
    bad = [r for r in res if not r["ok"]]
    json.dump(res, open(out / "selftest.json", "w", encoding="utf-8"), indent=1)
    print(f"\n{len(res) - len(bad)} PASS, {len(bad)} FAIL  (details: {out / 'selftest.json'})")
    if bad:
        print("First failure:\n" + (bad[0]["error"] or "")[-800:])
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
