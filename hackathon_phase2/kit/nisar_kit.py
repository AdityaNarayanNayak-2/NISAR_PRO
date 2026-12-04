#!/usr/bin/env python3
"""NISAR hackathon kit: quick, honest tools for ANY NISAR HDF5 file. Works on Windows and Linux.

Needs: numpy, h5py, scipy, matplotlib (pip install numpy h5py scipy matplotlib).
Optional: rasterio (GeoTIFF output). Without it the kit writes .npy + .json (grid info) instead.

Commands (python nisar_kit.py <command> -h for all options):
  info   FILE [FILE...]            what is in the file: product, band, dates, track/frame, layers, grid, area
  look   FILE                      multilooked picture in dB (PNG + GeoTIFF), any 2-D layer
  water  FILE                      water mask from one date: dark pixels (fixed dB or Otsu), area km2 + acres
  change BEFORE AFTER              two dates: stable water, new water (seed + grow), water loss, areas, 4-panel figure
  score  MAP.tif REF.tif           precision, recall, F1, IoU of two masks on the same grid (or REF reprojected)
  engine BEFORE AFTER              prints the NISAR Pro engine command for the same pair (faster, the validated method)

Common options: --pol HH (or HV, VV, ...), --looks 8 (8 x 8 -> 80 m from 10 m), --center LAT,LON --km 20 (crop),
--out folder. Every area is printed in km2 AND acres (1 acre = 0.004046856 km2).
"""
import argparse
import json
import math
import os
import sys
import time
from pathlib import Path

import numpy as np
for _s in (sys.stdout, sys.stderr):  # Windows: pipes and redirects default to cp1252, which cannot print some signs
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:  # noqa: BLE001
        pass

ACRE_KM2 = 0.004046856


def need(mod):
    try:
        return __import__(mod)
    except ImportError:
        sys.exit(f"Missing Python package '{mod}'. Install: pip install {mod}")


h5py = need("h5py")


def area_txt(km2):
    return f"{km2:,.2f} km2 ({km2 / ACRE_KM2:,.0f} acres)"


def s(v):
    """HDF5 value -> plain text/number."""
    if isinstance(v, bytes):
        return v.decode(errors="replace")
    if isinstance(v, np.ndarray):
        if v.dtype.kind == "S":
            return [x.decode(errors="replace") for x in v.ravel()]
        return v.tolist() if v.size < 8 else f"array{v.shape}"
    if isinstance(v, np.generic):
        return v.item()
    return v


# ---------------------------------------------------------------- lat/lon <-> UTM (WGS84)
def ll_to_utm(lat, lon, epsg):
    zone, south = epsg % 100, (epsg // 100) == 327
    a, f, k0 = 6378137.0, 1 / 298.257223563, 0.9996
    e2 = f * (2 - f)
    ep2 = e2 / (1 - e2)
    lon0 = math.radians((zone - 1) * 6 - 180 + 3)
    phi, lam = math.radians(lat), math.radians(lon)
    n = a / math.sqrt(1 - e2 * math.sin(phi) ** 2)
    t, c = math.tan(phi) ** 2, ep2 * math.cos(phi) ** 2
    A = math.cos(phi) * (lam - lon0)
    m = a * ((1 - e2 / 4 - 3 * e2 ** 2 / 64 - 5 * e2 ** 3 / 256) * phi
             - (3 * e2 / 8 + 3 * e2 ** 2 / 32 + 45 * e2 ** 3 / 1024) * math.sin(2 * phi)
             + (15 * e2 ** 2 / 256 + 45 * e2 ** 3 / 1024) * math.sin(4 * phi)
             - (35 * e2 ** 3 / 3072) * math.sin(6 * phi))
    x = k0 * n * (A + (1 - t + c) * A ** 3 / 6 + (5 - 18 * t + t * t + 72 * c - 58 * ep2) * A ** 5 / 120) + 500000
    y = k0 * (m + n * math.tan(phi) * (A * A / 2 + (5 - t + 9 * c + 4 * c * c) * A ** 4 / 24
                                        + (61 - 58 * t + t * t + 600 * c - 330 * ep2) * A ** 6 / 720))
    return x, (y + 10000000 if south else y)


# ---------------------------------------------------------------- finding layers
def science_root(h):
    sci = h["science"]
    band = next(k for k in sci.keys() if k.endswith("SAR"))     # LSAR or SSAR
    return band, sci[band]


def product_group(h):
    band, root = science_root(h)
    prod = next((k for k in root.keys() if k not in ("identification",)), None)
    return band, prod, root[prod] if prod else None


def find_layer(h, pol=None, dataset=None, freq="A"):
    """Returns (dataset, grid group). pol HH -> HHHH (GCOV) or HH (GSLC). dataset = full HDF5 path."""
    if dataset:
        d = h[dataset]
        return d, d.parent
    band, prod, g = product_group(h)
    grids = g.get("grids") if g is not None else None
    if grids is None:
        sys.exit(f"No 'grids' in {prod}. Use --dataset /science/.../name (see 'info').")
    fg = grids[f"frequency{freq}"]
    pol = (pol or "HH").upper()
    for name in (pol + pol if len(pol) == 2 else pol, pol):
        if name in fg:
            return fg[name], fg
    sys.exit(f"Layer {pol} not in frequency{freq}. Present: {', '.join(k for k in fg if fg[k].ndim == 2)}")


def grid_info(grp, shape):
    """Geo info of a grid group: EPSG, x/y of the top-left corner, spacing (metres)."""
    try:
        x, y = grp["xCoordinates"], grp["yCoordinates"]
        dx = float(grp["xCoordinateSpacing"][()]) if "xCoordinateSpacing" in grp else float(x[1] - x[0])
        dy = float(grp["yCoordinateSpacing"][()]) if "yCoordinateSpacing" in grp else float(y[1] - y[0])
        epsg = int(grp["projection"][()]) if "projection" in grp else None
        return {"epsg": epsg, "x0": float(x[0]) - dx / 2, "y0": float(y[0]) - dy / 2, "dx": dx, "dy": dy,
                "rows": shape[0], "cols": shape[1]}
    except Exception:
        return None


# ---------------------------------------------------------------- reading (multilook, in strips)
def read_ml(path, pol="HH", looks=8, center=None, km=None, dataset=None, freq="A", min_valid=0.5):
    """Average looks x looks pixels into one, reading strips so memory stays small.
    Returns (power array float32 with NaN = no data, geo dict, meta dict)."""
    h = h5py.File(path, "r")
    d, grp = find_layer(h, pol, dataset, freq)
    if d.ndim != 2:
        sys.exit(f"{d.name} is not 2-D")
    rows, cols = d.shape
    power = dataset is None or d.dtype.kind == "c"
    geo = grid_info(grp, d.shape)
    r0, r1, c0, c1 = 0, rows, 0, cols
    if center and km and geo and geo["epsg"] and geo["epsg"] // 100 in (326, 327):
        lat, lon = center
        x, y = ll_to_utm(lat, lon, geo["epsg"])
        cc = int((x - geo["x0"]) / geo["dx"])
        rr = int((y - geo["y0"]) / geo["dy"])
        half_c = int(km * 500 / abs(geo["dx"]))
        half_r = int(km * 500 / abs(geo["dy"]))
        r0, r1 = max(rr - half_r, 0), min(rr + half_r, rows)
        c0, c1 = max(cc - half_c, 0), min(cc + half_c, cols)
        if r1 <= r0 or c1 <= c0:
            sys.exit(f"Centre {lat}, {lon} is outside this scene.")
    elif center and km:
        print("Note: crop needs a UTM grid; reading the whole layer.")
    L = max(int(looks), 1)
    r0, c0 = r0 // L * L, c0 // L * L                                 # stay on the scene's L x L lattice
    r1 = r0 + (r1 - r0) // L * L
    c1 = c0 + (c1 - c0) // L * L
    out = np.full(((r1 - r0) // L, (c1 - c0) // L), np.nan, np.float32)
    chunk = (d.chunks[0] if d.chunks else 512)
    step = max(chunk, L) * max(1, 2048 // max(chunk, L))
    step = step // L * L or L
    t = time.time()
    for a in range(r0, r1, step):
        b = min(a + step, r1)
        blk = d[a:b, c0:c1]
        if np.iscomplexobj(blk):
            blk = (np.abs(blk) ** 2).astype(np.float32)          # GSLC etc.: power
        blk = blk.astype(np.float32, copy=False)
        bad = ~np.isfinite(blk)
        if power:
            bad |= blk <= 1e-4                                     # below -40 dB = no data (as the engine)
        blk[bad] = np.nan
        v = blk.reshape((b - a) // L, L, (c1 - c0) // L, L)
        n = np.isfinite(v).sum(axis=(1, 3))
        with np.errstate(invalid="ignore", divide="ignore"):
            m = np.nansum(v, axis=(1, 3)) / n
        m[n < min_valid * L * L] = np.nan
        out[(a - r0) // L:(b - r0) // L] = m
    g2 = None
    if geo:
        g2 = dict(geo)
        g2.update(x0=geo["x0"] + c0 * geo["dx"], y0=geo["y0"] + r0 * geo["dy"], dx=geo["dx"] * L, dy=geo["dy"] * L,
                  rows=out.shape[0], cols=out.shape[1])
    meta = {"file": Path(path).name, "layer": d.name, "looks": L, "window_rows": [r0, r1], "window_cols": [c0, c1],
            "read_seconds": round(time.time() - t, 1)}
    h.close()
    return out, g2, meta


def to_db(p):
    with np.errstate(divide="ignore", invalid="ignore"):
        return (10 * np.log10(p)).astype(np.float32)


def pixel_km2(geo):
    return abs(geo["dx"] * geo["dy"]) / 1e6 if geo else float("nan")


# ---------------------------------------------------------------- image helpers
def median3(a):
    """3 x 3 median filter that keeps NaN as no data."""
    need("scipy")
    nd = __import__("scipy.ndimage", fromlist=["ndimage"])
    bad = ~np.isfinite(a)
    fill = np.where(bad, np.nanmedian(a), a)
    m = nd.median_filter(fill, size=3, mode="nearest").astype(np.float32)
    m[bad] = np.nan
    return m


def cut_edge(valid, px):
    """Drop pixels closer than px to no data (scene edge looks falsely dark). Chessboard distance, as the engine."""
    if px <= 0:
        return valid
    if valid.all() or not valid.any():
        return valid
    nd = __import__("scipy.ndimage", fromlist=["ndimage"])
    pad = np.pad(valid, px + 1, constant_values=True)               # a crop border is not a scene edge
    dist = nd.distance_transform_cdt(pad, metric="chessboard")[px + 1:-px - 1, px + 1:-px - 1]
    return valid & (dist > px)


def otsu(values, bins=256):
    v = values[np.isfinite(values)]
    if v.size < 100:
        return float("nan")
    lo, hi = np.percentile(v, [0.5, 99.5])
    hist, edges = np.histogram(np.clip(v, lo, hi), bins=bins, range=(lo, hi))
    c = (edges[:-1] + edges[1:]) / 2
    w = np.cumsum(hist)
    mu = np.cumsum(hist * c)
    wt, mt = w[-1], mu[-1]
    with np.errstate(divide="ignore", invalid="ignore"):
        sb = (mt * w - mu * wt) ** 2 / (w * (wt - w))
    return float(c[np.nanargmax(sb[:-1])])


def clean_mask(mask, min_pixels):
    nd = __import__("scipy.ndimage", fromlist=["ndimage"])
    m = nd.binary_opening(mask, structure=np.ones((3, 3), bool))
    lab, n = nd.label(m, structure=np.ones((3, 3), int))
    if n:
        sizes = np.bincount(lab.ravel())
        keep = sizes >= min_pixels
        keep[0] = False
        m = keep[lab]
    return m


def grow(seed, cand):
    """Seed + grow (hysteresis): keep candidate groups that touch a seed pixel (8-neighbours)."""
    nd = __import__("scipy.ndimage", fromlist=["ndimage"])
    lab, n = nd.label(cand | seed, structure=np.ones((3, 3), int))
    has_seed = np.zeros(n + 1, bool)
    has_seed[np.unique(lab[seed])] = True
    has_seed[0] = False
    return has_seed[lab]


def save_png(path, arr, cmap="gray", vmin=None, vmax=None, title=None):
    plt = need_plt()
    v = arr[np.isfinite(arr)]
    if vmin is None and v.size:
        vmin, vmax = np.percentile(v, [2, 98])
    fig, ax = plt.subplots(figsize=(8, 8 * arr.shape[0] / max(arr.shape[1], 1)), dpi=150)
    im = ax.imshow(np.ma.masked_invalid(arr), cmap=cmap, vmin=vmin, vmax=vmax, interpolation="nearest")
    ax.set_axis_off()
    if title:
        ax.set_title(title, fontsize=10)
    fig.colorbar(im, ax=ax, fraction=0.03, pad=0.01)
    fig.savefig(path, bbox_inches="tight")
    plt.close(fig)


def need_plt():
    mpl = need("matplotlib")
    mpl.use("Agg")
    import matplotlib.pyplot as plt
    return plt


def save_raster(path_noext, arr, geo, nodata=None):
    """GeoTIFF if rasterio is installed, else .npy + .json with the grid."""
    try:
        import rasterio
        from rasterio.transform import from_origin
        prof = dict(driver="GTiff", height=arr.shape[0], width=arr.shape[1], count=1, dtype=str(arr.dtype),
                    compress="deflate", tiled=True)
        if geo and geo.get("epsg"):
            prof.update(crs=f"EPSG:{geo['epsg']}", transform=from_origin(geo["x0"], geo["y0"], geo["dx"], -geo["dy"]))
        if nodata is not None:
            prof["nodata"] = nodata
        with rasterio.open(str(path_noext) + ".tif", "w", **prof) as f:
            f.write(arr, 1)
        return str(path_noext) + ".tif"
    except ImportError:
        np.save(str(path_noext) + ".npy", arr)
        Path(str(path_noext) + ".json").write_text(json.dumps(geo, indent=1), encoding="utf-8")
        return str(path_noext) + ".npy"


def outdir(a, name):
    p = Path(a.out or "kit_out") / name
    p.mkdir(parents=True, exist_ok=True)
    return p


def parse_center(a):
    if not a.center:
        return None
    lat, lon = (float(x) for x in a.center.split(","))
    return lat, lon


# ---------------------------------------------------------------- commands
def cmd_info(a):
    for f in a.files:
        print("=" * 100)
        print(f"{f}  ({os.path.getsize(f) / 1e9:.2f} GB)")
        h = h5py.File(f, "r")
        try:
            band, root = science_root(h)
        except Exception:
            print("Not a NISAR science file. Top level:", list(h.keys()))
            continue
        idn = root.get("identification")
        if idn is not None:
            keep = ("productType", "productLevel", "radarBand", "trackNumber", "frameNumber", "orbitPassDirection",
                    "lookDirection", "zeroDopplerStartTime", "zeroDopplerEndTime", "listOfFrequencies",
                    "processingType", "productVersion", "granuleId", "isGeocoded", "isFullFrame")
            for k in keep:
                if k in idn:
                    print(f"  {k:24s} {s(idn[k][()])}")
            if "boundingPolygon" in idn:
                wkt = s(idn["boundingPolygon"][()])
                nums = [float(x) for x in wkt.replace("(", " ").replace(")", " ").replace(",", " ").split()
                        if x.replace(".", "").replace("-", "").isdigit()]
                if len(nums) >= 4:
                    xs, ys = nums[0::2], nums[1::2]
                    if len(nums) % 3 == 0 and max(abs(v) for v in nums[2::3]) > 90:
                        xs, ys = nums[0::3], nums[1::3]
                    print(f"  {'lon range':24s} {min(xs):.3f} .. {max(xs):.3f}")
                    print(f"  {'lat range':24s} {min(ys):.3f} .. {max(ys):.3f}")
        print("  layers (2-D):")

        def v(name, o):
            if isinstance(o, h5py.Dataset) and o.ndim == 2 and "metadata" not in name:
                print(f"    /{name:70s} {o.shape} {o.dtype}")
        h.visititems(v)
        try:
            d, g = find_layer(h, "HH")
            gi = grid_info(g, d.shape)
            if gi:
                km2 = abs(gi["dx"] * gi["dy"]) * gi["rows"] * gi["cols"] / 1e6
                print(f"  grid: EPSG {gi['epsg']}, {abs(gi['dx']):g} m pixels, {gi['rows']} x {gi['cols']}, "
                      f"bounding box {area_txt(km2)}")
                if "listOfCovarianceTerms" in g:
                    print(f"  covariance terms: {s(g['listOfCovarianceTerms'][()])}")
                if "listOfPolarizations" in g:
                    print(f"  polarizations: {s(g['listOfPolarizations'][()])}")
        except SystemExit:
            pass
        h.close()


def cmd_look(a):
    p, geo, meta = read_ml(a.file, a.pol, a.looks, parse_center(a), a.km, a.dataset, a.freq)
    db = to_db(p) if not a.linear else p
    o = outdir(a, Path(a.file).stem[:60] + f"_{a.pol}")
    save_png(o / "look.png", db, title=f"{meta['file'][:60]}\n{meta['layer']}  {'dB' if not a.linear else ''}")
    r = save_raster(o / "look_db", db, geo, nodata=float("nan"))
    v = db[np.isfinite(db)]
    print(f"Read {meta['layer']} in {meta['read_seconds']} s -> grid {db.shape}, {abs(geo['dx']) if geo else '?'} m")
    if v.size:
        print(f"Valid pixels {v.size:,}  ({area_txt(v.size * pixel_km2(geo))})")
        print(f"dB percentiles 2/50/98: {np.percentile(v, 2):.2f} / {np.percentile(v, 50):.2f} / {np.percentile(v, 98):.2f}")
        print(f"Otsu threshold: {otsu(v):.2f} dB")
    print(f"Wrote {o / 'look.png'} and {r}")
    (o / "look.json").write_text(json.dumps({**meta, "geo": geo}, indent=1), encoding="utf-8")


def cmd_water(a):
    p, geo, meta = read_ml(a.file, a.pol, a.looks, parse_center(a), a.km)
    db = median3(to_db(p))
    db[~cut_edge(np.isfinite(db), a.edge)] = np.nan
    thr = otsu(db) if a.thr == "otsu" else float(a.thr)
    w = np.isfinite(db) & (db < thr)
    w = clean_mask(w, a.min_pixels)
    pk = pixel_km2(geo)
    valid = np.isfinite(db).sum()
    o = outdir(a, Path(a.file).stem[:60] + f"_water_{a.pol}")
    out = np.where(np.isfinite(db), w.astype(np.uint8), 255).astype(np.uint8)
    r = save_raster(o / "water", out, geo, nodata=255)
    plt = need_plt()
    fig, ax = plt.subplots(1, 2, figsize=(14, 7), dpi=130)
    v = db[np.isfinite(db)]
    ax[0].imshow(np.ma.masked_invalid(db), cmap="gray", vmin=np.percentile(v, 2), vmax=np.percentile(v, 98))
    ax[0].set_title(f"{a.pol} backscatter (dB)")
    show = np.where(np.isfinite(db), np.where(w, 1.0, 0.0), np.nan)
    ax[1].imshow(np.ma.masked_invalid(show), cmap=need("matplotlib").colors.ListedColormap(["#e4e6e9", "#2f5aa6"]),
                 interpolation="nearest")
    ax[1].set_title(f"Water: dB < {thr:.2f}  ->  {area_txt(w.sum() * pk)}")
    for x in ax:
        x.set_axis_off()
    fig.savefig(o / "water.png", bbox_inches="tight")
    plt.close(fig)
    res = {**meta, "threshold_db": round(thr, 2), "threshold_method": a.thr, "water_km2": round(w.sum() * pk, 2),
           "water_acres": round(w.sum() * pk / ACRE_KM2), "valid_km2": round(valid * pk, 2),
           "valid_acres": round(valid * pk / ACRE_KM2), "pixel_m": abs(geo["dx"]), "geo": geo}
    (o / "water.json").write_text(json.dumps(res, indent=1), encoding="utf-8")
    print(f"Threshold {thr:.2f} dB ({a.thr}).  Water {area_txt(res['water_km2'])} of valid {area_txt(res['valid_km2'])}")
    print(f"Wrote {o / 'water.png'}, {r}, water.json")


def same_grid(g1, g2, s1, s2):
    if not (g1 and g2):
        return s1 == s2
    return (g1["epsg"] == g2["epsg"] and abs(g1["dx"] - g2["dx"]) < 1e-6 and abs(g1["dy"] - g2["dy"]) < 1e-6)


def align(a1, g1, a2, g2):
    """Cut both arrays to their common window (same EPSG and spacing, origins on the same lattice)."""
    if g1 is None or g2 is None:
        r, c = min(a1.shape[0], a2.shape[0]), min(a1.shape[1], a2.shape[1])
        return a1[:r, :c], a2[:r, :c], g1
    ox = round((g2["x0"] - g1["x0"]) / g1["dx"])
    oy = round((g2["y0"] - g1["y0"]) / g1["dy"])
    r0, c0 = max(0, oy), max(0, ox)
    r1 = min(a1.shape[0], oy + a2.shape[0])
    c1 = min(a1.shape[1], ox + a2.shape[1])
    if r1 <= r0 or c1 <= c0:
        sys.exit("The two scenes do not overlap.")
    b1 = a1[r0:r1, c0:c1]
    b2 = a2[r0 - oy:r1 - oy, c0 - ox:c1 - ox]
    g = dict(g1, x0=g1["x0"] + c0 * g1["dx"], y0=g1["y0"] + r0 * g1["dy"], rows=b1.shape[0], cols=b1.shape[1])
    return b1, b2, g


def cmd_change(a):
    c = parse_center(a)
    p1, g1, m1 = read_ml(a.before, a.pol, a.looks, c, a.km)
    p2, g2, m2 = read_ml(a.after, a.pol, a.looks, c, a.km)
    if not same_grid(g1, g2, p1.shape, p2.shape):
        sys.exit("Different grids (EPSG or pixel size). Use the same product type, band and frequency for both dates.")
    b, f, geo = align(to_db(p1), g1, to_db(p2), g2)
    b, f = median3(b), median3(f)
    ok = cut_edge(np.isfinite(b) & np.isfinite(f), a.edge)
    d = np.where(ok, f - b, np.nan)
    stable = ok & (b < a.perm) & (f < a.perm)
    seed = ok & ~stable & (d < a.seed)
    cand = ok & ~stable & (d < a.grow)
    new = clean_mask(grow(seed, cand), a.min_pixels)
    high = new & (d < a.seed)
    med = new & ~high
    loss = ok & (b < a.perm) & ~(f < a.perm) & (d >= 3.0)
    cls = np.zeros(d.shape, np.uint8)
    cls[stable], cls[high], cls[med], cls[loss] = 1, 2, 3, 5
    cls[~ok] = 255
    pk = pixel_km2(geo)
    o = outdir(a, f"change_{Path(a.before).stem[:30]}__{Path(a.after).stem[:30]}_{a.pol}")
    r = save_raster(o / "classes", cls, geo, nodata=255)
    save_raster(o / "change_db", d.astype(np.float32), geo, nodata=float("nan"))
    areas = {k: round(int(v.sum()) * pk, 2) for k, v in
             (("stable_water", stable), ("new_water_high", high), ("new_water_medium", med), ("new_water_total", new),
              ("water_loss", loss), ("valid", ok))}
    res = {"before": m1, "after": m2, "thresholds_db": {"stable_water_below": a.perm, "seed": a.seed, "grow": a.grow,
           "loss_brighter_by": 3.0}, "min_pixels": a.min_pixels, "edge_px": a.edge, "otsu_change_db": round(otsu(d), 2),
           "areas_km2": areas, "areas_acres": {k: round(v / ACRE_KM2) for k, v in areas.items()},
           "pixel_m": abs(geo["dx"]) if geo else None, "geo": geo,
           "note": "Kit method (scipy median, label-based growing). The NISAR Pro engine is the validated reference; "
                   "areas can differ slightly."}
    (o / "change.json").write_text(json.dumps(res, indent=1), encoding="utf-8")
    # 4-panel figure for slides
    plt = need_plt()
    mcol = need("matplotlib").colors
    fig, ax = plt.subplots(1, 4, figsize=(20, 5.6), dpi=130)
    v = np.concatenate([b[np.isfinite(b)], f[np.isfinite(f)]])
    lo, hi = np.percentile(v, [2, 98])
    ax[0].imshow(np.ma.masked_invalid(b), cmap="gray", vmin=lo, vmax=hi); ax[0].set_title("Before (dB)")
    ax[1].imshow(np.ma.masked_invalid(f), cmap="gray", vmin=lo, vmax=hi); ax[1].set_title("After (dB)")
    ax[2].imshow(np.ma.masked_invalid(d), cmap="RdBu", vmin=-8, vmax=8); ax[2].set_title("Change after - before (dB): red = darker")
    rgb = np.full(cls.shape + (3,), 1.0)
    pal = {0: "#e4e6e9", 1: "#2f5aa6", 2: "#3d8df0", 3: "#82b8f4", 5: "#d4892f"}
    for k, col in pal.items():
        rgb[cls == k] = mcol.to_rgb(col)
    ax[3].imshow(rgb, interpolation="nearest"); ax[3].set_title("Classes")
    from matplotlib.patches import Patch
    ax[3].legend(handles=[Patch(color=pal[1], label=f"Stable water {area_txt(areas['stable_water'])}"),
                          Patch(color=pal[2], label=f"New, high {area_txt(areas['new_water_high'])}"),
                          Patch(color=pal[3], label=f"New, medium {area_txt(areas['new_water_medium'])}"),
                          Patch(color=pal[5], label=f"Water loss {area_txt(areas['water_loss'])}")],
                 loc="upper center", bbox_to_anchor=(0.5, -0.01), fontsize=8, ncol=1, frameon=False)
    for x in ax:
        x.set_axis_off()
    fig.savefig(o / "change_4panel.png", bbox_inches="tight")
    plt.close(fig)
    print(f"Grid {d.shape} at {res['pixel_m']} m. Otsu of change: {res['otsu_change_db']} dB (reported, not used).")
    for k in ("stable_water", "new_water_high", "new_water_medium", "new_water_total", "water_loss", "valid"):
        print(f"  {k:18s} {area_txt(areas[k])}")
    print(f"Wrote {o}/change_4panel.png, {r}, change.json")


def cmd_score(a):
    rasterio = need("rasterio")
    from rasterio.warp import reproject, Resampling
    with rasterio.open(a.map) as m:
        mp = m.read(1); prof = m.profile
    with rasterio.open(a.ref) as rf:
        ref = np.full(mp.shape, 255, np.uint8)
        reproject(rf.read(1), ref, src_transform=rf.transform, src_crs=rf.crs, dst_transform=prof["transform"],
                  dst_crs=prof["crs"], resampling=Resampling.nearest, src_nodata=rf.nodata, dst_nodata=255)
    mv = {int(x) for x in a.map_water.split(",")}
    rv = {int(x) for x in a.ref_water.split(",")}
    nod = {255} | ({int(prof["nodata"])} if prof.get("nodata") is not None else set())
    ok = ~np.isin(mp, list(nod)) & (ref != 255)
    pm, pr = np.isin(mp, list(mv)) & ok, np.isin(ref, list(rv)) & ok
    tp, fp, fn = int((pm & pr).sum()), int((pm & ~pr).sum()), int((~pm & pr).sum())
    P = tp / (tp + fp) if tp + fp else float("nan")
    R = tp / (tp + fn) if tp + fn else float("nan")
    F1 = 2 * P * R / (P + R) if P + R else float("nan")
    iou = tp / (tp + fp + fn) if tp + fp + fn else float("nan")
    pk = abs(prof["transform"].a * prof["transform"].e) / 1e6
    print(f"Scored {area_txt(ok.sum() * pk)}:  precision {P:.3f}  recall {R:.3f}  F1 {F1:.3f}  IoU {iou:.3f}")
    print("(agreement with the reference, not accuracy, unless the reference is ground truth)")


def find_engine():
    here = Path(__file__).resolve()
    names = ["sar_science_processor.exe", "sar_science_processor"]
    roots = [Path.home() / "Desktop/sar_analyzer/sar_science_processor/target/release",
             Path(os.environ.get("LOCALAPPDATA", "")) / "Programs/NISAR Pro/sar_science_processor/target/release",
             Path(os.environ.get("ProgramFiles", "")) / "NISAR Pro/sar_science_processor/target/release",
             here.parent]
    for r in roots:
        for n in names:
            if (r / n).exists():
                return r / n
    return None


def cmd_engine(a):
    e = find_engine()
    band = "s" if "_S" in Path(a.after).name[:8] or "SSAR" in Path(a.after).name else "l"
    crop = f"--crop-preset {a.crop}" + (f" --crop-lat {a.center.split(',')[0]} --crop-lon {a.center.split(',')[1]}"
                                        if a.center else "")
    cmd = (f'"{e or "sar_science_processor"}" --mode flood --radar-band {band} {crop} --swath-edge-erosion 40 '
           f'--polarization {a.pol} --method {a.method} --input "{a.after}" --slave "{a.before}" --output "{a.out or "kit_out"}/engine/run"')
    print(cmd)
    if not e:
        print("(engine not found here: install NISAR Pro or build sar_science_processor)")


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
    sub = ap.add_subparsers(dest="cmd", required=True)

    def common(p, crop=True):
        p.add_argument("--pol", default="HH", help="HH, HV, VV, VH (GCOV terms HHHH etc. are found)")
        p.add_argument("--looks", type=int, default=8, help="pixels averaged per side (8: 10 m -> 80 m)")
        p.add_argument("--out", help="output folder (default kit_out)")
        p.add_argument("--edge", type=int, default=40, help="pixels cut next to no data (40 x 80 m = 3.2 km, as the engine)")
        if crop:
            p.add_argument("--center", help="crop centre 'LAT,LON'")
            p.add_argument("--km", type=float, default=20, help="crop size in km (with --center)")

    p = sub.add_parser("info"); p.add_argument("files", nargs="+"); p.set_defaults(fn=cmd_info)
    p = sub.add_parser("look"); p.add_argument("file"); common(p)
    p.add_argument("--dataset", help="any 2-D HDF5 path, e.g. /science/LSAR/GCOV/grids/frequencyA/HVHV")
    p.add_argument("--freq", default="A"); p.add_argument("--linear", action="store_true", help="no dB")
    p.set_defaults(fn=cmd_look)
    p = sub.add_parser("water"); p.add_argument("file"); common(p)
    p.add_argument("--thr", default="-13", help="dB value or 'otsu'"); p.add_argument("--min-pixels", type=int, default=8)
    p.set_defaults(fn=cmd_water)
    p = sub.add_parser("change"); p.add_argument("before"); p.add_argument("after"); common(p)
    p.add_argument("--seed", type=float, default=-5.0); p.add_argument("--grow", type=float, default=-2.5)
    p.add_argument("--perm", type=float, default=-13.0, help="stable water: below this on both dates")
    p.add_argument("--min-pixels", type=int, default=8)
    p.set_defaults(fn=cmd_change)
    p = sub.add_parser("score"); p.add_argument("map"); p.add_argument("ref")
    p.add_argument("--map-water", default="1,2,3", help="class values counted as water in MAP")
    p.add_argument("--ref-water", default="1", help="values counted as water in REF")
    p.set_defaults(fn=cmd_score)
    p = sub.add_parser("engine"); p.add_argument("before"); p.add_argument("after"); common(p, crop=False)
    p.add_argument("--center"); p.add_argument("--crop", default="full"); p.add_argument("--method", default="v1")
    p.set_defaults(fn=cmd_engine)
    a = ap.parse_args(_argv_globbed())
    a.fn(a)


if __name__ == "__main__":
    main()
