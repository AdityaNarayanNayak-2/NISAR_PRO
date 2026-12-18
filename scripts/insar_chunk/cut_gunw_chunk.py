#!/usr/bin/env python3
"""Cut one small piece ("chunk") out of a real NASA NISAR GUNW, keeping the GUNW layout.

For hands-on sessions: a full GUNW is about 2.3 GB; the piece is a few tens of MB and opens in
NISAR Pro (InSAR page, Infrastructure page, Viewer) and in nisar_hydro exactly like the full file.

    python3 cut_gunw_chunk.py GUNW.h5 --point 30.92,79.08 [--size 512] [--out-dir DIR]

What it does:
- The window is SIZE x SIZE pixels of the 80 m unwrapped grid, centred on the point
  (512 px = 40.96 km, the size of one HDF5 storage chunk in the NASA file). It is moved inside
  the frame if the point is near an edge.
- Every grid layer is cut to the same map box: unwrapped (80 m), pixel offsets (80 m),
  wrapped (20 m, 4 x as many pixels), and the 3-D radarGrid cubes (500 m) with 2 extra cells
  on each side so interpolation still works at the box edge.
- Everything else (orbit, attitude, identification, processing info) is copied unchanged.
- Changed on purpose: identification/boundingPolygon (the piece's box), the min/max/mean/stddev
  attributes of cut layers (recomputed on the piece), dimension scales (re-attached).
- Root attributes `subset_*` record the source granule and the exact rows/cols.

Output name: <source name>_CHUNK_<label>.h5 so NISAR Pro still reads track, frame and dates.
"""
import argparse
import os
import sys

import h5py
import numpy as np
from pyproj import Transformer

STATS = ("min_value", "max_value", "mean_value", "sample_stddev")
SKIP_ATTRS = ("DIMENSION_LIST", "REFERENCE_LIST")
CUBE_MARGIN = 2


def grid_groups(f):
    """Groups that hold their own xCoordinates + yCoordinates (1-D)."""
    out = {}

    def visit(name, obj):
        if isinstance(obj, h5py.Group) and "xCoordinates" in obj and "yCoordinates" in obj:
            x, y = obj["xCoordinates"], obj["yCoordinates"]
            if x.ndim == 1 and y.ndim == 1:
                out[name] = (x[:], y[:])

    f.visititems(visit)
    return out


def owner(path, grids):
    """Nearest ancestor group (or the group itself) that has coordinates."""
    parts = path.split("/")
    for i in range(len(parts) - 1, 0, -1):
        g = "/".join(parts[:i])
        if g in grids:
            return g
    return None


def index_range(centres, lo, hi, margin):
    """Indices whose pixel centre lies inside [lo, hi], widened by margin cells."""
    idx = np.nonzero((centres >= lo) & (centres <= hi))[0]
    if idx.size == 0:
        return None
    return max(int(idx[0]) - margin, 0), min(int(idx[-1]) + 1 + margin, centres.size)


def copy_attrs(src, dst):
    for k, v in src.attrs.items():
        if k in SKIP_ATTRS:
            continue
        try:
            dst.attrs[k] = v
        except (TypeError, ValueError):
            pass  # object references and other types that cannot cross files


def recompute_stats(ds, data):
    if not any(k in ds.attrs for k in STATS) or np.iscomplexobj(data) or data.dtype.kind not in "fiu":
        return
    v = data.astype(np.float64)
    fill = ds.attrs.get("_FillValue")
    ok = np.isfinite(v)
    if fill is not None:
        ok &= v != np.asarray(fill, dtype=np.float64).ravel()[0]
    v = v[ok]
    if v.size == 0:
        return
    vals = {"min_value": v.min(), "max_value": v.max(), "mean_value": v.mean(), "sample_stddev": v.std(ddof=1) if v.size > 1 else 0.0}
    for k, val in vals.items():
        if k in ds.attrs:
            ds.attrs[k] = np.asarray(val, dtype=ds.attrs[k].dtype if hasattr(ds.attrs[k], "dtype") else np.float64)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("gunw")
    ap.add_argument("--point", required=True, help="lat,lon at the centre of the piece")
    ap.add_argument("--size", type=int, default=512, help="pixels of the 80 m grid per side (default 512 = 40.96 km)")
    ap.add_argument("--label", default=None, help="name tag, e.g. GANGOTRI (default: the point)")
    ap.add_argument("--out-dir", default=".")
    a = ap.parse_args()
    lat, lon = (float(s) for s in a.point.split(","))

    src = h5py.File(a.gunw, "r")
    inst = next(k for k in src["science"] if k.endswith("SAR"))
    base = f"science/{inst}/GUNW"
    unw = f"{base}/grids/frequencyA/unwrappedInterferogram"
    proj = src[f"{unw}/projection"]
    epsg = int(proj.attrs.get("epsg_code", proj[()]))
    x, y = src[f"{unw}/xCoordinates"][:], src[f"{unw}/yCoordinates"][:]
    dx, dy = float(x[1] - x[0]), float(y[0] - y[1])
    px, py = Transformer.from_crs(4326, epsg, always_xy=True).transform(lon, lat)
    col, row = int((px - (x[0] - dx / 2)) // dx), int(((y[0] + dy / 2) - py) // dy)
    if not (0 <= row < y.size and 0 <= col < x.size):
        sys.exit(f"the point {lat},{lon} is outside this GUNW")
    n = min(a.size, y.size, x.size)
    r0 = min(max(row - n // 2, 0), y.size - n)
    c0 = min(max(col - n // 2, 0), x.size - n)
    # map box (pixel edges) of the piece
    xlo, xhi = x[c0] - dx / 2, x[c0 + n - 1] + dx / 2
    yhi, ylo = y[r0] + dy / 2, y[r0 + n - 1] - dy / 2

    grids = grid_groups(src)
    cuts = {}
    for g, (gx, gy) in grids.items():
        margin = CUBE_MARGIN if "radarGrid" in g else 0
        rc = index_range(gx, xlo, xhi, margin)
        rr = index_range(gy, ylo, yhi, margin)
        if rc and rr:
            cuts[g] = (rr, rc, gy.size, gx.size)

    label = a.label or f"{lat:.3f}N_{lon:.3f}E".replace("-", "m")
    stem = os.path.basename(a.gunw)
    stem = stem[:-3] if stem.endswith(".h5") else stem
    out_path = os.path.join(a.out_dir, f"{stem}_CHUNK_{label}.h5")
    os.makedirs(a.out_dir, exist_ok=True)

    dims = []  # (dataset path, axis, scale path) to re-attach
    with h5py.File(out_path, "w") as dst:
        copy_attrs(src, dst)

        def visit(name, obj):
            if isinstance(obj, h5py.Group):
                copy_attrs(obj, dst.require_group(name))
                return
            if isinstance(obj, h5py.Datatype):  # named (committed) type, e.g. the complex type
                dst[name] = obj.dtype
                return
            g = owner(name, grids)
            sl = None
            if g in cuts and obj.ndim >= 1:
                (ra, rb), (ca, cb), ny, nx = cuts[g]
                leaf = name.rsplit("/", 1)[1]
                if leaf == "xCoordinates" and obj.shape == (nx,):
                    sl = np.s_[ca:cb]
                elif leaf == "yCoordinates" and obj.shape == (ny,):
                    sl = np.s_[ra:rb]
                elif obj.ndim >= 2 and obj.shape[-2:] == (ny, nx):
                    sl = (Ellipsis, slice(ra, rb), slice(ca, cb))
            data = obj[sl] if sl is not None else obj[()]
            kw = {}
            if obj.shape != () and obj.chunks:
                kw["chunks"] = tuple(min(c, s) for c, s in zip(obj.chunks, np.shape(data)))
                if obj.compression:
                    kw.update(compression=obj.compression, compression_opts=obj.compression_opts, shuffle=obj.shuffle)
            d = dst.create_dataset(name, data=data, **kw)
            copy_attrs(obj, d)
            if sl is not None:
                recompute_stats(d, data)
            if "DIMENSION_LIST" in obj.attrs:
                for i, dim in enumerate(obj.dims):
                    for scale in dim.values():
                        dims.append((name, i, scale.name.lstrip("/")))

        src.visititems(visit)

        for name, i, scale in dims:
            try:
                s = dst[scale]
                if not h5py.h5ds.is_scale(s.id):
                    s.make_scale()
                dst[name].dims[i].attach_scale(s)
            except (KeyError, ValueError, RuntimeError):
                pass

        to_ll = Transformer.from_crs(epsg, 4326, always_xy=True)
        ring = [to_ll.transform(xx, yy) for xx, yy in ((xlo, yhi), (xhi, yhi), (xhi, ylo), (xlo, ylo), (xlo, yhi))]
        bp = f"science/{inst}/identification/boundingPolygon"
        if bp in dst:
            wkt = "POLYGON ((" + ", ".join(f"{lo:.6f} {la:.6f}" for lo, la in ring) + "))"
            attrs = dict(dst[bp].attrs)
            del dst[bp]
            dst.create_dataset(bp, data=np.bytes_(wkt))
            for k, v in attrs.items():
                dst[bp].attrs[k] = v

        dst.attrs["subset_of"] = np.bytes_(os.path.basename(a.gunw))
        dst.attrs["subset_point_lat_lon"] = np.array([lat, lon])
        dst.attrs["subset_rows_80m"] = np.array([r0, r0 + n], dtype=np.int64)
        dst.attrs["subset_cols_80m"] = np.array([c0, c0 + n], dtype=np.int64)
        dst.attrs["subset_note"] = np.bytes_(
            "A piece of a NASA NISAR GUNW cut by NISAR Pro scripts/insar_chunk/cut_gunw_chunk.py. "
            "Values are copied unchanged; only the grids are cut, the bounding polygon and layer statistics are for the piece.")

    km = n * dx / 1000
    sw = to_ll.transform(xlo, ylo)
    ne = to_ll.transform(xhi, yhi)
    print(f"source      {os.path.basename(a.gunw)}")
    print(f"point       {lat}, {lon} -> row {row}, col {col} of the 80 m grid")
    print(f"piece       rows {r0}-{r0 + n}, cols {c0}-{c0 + n} ({n} x {n} px, {km:.2f} km x {km:.2f} km, "
          f"{km * km:.2f} km2 / {km * km / 0.004046856:,.0f} acres)")
    print(f"box         S {sw[1]:.5f} W {sw[0]:.5f} N {ne[1]:.5f} E {ne[0]:.5f}")
    for g, ((ra, rb), (ca, cb), ny, nx) in cuts.items():
        print(f"  {g.split('/GUNW/')[-1]:<55} {rb - ra} x {cb - ca} of {ny} x {nx}")
    print(f"written     {out_path} ({os.path.getsize(out_path) / 1e6:.1f} MB)")


if __name__ == "__main__":
    main()
