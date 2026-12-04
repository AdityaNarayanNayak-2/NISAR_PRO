#!/usr/bin/env python3
"""Build feature stacks A, B and A+B on ONE grid, on the pixels valid in all of them (fair L vs S vs L+S tests).

  python fuse_stack.py --a L_HH.tif:db L_HV.tif:db --b S_HH.tif:db S_HV.tif:db --out pol_out/lsfuse_0902
  -> A.tif, B.tif, AB.tif (float32, NaN = not used), then:
  python nisar_pol.py classify pol_out/lsfuse_0902/A.tif  --train worldcover.tif --ref-classes "..." --split block --out .../A
  (same for B.tif and AB.tif) and compare the three classify_ml_holdout_score.json files.

':db' = the file is linear power, convert to dB. Every band of a multi-band file is used. The grid is the first --a file.
"""
import sys
import argparse
from pathlib import Path
import numpy as np
import rasterio
from rasterio.warp import reproject, Resampling
for _s in (sys.stdout, sys.stderr):  # Windows: pipes and redirects default to cp1252, which cannot print some signs
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:  # noqa: BLE001
        pass


def load(items, prof):
    out, names = [], []
    for it in items:
        path, _, opt = it.partition(":")
        with rasterio.open(path) as s:
            for b in range(1, s.count + 1):
                if prof is None:
                    prof = s.profile.copy()
                if (s.height, s.width) == (prof["height"], prof["width"]) and s.transform == prof["transform"]:
                    x = s.read(b).astype(np.float32)
                    if s.nodata is not None and not np.isnan(s.nodata):
                        x[x == s.nodata] = np.nan
                else:
                    x = np.full((prof["height"], prof["width"]), np.nan, np.float32)
                    reproject(s.read(b).astype(np.float32), x, src_transform=s.transform, src_crs=s.crs, dst_transform=prof["transform"],
                              dst_crs=prof["crs"], resampling=Resampling.average, src_nodata=s.nodata, dst_nodata=np.nan)
                if opt == "db":
                    with np.errstate(divide="ignore", invalid="ignore"):
                        x = np.where(x > 0, 10 * np.log10(x), np.nan).astype(np.float32)
                out.append(x); names.append(f"{Path(path).stem}[{b}]{'dB' if opt == 'db' else ''}")
    return out, names, prof


def _argv_globbed():
    """Windows cmd/PowerShell do not expand *.h5; do it here (a pattern that matches nothing is kept as typed)."""
    import glob as _g
    out = []
    for x in sys.argv[1:]:
        if not x.startswith("-") and ("*" in x or "?" in x):
            m = sorted(_g.glob(x)); out += m if m else [x]
        else:
            out.append(x)
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--a", nargs="+", required=True); ap.add_argument("--b", nargs="+", required=True)
    ap.add_argument("--mask", help="optional uint8 map on any grid: pixels with these codes are dropped (e.g. water.tif)")
    ap.add_argument("--mask-codes", default="255")
    ap.add_argument("--out", required=True)
    a = ap.parse_args(_argv_globbed())
    A, na, prof = load(a.a, None)
    B, nb, _ = load(a.b, prof)
    ok = np.all(np.isfinite(np.stack(A + B)), 0)
    if a.mask:
        m = np.full(ok.shape, 255, np.float32)
        with rasterio.open(a.mask) as s:
            reproject(s.read(1).astype(np.float32), m, src_transform=s.transform, src_crs=s.crs, dst_transform=prof["transform"],
                      dst_crs=prof["crs"], resampling=Resampling.nearest)
        ok &= ~np.isin(m, [float(c) for c in a.mask_codes.split(",")])
    o = Path(a.out); o.mkdir(parents=True, exist_ok=True)
    px = abs(prof["transform"].a * prof["transform"].e) / 1e6
    for name, arrs in (("A", A), ("B", B), ("AB", A + B)):
        st = np.stack([np.where(ok, x, np.nan) for x in arrs]).astype(np.float32)
        p = prof.copy(); p.update(count=len(arrs), dtype="float32", nodata=np.nan, compress="deflate", tiled=True, blockxsize=256, blockysize=256)
        with rasterio.open(o / f"{name}.tif", "w", **p) as d:
            d.write(st)
    (o / "bands.txt").write_text("A: " + ", ".join(na) + "\nB: " + ", ".join(nb) + f"\ncommon valid: {ok.sum() * px:,.2f} km2 ({ok.sum() * px / 0.004046856:,.0f} acres)\n", encoding="utf-8")
    print((o / "bands.txt").read_text())


if __name__ == "__main__":
    main()
