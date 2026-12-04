#!/usr/bin/env python3
"""NISAR polarimetry + L/S comparison kit (Phase II, 4 Dec 2026). Windows and Linux, works offline.

Needs: numpy, h5py, scipy, matplotlib, rasterio. Uses the Rust tool nisar_hydro (shipped with NISAR Pro)
to read and multilook layers fast; without it a plain h5py reader is used (slower, same result).

Commands (python nisar_pol.py <command> -h):
  layers  FILE                       every 2-D layer, its type and pixel size, polarisation mode (DP / FP / CP)
  fp      FILE                       quad-pol: Pauli RGB, Freeman-Durden (surface / double / volume),
                                     Cloude-Pottier H / A / alpha and the 8 H-alpha zones, RVI, areas per class
  cp      FILE                       compact-pol (RH/RV): Stokes, m-chi (odd / even / volume), CPR, degree of
                                     polarisation; --from-fp makes the same from a quad-pol file (simulated CP)
  dp      FILE                       dual-pol HH/HV: ratio, dual-pol RVI, 5 k-means classes
  ls      LFILE SFILE                L vs S on the same date: one grid, water in each band and agreement,
                                     backscatter by class, scatter plots, inland vs sea split
  water   FILE                       (--dem accepts a folder: --dem dem) water map (KI / Otsu / fixed dB) with optional DEM hill rule, sea split,
                                     --inc-norm (flatten incidence-angle trend), noise-floor check (NESZ)
  geometry FILE                      incidence angle and noise floor (NESZ) on the map grid
  bodies  WATER.tif                  separate water bodies (reservoirs, lakes, rivers): area, centre, name
  reservoirs OSM.json MAP [MAP...]   water area inside named reservoir outlines, several maps side by side
  classify TIF [TIF...]              unsupervised (k-means) or supervised (Gaussian max. likelihood) classes
  refgrid MAP REF [REF...] -o OUT    any reference raster (WorldCover, JRC water, organisers' map) on our grid
  zonal   POLYGONS MAP [MAP...]      area of each class inside every polygon (districts, AOIs; GeoJSON/KML/shapefile)
  compare MAP_A MAP_B                two water maps on any grids: both / only A / only B (dates, bands, methods)
  vectorize CLASSES.tif --codes 1    GeoJSON polygons (WGS84) with area km2 + acres each (for shapefile-style submission)
  report  FOLDER -o results.md       every result JSON in one markdown file (for the submission)
  score   MAP REF                    confusion matrix, overall accuracy, kappa, per-class precision/recall/F1;
                                     REF may be GeoTIFF, GeoJSON, KML, shapefile (.shp or .zip) or CSV points (lat, lon, label)

Every area is in km2 AND acres (1 acre = 0.004046856 km2). Pixel size default 80 m (looks picked from the file).
Region: --bbox S,W,N,E or --center LAT,LON --km 40 (seconds instead of minutes).
"""
import warnings
import argparse
import csv
import glob
import json
import math
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

import numpy as np

ACRE_KM2 = 0.004046856
HERE = Path(__file__).resolve().parent


def need(mod, pipname=None):
    try:
        return __import__(mod)
    except ImportError:
        sys.exit(f"Missing Python package '{mod}'. Install: pip install {pipname or mod}")


h5py = need("h5py")
rasterio = need("rasterio")
from rasterio.warp import reproject, Resampling  # noqa: E402
for _s in (sys.stdout, sys.stderr):  # Windows: pipes and redirects default to cp1252, which cannot print some signs
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:  # noqa: BLE001
        pass


def area(km2):
    return {"km2": round(float(km2), 2), "acres": round(float(km2) / ACRE_KM2)}


def atxt(km2):
    return f"{km2:,.2f} km² ({km2 / ACRE_KM2:,.0f} acres)"


def log(*a):
    print(*a, flush=True)


# ------------------------------------------------------------------ reading layers
def find_hydro():
    if os.environ.get("NISAR_POL_NO_HYDRO"):
        return None
    cands = [os.environ.get("NISAR_HYDRO", "")]
    w = shutil.which("nisar_hydro") or shutil.which("nisar_hydro.exe")
    cands.append(w or "")
    exe = "nisar_hydro.exe" if os.name == "nt" else "nisar_hydro"
    rel = Path("sar_science_processor/target/release") / exe
    roots = [HERE, HERE.parent, Path.home() / "Desktop/sar_analyzer"]
    if os.name == "nt":
        for env in ("LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"):
            if os.environ.get(env):
                roots += [Path(os.environ[env]) / "Programs/NISAR Pro", Path(os.environ[env]) / "NISAR Pro"]
    for r in roots:
        cands += [str(r / exe), str(r / rel)]
    for c in cands:
        if c and Path(c).is_file():
            return c
    return None


HYDRO = None


def h5_info(path):
    """band, mode, grids {freq: {layer: (shape, dtype, spacing_m)}}, meta."""
    out = {"file": Path(path).name, "grids": {}}
    with h5py.File(path, "r") as h:
        sci = h["science"]
        band = [k for k in sci.keys() if k.endswith("SAR")][0]
        out["band"] = band[0]
        prod = [k for k in sci[band].keys() if k not in ("identification",)]
        prod = [p for p in prod if isinstance(sci[band][p], h5py.Group) and "grids" in sci[band][p]]
        p = prod[0] if prod else None
        out["product"] = p
        ident = sci[band].get("identification")
        meta = {}
        if ident is not None:
            for k in ("trackNumber", "frameNumber", "orbitPassDirection", "zeroDopplerStartTime", "granuleId",
                      "productVersion", "lookDirection"):
                if k in ident:
                    v = ident[k][()]
                    meta[k] = v.decode() if isinstance(v, bytes) else (v.item() if hasattr(v, "item") else v)
        out["meta"] = meta
        if p:
            g = sci[band][p]["grids"]
            for f in g:
                fg = g[f]
                layers = {}
                dx = None
                if "xCoordinateSpacing" in fg:
                    dx = float(abs(fg["xCoordinateSpacing"][()]))
                for k, d in fg.items():
                    if isinstance(d, h5py.Dataset) and d.ndim == 2:
                        layers[k] = {"shape": list(d.shape), "dtype": str(d.dtype)}
                pols = fg.get("listOfPolarizations")
                pl = [x.decode() if isinstance(x, bytes) else str(x) for x in pols[()]] if pols is not None else []
                epsg = None
                if "projection" in fg:
                    epsg = int(np.array(fg["projection"][()]).item())
                out["grids"][f] = {"layers": layers, "spacing_m": dx, "polarizations": pl, "epsg": epsg}
    cov = set(out["grids"].get("frequencyA", {}).get("layers", {}))
    if {"HHHH", "HVHV", "VVVV", "HHVV"} <= cov:
        out["mode"] = "FP"
    elif any(k.startswith("R") or k.startswith("L") for k in cov if len(k) == 4 and k[0] in "RL"):
        out["mode"] = "CP"
    elif {"HHHH", "HVHV"} <= cov or {"VVVV", "VHVH"} <= cov:
        out["mode"] = "DP"
    else:
        out["mode"] = "SP"
    return out


def looks_for(info, freq="frequencyA", target=80.0):
    dx = info["grids"][freq]["spacing_m"] or 10.0
    return max(1, int(round(target / dx)))


def region_args(a):
    r = []
    if getattr(a, "bbox", None):
        r += ["--bbox", a.bbox]
    elif getattr(a, "center", None):
        r += ["--center", a.center, "--km", str(a.km)]
    return r


def read_layer(path, layer, part, looks, a, cache, freq="A", resample=None):
    """Multilooked layer (block mean) as (array float32, profile). part: power (diag), re, im."""
    tag = f"{Path(path).stem[:40]}_{freq}_{layer}_{part}_{looks}"
    if getattr(a, "bbox", None):
        tag += "_b" + re.sub(r"[^0-9]", "", a.bbox)[:24]
    elif getattr(a, "center", None):
        tag += "_c" + re.sub(r"[^0-9]", "", a.center)[:16] + f"k{a.km}"
    tif = Path(cache) / (tag + ".tif")
    if not tif.exists():
        Path(cache).mkdir(parents=True, exist_ok=True)
        t = time.time()
        if HYDRO:
            od = Path(cache) / ("_x_" + tag)
            cmd = [HYDRO, "export", str(path), "--dataset", layer, "--freq", freq, "--part",
                   part if part in ("re", "im", "abs", "phase") else "power", "--scale", "raw", "--looks", str(looks), "--edge", "0",
                   "--out", str(od)] + region_args(a) + (["--resample", resample] if resample else [])
            r = subprocess.run(cmd, capture_output=True, text=True)
            got = sorted(od.glob("*.tif"))
            if r.returncode != 0 or not got:
                sys.exit(f"nisar_hydro export failed for {layer}:\n{r.stdout[-800:]}\n{r.stderr[-800:]}")
            shutil.move(str(got[0]), tif)
            shutil.rmtree(od, ignore_errors=True)
        else:
            py_export(path, layer, part, looks, tif, freq, resample, a)
        log(f"  read {layer} {part} ({time.time() - t:.1f} s)")
    with rasterio.open(tif) as s:
        arr = s.read(1).astype(np.float32)
        prof = s.profile
    return arr, prof


def nisar_valid(path, looks, a, shape):
    """True where the NISAR `mask` layer says the pixel is usable (not 0 = partially focused, not 255 = outside swath)."""
    if getattr(a, "no_mask", False):
        return np.ones(shape, bool)
    try:
        m, _ = read_layer(path, "mask", "raw", looks, a, cache_dir(a), resample="mode")
    except SystemExit:
        log("  (no mask layer; not applied)")
        return np.ones(shape, bool)
    if m.shape != shape:
        return np.ones(shape, bool)
    return np.isfinite(m) & (m != 0) & (m != 255)


def py_window(x, y, epsg, looks, a):
    """Crop window (row0, col0, rows, cols) in full-res pixels, snapped to the looks lattice (same rule as nisar_hydro)."""
    R, C = len(y), len(x)
    if a is None or not (getattr(a, "bbox", None) or getattr(a, "center", None)):
        return 0, 0, R, C
    from rasterio.warp import transform as wtrans
    dx, dy = float(x[1] - x[0]), float(y[0] - y[1])
    xul, yul = float(x[0]) - dx / 2, float(y[0]) + dy / 2
    if getattr(a, "bbox", None):
        s_, w_, n_, e_ = [float(v) for v in a.bbox.split(",")]
        xs, ys = wtrans("EPSG:4326", f"EPSG:{epsg}", [w_, e_, w_, e_], [s_, s_, n_, n_])
        x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
    else:
        lat, lon = [float(v) for v in a.center.split(",")]
        (cx,), (cy,) = wtrans("EPSG:4326", f"EPSG:{epsg}", [lon], [lat])
        h_ = float(a.km) * 500.0
        x0, x1, y0, y1 = cx - h_, cx + h_, cy - h_, cy + h_
    x0, x1 = max(x0, xul), min(x1, xul + C * dx)
    y1, y0 = min(y1, yul), max(y0, yul - R * dy)
    up = lambda v: -(-max(0, int(np.ceil(v - 1e-6))) // looks) * looks
    c0, r0 = up((x0 - xul) / dx), up((yul - y1) / dy)
    c1, r1 = int(np.floor((x1 - xul) / dx + 1e-6)), int(np.floor((yul - y0) / dy + 1e-6))
    if c1 - c0 < looks or r1 - r0 < looks:
        sys.exit("the crop does not overlap this file (or is smaller than one output pixel)")
    return r0, c0, r1 - r0, c1 - c0


def py_export(path, layer, part, looks, tif, freq="A", resample=None, a=None):
    with h5py.File(path, "r") as h:
        band = [k for k in h["science"].keys() if k.endswith("SAR")][0]
        g = h["science"][band]["GCOV"]["grids"][f"frequency{freq}"]
        d = g[layer]
        x = g["xCoordinates"][()]
        y = g["yCoordinates"][()]
        epsg = int(np.array(g["projection"][()]).item())
        wr0, wc0, R, C = py_window(x, y, epsg, looks, a)
        x, y = x[wc0:], y[wr0:]
        orr, oc = R // looks, C // looks
        out = np.full((orr, oc), np.nan, np.float32)
        step = looks * max(1, 512 // looks)
        for r0 in range(0, orr * looks, step):
            r1 = min(r0 + step, orr * looks)
            blk = d[wr0 + r0:wr0 + r1, wc0: wc0 + oc * looks]
            if np.iscomplexobj(blk):
                v = {"re": blk.real, "im": blk.imag, "power": np.abs(blk) ** 2}[part]
            else:
                v = blk
            v = v.astype(np.float32)
            v[~np.isfinite(v)] = np.nan
            if part == "power" and resample != "mode":
                v[v <= 0] = np.nan
            n = (r1 - r0) // looks
            if resample == "mode":
                out[r0 // looks: r0 // looks + n] = v[looks // 2::looks, looks // 2: oc * looks: looks][:n]
                continue
            v = v.reshape(n, looks, oc, looks)
            cnt = np.isfinite(v).sum(axis=(1, 3))
            with np.errstate(invalid="ignore"), warnings.catch_warnings():
                warnings.simplefilter("ignore", RuntimeWarning)
                m = np.nanmean(v, axis=(1, 3))
            m[cnt < (looks * looks + 1) // 2] = np.nan
            out[r0 // looks: r0 // looks + n] = m
    dx = float(x[1] - x[0])
    dy = float(y[1] - y[0])
    from rasterio.transform import Affine
    tr = Affine(dx * looks, 0, float(x[0]) - dx / 2, 0, dy * looks, float(y[0]) - dy / 2)
    with rasterio.open(tif, "w", driver="GTiff", width=oc, height=orr, count=1, dtype="float32", crs=f"EPSG:{epsg}",
                       transform=tr, nodata=np.nan, compress="deflate") as s:
        s.write(out, 1)


def save_tif(path, arr, prof, dtype=None, nodata=None, count=1):
    p = dict(prof)
    p.update(driver="GTiff", dtype=dtype or str(arr.dtype), count=count, compress="deflate", tiled=False)
    p.pop("blockxsize", None); p.pop("blockysize", None)
    if nodata is not None:
        p["nodata"] = nodata
    with rasterio.open(path, "w", **p) as s:
        if count == 1:
            s.write(arr, 1)
        else:
            s.write(arr)


def plt():
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as p
    return p


def stretch(x, lo=2, hi=98):
    v = x[np.isfinite(x)]
    if v.size == 0:
        return np.zeros_like(x)
    a, b = np.percentile(v, [lo, hi])
    return np.clip((x - a) / (b - a + 1e-12), 0, 1)


def save_rgb(path, r, g, b, title=None, legend=None, db=True):
    P = plt()
    valid = np.isfinite(r) & np.isfinite(g) & np.isfinite(b)
    ch = []
    for c in (r, g, b):
        c = np.where(valid, c, np.nan)
        if db:
            pos = c[valid & (c > 0)]
            floor = np.percentile(pos, 1) if pos.size else 1e-6
            c = 10 * np.log10(np.where(valid, np.maximum(c, floor), np.nan))
        ch.append(stretch(c))
    rgb = np.dstack(ch + [valid.astype(float)])
    rgb[~valid] = 0
    fig = P.figure(figsize=(9, 9), dpi=150)
    ax = fig.add_axes([0, 0.04, 1, 0.92])
    ax.imshow(rgb, interpolation="nearest")
    ax.axis("off")
    if title:
        fig.suptitle(title, fontsize=10)
    if legend:
        fig.text(0.5, 0.01, legend, ha="center", fontsize=8)
    fig.savefig(path)
    P.close(fig)


def save_img(path, arr, cmap="viridis", vmin=None, vmax=None, title=None, cbar=None):
    P = plt()
    fig, ax = P.subplots(figsize=(9, 8.5), dpi=150)
    im = ax.imshow(np.ma.masked_invalid(arr), cmap=cmap, vmin=vmin, vmax=vmax, interpolation="nearest")
    ax.axis("off")
    if cbar:
        fig.colorbar(im, ax=ax, fraction=0.035, label=cbar)
    if title:
        ax.set_title(title, fontsize=10)
    fig.tight_layout()
    fig.savefig(path)
    P.close(fig)


def save_classes(path, cls, names, colors, title, px_km2, nodata=255):
    P = plt()
    from matplotlib.colors import ListedColormap
    from matplotlib.patches import Patch
    k = len(names)
    cm = ListedColormap(colors[:k])
    m = np.ma.masked_where(cls == nodata, cls)
    fig, ax = P.subplots(figsize=(9, 9), dpi=150)
    ax.imshow(m, cmap=cm, vmin=0.5, vmax=k + 0.5, interpolation="nearest")
    ax.axis("off")
    ax.set_title(title, fontsize=10)
    hs = [Patch(color=colors[i], label=f"{names[i]}  {(cls == i + 1).sum() * px_km2:,.0f} km²") for i in range(k)]
    ax.legend(handles=hs, loc="lower left", fontsize=7, framealpha=0.85)
    fig.tight_layout()
    fig.savefig(path)
    P.close(fig)


def px_area(prof):
    t = prof["transform"]
    return abs(t.a * t.e) / 1e6


def out_dir(a, name):
    o = Path(a.out or "pol_out") / name
    o.mkdir(parents=True, exist_ok=True)
    return o


def cache_dir(a):
    return Path(a.cache or (Path(a.out or "pol_out") / "_layers"))


def write_json(path, obj):
    with open(path, "w", encoding="utf-8") as f:
        json.dump(obj, f, indent=1, default=lambda o: o.item() if hasattr(o, "item") else str(o))


# ------------------------------------------------------------------ layers
MET_KEYS = ("product", "frequen", "band", "polari", "track", "frame", "orbit", "pass", "direction", "date", "time", "incidence",
            "spacing", "pixel", "line", "crs", "epsg", "projection", "utm", "image", "prod", "ll", "lr", "ul", "ur", "size", "look")


def show_met(path):
    """Print the useful lines of an organiser .met file, whatever its format (key=value, key: value, XML, JSON)."""
    txt = Path(path).read_text(errors="replace")
    log(f"━━ {Path(path).name} (metadata file, {len(txt):,} characters)")
    rows = []
    for m in re.finditer(r"<([A-Za-z_][\w.:-]*)[^>]*>([^<]{1,200})</\1>", txt):          # XML
        rows.append((m.group(1), m.group(2).strip()))
    if not rows:
        for line in txt.splitlines():
            m = re.match(r"\s*\"?([A-Za-z_][\w .()/-]{0,60}?)\"?\s*[:=]\s*(.+?)\s*,?$", line)
            if m:
                rows.append((m.group(1).strip(), m.group(2).strip().strip('"')))
    keep = [(k, v) for k, v in rows if any(w in k.lower() for w in MET_KEYS)] or rows
    for k, v in keep[:120]:
        log(f"  {k:34} {v[:120]}")
    if not rows:
        log(txt[:3000])


def cmd_layers(a):
    for f in a.files:
        if not f.lower().endswith((".h5", ".hdf5", ".he5")):
            show_met(f)
            continue
        for side in (Path(f).with_suffix(".met"), Path(str(f) + ".met")):
            if side.exists():
                show_met(side)
        i = h5_info(f)
        log(f"━━ {i['file']}")
        log(f"band {i['band']}  product {i['product']}  mode {i['mode']}  {json.dumps(i['meta'])}")
        for fr, g in i["grids"].items():
            log(f"  {fr}: spacing {g['spacing_m']} m, EPSG {g['epsg']}, polarisations {g['polarizations']}")
            for k, v in g["layers"].items():
                log(f"     {k:28} {v['shape'][0]}x{v['shape'][1]} {v['dtype']}")
        log(f"  looks for 80 m: {looks_for(i)}")
        try:
            for line in h5_extra_meta(f):
                log("  " + line)
        except Exception as e:  # noqa: BLE001
            log(f"  (extra metadata not read: {e})")


def wkt_points(wkt):
    """(lon, lat) of every vertex in a WKT POLYGON/MULTIPOLYGON, 2-D or 3-D, with or without the Z keyword."""
    pts = []
    for grp in re.findall(r"\(([^()]+)\)", wkt):
        for v in grp.split(","):
            xy = v.split()
            if len(xy) >= 2:
                pts.append((float(xy[0]), float(xy[1])))
    return pts


def h5_extra_meta(path):
    """Acquisition time (UTC and IST), footprint box, backscatter convention and processing flags, as text lines."""
    import datetime as _dt
    lines = []
    with h5py.File(path, "r") as h:
        band = [k for k in h["science"].keys() if k.endswith("SAR")][0]
        ident = h["science"][band]["identification"]
        dec = lambda v: v.decode() if isinstance(v, bytes) else (v.item() if hasattr(v, "item") else v)
        t0 = dec(ident["zeroDopplerStartTime"][()]) if "zeroDopplerStartTime" in ident else None
        t1 = dec(ident["zeroDopplerEndTime"][()]) if "zeroDopplerEndTime" in ident else None
        if t0:
            u = _dt.datetime.fromisoformat(t0[:19])
            ist = u + _dt.timedelta(hours=5, minutes=30)
            lines.append(f"time: {t0[:19]} to {str(t1)[:19]} UTC = {ist:%Y-%m-%d %H:%M:%S} IST (zero-Doppler, UTC in the product)")
        if "boundingPolygon" in ident:
            wkt = dec(ident["boundingPolygon"][()])
            pts = wkt_points(wkt)
            lo = [p[0] for p in pts]; la = [p[1] for p in pts]
            lines.append(f"footprint (boundingPolygon): lon {min(lo):.3f} to {max(lo):.3f} E, lat {min(la):.3f} to {max(la):.3f} N"
                         "  <- radar image footprint (like the .met Image* corners)")
        try:  # map grid corners = the geocoded product boundary (like the .met Prod* corners)
            from rasterio.warp import transform as wtrans
            gg = h["science"][band]["GCOV"]["grids"]
            fq = sorted(k for k in gg.keys() if k.startswith("frequency"))[0]
            xs_, ys_ = gg[fq]["xCoordinates"], gg[fq]["yCoordinates"]
            dx_, dy_ = float(xs_[1] - xs_[0]), float(ys_[1] - ys_[0])
            xa, xb = float(xs_[0]) - dx_ / 2, float(xs_[-1]) + dx_ / 2
            ya, yb = float(ys_[0]) - dy_ / 2, float(ys_[-1]) + dy_ / 2
            ep = int(np.array(gg[fq]["projection"][()]).item())
            lon_, lat_ = wtrans(f"EPSG:{ep}", "EPSG:4326", [xa, xb, xa, xb], [ya, ya, yb, yb])
            nm = ("UL", "UR", "LL", "LR")
            lines.append("product grid corners (EPSG:%d, like the .met Prod* corners): " % ep +
                         ", ".join(f"{n} {la_:.4f}N {lo_:.4f}E" for n, la_, lo_ in zip(nm, lat_, lon_)))
        except Exception as e:  # noqa: BLE001
            lines.append(f"product grid corners: not read ({e})")
        for k in ("absoluteOrbitNumber", "processingDateTime", "processingCenter", "isJointObservation", "hasInputDataException"):
            if k in ident:
                lines.append(f"{k}: {dec(ident[k][()])}")
        prods = [k for k in h["science"][band].keys() if k != "identification"]
        for pr in prods:
            par = f"science/{band}/{pr}/metadata/processingInformation/parameters"
            if par not in h:
                continue
            pp = h[par]
            flags = {k: dec(pp[k][()]) for k in pp if isinstance(pp[k], h5py.Dataset) and pp[k].size == 1 and k != "runConfigurationContents"}
            if "rtc" in pp:
                r = pp["rtc"]
                for k in ("inputBackscatterNormalizationConvention", "outputBackscatterNormalizationConvention", "outputBackscatterExpressionConvention"):
                    if k in r:
                        flags["rtc." + k] = dec(r[k][()])
            on = [k for k, v in flags.items() if str(v) == "True"]
            off = [k for k, v in flags.items() if str(v) == "False"]
            rest = {k: v for k, v in flags.items() if k not in on and k not in off}
            lines.append(f"backscatter: {rest.get('rtc.outputBackscatterNormalizationConvention', '?')} "
                         f"({rest.get('rtc.outputBackscatterExpressionConvention', '?')}), input {rest.get('rtc.inputBackscatterNormalizationConvention', '?')}")
            lines.append("applied: " + ", ".join(on))
            lines.append("NOT applied: " + ", ".join(off))
            rc = pp["runConfigurationContents"][()] if "runConfigurationContents" in pp else None
            if rc is not None:
                rc = dec(rc)
                m = re.search(r"mantissa_nbits:\s*(\d+)", rc)
                if m:
                    lines.append(f"stored with {m.group(1)} mantissa bits (lossy rounding of float32, normal for NISAR GCOV)")
            break
    return lines


# ------------------------------------------------------------------ quad-pol
def fp_cov(path, a, need_vh=False):
    """C3 for k_L = [HH, sqrt2 HV, VV] (HV, or (HV+VH)/2 with --sym), phase-calibrated unless --no-phase-cal.

    Phase calibration (channel phase imbalance, e.g. provisional products): the HH-VV phase of calm water
    (surface scattering) should be 0 and the HV-VH phase of any reciprocal target should be 0.
    With S'_pq = S_pq exp(i(r_p + t_q)):  phi(HH VV*) = (rH-rV)+(tH-tV),  phi(HV VH*) = (rV-rH)+(tH-tV).
    So rH-rV = (phi13 - phiX)/2, tH-tV = (phi13 + phiX)/2, and HH HV* carries rH-rV, HV VV* carries tH-tV."""
    info = h5_info(path)
    L = a.looks or looks_for(info)
    cache = cache_dir(a)
    g = lambda lay, part="power": read_layer(path, lay, part, L, a, cache)
    hh, prof = g("HHHH"); vv, _ = g("VVVV"); hv, _ = g("HVHV")
    c12 = g("HHHV", "re")[0] + 1j * g("HHHV", "im")[0]
    c13 = g("HHVV", "re")[0] + 1j * g("HHVV", "im")[0]
    c23 = g("HVVV", "re")[0] + 1j * g("HVVV", "im")[0]
    cx = g("HVVH", "re")[0] + 1j * g("HVVH", "im")[0]
    vh = g("VHVH")[0]
    valid = np.isfinite(hh) & np.isfinite(hv) & np.isfinite(vv) & (hh > 0) & (hv > 0) & (vv > 0) & (vh > 0)
    for z in (c12, c13, c23, cx):
        valid &= np.isfinite(z)
    valid &= nisar_valid(path, L, a, hh.shape)
    cal = {"applied": False}
    if not getattr(a, "no_phase_cal", False):
        with np.errstate(invalid="ignore", divide="ignore"):
            rho13 = c13 / np.sqrt(hh * vv)
            rhox = cx / np.sqrt(hv * vh)
        db = 10 * np.log10(np.where(valid, hh, np.nan))
        calm = valid & (db < np.nanpercentile(db, 10)) & (np.abs(rho13) > 0.6)
        if getattr(a, "water_ref", None):
            with rasterio.open(a.water_ref) as s:
                w = np.full(hh.shape, 255, np.uint8)
                reproject(s.read(1), w, src_transform=s.transform, src_crs=s.crs, dst_transform=prof["transform"],
                          dst_crs=prof["crs"], resampling=Resampling.nearest, src_nodata=255, dst_nodata=255)
            calm = valid & np.isin(w, (1, 2)) & (np.abs(rho13) > 0.5)
        bright = valid & (hv > np.nanpercentile(hv[valid], 50))
        if calm.sum() > 100:
            p13 = float(np.angle(np.nansum(rho13[calm])))
            px_ = float(np.angle(np.nansum(rhox[bright])))
            dr, dt = (p13 - px_) / 2, (p13 + px_) / 2
            c13 = c13 * np.exp(-1j * p13)
            c12 = c12 * np.exp(-1j * dr)
            c23 = c23 * np.exp(-1j * dt)
            cx = cx * np.exp(-1j * px_)
            cal = {"applied": True, "calm_water_pixels": int(calm.sum()),
                   "hh_vv_phase_deg_measured": math.degrees(p13), "hh_vv_coherence_calm": float(np.abs(np.nanmean(rho13[calm]))),
                   "hv_vh_phase_deg_measured": math.degrees(px_), "hv_vh_coherence": float(np.abs(np.nanmean(rhox[bright]))),
                   "receive_phase_rH_minus_rV_deg": math.degrees(dr), "transmit_phase_tH_minus_tV_deg": math.degrees(dt),
                   "how": "calm water = darkest 10 % HH with |rho_HHVV| > 0.6" if not getattr(a, "water_ref", None) else "water pixels of --water-ref"}
            log(f"  phase calibration: HH-VV {math.degrees(p13):+.1f} deg on {int(calm.sum()):,} calm-water pixels "
                f"(coherence {cal['hh_vv_coherence_calm']:.2f}), HV-VH {math.degrees(px_):+.1f} deg -> removed")
        else:
            log("  phase calibration skipped: not enough calm-water pixels")
    extra = {}
    if a.sym or need_vh:
        # NISAR names: first letter = transmit. HH VH* = (tH+rH)-(tV+rH) = tH-tV ; VH VV* = (tV+rH)-(tV+rV) = rH-rV
        a12 = g("HHVH", "re")[0] + 1j * g("HHVH", "im")[0]
        a23 = g("VHVV", "re")[0] + 1j * g("VHVV", "im")[0]
        if cal["applied"]:
            a12 = a12 * np.exp(-1j * math.radians(cal["transmit_phase_tH_minus_tV_deg"]))
            a23 = a23 * np.exp(-1j * math.radians(cal["receive_phase_rH_minus_rV_deg"]))
        extra = {"vh": vh, "hhvh": a12.astype(np.complex64), "vhvv": a23.astype(np.complex64), "hvvh": cx.astype(np.complex64),
                 "hv_raw": hv, "hhhv": c12.astype(np.complex64), "hvvv": c23.astype(np.complex64)}
    if a.sym:
        hv = (hv + vh + 2 * cx.real) / 4
        c12, c23 = (c12 + extra["hhvh"]) / 2, (c23 + extra["vhvv"]) / 2
    C = {"hh": hh, "hv": hv, "vv": vv, "c12": c12.astype(np.complex64), "c13": c13.astype(np.complex64),
         "c23": c23.astype(np.complex64), "cal": cal, **extra}
    return C, valid, prof, info, L


def freeman_durden(hh, hv, vv, c13):
    """Freeman & Durden 1998 three-component model. Inputs <|HH|^2>, <|HV|^2>, <|VV|^2>, <HH VV*>."""
    fv = 3.0 * hv
    A = hh - fv
    B = vv - fv
    Cc = c13 - fv / 3.0
    Pv = 8.0 * hv
    Ps = np.zeros_like(hh); Pd = np.zeros_like(hh)
    with np.errstate(invalid="ignore", divide="ignore"):
        surf = Cc.real >= 0
        num = A * B - np.abs(Cc) ** 2
        fd = num / (A + B + 2 * Cc.real)       # surface dominant: alpha = -1
        fs = num / (A + B - 2 * Cc.real)       # double dominant: beta = +1
        Ps = np.where(surf, A + B - 2 * fd, 2 * fs)
        Pd = np.where(surf, 2 * fd, A + B - 2 * fs)
    span = hh + 2 * hv + vv
    bad = (A <= 0) | (B <= 0) | ~np.isfinite(Ps) | ~np.isfinite(Pd)
    Ps = np.where(bad, 0, np.clip(Ps, 0, None))
    Pd = np.where(bad, 0, np.clip(Pd, 0, None))
    Pv = np.where(bad, span, Pv)
    return Ps, Pd, Pv, span


def h_a_alpha(C, valid, rows=256):
    """Cloude-Pottier from T3 (Pauli). Returns H, A, alpha (deg), T11, T22, T33, lambda1."""
    hh, hv, vv, c12, c13, c23 = C["hh"], C["hv"], C["vv"], C["c12"], C["c13"], C["c23"]
    R, Cn = hh.shape
    H = np.full((R, Cn), np.nan, np.float32); A = H.copy(); AL = H.copy(); L1 = H.copy()
    s2 = math.sqrt(2)
    U = np.array([[1, 0, 1], [1, 0, -1], [0, s2, 0]], complex) / s2
    for r0 in range(0, R, rows):
        sl = slice(r0, min(R, r0 + rows))
        m = valid[sl]
        if not m.any():
            continue
        n = m.sum()
        Cm = np.zeros((n, 3, 3), complex)
        Cm[:, 0, 0] = hh[sl][m]; Cm[:, 1, 1] = 2 * hv[sl][m]; Cm[:, 2, 2] = vv[sl][m]
        Cm[:, 0, 1] = s2 * c12[sl][m]; Cm[:, 0, 2] = c13[sl][m]; Cm[:, 1, 2] = s2 * c23[sl][m]
        Cm[:, 1, 0] = np.conj(Cm[:, 0, 1]); Cm[:, 2, 0] = np.conj(Cm[:, 0, 2]); Cm[:, 2, 1] = np.conj(Cm[:, 1, 2])
        T = U @ Cm @ U.conj().T
        w, v = np.linalg.eigh(T)              # ascending
        w = np.clip(w[:, ::-1], 0, None); v = v[:, :, ::-1]
        tot = w.sum(1, keepdims=True) + 1e-30
        p = w / tot
        with np.errstate(divide="ignore", invalid="ignore"):
            ent = -np.nansum(np.where(p > 0, p * np.log(p) / np.log(3), 0), axis=1)
            ani = (w[:, 1] - w[:, 2]) / (w[:, 1] + w[:, 2] + 1e-30)
        alp = np.degrees(np.arccos(np.clip(np.abs(v[:, 0, :]), 0, 1)))
        al = (p * alp).sum(1)
        for arr, val in ((H, ent), (A, ani), (AL, al), (L1, w[:, 0])):
            blk = arr[sl]; blk[m] = val; arr[sl] = blk
    return H, A, AL, L1


H_ALPHA_ZONES = [  # (name, Hmin, Hmax, amin, amax) Cloude & Pottier 1997
    ("Z1 high entropy multiple", 0.9, 1.01, 55, 91),
    ("Z2 high entropy vegetation", 0.9, 1.01, 40, 55),
    ("Z3 high entropy surface (not feasible)", 0.9, 1.01, -1, 40),
    ("Z4 medium entropy multiple", 0.5, 0.9, 50, 91),
    ("Z5 medium entropy vegetation", 0.5, 0.9, 40, 50),
    ("Z6 medium entropy surface", 0.5, 0.9, -1, 40),
    ("Z7 low entropy multiple (dihedral)", -0.01, 0.5, 47.5, 91),
    ("Z8 low entropy dipole", -0.01, 0.5, 42.5, 47.5),
    ("Z9 low entropy surface", -0.01, 0.5, -1, 42.5),
]
ZONE_COLORS = ["#7f1d1d", "#166534", "#9ca3af", "#dc2626", "#22c55e", "#a16207", "#f97316", "#facc15", "#1d4ed8"]


def cmd_fp(a):
    C, valid, prof, info, L = fp_cov(a.file, a)
    o = out_dir(a, Path(a.file).stem[:48] + "_fp")
    px = px_area(prof)
    hh, hv, vv = C["hh"], C["hv"], C["vv"]
    log(f"quad-pol, {L} looks -> {prof['transform'].a:.0f} m pixels, valid {atxt(valid.sum() * px)}")
    nan = lambda x: np.where(valid, x, np.nan).astype(np.float32)
    # Pauli
    t11 = (hh + vv + 2 * C["c13"].real) / 2
    t22 = (hh + vv - 2 * C["c13"].real) / 2
    t33 = 2 * hv
    save_rgb(o / "pauli_rgb.png", nan(t22), nan(t33), nan(t11),
             title=f"Pauli RGB  {info['band']}-band {info['meta'].get('zeroDopplerStartTime', '')[:10]}",
             legend="red |HH−VV|² double bounce (buildings, trunks)   green 2|HV|² volume (forest, crops)   blue |HH+VV|² surface (water, bare soil)")
    save_tif(o / "pauli_t11_t22_t33.tif", np.stack([nan(t11), nan(t22), nan(t33)]), prof, "float32", np.nan, 3)
    # Freeman-Durden
    Ps, Pd, Pv, span = freeman_durden(hh, hv, vv, C["c13"])
    save_rgb(o / "freeman_durden_rgb.png", nan(Pd), nan(Pv), nan(Ps),
             title="Freeman-Durden: red double bounce, green volume, blue surface",
             legend="Freeman & Durden 1998 three-component model on the multilooked covariance")
    save_tif(o / "freeman_durden_ps_pd_pv.tif", np.stack([nan(Ps), nan(Pd), nan(Pv)]), prof, "float32", np.nan, 3)
    dom = np.full(hh.shape, 255, np.uint8)
    st = np.stack([Ps, Pd, Pv])
    dom[valid] = (np.argmax(st[:, valid], axis=0) + 1).astype(np.uint8)
    # H/A/alpha
    log("  H / A / alpha (eigen-decomposition per pixel)...")
    t = time.time()
    H, A, AL, L1 = h_a_alpha(C, valid)
    log(f"  done in {time.time() - t:.1f} s")
    save_tif(o / "entropy_anisotropy_alpha.tif", np.stack([H, A, AL]), prof, "float32", np.nan, 3)
    save_img(o / "entropy.png", H, "magma", 0, 1, "Entropy H (0 = one scattering type, 1 = random)", "H")
    save_img(o / "alpha.png", AL, "twilight_shifted", 0, 90, "Mean alpha angle (0 surface, 45 volume/dipole, 90 double bounce)", "degrees")
    save_img(o / "anisotropy.png", A, "cividis", 0, 1, "Anisotropy A", "A")
    zone = np.full(hh.shape, 255, np.uint8)
    for i, (_, h0, h1, a0, a1) in enumerate(H_ALPHA_ZONES):
        zone[valid & (H >= h0) & (H < h1) & (AL >= a0) & (AL < a1)] = i + 1
    save_tif(o / "h_alpha_zones.tif", zone, prof, "uint8", 255)
    save_classes(o / "h_alpha_zones.png", zone, [z[0] for z in H_ALPHA_ZONES], ZONE_COLORS,
                 "Cloude-Pottier H-alpha zones (unsupervised)", px)
    # H-alpha plane plot
    P = plt()
    fig, ax = P.subplots(figsize=(6.5, 5), dpi=150)
    hv_ = H[valid][::7]; av_ = AL[valid][::7]
    ax.hist2d(hv_, av_, bins=[200, 180], range=[[0, 1], [0, 90]], cmap="Greys", norm=__import__("matplotlib").colors.LogNorm())
    for x in (0.5, 0.9):
        ax.axvline(x, color="#b91c1c", lw=0.8)
    for (x0, x1, y) in ((0, 0.5, 42.5), (0, 0.5, 47.5), (0.5, 0.9, 40), (0.5, 0.9, 50), (0.9, 1, 40), (0.9, 1, 55)):
        ax.plot([x0, x1], [y, y], color="#b91c1c", lw=0.8)
    ax.set_xlabel("Entropy H"); ax.set_ylabel("alpha (deg)"); ax.set_title("H-alpha plane (every 7th valid pixel)")
    fig.tight_layout(); fig.savefig(o / "h_alpha_plane.png"); P.close(fig)
    # RVI (quad): 8 HV / (HH + VV + 2 HV)
    rvi = nan(8 * hv / (hh + vv + 2 * hv))
    save_img(o / "rvi.png", rvi, "YlGn", 0, 1.2, "Radar Vegetation Index 8HV/(HH+VV+2HV)", "RVI")
    save_tif(o / "rvi.tif", rvi, prof, "float32", np.nan)
    save_tif(o / "freeman_durden_dominant.tif", dom, prof, "uint8", 255)
    save_classes(o / "freeman_durden_dominant.png", dom, ["surface", "double bounce", "volume"],
                 ["#2563eb", "#dc2626", "#16a34a"], "Dominant Freeman-Durden mechanism", px)

    def stats(x):
        v = x[valid & np.isfinite(x)]
        return {"p10": float(np.percentile(v, 10)), "median": float(np.median(v)), "p90": float(np.percentile(v, 90))}
    res = {"file": Path(a.file).name, "band": info["band"], "date": info["meta"].get("zeroDopplerStartTime", "")[:10],
           "track": info["meta"].get("trackNumber"), "frame": info["meta"].get("frameNumber"),
           "looks": L, "pixel_m": prof["transform"].a, "valid": area(valid.sum() * px), "symmetrised_hv": bool(a.sym),
           "freeman_durden_share_of_power": {k: float(np.nansum(np.where(valid, x, 0)) / np.nansum(np.where(valid, span, 0)))
                                             for k, x in (("surface", Ps), ("double", Pd), ("volume", Pv))},
           "freeman_durden_dominant": {n: area((dom == i + 1).sum() * px) for i, n in enumerate(["surface", "double", "volume"])},
           "h_alpha_zones": {z[0]: area((zone == i + 1).sum() * px) for i, z in enumerate(H_ALPHA_ZONES)},
           "entropy": stats(H), "alpha_deg": stats(AL), "anisotropy": stats(A), "rvi": stats(rvi),
           "hh_vv_correlation_median": float(np.median((C["c13"].real / np.sqrt(hh * vv))[valid])),
           "phase_calibration": C["cal"],
           "note": "Unsupervised scattering decompositions; class names describe the scattering model, not checked land cover."}
    write_json(o / "fp_summary.json", res)
    log(json.dumps({k: res[k] for k in ("valid", "freeman_durden_dominant", "freeman_durden_share_of_power")}, indent=1))
    log("H-alpha zones:")
    for k, v in res["h_alpha_zones"].items():
        log(f"  {k:42} {atxt(v['km2'])}")
    log(f"outputs in {o}")


# ------------------------------------------------------------------ compact-pol
def cp_from_fp(a):
    """Simulated compact-pol (right-circular transmit, H and V receive) from a quad-pol covariance.
    NISAR channel names: first letter = transmit, second = receive. Transmit (H - iV)/sqrt2:
      E_H = (S_HH - i S_VH)/sqrt2,  E_V = (S_HV - i S_VV)/sqrt2   (exact, no reciprocity needed)."""
    C, valid, prof, info, L = fp_cov(a.file, a, need_vh=True)
    hh, hv, vv, vh = C["hh"], C["hv_raw"], C["vv"], C["vh"]
    hhvh, hhvv, hvvv, vhvv, hvvh, hhhv = C["hhvh"], C["c13"], C["hvvv"], C["vhvv"], C["hvvh"], C["hhhv"]
    ehh = (hh + vh - 2 * hhvh.imag) / 2                       # <|E_H|^2>
    evv = (hv + vv - 2 * hvvv.imag) / 2                       # <|E_V|^2>
    # <E_H E_V*> = [<HH HV*> + i<HH VV*> - i<VH HV*> + <VH VV*>]/2 ; <VH HV*> = conj(<HV VH*>)
    ehv = (hhhv + 1j * hhvv - 1j * np.conj(hvvh) + vhvv) / 2
    return ehh, evv, ehv, valid, prof, info, L


def cp_layers(path, a):
    info = h5_info(path)
    lay = info["grids"]["frequencyA"]["layers"]
    names = list(lay)
    co = [k for k in names if len(k) == 4 and k[:2] == k[2:] and k[0] in "RL"]
    cx = [k for k in names if len(k) == 4 and k[0] in "RL" and k[:2] != k[2:]]
    if len(co) < 2 or not cx:
        sys.exit(f"Not a compact-pol GCOV (layers: {names}). Use --from-fp for a quad-pol file.")
    hk = [k for k in co if k[1] == "H"][0]
    vk = [k for k in co if k[1] == "V"][0]
    xk = cx[0]
    L = a.looks or looks_for(info)
    cache = cache_dir(a)
    ehh, prof = read_layer(path, hk, "power", L, a, cache)
    evv, _ = read_layer(path, vk, "power", L, a, cache)
    xr, _ = read_layer(path, xk, "re", L, a, cache)
    xi, _ = read_layer(path, xk, "im", L, a, cache)
    ehv = xr + 1j * xi
    if xk[1] == "V":       # stored as <E_V E_H*>
        ehv = np.conj(ehv)
    valid = np.isfinite(ehh) & np.isfinite(evv) & np.isfinite(ehv) & (ehh > 0) & (evv > 0)
    valid &= nisar_valid(path, L, a, ehh.shape)
    log(f"compact-pol layers: {hk}, {vk}, {xk}")
    return ehh, evv, ehv, valid, prof, info, L


def cmd_cp(a):
    if a.from_fp:
        ehh, evv, ehv, valid, prof, info, L = cp_from_fp(a)
        kind = "simulated from quad-pol"
    else:
        ehh, evv, ehv, valid, prof, info, L = cp_layers(a.file, a)
        kind = "compact-pol product"
    o = out_dir(a, Path(a.file).stem[:48] + ("_cpsim" if a.from_fp else "_cp"))
    px = px_area(prof)
    # Receive-phase check: over calm water the return is (almost) purely circular, so arg<E_H E_V*> = +-90 deg.
    cpcal = {"applied": False}
    with np.errstate(invalid="ignore", divide="ignore"):
        rho = ehv / np.sqrt(ehh * evv)
        db0 = 10 * np.log10(np.where(valid, ehh + evv, np.nan))
    calm = valid & (db0 < np.nanpercentile(db0[valid], 10)) & (np.abs(rho) > 0.6)
    if calm.sum() > 100:
        d = math.degrees(float(np.angle(np.nansum(rho[calm] / np.abs(rho[calm])))))
        target = 90.0 if d >= 0 else -90.0
        off = d - target
        cpcal = {"calm_water_pixels": int(calm.sum()), "hv_phase_deg_measured": d, "expected_deg": target,
                 "offset_deg": off, "coherence": float(np.abs(np.nanmean(rho[calm]))), "applied": False}
        if not getattr(a, "no_phase_cal", False) and abs(off) > 2:
            ehv = ehv * np.exp(-1j * math.radians(off))
            cpcal["applied"] = True
        log(f"  compact-pol phase check: arg<E_H E_V*> on calm water {d:+.1f} deg (expected {target:+.0f}), "
            f"offset {off:+.1f} deg, coherence {cpcal['coherence']:.2f}" + (" -> removed" if cpcal["applied"] else ""))
    S0 = ehh + evv
    S1 = ehh - evv
    S2 = 2 * ehv.real
    S3 = -2 * ehv.imag
    with np.errstate(invalid="ignore", divide="ignore"):
        m = np.clip(np.sqrt(S1 ** 2 + S2 ** 2 + S3 ** 2) / S0, 0, 1)
    # Which circular sense is "opposite" (odd bounce)? Decide on the darkest, most polarised pixels
    # (open water / calm sea: surface scattering) instead of trusting a sign convention.
    db = 10 * np.log10(np.where(S0 > 0, S0, np.nan))
    ref = valid & np.isfinite(db) & (db < np.nanpercentile(db[valid], 10)) & (m > 0.5)
    if a.water_ref:
        with rasterio.open(a.water_ref) as s:
            w = np.full(S0.shape, 255, np.uint8)
            reproject(s.read(1), w, src_transform=s.transform, src_crs=s.crs, dst_transform=prof["transform"],
                      dst_crs=prof["crs"], resampling=Resampling.nearest, src_nodata=255, dst_nodata=255)
        ref = valid & (w == 1) & (m > 0.3)
    sgn = float(np.sign(np.nanmedian(S3[ref]))) if ref.any() else 1.0
    sgn = sgn or 1.0
    oc = (S0 + sgn * S3) / 2          # opposite sense to transmit (odd bounce)
    sc = (S0 - sgn * S3) / 2          # same sense (even bounce, volume)
    with np.errstate(invalid="ignore", divide="ignore"):
        sin2chi = np.clip(sgn * S3 / (m * S0), -1, 1)
        cpr = sc / oc
        delta = np.degrees(np.arctan2(S3, S2))
    odd = m * S0 * (1 + sin2chi) / 2
    even = m * S0 * (1 - sin2chi) / 2
    vol = S0 * (1 - m)
    nan = lambda x: np.where(valid, x, np.nan).astype(np.float32)
    title = f"m-chi ({kind}) {info['band']}-band {info['meta'].get('zeroDopplerStartTime', '')[:10]}"
    save_rgb(o / "m_chi_rgb.png", nan(even), nan(vol), nan(odd), title=title,
             legend="red even bounce (buildings, trunk-ground)   green random volume (canopy)   blue odd bounce (water, soil); Raney 2012")
    save_tif(o / "m_chi_odd_even_vol.tif", np.stack([nan(odd), nan(even), nan(vol)]), prof, "float32", np.nan, 3)
    save_tif(o / "stokes_s0_s1_s2_s3.tif", np.stack([nan(S0), nan(S1), nan(S2), nan(S3)]), prof, "float32", np.nan, 4)
    save_tif(o / "degree_of_polarisation_m.tif", nan(m), prof, "float32", np.nan)
    save_tif(o / "cpr.tif", nan(cpr), prof, "float32", np.nan)
    save_img(o / "degree_of_polarisation.png", nan(m), "magma", 0, 1, "Degree of polarisation m", "m")
    save_img(o / "cpr.png", nan(cpr), "viridis", 0, 1.5, "Circular polarisation ratio SC/OC", "CPR")
    save_img(o / "s0_db.png", nan(db), "gray", np.nanpercentile(db[valid], 2), np.nanpercentile(db[valid], 98), "S0 total power (dB)", "dB")
    dom = np.full(S0.shape, 255, np.uint8)
    st = np.stack([odd, even, vol])
    dom[valid] = (np.argmax(st[:, valid], axis=0) + 1).astype(np.uint8)
    save_tif(o / "m_chi_dominant.tif", dom, prof, "uint8", 255)
    save_classes(o / "m_chi_dominant.png", dom, ["odd (surface)", "even (double)", "volume"],
                 ["#2563eb", "#dc2626", "#16a34a"], "Dominant m-chi mechanism", px)
    sp = lambda x: float(np.nansum(np.where(valid, x, 0)) / np.nansum(np.where(valid, S0, 0)))

    def stats(x):
        v = x[valid & np.isfinite(x)]
        return {"p10": float(np.percentile(v, 10)), "median": float(np.median(v)), "p90": float(np.percentile(v, 90))}
    res = {"file": Path(a.file).name, "kind": kind, "band": info["band"],
           "date": info["meta"].get("zeroDopplerStartTime", "")[:10], "looks": L, "pixel_m": prof["transform"].a,
           "valid": area(valid.sum() * px), "odd_sense_sign_of_S3": sgn, "phase_check": cpcal,
           "odd_sense_check": {"pixels": int(ref.sum()), "median_cpr_there": float(np.nanmedian(cpr[ref])) if ref.any() else None,
                               "how": "--water-ref water pixels" if a.water_ref else "darkest 10 % with m > 0.5 (calm water)"},
           "share_of_power": {"odd": sp(odd), "even": sp(even), "volume": sp(vol)},
           "dominant": {n: area((dom == i + 1).sum() * px) for i, n in enumerate(["odd", "even", "volume"])},
           "m": stats(m), "cpr": stats(cpr), "delta_deg": stats(delta),
           "note": "Unsupervised; mechanism names follow Raney et al. 2012 m-chi, not checked land cover."}
    write_json(o / "cp_summary.json", res)
    log(json.dumps({k: res[k] for k in ("valid", "odd_sense_check", "share_of_power", "dominant")}, indent=1))
    log(f"outputs in {o}")


# ------------------------------------------------------------------ dual-pol
def kmeans(X, k, iters=30, seed=0):
    rng = np.random.default_rng(seed)
    sub = X[rng.choice(len(X), min(len(X), 200000), replace=False)]
    c = sub[np.argsort(sub[:, 0])[np.linspace(0, len(sub) - 1, k).astype(int)]]
    for _ in range(iters):
        d = ((sub[:, None, :] - c[None]) ** 2).sum(-1)
        lab = d.argmin(1)
        nc = np.array([sub[lab == j].mean(0) if (lab == j).any() else c[j] for j in range(k)])
        if np.allclose(nc, c, atol=1e-4):
            break
        c = nc
    order = np.argsort(c[:, 0])
    c = c[order]
    lab = np.empty(len(X), np.int64)
    for s in range(0, len(X), 2_000_000):
        lab[s:s + 2_000_000] = ((X[s:s + 2_000_000, None, :] - c[None]) ** 2).sum(-1).argmin(1)
    return lab, c


def cmd_dp(a):
    info = h5_info(a.file)
    L = a.looks or looks_for(info)
    cache = cache_dir(a)
    lays = info["grids"]["frequencyA"]["layers"]
    co, cr = ("HHHH", "HVHV") if "HHHH" in lays else ("VVVV", "VHVH") if "VVVV" in lays else ("HHHH", "HVHV")
    if co != "HHHH":
        log(f"  dual-pol VV/VH file: using {co} as co-pol and {cr} as cross-pol (labels below say HH/HV)")
    hh, prof = read_layer(a.file, co, "power", L, a, cache)
    hv, _ = read_layer(a.file, cr, "power", L, a, cache)
    o = out_dir(a, Path(a.file).stem[:48] + "_dp")
    px = px_area(prof)
    valid = np.isfinite(hh) & np.isfinite(hv) & (hh > 0) & (hv > 0)
    valid &= nisar_valid(a.file, L, a, hh.shape)
    hd = 10 * np.log10(np.where(valid, hh, np.nan)); vd = 10 * np.log10(np.where(valid, hv, np.nan))
    ratio = vd - hd
    rvi = np.where(valid, 4 * hv / (hh + hv), np.nan)
    save_rgb(o / "dual_pol_rgb.png", np.where(valid, hh, np.nan), np.where(valid, hv, np.nan), np.where(valid, hh / hv, np.nan),
             title=f"{info['band']}-band {info['meta'].get('zeroDopplerStartTime', '')[:10]}  R HH, G HV, B HH/HV",
             legend="green = volume (forest, crops); magenta/red = bright HH (towns, double bounce); dark = water")
    save_img(o / "hv_hh_ratio_db.png", ratio, "RdYlGn", -16, -2, "HV/HH ratio (dB)", "dB")
    save_img(o / "dual_rvi.png", rvi, "YlGn", 0, 1, "Dual-pol RVI 4HV/(HH+HV)", "RVI")
    save_tif(o / "hh_hv_db_ratio_rvi.tif", np.stack([hd, vd, ratio, rvi]).astype(np.float32), prof, "float32", np.nan, 4)
    X = np.stack([hd[valid], vd[valid]], 1)
    lab, c = kmeans(X, a.k)
    cls = np.full(hh.shape, 255, np.uint8); cls[valid] = lab + 1
    save_tif(o / "kmeans_classes.tif", cls, prof, "uint8", 255)
    cols = ["#1e3a8a", "#60a5fa", "#a3a3a3", "#84cc16", "#15803d", "#f59e0b", "#dc2626", "#7c3aed"]
    save_classes(o / "kmeans_classes.png", cls, [f"class {i + 1}: HH {c[i, 0]:.1f}, HV {c[i, 1]:.1f} dB" for i in range(a.k)],
                 cols, "k-means on HH, HV (dB), darkest HH first", px)
    dual = None
    if "HHHV" in info["grids"]["frequencyA"]["layers"]:
        # dual-pol H / alpha (Cloude 2007) from the 2x2 covariance [HH, HV] with the complex cross term
        br, _ = read_layer(a.file, "HHHV", "re", L, a, cache)
        bi, _ = read_layer(a.file, "HHHV", "im", L, a, cache)
        b2 = br ** 2 + bi ** 2
        with np.errstate(invalid="ignore", divide="ignore"):
            tr_, df = (hh + hv) / 2, (hh - hv) / 2
            root = np.sqrt(df ** 2 + b2)
            l1, l2 = tr_ + root, np.clip(tr_ - root, 0, None)
            p1, p2 = l1 / (l1 + l2), l2 / (l1 + l2)
            H2 = -(p1 * np.log2(np.where(p1 > 0, p1, 1)) + p2 * np.log2(np.where(p2 > 0, p2, 1)))
            e0 = np.sqrt(b2) / np.sqrt(b2 + (l1 - hh) ** 2)
            a1 = np.degrees(np.arccos(np.clip(e0, 0, 1)))
            AL2 = p1 * a1 + p2 * (90 - a1)
            coh = np.sqrt(b2 / (hh * hv))
        H2 = np.where(valid, H2, np.nan).astype(np.float32); AL2 = np.where(valid, AL2, np.nan).astype(np.float32)
        save_tif(o / "dualpol_entropy_alpha.tif", np.stack([H2, AL2, np.where(valid, coh, np.nan).astype(np.float32)]), prof, "float32", np.nan, 3)
        save_img(o / "dualpol_entropy.png", H2, "magma", 0, 1, "Dual-pol entropy H (HH, HV with cross term)", "H")
        save_img(o / "dualpol_alpha.png", AL2, "twilight_shifted", 0, 90, "Dual-pol alpha (deg)", "deg")
        st = lambda x: {"p10": float(np.nanpercentile(x, 10)), "median": float(np.nanmedian(x)), "p90": float(np.nanpercentile(x, 90))}
        dual = {"entropy": st(H2), "alpha_deg": st(AL2), "hh_hv_coherence": st(np.where(valid, coh, np.nan))}
        log(f"  dual-pol H/alpha: entropy median {dual['entropy']['median']:.2f}, alpha median {dual['alpha_deg']['median']:.1f} deg")
    else:
        log("  no HH-HV cross term in this product: dual-pol H/alpha not possible")
    res = {"file": Path(a.file).name, "band": info["band"], "valid": area(valid.sum() * px), "looks": L, "dual_pol_h_alpha": dual,
           "classes": [{"class": i + 1, "hh_db": float(c[i, 0]), "hv_db": float(c[i, 1]), "ratio_db": float(c[i, 1] - c[i, 0]),
                        **area((cls == i + 1).sum() * px)} for i in range(a.k)]}
    write_json(o / "dp_summary.json", res)
    for r in res["classes"]:
        log(f"  class {r['class']}: HH {r['hh_db']:.2f} HV {r['hv_db']:.2f} ratio {r['ratio_db']:.2f}  {atxt(r['km2'])}")
    log(f"outputs in {o}")



# ------------------------------------------------------------------ geometry and noise
def meta_on_grid(path, rel, prof, height=500.0):
    """A metadata grid (2-D, or 3-D radarGrid cube at the layer nearest `height` m) bilinear onto the map grid."""
    from rasterio.transform import Affine
    with h5py.File(path, "r") as h:
        band = [k for k in h["science"].keys() if k.endswith("SAR")][0]
        m = h["science"][band]["GCOV"]["metadata"]
        d = m[rel]
        grp = d.parent
        x = grp["xCoordinates"][()]; y = grp["yCoordinates"][()]
        if d.ndim == 3:
            hs = grp["heightAboveEllipsoid"][()]
            v = d[int(np.argmin(np.abs(hs - height)))]
        else:
            v = d[()]
    v = np.asarray(v)
    if np.iscomplexobj(v):
        v = np.abs(v)
    v = v.astype(np.float32)
    dx, dy = float(x[1] - x[0]), float(y[1] - y[0])
    tr = Affine(dx, 0, float(x[0]) - dx / 2, 0, dy, float(y[0]) - dy / 2)
    out = np.full((prof["height"], prof["width"]), np.nan, np.float32)
    reproject(v, out, src_transform=tr, src_crs=prof["crs"], dst_transform=prof["transform"], dst_crs=prof["crs"],
              resampling=Resampling.bilinear, src_nodata=np.nan, dst_nodata=np.nan)
    return out


def incidence_on_grid(path, prof):
    try:
        return meta_on_grid(path, "radarGrid/incidenceAngle", prof)
    except Exception as e:  # noqa: BLE001
        log(f"  no incidence angle ({e})")
        return None


def nesz_db_on_grid(path, prof, pol="HH", freq="A"):
    try:
        v = meta_on_grid(path, f"calibrationInformation/frequency{freq}/noiseEquivalentBackscatter/{pol}", prof)
        return 10 * np.log10(np.where(v > 0, v, np.nan))
    except Exception as e:  # noqa: BLE001
        log(f"  no NESZ for {pol} ({e})")
        return None


def inc_normalise(db, inc, valid, water_guess=None):
    """Empirical: fit land backscatter (dB) vs incidence with binned medians, flatten to the median angle."""
    land = valid & np.isfinite(inc)
    if water_guess is not None:
        land &= ~water_guess
    th, v = inc[land], db[land]
    bins = np.linspace(np.nanpercentile(th, 1), np.nanpercentile(th, 99), 25)
    mid, med = [], []
    for b0, b1 in zip(bins[:-1], bins[1:]):
        mm = (th >= b0) & (th < b1)
        if mm.sum() > 500:
            mid.append((b0 + b1) / 2); med.append(np.median(v[mm]))
    if len(mid) < 4:
        return db, 0.0, float("nan")
    slope, icpt = np.polyfit(mid, med, 1)
    ref = float(np.nanmedian(th))
    return db - slope * (inc - ref), float(slope), ref


def cmd_geometry(a):
    info = h5_info(a.file)
    L = a.looks or looks_for(info)
    diag = [k for k in info["grids"]["frequencyA"]["layers"] if len(k) == 4 and k[:2] == k[2:]]
    first = "HHHH" if "HHHH" in diag else (diag[0] if diag else "HHHH")  # compact-pol: RHRH
    p, prof = read_layer(a.file, first, "power", L, a, cache_dir(a))
    o = out_dir(a, Path(a.file).stem[:48] + "_geometry")
    inc = incidence_on_grid(a.file, prof)
    res = {"file": Path(a.file).name}
    if inc is not None:
        save_tif(o / "incidence_deg.tif", inc, prof, "float32", np.nan)
        save_img(o / "incidence.png", inc, "viridis", None, None, "Incidence angle (deg)", "deg")
        v = inc[np.isfinite(inc)]
        res["incidence_deg"] = {"min": float(v.min()), "median": float(np.median(v)), "max": float(v.max())}
    pols = [k[:2] for k in info["grids"]["frequencyA"]["layers"] if len(k) == 4 and k[:2] == k[2:]]
    res["nesz_db"] = {}
    for pol in pols:
        n = nesz_db_on_grid(a.file, prof, pol)
        if n is None:
            continue
        save_tif(o / f"nesz_{pol}_db.tif", n, prof, "float32", np.nan)
        lay, _ = read_layer(a.file, pol + pol, "power", L, a, cache_dir(a))
        db = 10 * np.log10(np.where(lay > 0, lay, np.nan))
        margin = db - n
        ok = np.isfinite(margin)
        v = n[np.isfinite(n)]
        res["nesz_db"][pol] = {"min": float(v.min()), "median": float(np.median(v)), "max": float(v.max()),
                               "share_of_pixels_within_3dB_of_noise": float((margin[ok] < 3).mean())}
    write_json(o / "geometry_summary.json", res)
    log(json.dumps(res, indent=1))
    log(f"outputs in {o}")


# ------------------------------------------------------------------ thresholds and water
def otsu(v, bins=512):
    h, e = np.histogram(v, bins)
    c = (e[:-1] + e[1:]) / 2
    w0 = np.cumsum(h); w1 = w0[-1] - w0
    m0 = np.cumsum(h * c) / np.maximum(w0, 1); m1 = (np.sum(h * c) - np.cumsum(h * c)) / np.maximum(w1, 1)
    return float(c[np.argmax(w0 * w1 * (m0 - m1) ** 2)])


def ki(v, bins=512):
    """Kittler-Illingworth minimum error threshold."""
    h, e = np.histogram(v, bins)
    p = h / h.sum(); c = (e[:-1] + e[1:]) / 2
    best, t = np.inf, c[0]
    P0 = np.cumsum(p); M0 = np.cumsum(p * c); S0 = np.cumsum(p * c * c)
    for i in range(1, bins - 1):
        a0, a1 = P0[i], 1 - P0[i]
        if a0 < 1e-4 or a1 < 1e-4:
            continue
        m0 = M0[i] / a0; m1 = (M0[-1] - M0[i]) / a1
        v0 = S0[i] / a0 - m0 ** 2; v1 = (S0[-1] - S0[i]) / a1 - m1 ** 2
        if v0 <= 0 or v1 <= 0:
            continue
        j = 1 + 2 * (a0 * math.log(math.sqrt(v0)) + a1 * math.log(math.sqrt(v1))) - 2 * (a0 * math.log(a0) + a1 * math.log(a1))
        if j < best:
            best, t = j, c[i]
    return float(t)


def tile_threshold(db, valid, tile=64, method="ki"):
    """Bimodal tiles (Ashman D >= 2, both classes >= 10 %), then KI or Otsu on their pixels."""
    R, C = db.shape
    keep = []
    for r in range(0, R - tile + 1, tile):
        for c in range(0, C - tile + 1, tile):
            v = db[r:r + tile, c:c + tile][valid[r:r + tile, c:c + tile]]
            if v.size < tile * tile * 0.8:
                continue
            t = otsu(v, 128)
            lo, hi = v[v < t], v[v >= t]
            if lo.size < 0.1 * v.size or hi.size < 0.1 * v.size:
                continue
            d = math.sqrt(2) * abs(lo.mean() - hi.mean()) / math.sqrt(lo.var() + hi.var() + 1e-9)
            if d >= 2 and lo.mean() < -15:
                keep.append(v)
    if len(keep) < 5:
        return (ki if method == "ki" else otsu)(db[valid]), 0
    v = np.concatenate(keep)
    return (ki if method == "ki" else otsu)(v), len(keep)


def expand_dems(dems):
    out = []
    for d in dems or []:
        if os.path.isdir(d):
            out += sorted(glob.glob(os.path.join(d, "*.tif")))
        elif any(ch in d for ch in "*?["):
            out += sorted(glob.glob(d))
        else:
            out.append(d)
    return out


def dem_on_grid(dems, prof):
    dems = expand_dems(dems)
    if not dems:
        return None
    from rasterio.merge import merge
    srcs = [rasterio.open(d) for d in dems]
    mos, tr = merge(srcs)
    crs = srcs[0].crs
    for s in srcs:
        s.close()
    out = np.full((prof["height"], prof["width"]), np.nan, np.float32)
    reproject(mos[0].astype(np.float32), out, src_transform=tr, src_crs=crs, dst_transform=prof["transform"],
              dst_crs=prof["crs"], resampling=Resampling.average, src_nodata=-32767, dst_nodata=np.nan)
    return out


def slope_pct(dem, px_m):
    gy, gx = np.gradient(dem, px_m)
    return 100 * np.hypot(gx, gy)


def split_sea(water, px, sea_km2=1000.0):
    from scipy import ndimage
    lab, n = ndimage.label(water, structure=np.ones((3, 3)))
    sz = np.bincount(lab.ravel()) * px
    sz[0] = 0
    sea_ids = np.nonzero(sz > sea_km2)[0]
    sea = np.isin(lab, sea_ids)
    return sea, lab


def water_map(db, valid, thr):
    if thr in ("auto", "ki", "otsu"):
        if thr == "auto":
            t, n = tile_threshold(db, valid)
        else:
            t, n = (ki if thr == "ki" else otsu)(db[valid]), 0
    else:
        t, n = float(thr), 0
    return (db < t) & valid, t, n


def cmd_water(a):
    info = h5_info(a.file) if a.file.endswith(".h5") else None
    if info:
        L = a.looks or looks_for(info)
        lay = f"{a.pol}{a.pol}" if len(a.pol) == 2 else a.pol
        p, prof = read_layer(a.file, lay, "power", L, a, cache_dir(a))
    else:
        with rasterio.open(a.file) as s:
            p = s.read(1).astype(np.float32); prof = s.profile
    o = out_dir(a, Path(a.file).stem[:48] + f"_water_{a.pol}" + ("_inc" if a.inc_norm else "") + (f"_o{a.open}" if a.open else "") + (f"_m{a.min_km2:g}" if a.min_km2 else "") + a.tag)
    px = px_area(prof)
    valid = np.isfinite(p) & (p > 0)
    if info:
        valid &= nisar_valid(a.file, L, a, p.shape)
    db = 10 * np.log10(np.where(valid, p, np.nan))
    slope = None
    if a.inc_norm and info:
        inc = incidence_on_grid(a.file, prof)
        if inc is not None:
            w0, _, _ = water_map(db, valid, a.thr)
            db, slope, thref = inc_normalise(db, inc, valid, w0)
            log(f"  incidence normalisation: land {slope:+.3f} dB per degree, flattened to {thref:.1f} deg")
    w, t, ntiles = water_map(db, valid, a.thr)
    if a.open:
        from scipy import ndimage
        w = ndimage.binary_opening(w, np.ones((a.open, a.open)))
    if a.min_km2:
        from scipy import ndimage
        lab, _ = ndimage.label(w, np.ones((3, 3)))
        sz = np.bincount(lab.ravel()) * px_area(prof); sz[0] = 0
        w = np.isin(lab, np.nonzero(sz >= a.min_km2)[0])
    noise_share = None
    if info:
        n = nesz_db_on_grid(a.file, prof, a.pol)
        if n is not None:
            raw_db = 10 * np.log10(np.where(valid, p, np.nan))
            mm = w & np.isfinite(n)
            noise_share = float(((raw_db - n)[mm] < 3).mean()) if mm.any() else None
            if noise_share is not None:
                log(f"  {100 * noise_share:.1f} % of water pixels are within 3 dB of the noise floor (NESZ)")
    dropped = 0.0
    if a.dem:
        dem = dem_on_grid(a.dem, prof)
        sl = slope_pct(dem, prof["transform"].a)
        hill = w & (sl > a.max_slope)
        dropped = hill.sum() * px
        w &= ~hill
    sea, lab = split_sea(w, px, a.sea_km2)
    cls = np.where(valid, 0, 255).astype(np.uint8)
    cls[w & ~sea] = 1
    cls[sea] = 2
    save_tif(o / "water.tif", cls, prof, "uint8", 255)
    # class codes in the PNG legend start at 1, so remap for the picture only
    pic = np.where(cls == 255, 255, cls + 1).astype(np.uint8)
    save_classes(o / "water.png", pic, ["land", "inland water", "sea"], ["#d4d4d4", "#1d4ed8", "#93c5fd"],
                 f"Water {a.pol} {info['band'] + '-band ' if info else ''}threshold {t:.2f} dB", px)
    res = {"file": Path(a.file).name, "pol": a.pol, "threshold_db": t, "method": a.thr, "tiles_used": ntiles,
           "valid": area(valid.sum() * px), "water_all": area(w.sum() * px), "inland_water": area((w & ~sea).sum() * px),
           "sea": area(sea.sum() * px), "hill_rule_dropped": area(dropped) if a.dem else None,
           "incidence_normalisation_db_per_deg": slope, "opening_px": a.open, "min_body_km2": a.min_km2, "water_pixels_within_3db_of_nesz": noise_share,
           "classes": "0 land, 1 inland water, 2 sea (connected water body > sea_km2), 255 no data", "sea_km2": a.sea_km2}
    write_json(o / "water_summary.json", res)
    log(f"threshold {t:.2f} dB ({a.thr}, {ntiles} tiles)  valid {atxt(valid.sum() * px)}")
    log(f"  inland water {atxt((w & ~sea).sum() * px)}   sea {atxt(sea.sum() * px)}" +
        (f"   hill rule dropped {atxt(dropped)}" if a.dem else ""))
    log(f"outputs in {o}")


# ------------------------------------------------------------------ L vs S
def on_grid(arr, prof, dst_prof, resampling=Resampling.average):
    out = np.full((dst_prof["height"], dst_prof["width"]), np.nan, np.float32)
    reproject(arr.astype(np.float32), out, src_transform=prof["transform"], src_crs=prof["crs"],
              dst_transform=dst_prof["transform"], dst_crs=dst_prof["crs"], resampling=resampling,
              src_nodata=np.nan, dst_nodata=np.nan)
    return out


def cmd_ls(a):
    iL, iS = h5_info(a.lfile), h5_info(a.sfile)
    cache = cache_dir(a)
    o = out_dir(a, f"LvsS_{iL['meta'].get('zeroDopplerStartTime', '')[:10]}")
    LL, LS = a.looks or looks_for(iL), looks_for(iS)
    pols = [p for p in ("HH", "HV", "VV") if f"{p}{p}" in iL["grids"]["frequencyA"]["layers"] and f"{p}{p}" in iS["grids"]["frequencyA"]["layers"]]
    if not pols:
        log("No common linear polarisation; comparing L HH/HV with S compact-pol total power (S0 = RH + RV).")
    ref = None
    L, S = {}, {}
    for p in pols or ["HH", "HV"]:
        L[p], profL = read_layer(a.lfile, p + p, "power", LL, a, cache)
        ref = ref or profL
    if pols:
        for p in pols:
            s, profS = read_layer(a.sfile, p + p, "power", LS, a, cache)
            S[p] = on_grid(s, profS, ref)
    else:
        lay = iS["grids"]["frequencyA"]["layers"]
        co = [k for k in lay if len(k) == 4 and k[:2] == k[2:] and k[0] in "RL"]
        tot = None
        for k in co:
            s, profS = read_layer(a.sfile, k, "power", LS, a, cache)
            tot = s if tot is None else tot + s
        S["S0"] = on_grid(tot, profS, ref)
        if iL["mode"] == "FP":
            # same measurement on both bands: L compact-pol simulated from quad-pol (right-circular transmit)
            for k, v in (("sym", False), ("no_phase_cal", False), ("water_ref", None)):
                if not hasattr(a, k):
                    setattr(a, k, v)
            a_file = getattr(a, "file", None)
            a.file = a.lfile
            ehh, evv, _, vL, profL2, _, _ = cp_from_fp(a)
            a.file = a_file
            L["S0"] = np.where(vL, ehh + evv, np.nan).astype(np.float32)
            res_note = "L S0 = compact-pol simulated from L quad-pol (phase calibrated); S S0 = RH + RV of the S compact-pol product"
        else:
            L["S0"] = L["HH"] + L["HV"]
            res_note = "L S0 approximated by HH + HV (no quad-pol)"
        log("  " + res_note)
    px = px_area(ref)
    keys = list(S)
    valid = nisar_valid(a.lfile, LL, a, L[list(L)[0]].shape)
    mS, pS = None, None
    if not a.no_mask:
        try:
            mS, pS = read_layer(a.sfile, "mask", "raw", LS, a, cache, resample="mode")
        except SystemExit:
            log("  S-band mask not read; not applied")
    if mS is not None:
        okS = np.where(np.isfinite(mS) & (mS != 0) & (mS != 255), 1.0, np.nan).astype(np.float32)
        valid &= np.isfinite(on_grid(okS, pS, ref, Resampling.nearest))
    for k in keys:
        valid &= np.isfinite(L[k]) & np.isfinite(S[k]) & (L[k] > 0) & (S[k] > 0)
    dbL = {k: 10 * np.log10(np.where(valid, L[k], np.nan)) for k in keys}
    dbS = {k: 10 * np.log10(np.where(valid, S[k], np.nan)) for k in keys}
    res = {"date": iL["meta"].get("zeroDopplerStartTime", "")[:10], "L": iL["file"], "S": iS["file"],
           "note": locals().get("res_note", "same linear polarisations in both bands"),
           "grid": f"L-band grid, {ref['transform'].a:.0f} m, {ref['crs']}", "common_valid": area(valid.sum() * px),
           "per_pol": {}}
    dem = dem_on_grid(a.dem, ref) if a.dem else None
    sl = slope_pct(dem, ref["transform"].a) if dem is not None else None
    P = plt()
    fig, axes = P.subplots(1, len(keys), figsize=(5.5 * len(keys), 5), dpi=140, squeeze=False)
    for i, k in enumerate(keys):
        wL, tL, _ = water_map(dbL[k], valid, a.thr)
        wS, tS, _ = water_map(dbS[k], valid, a.thr)
        if sl is not None:
            wL &= sl <= a.max_slope; wS &= sl <= a.max_slope
        seaL, _ = split_sea(wL, px, a.sea_km2); seaS, _ = split_sea(wS, px, a.sea_km2)
        sea = seaL | seaS
        iLw, iSw = wL & ~sea, wS & ~sea
        both, lo, so = iLw & iSw, iLw & ~iSw, ~iLw & iSw
        cls = np.where(valid, 0, 255).astype(np.uint8)
        cls[both] = 1; cls[lo] = 2; cls[so] = 3; cls[sea] = 4
        save_tif(o / f"water_agreement_{k}.tif", cls, ref, "uint8", 255)
        pic = np.where(cls == 255, 255, cls + 1).astype(np.uint8)
        save_classes(o / f"water_agreement_{k}.png", pic, ["land in both", "inland water in both", "water only in L", "water only in S", "sea"],
                     ["#e5e5e5", "#1d4ed8", "#f59e0b", "#db2777", "#bfdbfe"], f"Water, L vs S, {k} (thresholds L {tL:.1f}, S {tS:.1f} dB)", px)
        d = dbS[k][valid] - dbL[k][valid]
        cc = float(np.corrcoef(dbL[k][valid], dbS[k][valid])[0, 1])
        res["per_pol"][k] = {
            "threshold_db": {"L": tL, "S": tS},
            "inland_water": {"L": area(iLw.sum() * px), "S": area(iSw.sum() * px), "both": area(both.sum() * px),
                             "only_L": area(lo.sum() * px), "only_S": area(so.sum() * px),
                             "agreement_f1_S_vs_L": float(2 * both.sum() / max(1, 2 * both.sum() + lo.sum() + so.sum()))},
            "sea": area(sea.sum() * px),
            "db": {"L_median": float(np.nanmedian(dbL[k][valid])), "S_median": float(np.nanmedian(dbS[k][valid])),
                   "S_minus_L_median": float(np.median(d)), "S_minus_L_p10": float(np.percentile(d, 10)),
                   "S_minus_L_p90": float(np.percentile(d, 90)), "pearson_r_db": cc}}
        ax = axes[0, i]
        sub = np.random.default_rng(0).choice(valid.sum(), min(valid.sum(), 400000), replace=False)
        ax.hist2d(dbL[k][valid][sub], dbS[k][valid][sub], bins=200, range=[[-35, 5], [-35, 5]], cmap="Greys",
                  norm=__import__("matplotlib").colors.LogNorm())
        ax.plot([-35, 5], [-35, 5], color="#b91c1c", lw=0.8)
        ax.set_xlabel(f"L-band {k} (dB)"); ax.set_ylabel(f"S-band {k} (dB)")
        ax.set_title(f"{k}: r = {cc:.2f}, median S−L {np.median(d):+.1f} dB")
    fig.tight_layout(); fig.savefig(o / "scatter_L_vs_S.png"); P.close(fig)
    # backscatter by L-band k-means class (what each band sees on the same ground)
    if "HH" in keys and "HV" in keys:
        X = np.stack([dbL["HH"][valid], dbL["HV"][valid]], 1)
        lab, c = kmeans(X, 5)
        rows = []
        for j in range(5):
            mm = lab == j
            rows.append({"class_from_L": j + 1, "area": area(mm.sum() * px),
                         **{f"{b}_{k}_db": float(np.median((dbL if b == 'L' else dbS)[k][valid][mm])) for b in ("L", "S") for k in ("HH", "HV")}})
        res["by_L_class"] = rows
        # RGB: R = L HV, G = S HV, B = S HH -> where the bands differ
        save_rgb(o / "rgb_LHV_SHV_SHH.png", np.where(valid, L["HV"], np.nan), np.where(valid, S["HV"], np.nan),
                 np.where(valid, S["HH"], np.nan), title="R: L-band HV   G: S-band HV   B: S-band HH",
                 legend="red/orange = L sees more volume (forest, deeper canopy); green = S-band volume (crops, shrubs)")
        save_tif(o / "L_S_db_stack.tif", np.stack([dbL["HH"], dbL["HV"], dbS["HH"], dbS["HV"]]).astype(np.float32), ref, "float32", np.nan, 4)
    write_json(o / "ls_summary.json", res)
    log(json.dumps(res, indent=1))
    log(f"outputs in {o}")


# ------------------------------------------------------------------ water bodies
def cmd_bodies(a):
    from scipy import ndimage
    from pyproj import Transformer
    with rasterio.open(a.water) as s:
        w = s.read(1); prof = s.profile
    codes = [int(x) for x in a.codes.split(",")]
    water = np.isin(w, codes)
    px = px_area(prof)
    lab, n = ndimage.label(water, structure=np.ones((3, 3)))
    sz = np.bincount(lab.ravel()); sz[0] = 0
    idx = np.argsort(sz)[::-1][: a.top]
    objs = ndimage.find_objects(lab)
    tr = prof["transform"]
    to_ll = Transformer.from_crs(prof["crs"], "EPSG:4326", always_xy=True)
    names = []
    if a.names and Path(a.names).exists():
        names = json.load(open(a.names, encoding="utf-8"))   # list of {lat, lon, name}
    rows = []
    for rank, i in enumerate(idx):
        if sz[i] == 0:
            break
        sl = objs[i - 1]
        rr, cc = np.nonzero(lab[sl] == i)
        r, c = rr.mean() + sl[0].start, cc.mean() + sl[1].start
        x, y = tr.c + (c + 0.5) * tr.a, tr.f + (r + 0.5) * tr.e
        lon, lat = to_ll.transform(x, y)
        nm = ""
        if names:
            dd = [((n["lat"] - lat) ** 2 + ((n["lon"] - lon) * math.cos(math.radians(lat))) ** 2) ** 0.5 * 111 for n in names]
            j = int(np.argmin(dd))
            if dd[j] < 3:
                nm = names[j]["name"]
        rows.append({"rank": rank + 1, "km2": round(sz[i] * px, 2), "acres": round(sz[i] * px / ACRE_KM2),
                     "lat": round(lat, 4), "lon": round(lon, 4), "name": nm,
                     "length_km": round(max(sl[0].stop - sl[0].start, sl[1].stop - sl[1].start) * tr.a / 1000, 1)})
    o = Path(a.out or "pol_out"); o.mkdir(parents=True, exist_ok=True)
    stem = Path(a.water).stem
    with open(o / f"{stem}_bodies.csv", "w", newline="", encoding="utf-8-sig") as f:
        wr = csv.DictWriter(f, fieldnames=list(rows[0])); wr.writeheader(); wr.writerows(rows)
    write_json(o / f"{stem}_bodies.json", rows)
    for r in rows:
        log(f"{r['rank']:3} {r['km2']:10,.2f} km² {r['acres']:9,} ac  {r['lat']:.4f},{r['lon']:.4f}  {r['length_km']:6} km  {r['name']}")
    log(f"{n} separate bodies; wrote {o / (stem + '_bodies.csv')}")



def cmd_reservoirs(a):
    """Water area inside each named reservoir outline (OSM bounding box), for several maps. Water bodies are
    counted when their centre lies inside the box (so a river passing by is not added)."""
    from scipy import ndimage
    from pyproj import Transformer
    res = json.load(open(a.osm, encoding="utf-8"))
    res = [r for r in res if r["osm"].split("/")[1] in ("reservoir", "water", "lake") or r["osm"].startswith("water/")]
    table = []
    for mp in a.maps:
        with rasterio.open(mp) as s:
            w = s.read(1); prof = s.profile
        codes = [int(x) for x in a.codes.split(",")]
        water = np.isin(w, codes)
        px = px_area(prof)
        lab, n = ndimage.label(water, np.ones((3, 3)))
        idx = np.arange(1, n + 1)
        cy, cx = np.array(ndimage.center_of_mass(water, lab, idx)).T if n else (np.array([]), np.array([]))
        cnt = ndimage.sum(water, lab, idx)
        tr = prof["transform"]
        to_map = Transformer.from_crs("EPSG:4326", prof["crs"], always_xy=True)
        X = tr.c + (cx + 0.5) * tr.a; Y = tr.f + (cy + 0.5) * tr.e
        for r in res:
            S, N_, W_, E = r["bbox_snwe"]
            xs, ys = to_map.transform([W_, E, E, W_], [S, S, N_, N_])
            inside = (X >= min(xs)) & (X <= max(xs)) & (Y >= min(ys)) & (Y <= max(ys))
            # covered by the map at all?
            c0, r0 = ~tr * (min(xs), max(ys)); c1, r1 = ~tr * (max(xs), min(ys))
            r0, r1, c0, c1 = [int(round(v)) for v in (r0, r1, c0, c1)]
            win = w[max(0, r0):max(0, r1), max(0, c0):max(0, c1)]
            nod = s.nodata if s.nodata is not None else 255
            cov = float((win != nod).mean()) if win.size else 0.0
            km2 = float(cnt[inside].sum() * px)
            table.append({"map": mp, "reservoir": r["name"], "km2": round(km2, 2), "acres": round(km2 / ACRE_KM2),
                          "box_covered_share": round(cov, 2)})
    o = Path(a.out or "pol_out"); o.mkdir(parents=True, exist_ok=True)
    write_json(o / "reservoir_areas.json", table)
    names = sorted({t["reservoir"] for t in table}, key=lambda x: x)
    maps = list(dict.fromkeys(t["map"] for t in table))
    log("reservoir".ljust(32) + "".join(f"{Path(m).parent.name[-26:]:>28}" for m in maps))
    for nm in names:
        row = nm[:31].ljust(32)
        for m in maps:
            t = [x for x in table if x["map"] == m and x["reservoir"] == nm][0]
            row += (f"{t['km2']:>12,.2f} km² ({t['box_covered_share']:.0%})").rjust(28) if t["box_covered_share"] > 0.5 else "not covered".rjust(28)
        log(row)
    log(f"wrote {o / 'reservoir_areas.json'}")



def read_polygons(path):
    """Polygons from GeoJSON / KML / shapefile (.shp or .zip) -> (features, source CRS for pyproj)."""
    ext = Path(path).suffix.lower()
    src = "EPSG:4326"
    if ext in (".shp", ".zip", ".dbf"):
        feats, wkt = read_shapefile(path)
        if wkt:
            from pyproj import CRS
            src = CRS.from_wkt(wkt)
    elif ext in (".geojson", ".json"):
        gj = json.load(open(path, encoding="utf8"))
        feats = gj["features"] if "features" in gj else [gj]
        cname = ((gj.get("crs") or {}).get("properties") or {}).get("name")
        if cname and not any(t in cname.upper() for t in ("CRS84", "4326")):
            src = cname
    elif ext == ".kml":
        txt = open(path, encoding="utf8", errors="ignore").read()
        feats = []
        for pm in re.findall(r"<Placemark.*?</Placemark>", txt, re.S):
            nm = re.search(r"<name>(.*?)</name>", pm, re.S)
            rings = [[tuple(map(float, c.split(",")[:2])) for c in crd.split()] for crd in re.findall(r"<coordinates>(.*?)</coordinates>", pm, re.S)]
            rings = [r for r in rings if len(r) >= 3]
            if rings:
                feats.append({"type": "Feature", "geometry": {"type": "MultiPolygon", "coordinates": [[r] for r in rings]},
                              "properties": {"name": nm.group(1).strip() if nm else ""}})
    else:
        sys.exit(f"{path}: polygons must be GeoJSON, KML or shapefile (.shp/.zip)")
    feats = [f for f in feats if f.get("geometry") and f["geometry"]["type"] in ("Polygon", "MultiPolygon")]
    if not feats:
        sys.exit(f"{path}: no polygons found")
    return feats, src


def cmd_zonal(a):
    """Area of each map class inside every polygon (districts, taluks, AOIs, reservoir outlines), km2 + acres, JSON + CSV."""
    from rasterio.features import rasterize
    from shapely.geometry import shape, mapping
    from shapely.ops import transform as stf
    from pyproj import Transformer
    from rasterio.transform import Affine
    feats, src = read_polygons(a.polygons)
    nf = a.name_field
    if not nf:
        keys = list((feats[0].get("properties") or {}).keys())
        nf = next((k for k in keys if k.lower() in ("name", "district", "dtname", "dist_name", "taluk", "tehsil", "block", "label", "id")), None)
    log(f"{len(feats)} polygons from {Path(a.polygons).name}; name field: {nf}; fields: {list((feats[0].get('properties') or {}).keys())[:15]}")
    rows = []
    for mp in a.maps:
        with rasterio.open(mp) as s_:
            arr = s_.read(1); prof = s_.profile
            nod = s_.nodata if s_.nodata is not None else 255
        px = px_area(prof)
        to_map = Transformer.from_crs(src, prof["crs"], always_xy=True)
        codes = sorted(int(c) for c in np.unique(arr) if c != nod and np.isfinite(c)) if a.codes == "all" else [int(x) for x in a.codes.split(",")]
        for i, f in enumerate(feats):
            try:
                g = stf(lambda x, y, z=None: to_map.transform(x, y), shape(f["geometry"]))
            except Exception:  # noqa: BLE001  (shapes far outside the projection)
                continue
            tr = prof["transform"]
            c0, r0 = ~tr * (g.bounds[0], g.bounds[3]); c1, r1 = ~tr * (g.bounds[2], g.bounds[1])
            r0, c0 = max(0, int(np.floor(r0))), max(0, int(np.floor(c0)))
            r1, c1 = min(arr.shape[0], int(np.ceil(r1))), min(arr.shape[1], int(np.ceil(c1)))
            if r1 <= r0 or c1 <= c0:
                continue  # polygon outside this map
            sub_ = arr[r0:r1, c0:c1]
            m = rasterize([(mapping(g), 1)], out_shape=sub_.shape, transform=tr * Affine.translation(c0, r0), fill=0, dtype="uint8",
                          all_touched=False).astype(bool)
            name = str((f.get("properties") or {}).get(nf, i + 1)) if nf else str(i + 1)
            arr_full, arr = arr, sub_
            valid = m & (arr != nod)
            r = {"map": mp, "polygon": name, "polygon_km2": round(g.area / 1e6, 2), "polygon_acres": round(g.area / 1e6 / ACRE_KM2),
                 "covered_share": round(float(valid.sum() / m.sum()), 3) if m.sum() else 0.0}
            for c in codes:
                k2 = float(((arr == c) & m).sum() * px)
                r[f"class_{c}_km2"] = round(k2, 2); r[f"class_{c}_acres"] = round(k2 / ACRE_KM2)
            arr = arr_full
            rows.append(r)
    o = Path(a.out); o.mkdir(parents=True, exist_ok=True)
    write_json(o / "zonal.json", rows)
    with open(o / "zonal.csv", "w", newline="", encoding="utf-8-sig") as fh:
        w = csv.DictWriter(fh, fieldnames=list(dict.fromkeys(k for r in rows for k in r))); w.writeheader(); w.writerows(rows)
    for r in rows:
        cls = "  ".join(f"class {k.split('_')[1]}: {r[k]:,.2f} km² ({r[k.replace('_km2', '_acres')]:,} ac)" for k in r if k.startswith("class_") and k.endswith("_km2"))
        mm = re.search(r"_([LS])2_PR_GCOV_\d{3}_(\d{3})_([AD])_", Path(r["map"]).resolve().as_posix())
        tag = f"{mm.group(1)}-band T{mm.group(2)} {'asc' if mm.group(3) == 'A' else 'desc'}" if mm else Path(r["map"]).parent.name[-20:]
        log(f"{r['polygon'][:28]:28} {tag:>20}  covered {r['covered_share']:.0%}  {cls}")
    log(f"wrote {o / 'zonal.json'} and zonal.csv (areas count only pixels whose centre is inside the polygon)")


def cmd_compare(a):
    """Two water maps (any grids): put B on A's grid, keep pixels valid in both, stable / only A / only B, areas."""
    with rasterio.open(a.a) as s:
        A = s.read(1); prof = s.profile; nodA = s.nodata if s.nodata is not None else 255
    with rasterio.open(a.b) as s:
        B = np.full(A.shape, 255, np.uint8)
        reproject(s.read(1), B, src_transform=s.transform, src_crs=s.crs, dst_transform=prof["transform"],
                  dst_crs=prof["crs"], resampling=Resampling.nearest, src_nodata=s.nodata if s.nodata is not None else 255, dst_nodata=255)
    codes = [int(x) for x in a.codes.split(",")]
    ok = (A != nodA) & (B != 255)
    if a.exclude_codes:
        ex = [int(x) for x in a.exclude_codes.split(",")]
        ok &= ~np.isin(A, ex) & ~np.isin(B, ex)
    wa, wb = np.isin(A, codes) & ok, np.isin(B, codes) & ok
    px = px_area(prof)
    cls = np.where(ok, 0, 255).astype(np.uint8)
    cls[wa & wb] = 1; cls[wa & ~wb] = 2; cls[~wa & wb] = 3
    o = Path(a.out or "pol_out") / a.name; o.mkdir(parents=True, exist_ok=True)
    save_tif(o / "compare.tif", cls, prof, "uint8", 255)
    pic = np.where(cls == 255, 255, cls + 1).astype(np.uint8)
    save_classes(o / "compare.png", pic, ["land in both", f"water in both", f"water only in {a.label_a}", f"water only in {a.label_b}"],
                 ["#e5e5e5", "#1d4ed8", "#f59e0b", "#db2777"], f"{a.label_a} vs {a.label_b} (pixels valid in both)", px)
    both, oa, ob = (wa & wb).sum(), (wa & ~wb).sum(), (~wa & wb).sum()
    res = {"a": a.a, "b": a.b, "label_a": a.label_a, "label_b": a.label_b, "common_valid": area(ok.sum() * px),
           "water_a": area(wa.sum() * px), "water_b": area(wb.sum() * px), "both": area(both * px),
           "only_a": area(oa * px), "only_b": area(ob * px), "f1_like_overlap": float(2 * both / max(1, 2 * both + oa + ob)),
           "net_change_b_minus_a": area((wb.sum() - wa.sum()) * px)}
    write_json(o / "compare.json", res)
    log(f"common valid {atxt(ok.sum() * px)}")
    log(f"  water {a.label_a}: {atxt(wa.sum() * px)}   {a.label_b}: {atxt(wb.sum() * px)}")
    log(f"  both {atxt(both * px)}   only {a.label_a} {atxt(oa * px)}   only {a.label_b} {atxt(ob * px)}   overlap F1 {res['f1_like_overlap']:.3f}")
    log(f"outputs in {o}")


# ------------------------------------------------------------------ classification
def stack_tifs(paths):
    arrs, prof = [], None
    for p in paths:
        with rasterio.open(p) as s:
            if prof is None:
                prof = s.profile
                for b in range(1, s.count + 1):
                    arrs.append(s.read(b).astype(np.float32))
            else:
                for b in range(1, s.count + 1):
                    out = np.full((prof["height"], prof["width"]), np.nan, np.float32)
                    reproject(s.read(b).astype(np.float32), out, src_transform=s.transform, src_crs=s.crs,
                              dst_transform=prof["transform"], dst_crs=prof["crs"], resampling=Resampling.average,
                              src_nodata=s.nodata, dst_nodata=np.nan)
                    arrs.append(out)
    return np.stack(arrs), prof


def read_shapefile(path):
    """Plain-Python ESRI shapefile reader (no GDAL/fiona): .shp + .dbf (+ .prj), or a .zip holding them.
    Returns (GeoJSON-like features, CRS WKT or None). Points, multipoints, lines and polygons, with or without Z/M."""
    import struct, zipfile, io
    path = Path(path)
    if path.suffix.lower() == ".zip":
        z = zipfile.ZipFile(path)
        shps = [n for n in z.namelist() if n.lower().endswith(".shp") and not n.startswith("__MACOSX")]
        if not shps:
            sys.exit(f"{path}: no .shp inside the zip")
        if len(shps) > 1:
            log(f"  {len(shps)} shapefiles in the zip, using {shps[0]}: {shps}")
        base = shps[0][:-4]
        get = lambda ext: next((z.read(n) for n in z.namelist() if n.lower() == (base + ext).lower()), None)
    else:
        base = path.with_suffix("")
        def get(ext):
            for e in (ext, ext.upper()):
                q = Path(str(base) + e)
                if q.exists():
                    return q.read_bytes()
            return None
    shp, dbf, prj = get(".shp"), get(".dbf"), get(".prj")
    if shp is None:
        sys.exit(f"{path}: .shp not found")
    # attributes
    recs = []
    if dbf:
        n, hl, rl = struct.unpack("<IHH", dbf[4:12])
        fields, o = [], 32
        while dbf[o] != 0x0D:
            nm = dbf[o:o + 11].split(b"\0")[0].decode("latin-1"); ty = chr(dbf[o + 11]); ln = dbf[o + 16]
            fields.append((nm, ty, ln)); o += 32
        for i in range(n):
            r = dbf[hl + i * rl: hl + (i + 1) * rl]
            if not r or r[:1] == b"*":
                recs.append(None); continue
            d, o = {}, 1
            for nm, ty, ln in fields:
                raw = r[o:o + ln]; o += ln
                try:
                    v = raw.decode("utf-8").strip()
                except UnicodeDecodeError:
                    v = raw.decode("latin-1").strip()
                if ty in "NF" and v:
                    try:
                        v = float(v); v = int(v) if v.is_integer() else v
                    except ValueError:
                        pass
                d[nm] = v
            recs.append(d)
    def ring_area(pts):
        return sum(x0 * y1 - x1 * y0 for (x0, y0), (x1, y1) in zip(pts, pts[1:] + pts[:1])) / 2
    feats, o, k = [], 100, 0
    while o + 8 <= len(shp):
        clen = struct.unpack(">i", shp[o + 4:o + 8])[0] * 2
        c = shp[o + 8:o + 8 + clen]; o += 8 + clen
        props = recs[k] if k < len(recs) else {}; k += 1
        if props is None or len(c) < 4:
            continue
        st = struct.unpack("<i", c[:4])[0]
        base_t = {0: 0, 1: 1, 11: 1, 21: 1, 3: 3, 13: 3, 23: 3, 5: 5, 15: 5, 25: 5, 8: 8, 18: 8, 28: 8}.get(st, -1)
        if base_t == 0:
            continue
        if base_t == 1:
            x, y = struct.unpack("<2d", c[4:20]); geom = {"type": "Point", "coordinates": [x, y]}
        elif base_t == 8:
            npt = struct.unpack("<i", c[36:40])[0]
            xy = struct.unpack(f"<{2 * npt}d", c[40:40 + 16 * npt])
            geom = {"type": "MultiPoint", "coordinates": [[xy[2 * i], xy[2 * i + 1]] for i in range(npt)]}
        elif base_t in (3, 5):
            npa, npt = struct.unpack("<2i", c[36:44])
            parts = list(struct.unpack(f"<{npa}i", c[44:44 + 4 * npa])) + [npt]
            o2 = 44 + 4 * npa
            xy = struct.unpack(f"<{2 * npt}d", c[o2:o2 + 16 * npt])
            pts = [(xy[2 * i], xy[2 * i + 1]) for i in range(npt)]
            rings = [pts[parts[i]:parts[i + 1]] for i in range(npa)]
            if base_t == 3:
                geom = {"type": "MultiLineString", "coordinates": [[list(p) for p in r] for r in rings]}
            else:  # outer rings clockwise (negative area), holes counter-clockwise
                polys = []
                for r in rings:
                    if len(r) < 3:
                        continue
                    if ring_area(r) <= 0 or not polys:
                        polys.append([r])
                    else:
                        from shapely.geometry import Polygon as _P, Point as _Pt
                        hit = next((pp for pp in polys if _P(pp[0]).contains(_Pt(r[0]))), polys[-1])
                        hit.append(r)
                geom = {"type": "MultiPolygon", "coordinates": [[[list(p) for p in r] for r in pp] for pp in polys]}
        else:
            log(f"  shapefile shape type {st} skipped"); continue
        feats.append({"type": "Feature", "geometry": geom, "properties": props})
    return feats, (prj.decode("latin-1") if prj else None)


def ref_on_grid(ref, prof, label_field=None):
    """Reference labels on the map grid: GeoTIFF, GeoJSON/KML polygons or points, CSV points (lat, lon, label)."""
    H, W = prof["height"], prof["width"]
    out = np.zeros((H, W), np.int32)
    ext = Path(ref).suffix.lower()
    from pyproj import Transformer
    to_map = Transformer.from_crs("EPSG:4326", prof["crs"], always_xy=True)
    tr = prof["transform"]
    if ext in (".tif", ".tiff"):
        with rasterio.open(ref) as s:
            o2 = np.zeros((H, W), np.float32)
            reproject(s.read(1).astype(np.float32), o2, src_transform=s.transform, src_crs=s.crs, dst_transform=tr,
                      dst_crs=prof["crs"], resampling=Resampling.mode, src_nodata=s.nodata, dst_nodata=0)
            o2[~np.isfinite(o2)] = 0
            if s.nodata is not None and np.isfinite(s.nodata):
                o2[o2 == s.nodata] = 0
            return np.round(o2).astype(np.int32), {}
    feats, names = [], {}
    if ext in (".geojson", ".json"):
        gj = json.load(open(ref, encoding="utf-8"))
        feats = gj["features"] if "features" in gj else [gj]
        cname = ((gj.get("crs") or {}).get("properties") or {}).get("name")
        if cname and not any(t in cname.upper() for t in ("CRS84", "4326")):
            log(f"  GeoJSON CRS: {cname}")
            to_map = Transformer.from_crs(cname, prof["crs"], always_xy=True)
    elif ext == ".kml":
        txt = open(ref, encoding="utf8", errors="ignore").read()
        for pm in re.findall(r"<Placemark.*?</Placemark>", txt, re.S):
            nm = re.search(r"<name>(.*?)</name>", pm, re.S)
            for crd in re.findall(r"<coordinates>(.*?)</coordinates>", pm, re.S):
                pts = [tuple(map(float, c.split(",")[:2])) for c in crd.split()]
                geom = {"type": "Point", "coordinates": pts[0]} if len(pts) == 1 else {"type": "Polygon", "coordinates": [pts]}
                feats.append({"type": "Feature", "geometry": geom, "properties": {"label": (nm.group(1).strip() if nm else "1")}})
    elif ext == ".csv":
        rows = list(csv.DictReader(open(ref, encoding="utf8", errors="ignore")))
        k = {c.lower(): c for c in rows[0]}
        la = k.get("lat") or k.get("latitude") or k.get("y"); lo = k.get("lon") or k.get("longitude") or k.get("long") or k.get("x")
        lf = label_field or k.get("label") or k.get("class") or k.get("class_id") or k.get("value") or list(rows[0])[-1]
        for r in rows:
            feats.append({"type": "Feature", "geometry": {"type": "Point", "coordinates": [float(r[lo]), float(r[la])]},
                          "properties": {"label": r[lf]}})
    elif ext in (".shp", ".zip", ".dbf"):
        feats, wkt = read_shapefile(ref)
        if wkt:
            from pyproj import CRS
            src = CRS.from_wkt(wkt)
            if not src.is_geographic or src.to_epsg() != 4326:
                log(f"  shapefile CRS: {src.name}")
            to_map = Transformer.from_crs(src, prof["crs"], always_xy=True)
        else:
            log("  no .prj next to the shapefile: assuming lon/lat WGS84")
        log(f"  {len(feats)} shapes read from {Path(ref).name}; fields: {list((feats[0]['properties'] or {}).keys()) if feats else []}")
    else:
        sys.exit(f"Reference format {ext} not supported here; convert to GeoJSON/CSV/GeoTIFF/shapefile.")
    from rasterio.features import rasterize
    from shapely.geometry import shape, mapping
    from shapely.ops import transform as stf
    shapes = []
    for f in feats:
        pr = f.get("properties") or {}
        lab = pr.get(label_field) if label_field else None
        if lab is None:
            for kk in ("label", "class", "class_id", "value", "Class", "CLASS", "name", "Name", "id"):
                if kk in pr:
                    lab = pr[kk]; break
        lab = 1 if lab is None else lab
        try:
            v = int(float(lab))
        except (TypeError, ValueError):
            v = names.setdefault(str(lab), len(names) + 1)
        g = stf(lambda x, y, z=None: to_map.transform(x, y), shape(f["geometry"]))
        if g.geom_type in ("Point", "MultiPoint"):
            pts = [g] if g.geom_type == "Point" else list(g.geoms)
            for p in pts:
                c = int((p.x - tr.c) / tr.a); r = int((p.y - tr.f) / tr.e)
                if 0 <= r < H and 0 <= c < W:
                    out[r, c] = v
        else:
            shapes.append((mapping(g), v))
    if shapes:
        poly = rasterize(shapes, out_shape=(H, W), transform=tr, fill=0, dtype="int32")
        out = np.where(out > 0, out, poly)
    return out, {v: k for k, v in names.items()}


def confusion(pred, ref, mask):
    p, r = pred[mask].astype(np.int64), ref[mask].astype(np.int64)
    labs = sorted(set(np.unique(r)) | set(np.unique(p)))
    idx = {l: i for i, l in enumerate(labs)}
    M = np.zeros((len(labs), len(labs)), np.int64)
    np.add.at(M, (np.vectorize(idx.get)(r), np.vectorize(idx.get)(p)), 1)
    n = M.sum()
    oa = np.trace(M) / n if n else float("nan")
    pe = (M.sum(0) * M.sum(1)).sum() / n ** 2 if n else 0
    kappa = (oa - pe) / (1 - pe) if pe < 1 else float("nan")
    per = {}
    for l, i in idx.items():
        tp = M[i, i]; fp = M[:, i].sum() - tp; fn = M[i, :].sum() - tp
        per[int(l)] = {"precision": tp / (tp + fp) if tp + fp else None, "recall": tp / (tp + fn) if tp + fn else None,
                       "f1": 2 * tp / (2 * tp + fp + fn) if 2 * tp + fp + fn else None, "iou": tp / (tp + fp + fn) if tp + fp + fn else None,
                       "ref_pixels": int(M[i, :].sum()), "map_pixels": int(M[:, i].sum())}
    return {"labels": [int(x) for x in labs], "matrix_rows_ref_cols_map": M.tolist(), "overall_accuracy": oa, "kappa": kappa,
            "per_class": per, "pixels": int(n)}


def parse_map(s):
    """'1,2:1;3:2' -> {1:1, 2:1, 3:2}; codes not listed keep their value."""
    m = {}
    if not s:
        return m
    for part in s.split(";"):
        src, dst = part.split(":")
        for x in src.split(","):
            m[int(x)] = int(dst)
    return m


def remap(a, m, keep_others=True):
    if not m:
        return a
    out = a.copy() if keep_others else np.zeros_like(a)
    for k, v in m.items():
        out[a == k] = v
    return out


def cmd_score(a):
    with rasterio.open(a.map) as s:
        mp = s.read(1).astype(np.int32); prof = s.profile; nod = s.nodata
    ref, names = ref_on_grid(a.ref, prof, a.label_field)
    mp = remap(mp, parse_map(a.map_classes), not a.only_listed)
    ref = remap(ref, parse_map(a.ref_classes), not a.only_listed)
    mask = (ref != 0) if not a.ref_zero_is_class else np.ones_like(ref, bool)
    if nod is not None:
        mask &= s_valid(a.map, nod)
    if a.ignore:
        for v in a.ignore.split(","):
            mask &= (mp != int(v)) & (ref != int(v))
    res = confusion(mp, ref, mask)
    px = px_area(prof)
    res["scored_area"] = area(res["pixels"] * px)
    res["ref_names"] = names
    res["map"], res["ref"] = Path(a.map).name, Path(a.ref).name
    o = Path(a.out or "pol_out"); o.mkdir(parents=True, exist_ok=True)
    write_json(o / f"score_{Path(a.map).stem}_vs_{Path(a.ref).stem}.json", res)
    log(f"scored {res['pixels']:,} pixels = {atxt(res['scored_area']['km2'])}")
    log(f"overall accuracy {res['overall_accuracy']:.4f}   kappa {res['kappa']:.4f}")
    labs = res["labels"]
    log("confusion (rows = reference, columns = map): " + " ".join(f"{l:>9}" for l in labs))
    for l, row in zip(labs, res["matrix_rows_ref_cols_map"]):
        log(f"  ref {l:>4} {names.get(l, ''):12} " + " ".join(f"{v:>9,}" for v in row))
    for l, v in res["per_class"].items():
        f = lambda x: "—" if x is None else f"{x:.3f}"
        log(f"  class {l:>4} {names.get(l, ''):12} precision {f(v['precision'])} recall {f(v['recall'])} F1 {f(v['f1'])} IoU {f(v['iou'])}")


def s_valid(path, nod):
    with rasterio.open(path) as s:
        x = s.read(1)
    return ~((x == nod) | (np.isnan(x) if np.issubdtype(x.dtype, np.floating) else False))


def cmd_classify(a):
    X, prof = stack_tifs(a.tifs)
    if a.db:
        with np.errstate(divide="ignore", invalid="ignore"):
            X = np.where(X > 0, 10 * np.log10(X), np.nan)
    valid = np.all(np.isfinite(X), 0)
    F = X[:, valid].T.astype(np.float64)
    mu, sd = F.mean(0), F.std(0) + 1e-9
    Z = (F - mu) / sd
    o = Path(a.out or "pol_out") / "classify"; o.mkdir(parents=True, exist_ok=True)
    px = px_area(prof)
    cls = np.full(valid.shape, 0, np.uint8)
    if a.train:
        ref, names = ref_on_grid(a.train, prof, a.label_field)
        ref = remap(ref, parse_map(a.ref_classes))
        labs = [int(l) for l in np.unique(ref[valid]) if 0 < l < 255]
        rv = ref[valid]
        rng = np.random.default_rng(1)
        # hold out 30 % of the labelled pixels to score
        rv = np.where(np.isin(rv, labs), rv, 0)
        lab_idx = np.nonzero(rv != 0)[0]
        if getattr(a, "split", "random") == "block":
            # whole B x B pixel blocks go to train (70 %) or test (30 %): neighbours of a test pixel are not in training
            rr, cc = np.nonzero(valid)
            bid = (rr // a.block) * (valid.shape[1] // a.block + 1) + (cc // a.block)
            ub = np.unique(bid); is_te = np.zeros(bid.max() + 1, bool)
            is_te[rng.choice(ub, int(round(len(ub) * 0.3)), replace=False)] = True
            te_mask = is_te[bid[lab_idx]]
            tr_i, te_i = lab_idx[~te_mask], lab_idx[te_mask]
        else:
            rng.shuffle(lab_idx)
            cut = int(len(lab_idx) * 0.7)
            tr_i, te_i = lab_idx[:cut], lab_idx[cut:]
        means, icovs, logdets = [], [], []
        for l in labs:
            Zl = Z[tr_i][rv[tr_i] == l]
            if len(Zl) < Z.shape[1] + 2:
                Zl = Z[rv == l]
            m = Zl.mean(0); cv = np.cov(Zl.T) + np.eye(Z.shape[1]) * 1e-3
            means.append(m); icovs.append(np.linalg.inv(cv)); logdets.append(np.linalg.slogdet(cv)[1])
        best = np.full(len(Z), -np.inf); arg = np.zeros(len(Z), np.int64)
        for j, l in enumerate(labs):
            d = Z - means[j]
            ll = -0.5 * (np.einsum("ij,jk,ik->i", d, icovs[j], d) + logdets[j])
            better = ll > best
            best[better] = ll[better]; arg[better] = l
        cls[valid] = arg.astype(np.uint8)
        test = np.zeros(valid.shape, bool)
        vv = np.nonzero(valid.ravel())[0][te_i]
        test.ravel()[vv] = True
        refm = np.zeros(valid.shape, np.int32); refm[valid] = rv
        res = confusion(cls.astype(np.int32), refm, test)
        res["method"] = ("Gaussian maximum likelihood, " + (f"{a.block} x {a.block} px blocks: 70 % of blocks train, 30 % held out to score"
                         if getattr(a, "split", "random") == "block" else "70 % of labelled pixels to train, 30 % held out to score (random pixels)"))
        res["split"] = getattr(a, "split", "random")
        res["ref_names"] = names
        write_json(o / "classify_ml_holdout_score.json", res)
        log(f"held-out pixels {res['pixels']:,}: overall accuracy {res['overall_accuracy']:.4f}, kappa {res['kappa']:.4f}")
        k = len(labs)
        names_l = [names.get(int(l), str(int(l))) for l in labs]
        tif_cls = cls
    else:
        lab, c = kmeans(Z, a.k)
        cls[valid] = (lab + 1).astype(np.uint8)
        k = a.k
        cent = c * sd + mu
        names_l = [f"class {i + 1}: " + ", ".join(f"{v:.1f}" for v in cent[i]) for i in range(k)]
        log("k-means centres (feature units, input order): ")
        for n in names_l:
            log("  " + n)
        tif_cls = cls
    tif_cls = np.where(valid, tif_cls, 255).astype(np.uint8)
    save_tif(o / "classes.tif", tif_cls, prof, "uint8", 255)
    cols = ["#1e3a8a", "#60a5fa", "#a3a3a3", "#84cc16", "#15803d", "#f59e0b", "#dc2626", "#7c3aed", "#0f766e", "#be185d"]
    if a.train:
        pic = np.full(valid.shape, 255, np.uint8)
        for j, l in enumerate(labs):
            pic[tif_cls == l] = j + 1
    else:
        pic = tif_cls
    save_classes(o / "classes.png", pic, names_l, cols, "Classes", px)
    areas = {n: area((pic == i + 1).sum() * px) for i, n in enumerate(names_l)}
    write_json(o / "classes_areas.json", areas)
    for n, v in areas.items():
        log(f"  {n:50} {atxt(v['km2'])}")
    log(f"outputs in {o}")



# ------------------------------------------------------------------ references onto the map grid
def cmd_refgrid(a):
    """Put reference rasters (any CRS, any size, several tiles) on the grid of MAP. GDAL warps lazily (no huge mosaic)."""
    with rasterio.open(a.grid) as g:
        prof = g.profile
    H, W = prof["height"], prof["width"]
    rs = {"mode": Resampling.mode, "average": Resampling.average, "nearest": Resampling.nearest, "max": Resampling.max}[a.resampling]
    out = np.full((H, W), np.nan, np.float32)
    for r in a.refs:
        with rasterio.open(r) as s:
            tmp = np.full((H, W), np.nan, np.float32)
            reproject(rasterio.band(s, 1), tmp, dst_transform=prof["transform"], dst_crs=prof["crs"], resampling=rs,
                      src_nodata=s.nodata if a.src_nodata is None else a.src_nodata, dst_nodata=np.nan)
            out = np.where(np.isfinite(out), out, tmp)
    o = Path(a.output); o.parent.mkdir(parents=True, exist_ok=True)
    if a.water_codes or a.min is not None:
        w = np.full((H, W), 255, np.uint8)
        ok = np.isfinite(out)
        if a.water_codes:
            codes = [int(x) for x in a.water_codes.split(",")]
            w[ok] = np.isin(np.round(out[ok]).astype(int), codes).astype(np.uint8)
        else:
            w[ok] = (out[ok] >= a.min).astype(np.uint8)
        save_tif(o, w, prof, "uint8", 255)
        px = px_area(prof)
        log(f"reference water {atxt((w == 1).sum() * px)} of {atxt(ok.sum() * px)} covered -> {o}")
    else:
        save_tif(o, out, prof, "float32", np.nan)
        v = out[np.isfinite(out)]
        u, c = np.unique(np.round(v).astype(int), return_counts=True)
        px = px_area(prof)
        if len(u) <= 30:
            for uu, cc in zip(u, c):
                log(f"  value {uu:>4}: {atxt(cc * px)}")
        log(f"-> {o}")



def cmd_report(a):
    """Collect every *_summary.json / compare.json / score_*.json / reservoir_areas.json under a folder into results.md."""
    root = Path(a.folder)
    out = [f"# Results ({time.strftime('%Y-%m-%d %H:%M')})", "", "Every area in km² and acres. Generated by nisar_pol.py report from the JSON files.", ""]
    def ar(v):
        return f"{v['km2']:,.2f} km² ({v['acres']:,} ac)" if isinstance(v, dict) and "km2" in v else str(v)
    for f in sorted(root.rglob("*.json")):
        if "_layers" in f.parts:
            continue
        try:
            d = json.load(open(f, encoding="utf-8"))
        except Exception:  # noqa: BLE001
            continue
        rel = f.relative_to(root)
        if f.name == "water_summary.json":
            out += [f"## Water: {rel.parent}", f"- file {d.get('file')}, pol {d.get('pol')}, threshold {d.get('threshold_db', 0):.2f} dB ({d.get('method')})",
                    f"- inland water {ar(d['inland_water'])}; sea {ar(d['sea'])}; valid {ar(d['valid'])}",
                    f"- incidence normalisation {d.get('incidence_normalisation_db_per_deg')} dB/deg; opening {d.get('opening_px')}; min body {d.get('min_body_km2')} km²", ""]
        elif f.name == "fp_summary.json":
            s_ = d["freeman_durden_share_of_power"]
            out += [f"## Quad-pol: {rel.parent}", f"- valid {ar(d['valid'])}; phase calibration {json.dumps(d.get('phase_calibration', {}))}",
                    f"- Freeman-Durden share of power: surface {100 * s_['surface']:.1f} %, double {100 * s_['double']:.1f} %, volume {100 * s_['volume']:.1f} %"]
            out += [f"- {k}: {ar(v)}" for k, v in d["h_alpha_zones"].items()] + [""]
        elif f.name == "cp_summary.json":
            s_ = d["share_of_power"]
            out += [f"## Compact-pol m-chi ({d['kind']}): {rel.parent}", f"- valid {ar(d['valid'])}; odd {100 * s_['odd']:.1f} %, even {100 * s_['even']:.1f} %, volume {100 * s_['volume']:.1f} %",
                    f"- odd-sense check {json.dumps(d['odd_sense_check'])}", ""]
        elif f.name == "dp_summary.json":
            out += [f"## Dual-pol classes: {rel.parent}"] + [f"- class {c['class']}: HH {c['hh_db']:.2f} dB, HV {c['hv_db']:.2f} dB, {c['km2']:,.2f} km² ({c['acres']:,} ac)" for c in d["classes"]] + [""]
        elif f.name == "ls_summary.json":
            out += [f"## L vs S {d['date']}: {rel.parent}", f"- common valid {ar(d['common_valid'])}"]
            for k, v in d["per_pol"].items():
                iw = v["inland_water"]
                out.append(f"- {k}: L {ar(iw['L'])}, S {ar(iw['S'])}, both {ar(iw['both'])}, F1 {iw['agreement_f1_S_vs_L']:.3f}; "
                           f"median S−L {v['db']['S_minus_L_median']:+.2f} dB, r {v['db']['pearson_r_db']:.3f}")
            out.append("")
        elif f.name == "compare.json":
            out += [f"## Compare {d['label_a']} vs {d['label_b']}: {rel.parent}", f"- common valid {ar(d['common_valid'])}; {d['label_a']} {ar(d['water_a'])}; {d['label_b']} {ar(d['water_b'])}; both {ar(d['both'])}; F1 {d['f1_like_overlap']:.3f}", ""]
        elif isinstance(d, dict) and "threshold_method" in d and "class_km2" in d:   # thresh_map.py
            line = [f"## Threshold map: {rel}", f"- {Path(d['layer']).name} {'(dB) ' if d.get('db') else ''}{d['rule']} ({d['threshold_method']}): "
                    f"{d['class_km2']:,.2f} km² ({d['class_acres']:,} ac) of {d['valid_km2']:,.2f} km² valid"]
            g = d.get("agreement")
            if g:
                line.append(f"- vs {Path(g['reference']).name} ({g['ref_classes']}) on {g['scored_km2']:,.2f} km² ({g['scored_acres']:,} ac): "
                            f"P {g['precision']:.3f}, R {g['recall']:.3f}, F1 {g['f1']:.3f}, overall {g['overall_agreement']:.3f}, kappa {g['kappa']:.3f}")
            out += line + [""]
        elif isinstance(d, dict) and "jrc_water50" in d and "map" in d:   # run_sband.sh inland agreement
            out += [f"## Inland water agreement: {rel} (map {d['map']})"] + [
                f"- vs {k}: P {v['precision']:.3f}, R {v['recall']:.3f}, F1 {v['f1']:.3f}" for k, v in d.items() if isinstance(v, dict)] + [""]
        elif f.name.startswith("score_") or f.name == "classify_ml_holdout_score.json":
            out += [f"## Score: {rel}", f"- scored {d.get('pixels'):,} pixels; overall accuracy {d['overall_accuracy']:.4f}; kappa {d['kappa']:.4f}"]
            out += [f"- class {k}: P {v['precision'] if v['precision'] is None else round(v['precision'], 3)}, R {v['recall'] if v['recall'] is None else round(v['recall'], 3)}, F1 {v['f1'] if v['f1'] is None else round(v['f1'], 3)}" for k, v in d["per_class"].items()] + [""]
        elif f.name == "reservoir_areas.json":
            out += [f"## Reservoirs: {rel.parent}"] + [f"- {r['reservoir']}: {r['km2']:,.2f} km² ({r['acres']:,} ac) in {Path(r['map']).parent.name}/{Path(r['map']).name} (box covered {r['box_covered_share']:.0%})" for r in d] + [""]
    Path(a.output).write_text("\n".join(out), encoding="utf-8")
    log(f"wrote {a.output} ({len(out)} lines)")



WGS84_PRJ = ('GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563]],'
             'PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]]')


def write_shapefile(base, feats, fields):
    """Plain-Python polygon shapefile (.shp .shx .dbf .prj, WGS84) + a .zip of the four. fields: [(name<=10, width, decimals)]."""
    import struct, zipfile, datetime as _dt
    from shapely.geometry import shape
    from shapely.geometry.polygon import orient
    base = Path(base)
    recs, allb = [], [np.inf, np.inf, -np.inf, -np.inf]
    for f in feats:
        g = shape(f["geometry"])
        polys = list(g.geoms) if g.geom_type == "MultiPolygon" else [g]
        rings = []
        for pg in polys:
            pg = orient(pg, sign=-1.0)  # shapefile: outer ring clockwise, holes counter-clockwise
            rings.append(list(pg.exterior.coords)); rings += [list(r.coords) for r in pg.interiors]
        pts = [p_ for r in rings for p_ in r]
        xs = [p_[0] for p_ in pts]; ys = [p_[1] for p_ in pts]
        bb = (min(xs), min(ys), max(xs), max(ys))
        allb = [min(allb[0], bb[0]), min(allb[1], bb[1]), max(allb[2], bb[2]), max(allb[3], bb[3])]
        parts, k = [], 0
        for r in rings:
            parts.append(k); k += len(r)
        c = struct.pack("<i4d2i", 5, *bb, len(rings), len(pts)) + struct.pack(f"<{len(parts)}i", *parts) + \
            b"".join(struct.pack("<2d", p_[0], p_[1]) for p_ in pts)
        recs.append(c)
    if not recs:
        allb = [0, 0, 0, 0]
    def header(total_bytes):
        return struct.pack(">7i", 9994, 0, 0, 0, 0, 0, total_bytes // 2) + struct.pack("<2i4d4d", 1000, 5, *allb, 0, 0, 0, 0)
    shp_len = 100 + sum(8 + len(c) for c in recs)
    shp, shx, off = [header(shp_len)], [header(100 + 8 * len(recs))], 100
    for i, c in enumerate(recs, 1):
        shp.append(struct.pack(">2i", i, len(c) // 2) + c)
        shx.append(struct.pack(">2i", off // 2, len(c) // 2)); off += 8 + len(c)
    Path(str(base) + ".shp").write_bytes(b"".join(shp))
    Path(str(base) + ".shx").write_bytes(b"".join(shx))
    t = _dt.date.today()
    rl = 1 + sum(w for _, w, _ in fields)
    dbf = [struct.pack("<4BIHH20x", 3, t.year - 1900, t.month, t.day, len(feats), 32 + 32 * len(fields) + 1, rl)]
    for nm, w, dec in fields:
        dbf.append(struct.pack("<11sc4xBB14x", nm.encode()[:10], b"N", w, dec))
    dbf.append(b"\r")
    for f in feats:
        row = b" "
        for nm, w, dec in fields:
            v = f["properties"].get(nm, 0)
            row += (f"{v:.{dec}f}" if dec else f"{int(v)}").rjust(w)[:w].encode()
        dbf.append(row)
    dbf.append(b"\x1a")
    Path(str(base) + ".dbf").write_bytes(b"".join(dbf))
    Path(str(base) + ".prj").write_text(WGS84_PRJ)
    with zipfile.ZipFile(str(base) + "_shapefile.zip", "w", zipfile.ZIP_DEFLATED) as z:
        for e in (".shp", ".shx", ".dbf", ".prj"):
            z.write(str(base) + e, base.name + e)
    return str(base) + "_shapefile.zip"


def cmd_vectorize(a):
    """Class GeoTIFF -> GeoJSON polygons in WGS84 (lon/lat), with class, area km2 and acres per polygon."""
    from rasterio.features import shapes
    from shapely.geometry import shape, mapping
    from shapely.ops import transform as stf
    from pyproj import Transformer
    with rasterio.open(a.tif) as s:
        arr = s.read(1); prof = s.profile
    codes = [int(x) for x in a.codes.split(",")]
    mask = np.isin(arr, codes)
    to_ll = Transformer.from_crs(prof["crs"], "EPSG:4326", always_xy=True).transform
    feats = []
    px = px_area(prof)
    for geom, val in shapes(arr.astype(np.int32), mask=mask, transform=prof["transform"], connectivity=8):
        g = shape(geom)
        km2 = g.area / 1e6
        if km2 < a.min_km2:
            continue
        if a.simplify:
            g = g.simplify(a.simplify * prof["transform"].a, preserve_topology=True)
        gl = stf(to_ll, g)
        c = gl.representative_point()
        feats.append({"type": "Feature", "geometry": mapping(gl),
                      "properties": {"class": int(val), "area_km2": round(km2, 4), "area_acres": round(km2 / ACRE_KM2, 1),
                                     "lat": round(c.y, 5), "lon": round(c.x, 5)}})
    feats.sort(key=lambda f: -f["properties"]["area_km2"])
    out = a.output or str(Path(a.tif).with_suffix(".geojson"))
    json.dump({"type": "FeatureCollection", "name": Path(a.tif).stem,
               "crs_note": "WGS84 lon/lat; areas computed in the map projection " + str(prof["crs"]), "features": feats}, open(out, "w", encoding="utf-8"))
    tot = sum(f["properties"]["area_km2"] for f in feats)
    log(f"{len(feats)} polygons, total {atxt(tot)} -> {out}")
    if getattr(a, "shp", False):
        for f in feats:  # dbf field names are at most 10 letters
            f["properties"]["area_ac"] = f["properties"]["area_acres"]
        z = write_shapefile(Path(out).with_suffix(""), feats,
                            [("class", 6, 0), ("area_km2", 16, 4), ("area_ac", 16, 1), ("lat", 11, 5), ("lon", 11, 5)])
        log(f"shapefile (WGS84): {Path(out).with_suffix('.shp')} + .shx .dbf .prj, zipped: {z}")


# ------------------------------------------------------------------ main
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
    global HYDRO
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)

    def common(p):
        p.add_argument("--looks", type=int, help="block size (default: whatever gives 80 m)")
        p.add_argument("--bbox", help="S,W,N,E degrees")
        p.add_argument("--center", help="LAT,LON"); p.add_argument("--km", type=float, default=40)
        p.add_argument("--out", default="pol_out"); p.add_argument("--cache", help="folder for multilooked layers")
        p.add_argument("--no-mask", action="store_true", help="keep pixels the NISAR mask layer marks invalid")
    p = sub.add_parser("layers"); p.add_argument("files", nargs="+"); p.set_defaults(fn=cmd_layers)
    p = sub.add_parser("fp"); p.add_argument("file"); common(p)
    p.add_argument("--sym", action="store_true", help="use (HV+VH)/2 (reads 4 more layers)")
    p.add_argument("--no-phase-cal", action="store_true", help="do not remove the HH-VV / HV-VH channel phase offsets")
    p.add_argument("--water-ref", help="water GeoTIFF (1 or 2 = water) for the phase calibration"); p.set_defaults(fn=cmd_fp)
    p = sub.add_parser("cp"); p.add_argument("file"); common(p)
    p.add_argument("--from-fp", action="store_true", help="simulate compact-pol from a quad-pol file")
    p.add_argument("--sym", action="store_true"); p.add_argument("--no-phase-cal", action="store_true")
    p.add_argument("--water-ref", help="water GeoTIFF (1 = water) to decide the odd-bounce circular sense"); p.set_defaults(fn=cmd_cp)
    p = sub.add_parser("dp"); p.add_argument("file"); common(p); p.add_argument("--k", type=int, default=5); p.set_defaults(fn=cmd_dp)
    p = sub.add_parser("water"); p.add_argument("file"); common(p)
    p.add_argument("--pol", default="HH"); p.add_argument("--thr", default="auto", help="auto (KI on bimodal tiles), ki, otsu or dB")
    p.add_argument("--dem", action="append"); p.add_argument("--max-slope", type=float, default=7)
    p.add_argument("--sea-km2", type=float, default=1000)
    p.add_argument("--inc-norm", action="store_true", help="flatten backscatter vs incidence angle (slope fitted on land) before the threshold")
    p.add_argument("--open", type=int, default=0, help="morphological opening K x K pixels (removes speckle; 3 recommended)")
    p.add_argument("--min-km2", type=float, default=0, help="drop water bodies smaller than this (km2)")
    p.add_argument("--tag", default="", help="suffix for the output folder")
    p.set_defaults(fn=cmd_water)
    p = sub.add_parser("geometry"); p.add_argument("file"); common(p); p.set_defaults(fn=cmd_geometry)
    p = sub.add_parser("ls"); p.add_argument("lfile"); p.add_argument("sfile"); common(p)
    p.add_argument("--thr", default="auto"); p.add_argument("--dem", action="append"); p.add_argument("--max-slope", type=float, default=7)
    p.add_argument("--sea-km2", type=float, default=1000); p.set_defaults(fn=cmd_ls)
    p = sub.add_parser("bodies"); p.add_argument("water"); p.add_argument("--codes", default="1")
    p.add_argument("--top", type=int, default=25); p.add_argument("--names"); p.add_argument("--out", default="pol_out"); p.set_defaults(fn=cmd_bodies)
    p = sub.add_parser("reservoirs"); p.add_argument("osm", help="JSON list of {name, bbox_snwe, osm}"); p.add_argument("maps", nargs="+")
    p.add_argument("--codes", default="1"); p.add_argument("--out", default="pol_out"); p.set_defaults(fn=cmd_reservoirs)
    p = sub.add_parser("zonal"); p.add_argument("polygons", help="GeoJSON / KML / shapefile (.shp or .zip)"); p.add_argument("maps", nargs="+")
    p.add_argument("--codes", default="1", help="map codes to count, or 'all'"); p.add_argument("--name-field"); p.add_argument("--out", default="pol_out/zonal")
    p.set_defaults(fn=cmd_zonal)
    p = sub.add_parser("compare"); p.add_argument("a"); p.add_argument("b"); p.add_argument("--codes", default="1")
    p.add_argument("--exclude-codes", help="leave out these codes in either map (e.g. 2 = sea)")
    p.add_argument("--label-a", default="A"); p.add_argument("--label-b", default="B"); p.add_argument("--name", default="compare")
    p.add_argument("--out", default="pol_out"); p.set_defaults(fn=cmd_compare)
    p = sub.add_parser("classify"); p.add_argument("tifs", nargs="+"); p.add_argument("--k", type=int, default=6)
    p.add_argument("--db", action="store_true", help="inputs are linear power: convert to dB first")
    p.add_argument("--train", help="labels (GeoTIFF / GeoJSON / KML / CSV points) for supervised classes")
    p.add_argument("--label-field"); p.add_argument("--ref-classes", help="remap labels, e.g. '10,20:1;80:2'")
    p.add_argument("--split", choices=["random", "block"], default="random", help="hold-out by random pixels or by whole blocks (honest)")
    p.add_argument("--block", type=int, default=64, help="block size in pixels for --split block")
    p.add_argument("--out", default="pol_out"); p.set_defaults(fn=cmd_classify)
    p = sub.add_parser("score"); p.add_argument("map"); p.add_argument("ref")
    p.add_argument("--map-classes", help="remap map codes, e.g. '1,2,3:1;0:2'"); p.add_argument("--ref-classes", help="e.g. '80:1;10,20,30,40:2'")
    p.add_argument("--only-listed", action="store_true", help="codes not in the remap become 0 (not scored on the reference side)")
    p.add_argument("--label-field"); p.add_argument("--ignore", help="codes to leave out, e.g. 255")
    p.add_argument("--ref-zero-is-class", action="store_true"); p.add_argument("--out", default="pol_out"); p.set_defaults(fn=cmd_score)
    p = sub.add_parser("refgrid", help="reference rasters onto a map grid"); p.add_argument("grid"); p.add_argument("refs", nargs="+")
    p.add_argument("-o", "--output", required=True); p.add_argument("--resampling", default="mode", help="mode (classes), average (fractions, %%), nearest, max")
    p.add_argument("--water-codes", help="reference codes that are water (e.g. WorldCover 80) -> 1/0 mask")
    p.add_argument("--min", type=float, help="value >= min is water (e.g. JRC occurrence 50)")
    p.add_argument("--src-nodata", type=float); p.set_defaults(fn=cmd_refgrid)
    p = sub.add_parser("vectorize"); p.add_argument("tif"); p.add_argument("--codes", default="1"); p.add_argument("--shp", action="store_true", help="also write an ESRI shapefile (+ zip)")
    p.add_argument("--min-km2", type=float, default=0.0); p.add_argument("--simplify", type=float, default=0.5, help="in pixels (0 = off)")
    p.add_argument("-o", "--output"); p.set_defaults(fn=cmd_vectorize)
    p = sub.add_parser("report"); p.add_argument("folder"); p.add_argument("-o", "--output", default="results.md"); p.set_defaults(fn=cmd_report)
    a = ap.parse_args(_argv_globbed())
    HYDRO = find_hydro()
    if a.cmd not in ("score", "classify", "bodies", "layers", "refgrid", "reservoirs", "compare", "report", "vectorize", "zonal"):
        log(f"reader: {'nisar_hydro ' + HYDRO if HYDRO else 'h5py (no nisar_hydro found; slower)'}")
    t = time.time()
    try:
        a.fn(a)
    except FileNotFoundError as e:
        sys.exit(f"error: file not found: {e.filename or e}\n  Check the folder (cd) and the name. Put quotes around paths with spaces.")
    except MemoryError:
        sys.exit("error: not enough memory. Close other programs, or run a crop first: --center LAT,LON --km 40, or bigger pixels: --looks 16")
    except KeyError as e:
        sys.exit(f"error: this file has no layer {e}. Run `layers FILE` to see what it has (DP files have no VV; CP files have RH/RV).")
    log(f"done in {time.time() - t:.1f} s")


if __name__ == "__main__":
    main()
