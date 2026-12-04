#!/usr/bin/env python3
"""Agreement of any water map with Sentinel-2 (optical), for any area and date. Needs internet.

  python s2_agree.py MAP.tif [--water 1] [--date 2026-09-12] [--days 2] [--ndwi 0] [--out s2_out]

MAP.tif: any GeoTIFF where some values mean water, e.g.
  nisar_hydro water_<date>.tif        (1 = water, 0 = dry, 255 = no data)   -> --water 1   (default)
  NISAR Pro class map *_flood_class.tif (water on the later date = 1,2,3)  -> --water 1,2,3
The date is read from the file name (water_20260912.tif) or given with --date.

What it does: finds Sentinel-2 L2A scenes (Microsoft Planetary Computer, free, no login) over the
map within --days of the date, mosaics them (closest date first), drops cloud, cloud shadow,
cirrus and no-data (grown by 3 pixels), computes NDWI = (green - NIR) / (green + NIR) on the map's
own grid, calls NDWI >= --ndwi water, and scores the map on the clear pixels.

This is agreement with an optical map, not accuracy: optical cannot see water under crops or trees,
turbid water can have low NDWI, and the two satellites pass at different times.
"""
import argparse, datetime as dt, json, os, re, sys
import numpy as np
for _s in (sys.stdout, sys.stderr):  # Windows: pipes and redirects default to cp1252, which cannot print some signs
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:  # noqa: BLE001
        pass
try:
    import rasterio, requests
    from rasterio.enums import Resampling
    from rasterio.warp import reproject, transform_bounds
except ImportError:
    sys.exit("needs: pip install numpy rasterio requests")

STAC = "https://planetarycomputer.microsoft.com/api/stac/v1/search"
TOKEN = "https://planetarycomputer.microsoft.com/api/sas/v1/token/sentinel-2-l2a"
BAD_SCL = (0, 1, 3, 8, 9, 10, 11)  # no data, defective, cloud shadow, cloud medium/high, cirrus, snow
UA = {"User-Agent": "NISAR-Pro"}
ACRE_KM2 = 0.004046856


def grow(mask, r):
    out = mask.astype(np.int32)
    for axis in (0, 1):
        pad = [(0, 0), (0, 0)]; pad[axis] = (r + 1, r)
        c = np.cumsum(np.pad(out, pad), axis=axis); n = out.shape[axis]
        out = ((np.take(c, range(2 * r + 1, 2 * r + 1 + n), axis=axis) - np.take(c, range(0, n), axis=axis)) > 0).astype(np.int32)
    return out.astype(bool)


def read_band(url, grid, decimate):
    out = np.full(grid["shape"], np.nan, np.float32)
    with rasterio.open(url) as s:
        h, w = max(1, s.height // decimate), max(1, s.width // decimate)
        a = s.read(1, out_shape=(h, w), resampling=Resampling.average).astype(np.float32)
        t = s.transform * s.transform.scale(s.width / w, s.height / h)
        a[a == 0] = np.nan
        reproject(a, out, src_transform=t, src_crs=s.crs, src_nodata=np.nan, dst_transform=grid["transform"],
                  dst_crs=grid["crs"], dst_nodata=np.nan, resampling=Resampling.bilinear)
    return out


def read_scl(url, grid):
    bad = np.zeros(grid["shape"], np.uint8); known = np.zeros(grid["shape"], np.uint8)
    with rasterio.open(url) as s:
        scl = s.read(1)
        for vals, dst in ((np.isin(scl, BAD_SCL), bad), (scl != 0, known)):
            reproject(vals.astype(np.uint8), dst, src_transform=s.transform, src_crs=s.crs,
                      dst_transform=grid["transform"], dst_crs=grid["crs"], resampling=Resampling.max)
    return bad.astype(bool), known.astype(bool)


def metrics(pred, ref):
    tp = int((pred & ref).sum()); fp = int((pred & ~ref).sum()); fn = int((~pred & ref).sum()); tn = int((~pred & ~ref).sum())
    sd = lambda a, b: round(a / b, 4) if b else None
    return dict(true_positive=tp, false_positive=fp, false_negative=fn, true_negative=tn, precision=sd(tp, tp + fp),
                recall=sd(tp, tp + fn), f1=sd(2 * tp, 2 * tp + fp + fn), iou=sd(tp, tp + fp + fn))


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("map")
    p.add_argument("--water", default="1", help="map values that mean water, e.g. 1 or 1,2,3")
    p.add_argument("--date", help="radar date YYYY-MM-DD (default: from the file name)")
    p.add_argument("--days", type=int, default=2, help="search Sentinel-2 this many days before/after")
    p.add_argument("--ndwi", type=float, default=0.0, help="NDWI at or above this = water (0 is the usual choice)")
    p.add_argument("--max-cloud", type=float, default=90, help="skip scenes cloudier than this (%%)")
    p.add_argument("--out", default="s2_out")
    a = p.parse_args()
    os.makedirs(a.out, exist_ok=True)

    date = a.date
    if not date:
        m = re.search(r"(20\d{2})(\d{2})(\d{2})", os.path.basename(a.map))
        if not m:
            sys.exit("give --date YYYY-MM-DD (no date in the file name)")
        date = f"{m[1]}-{m[2]}-{m[3]}"
    d0 = dt.date.fromisoformat(date)
    water_vals = [int(x) for x in a.water.split(",")]

    with rasterio.open(a.map) as s:
        cls = s.read(1)
        nod = s.nodata
        grid = dict(shape=s.shape, transform=s.transform, crs=s.crs, bounds=tuple(s.bounds))
        px_km2 = abs(s.transform.a * s.transform.e) / 1e6
        if s.crs.is_geographic:
            sys.exit("map is in degrees; use a UTM map (all NISAR Pro outputs are UTM)")
    valid = np.ones(cls.shape, bool) if nod is None else cls != nod
    if nod is None and 255 in np.unique(cls):
        valid &= cls != 255
    decimate = max(1, int(round(abs(grid["transform"].a) / 10)))  # 10 m bands -> map pixel size

    bbox = transform_bounds(grid["crs"], "EPSG:4326", *grid["bounds"])
    t0, t1 = d0 - dt.timedelta(days=a.days), d0 + dt.timedelta(days=a.days)
    print(f"map {a.map}: {cls.shape[1]}x{cls.shape[0]} px of {px_km2*1e6:.0f} m2, radar date {date}")
    print(f"searching Sentinel-2 L2A {t0}..{t1} over lon {bbox[0]:.3f}..{bbox[2]:.3f}, lat {bbox[1]:.3f}..{bbox[3]:.3f}")
    r = requests.post(STAC, headers=UA, timeout=120, json={"collections": ["sentinel-2-l2a"], "bbox": list(bbox), "limit": 200,
                      "datetime": f"{t0}T00:00:00Z/{t1}T23:59:59Z", "query": {"eo:cloud_cover": {"lte": a.max_cloud}}})
    r.raise_for_status()
    items = r.json()["features"]
    if not items:
        sys.exit("no Sentinel-2 scene in that window; try --days 5 or a higher --max-cloud")
    token = requests.get(TOKEN, headers=UA, timeout=60).json()["token"]

    def gap(i):
        return abs((dt.datetime.fromisoformat(i["properties"]["datetime"].replace("Z", "+00:00")).date() - d0).days)
    items.sort(key=lambda i: (gap(i), i["properties"]["eo:cloud_cover"]))
    ndwi = np.full(grid["shape"], np.nan, np.float32); clear = np.zeros(grid["shape"], bool); used = []
    for it in items:
        if clear[valid].all():
            break
        url = lambda b: it["assets"][b]["href"] + "?" + token
        try:
            g = read_band(url("B03"), grid, decimate); n = read_band(url("B08"), grid, decimate)
            bad, known = read_scl(url("SCL"), grid)
        except Exception as e:  # one broken tile should not stop the check
            print("  skip", it["id"], e); continue
        ok = known & ~grow(bad, 3) & np.isfinite(g) & np.isfinite(n)
        new = ok & ~clear
        if not new.any():
            continue
        ndwi[new] = ((g - n) / np.maximum(g + n, 1.0))[new]
        clear |= new
        used.append(dict(id=it["id"], datetime=it["properties"]["datetime"], cloud_percent=round(it["properties"]["eo:cloud_cover"], 1),
                         days_from_radar=gap(it), pixels_used=int(new.sum())))
        print(f"  {it['id'][:60]}  {it['properties']['datetime'][:16]}  cloud {used[-1]['cloud_percent']}%  used {used[-1]['pixels_used']} px")

    scored = valid & clear
    if scored.sum() == 0:
        sys.exit("no cloud-free Sentinel-2 pixels over the map")
    pred = np.isin(cls, water_vals); ref = ndwi >= a.ndwi
    m = metrics(pred[scored], ref[scored])
    km = lambda n: round(n * px_km2, 2)
    res = dict(map=a.map, map_water_values=water_vals, radar_date=date, reference="Sentinel-2 L2A NDWI (Planetary Computer)",
               ndwi_threshold=a.ndwi, scenes=used, scored_km2=km(scored.sum()), scored_acres=round(km(scored.sum()) / ACRE_KM2),
               share_of_map_scored=round(float(scored.sum() / max(valid.sum(), 1)), 4),
               map_water_km2=km(pred[scored].sum()), map_water_acres=round(km(pred[scored].sum()) / ACRE_KM2),
               s2_water_km2=km(ref[scored].sum()), s2_water_acres=round(km(ref[scored].sum()) / ACRE_KM2),
               sensitivity_f1={str(t): metrics(pred[scored], (ndwi >= t)[scored])["f1"] for t in (-0.1, 0.0, 0.1, 0.2)},
               **m, note="Agreement with optical water on cloud-free pixels, not accuracy.")
    stem = os.path.splitext(os.path.basename(a.map))[0]
    json.dump(res, open(os.path.join(a.out, f"s2_agree_{stem}.json"), "w"), indent=2)
    # picture: both water (blue), only radar (amber), only Sentinel-2 (purple), cloud/no data (transparent)
    img = np.zeros(cls.shape + (4,), np.uint8)
    img[scored & pred & ref] = (47, 90, 166, 255); img[scored & pred & ~ref] = (212, 137, 47, 255)
    img[scored & ~pred & ref] = (150, 80, 140, 255); img[scored & ~pred & ~ref] = (70, 70, 70, 255)
    try:
        from PIL import Image
        Image.fromarray(img).save(os.path.join(a.out, f"s2_agree_{stem}.png"))
    except ImportError:
        pass
    print(f"\nscored {res['scored_km2']} km2 ({res['scored_acres']} acres) of cloud-free pixels = {100*res['share_of_map_scored']:.1f}% of the map")
    print(f"water: radar {res['map_water_km2']} km2 ({res['map_water_acres']} acres), Sentinel-2 {res['s2_water_km2']} km2 ({res['s2_water_acres']} acres)")
    print(f"precision {m['precision']}  recall {m['recall']}  F1 {m['f1']}  IoU {m['iou']}   (NDWI >= {a.ndwi})")
    print(f"F1 if NDWI cut were -0.1/0/0.1/0.2: {res['sensitivity_f1']}")
    print(f"picture: blue both, amber radar only, purple Sentinel-2 only -> {a.out}/s2_agree_{stem}.png")


if __name__ == "__main__":
    main()
