#!/usr/bin/env python3
"""Download Copernicus DEM GLO-30 tiles (30 m terrain height, free, no login) for a box.

  python get_dem.py S W N E [--out dem]        e.g.  python get_dem.py 24.5 85 27 88.5

Tiles are 1 x 1 degree GeoTIFFs (about 20-60 MB each) from the public AWS Open Data bucket
copernicus-dem-30m. Sea-only tiles do not exist and are skipped. This is the DEM family NISAR's
own processing uses (Copernicus 30 m). Use them with nisar_hydro:
  nisar_hydro water FILES --dem dem/a.tif --dem dem/b.tif          (hill rule: drop slope > 7 %)
  nisar_hydro depth water_<date>.tif --dem dem/a.tif ...           (flood depth in metres)
Standard library only. Needs internet: run it on 3 Dec once the dataset area is known.
"""
import argparse, math, os, sys, urllib.request, urllib.error
for _s in (sys.stdout, sys.stderr):  # Windows: pipes and redirects default to cp1252, which cannot print some signs
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:  # noqa: BLE001
        pass

BASE = "https://copernicus-dem-30m.s3.amazonaws.com"


def name(lat, lon):
    ns = f"{'N' if lat >= 0 else 'S'}{abs(lat):02d}_00"
    ew = f"{'E' if lon >= 0 else 'W'}{abs(lon):03d}_00"
    return f"Copernicus_DSM_COG_10_{ns}_{ew}_DEM"


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for k in ("S", "W", "N", "E"):
        p.add_argument(k, type=float)
    p.add_argument("--out", default="dem")
    a = p.parse_args()
    if a.S >= a.N or a.W >= a.E:
        sys.exit("give S W N E with S < N and W < E")
    os.makedirs(a.out, exist_ok=True)
    tiles = [(la, lo) for la in range(math.floor(a.S), math.ceil(a.N)) for lo in range(math.floor(a.W), math.ceil(a.E))]
    print(f"{len(tiles)} tile(s) for {a.S},{a.W} .. {a.N},{a.E}")
    got = []
    for la, lo in tiles:
        n = name(la, lo); dst = os.path.join(a.out, n + ".tif")
        if os.path.exists(dst) and os.path.getsize(dst) > 0:
            print("  have", n); got.append(dst); continue
        req = urllib.request.Request(f"{BASE}/{n}/{n}.tif", headers={"User-Agent": "NISAR-Pro"})
        try:
            with urllib.request.urlopen(req, timeout=300) as r, open(dst + ".part", "wb") as f:
                while True:
                    b = r.read(1 << 20)
                    if not b:
                        break
                    f.write(b)
            os.replace(dst + ".part", dst); got.append(dst)
            print(f"  got  {n}  {os.path.getsize(dst) / 1e6:.0f} MB")
        except urllib.error.HTTPError as e:
            print(f"  none {n} (HTTP {e.code}: sea or no tile)")
    print("\nuse with nisar_hydro:", " ".join(f"--dem {g}" for g in got))


if __name__ == "__main__":
    main()
