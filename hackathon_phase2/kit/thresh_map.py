#!/usr/bin/env python3
"""One-band threshold map (forest from HV, built-up from double bounce, crops from RVI ...) plus agreement with a class reference.

  python thresh_map.py LAYER.tif [--band 1] [--db] [--thr otsu|ki|<value>] [--above] [--mask water.tif --mask-codes 1,2,255]
                       [--ref worldcover_on_grid.tif --ref-classes "10:1;20,30,40,50,60,90,95:0"] [--name forest] [--out pol_out]

Output: <name>.tif (1 = class, 0 = not, 255 = no data), <name>.png, <name>.json (threshold, area km2 + acres, agreement).
The reference must already be on the same grid (use nisar_pol.py refgrid). Reference codes not listed in --ref-classes are not scored.
"""
import sys
import argparse, json
from pathlib import Path
import numpy as np
import rasterio
for _s in (sys.stdout, sys.stderr):  # Windows: pipes and redirects default to cp1252, which cannot print some signs
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:  # noqa: BLE001
        pass

ACRE = 0.004046856


def otsu(x, bins=256):
    h, e = np.histogram(x, bins=bins); c = (e[:-1] + e[1:]) / 2; h = h.astype(float)
    w0 = np.cumsum(h); w1 = w0[-1] - w0; m = np.cumsum(h * c)
    mu0 = m / np.maximum(w0, 1); mu1 = (m[-1] - m) / np.maximum(w1, 1)
    return float(c[np.argmax(w0 * w1 * (mu0 - mu1) ** 2)])


def ki(x, bins=256):
    h, e = np.histogram(x, bins=bins); c = (e[:-1] + e[1:]) / 2; p = h / h.sum()
    best, t = np.inf, c[bins // 2]
    for i in range(2, bins - 2):
        p0, p1 = p[:i].sum(), p[i:].sum()
        if p0 < 1e-4 or p1 < 1e-4:
            continue
        m0 = (p[:i] * c[:i]).sum() / p0; m1 = (p[i:] * c[i:]).sum() / p1
        s0 = np.sqrt((p[:i] * (c[:i] - m0) ** 2).sum() / p0); s1 = np.sqrt((p[i:] * (c[i:] - m1) ** 2).sum() / p1)
        if s0 <= 0 or s1 <= 0:
            continue
        j = 1 + 2 * (p0 * np.log(s0) + p1 * np.log(s1)) - 2 * (p0 * np.log(p0) + p1 * np.log(p1))
        if j < best:
            best, t = j, c[i]
    return float(t)


def parse_map(s):
    out = {}
    for part in s.split(";"):
        k, v = part.split(":")
        for code in k.split(","):
            out[int(float(code))] = int(v)
    return out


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
    ap.add_argument("layer"); ap.add_argument("--band", type=int, default=1)
    ap.add_argument("--db", action="store_true", help="layer is linear power: threshold in dB")
    ap.add_argument("--thr", default="otsu"); ap.add_argument("--above", action="store_true", help="class = above the threshold")
    ap.add_argument("--mask"); ap.add_argument("--mask-codes", default="1,2,255", help="mask values to leave out (default water, sea, no data)")
    ap.add_argument("--ref"); ap.add_argument("--ref-classes")
    ap.add_argument("--name", default="thresh"); ap.add_argument("--out", default="pol_out")
    a = ap.parse_args(_argv_globbed())
    with rasterio.open(a.layer) as s:
        x = s.read(a.band).astype(np.float64); prof = s.profile
    px = abs(prof["transform"].a * prof["transform"].e) / 1e6
    if a.db:
        x = 10 * np.log10(np.where(x > 0, x, np.nan))
    valid = np.isfinite(x)
    if a.mask:
        m = rasterio.open(a.mask).read(1)
        valid &= ~np.isin(m, [int(c) for c in a.mask_codes.split(",")])
    v = x[valid]
    lo, hi = np.percentile(v, [0.5, 99.5]); v = v[(v >= lo) & (v <= hi)]
    t = otsu(v) if a.thr == "otsu" else ki(v) if a.thr == "ki" else float(a.thr)
    cls = (x > t) if a.above else (x < t)
    outm = np.where(valid, cls.astype(np.uint8), 255).astype(np.uint8)
    o = Path(a.out); o.mkdir(parents=True, exist_ok=True)
    p2 = prof.copy(); p2.update(count=1, dtype="uint8", nodata=255, compress="deflate")
    with rasterio.open(o / f"{a.name}.tif", "w", **p2) as d:
        d.write(outm, 1)
    km2 = float(cls[valid].sum() * px); vk = float(valid.sum() * px)
    res = {"layer": a.layer, "band": a.band, "db": a.db, "rule": f"{'>' if a.above else '<'} {t:.3f}", "threshold_method": a.thr,
           "threshold": t, "class_km2": round(km2, 2), "class_acres": round(km2 / ACRE), "valid_km2": round(vk, 2),
           "valid_acres": round(vk / ACRE), "share": round(km2 / vk, 4) if vk else None}
    print(f"threshold {t:.3f} ({a.thr}), class {'above' if a.above else 'below'}: {km2:,.2f} km2 ({km2 / ACRE:,.0f} acres) "
          f"of {vk:,.2f} km2 valid ({100 * km2 / max(vk, 1e-9):.1f} %)")
    if a.ref:
        r = rasterio.open(a.ref).read(1)
        rm = parse_map(a.ref_classes) if a.ref_classes else {1: 1, 0: 0}
        ref = np.full(r.shape, 255, np.uint8)
        for k, val in rm.items():
            ref[r == k] = val
        ok = valid & (ref != 255)
        mm, tt = cls[ok], ref[ok] == 1
        tp = int((mm & tt).sum()); fp = int((mm & ~tt).sum()); fn = int((~mm & tt).sum()); tn = int((~mm & ~tt).sum())
        n = tp + fp + fn + tn; oa = (tp + tn) / n
        pe = ((tp + fp) * (tp + fn) + (fn + tn) * (fp + tn)) / n ** 2
        res["agreement"] = {"reference": a.ref, "ref_classes": a.ref_classes, "scored_km2": round(n * px, 2),
                            "scored_acres": round(n * px / ACRE), "precision": tp / max(1, tp + fp), "recall": tp / max(1, tp + fn),
                            "f1": 2 * tp / max(1, 2 * tp + fp + fn), "overall_agreement": oa, "kappa": (oa - pe) / (1 - pe) if pe < 1 else None}
        g = res["agreement"]
        print(f"agreement on {g['scored_km2']:,.2f} km2: precision {g['precision']:.3f} recall {g['recall']:.3f} F1 {g['f1']:.3f} "
              f"overall {oa:.3f} kappa {g['kappa']:.3f}")
    json.dump(res, open(o / f"{a.name}.json", "w"), indent=1)
    try:
        import matplotlib; matplotlib.use("Agg"); import matplotlib.pyplot as plt
        from matplotlib.colors import ListedColormap
        show = np.where(outm == 255, np.nan, outm.astype(float))
        st = max(1, max(show.shape) // 1600)
        plt.figure(figsize=(8, 8)); plt.imshow(show[::st, ::st], cmap=ListedColormap(["#d9d4c7", "#2f6b3a"]), vmin=0, vmax=1, interpolation="nearest")
        plt.title(f"{a.name}: {km2:,.2f} km² ({km2 / ACRE:,.0f} ac)"); plt.axis("off"); plt.tight_layout()
        plt.savefig(o / f"{a.name}.png", dpi=110); plt.close()
    except Exception as e:  # noqa: BLE001
        print("no picture:", e)
    print("->", o / f"{a.name}.tif")


if __name__ == "__main__":
    main()
