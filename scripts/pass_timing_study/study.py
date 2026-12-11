"""Did the radar look when the river was high? NISAR + Sentinel-1 passes vs GloFAS river peaks, 2026 monsoon.

    python3 -I scripts/pass_timing_study/study.py [--cache ~/Desktop/nisar_data/pass_timing_cache]

For each river town in points.json (standard library only, public APIs, no account):
  1. OpenStreetMap Nominatim gives the town's position (1 request/s, cached).
  2. GloFAS v4 (Open-Meteo Flood API): the cell with the largest mean flow among the 3 x 3 cells (0.05 deg)
     around it (same rule as the gateway's Watch `snap`); if that cell's mean flow START .. END is below
     100 m3/s (a side stream), the largest among 7 x 7 cells instead. Daily flow 1984-01-01 .. END.
     2-year level = 50th percentile of the yearly maxima of complete years (>= 330 days) up to 2025,
     the same empirical rule as sar-gateway/src/outlook.rs (`levels_from`).
  3. Radar looks at that cell (scene footprint contains the point), START .. END:
     NISAR L2 GCOV in the NASA ASF archive (L-band; S-band is not at ASF) and Sentinel-1 RTC on
     Microsoft Planetary Computer. One look per UTC date per mission.
Per point: days at or above the 2-year level ("high-flow days") and their runs ("high-flow spells"),
the season peak (largest flow START .. END), days from the peak to the first look on or after it,
spells with at least one look inside, longest gap between looks. Written to results.json.

All flows are GloFAS model values, not gauge readings. A look means the scene covers the river cell; it
says nothing about whether flood water was visible or mapped.
"""
import argparse
import datetime as dt
import json
import math
import os
import statistics
import time
import urllib.parse
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
START, END = "2026-06-01", "2026-10-31"
UA = {"User-Agent": "NISAR-Pro"}
FLOOD = "https://flood-api.open-meteo.com/v1/flood"


def fetch(url, data=None, headers=None, tries=6):
    h = dict(UA, **(headers or {}))
    for i in range(tries):
        try:
            req = urllib.request.Request(url, data=data, headers=h)
            with urllib.request.urlopen(req, timeout=180) as r:
                return json.loads(r.read())
        except urllib.error.HTTPError as e:
            wait = 65 if e.code == 429 else 10 * (i + 1)
            print(f"  HTTP {e.code} on {url[:90]}..., waiting {wait} s")
            time.sleep(wait)
        except Exception as e:  # network hiccup
            print(f"  {type(e).__name__} on {url[:90]}..., retry")
            time.sleep(10 * (i + 1))
    raise SystemExit(f"giving up on {url}")


def cached(cache, key, fn):
    p = cache / (key + ".json")
    if p.exists():
        return json.loads(p.read_text())
    v = fn()
    p.write_text(json.dumps(v))
    return v


def geocode(cache, q):
    def go():
        time.sleep(1.1)
        u = "https://nominatim.openstreetmap.org/search?" + urllib.parse.urlencode(
            {"q": q, "format": "jsonv2", "limit": 1, "countrycodes": "in"})
        r = fetch(u)
        if not r:
            raise SystemExit(f"Nominatim found nothing for {q}")
        return {"lat": float(r[0]["lat"]), "lon": float(r[0]["lon"]), "display_name": r[0]["display_name"]}
    return cached(cache, "geo_" + q.replace(",", "").replace(" ", "_"), go)


MIN_SNAP_FLOW = 100.0  # m3/s: below this the 3 x 3 search missed the big river


def snap(cache, name, lat, lon):
    """Largest mean-flow cell among 3 x 3 cells (gateway rule); if that cell's mean flow over the window is
    below MIN_SNAP_FLOW (a side stream: the main channel is more than one cell from the town centre),
    the largest among 7 x 7 cells (about +-16 km) instead."""
    def search(r):
        la, lo = [], []
        for i in range(-r, r + 1):
            for j in range(-r, r + 1):
                la.append(f"{lat + i * 0.05:.3f}")
                lo.append(f"{lon + j * 0.05:.3f}")
        time.sleep(2)
        u = f"{FLOOD}?latitude={','.join(la)}&longitude={','.join(lo)}&daily=river_discharge&start_date={START}&end_date={END}"
        best = None
        for c in fetch(u):
            v = [x for x in c["daily"]["river_discharge"] if x is not None]
            if v and (best is None or sum(v) / len(v) > best[2]):
                best = (c["latitude"], c["longitude"], sum(v) / len(v))
        return {"lat": best[0], "lon": best[1], "mean_flow_window": best[2], "search_cells": (2 * r + 1) ** 2}

    def go():
        b = search(1)
        return b if b["mean_flow_window"] >= MIN_SNAP_FLOW else search(3)
    return cached(cache, f"snap_{name.replace(' ', '_')}", go)


def flow(cache, name, lat, lon):
    def go():
        time.sleep(2)
        u = f"{FLOOD}?latitude={lat}&longitude={lon}&daily=river_discharge&start_date=1984-01-01&end_date={END}"
        d = fetch(u)
        return {"time": d["daily"]["time"], "q": d["daily"]["river_discharge"]}
    return cached(cache, f"flow_{name.replace(' ', '_')}", go)


def pct(sorted_v, p):
    # same as outlook.rs pct(): linear between closest ranks
    if not sorted_v:
        return math.nan
    k = (len(sorted_v) - 1) * p
    lo, hi = math.floor(k), math.ceil(k)
    return sorted_v[lo] + (sorted_v[hi] - sorted_v[lo]) * (k - lo)


def levels(times, q, last_year=2025):
    by = {}
    for t, v in zip(times, q):
        y = int(t[:4])
        if v is None or y > last_year:
            continue
        by.setdefault(y, []).append(v)
    full = sorted(y for y, v in by.items() if len(v) >= 330)
    maxima = sorted(max(by[y]) for y in full)
    return {"y2": pct(maxima, 0.5), "y5": pct(maxima, 0.8), "y20": pct(maxima, 0.95),
            "years": len(maxima), "first_year": full[0], "last_year": full[-1]}


def nisar_looks(cache, name, lat, lon):
    def go():
        u = "https://api.daac.asf.alaska.edu/services/search/param?" + urllib.parse.urlencode({
            "platform": "NISAR", "processingLevel": "GCOV", "intersectsWith": f"POINT({lon} {lat})",
            "start": START + "T00:00:00Z", "end": END + "T23:59:59Z", "output": "geojson", "maxResults": 2000})
        d = fetch(u)
        out = []
        for f in d["features"]:
            p = f["properties"]
            out.append({"id": p.get("sceneName") or p.get("fileID"), "time": p["startTime"],
                        "track": p.get("pathNumber"), "direction": p.get("flightDirection")})
        return out
    return cached(cache, f"nisar_{name.replace(' ', '_')}", go)


def s1_looks(cache, name, lat, lon):
    def go():
        body = {"collections": ["sentinel-1-rtc"], "intersects": {"type": "Point", "coordinates": [lon, lat]},
                "datetime": f"{START}T00:00:00Z/{END}T23:59:59Z", "limit": 500}
        url = "https://planetarycomputer.microsoft.com/api/stac/v1/search"
        out, pages = [], 0
        while url and pages < 10:
            d = fetch(url, data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
            for f in d["features"]:
                p = f["properties"]
                out.append({"id": f["id"], "time": p["datetime"], "platform": p.get("platform"),
                            "orbit": p.get("sat:relative_orbit"), "direction": p.get("sat:orbit_state")})
            nxt = next((l for l in d.get("links", []) if l.get("rel") == "next"), None)
            url, pages = (nxt["href"], pages + 1) if nxt else (None, pages)
            if nxt and nxt.get("body"):
                body = nxt["body"]
        return out
    return cached(cache, f"s1_{name.replace(' ', '_')}", go)


def day(s):
    return dt.date.fromisoformat(s[:10])


def first_on_or_after(dates, d):
    later = [x for x in dates if x >= d]
    return min(later) if later else None


def longest_gap(dates):
    s = sorted(dates)
    return max((b - a).days for a, b in zip(s, s[1:])) if len(s) > 1 else None


def any_day_wait(dates):
    ds = sorted(day(x) for x in dates)
    d, end, waits = dt.date.fromisoformat(START), dt.date.fromisoformat(END), []
    while d <= end:
        f = first_on_or_after(ds, d)
        if f:
            waits.append((f - d).days)
        d += dt.timedelta(days=1)
    return statistics.median(waits)


def india_gap(rows, m):
    """Longest gap between dates with a look at ANY of the towns."""
    s = sorted({day(x) for r in rows for x in r[m]["dates"]})
    g = [(b - a, a, b) for a, b in zip(s, s[1:])]
    days, a, b = max(g)
    return {"days": days.days, "from": a.isoformat(), "to": b.isoformat()}


def analyse(times, q, lvl, looks):
    start, end = dt.date.fromisoformat(START), dt.date.fromisoformat(END)
    series = [(day(t), v) for t, v in zip(times, q) if v is not None and start <= day(t) <= end]
    peak_d, peak_q = max(series, key=lambda x: x[1])
    high = [d for d, v in series if v >= lvl]
    spells, cur = [], []
    for d in high:
        if cur and (d - cur[-1]).days == 1:
            cur.append(d)
        else:
            if cur:
                spells.append(cur)
            cur = [d]
    if cur:
        spells.append(cur)
    out = {"peak_date": peak_d.isoformat(), "peak_flow": peak_q, "peak_vs_2yr": peak_q / lvl,
           "high_flow_days": len(high),
           "spells": [{"start": s[0].isoformat(), "end": s[-1].isoformat(), "days": len(s)} for s in spells]}
    for m, ds in looks.items():
        ds = sorted(set(ds))
        f = first_on_or_after(ds, peak_d)
        out[m] = {
            "looks": len(ds),
            "peak_to_look_days": (f - peak_d).days if f else None,
            "spells_seen": sum(1 for s in spells if any(s[0] <= d <= s[-1] for d in ds)),
            "high_days_with_look": sum(1 for d in high if d in ds),
            "longest_gap_days": longest_gap(ds),
            "dates": [d.isoformat() for d in ds],
        }
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--cache", default=os.path.expanduser("~/Desktop/nisar_data/pass_timing_cache"))
    a = ap.parse_args()
    cache = Path(a.cache)
    cache.mkdir(parents=True, exist_ok=True)
    pts = json.loads((HERE / "points.json").read_text())["points"]
    rows = []
    for p in pts:
        print(p["name"], "...", flush=True)
        g = geocode(cache, p["q"])
        c = snap(cache, p["name"], g["lat"], g["lon"])
        f = flow(cache, p["name"], c["lat"], c["lon"])
        lv = levels(f["time"], f["q"])
        n = nisar_looks(cache, p["name"], c["lat"], c["lon"])
        s = s1_looks(cache, p["name"], c["lat"], c["lon"])
        nd = [day(x["time"]) for x in n]
        sd = [day(x["time"]) for x in s]
        res = analyse(f["time"], f["q"], lv["y2"], {"nisar": nd, "sentinel1": sd, "both": nd + sd})
        win = [(t, v) for t, v in zip(f["time"], f["q"]) if START <= t <= END]
        rows.append(dict(p, geocoded=g, cell=c, levels=lv, **res,
                         nisar_tracks=sorted({(x["track"], x["direction"]) for x in n}),
                         s1_orbits=sorted({(x["platform"], x["orbit"], x["direction"]) for x in s}),
                         daily={"time": [t for t, _ in win], "q": [v for _, v in win]}))
        r = rows[-1]
        print(f"  cell {c['lat']:.3f},{c['lon']:.3f} mean {c['mean_flow_window']:.0f} m3/s, 2-yr {lv['y2']:.0f}, "
              f"peak {r['peak_date']} {r['peak_flow']:.0f} ({r['peak_vs_2yr']:.2f}x), high days {r['high_flow_days']}, "
              f"looks N{r['nisar']['looks']} S{r['sentinel1']['looks']}, peak->look N{r['nisar']['peak_to_look_days']} "
              f"S{r['sentinel1']['peak_to_look_days']} B{r['both']['peak_to_look_days']}")

    def agg(m):
        d = [r[m]["peak_to_look_days"] for r in rows if r[m]["peak_to_look_days"] is not None]
        sp = sum(len(r["spells"]) for r in rows)
        hd = sum(r["high_flow_days"] for r in rows)
        return {
            "points_with_any_look": sum(1 for r in rows if r[m]["looks"] > 0),
            "median_looks": statistics.median(r[m]["looks"] for r in rows),
            "peak_to_look_median_days": statistics.median(d) if d else None,
            "peak_to_look_max_days": max(d) if d else None,
            "peak_to_look_within_2_days": sum(1 for x in d if x <= 2),
            "peak_to_look_none_by_end": sum(1 for r in rows if r[m]["peak_to_look_days"] is None),
            "spells_total": sp, "spells_seen": sum(r[m]["spells_seen"] for r in rows),
            "high_days_total": hd, "high_days_with_look": sum(r[m]["high_days_with_look"] for r in rows),
            "median_longest_gap_days": statistics.median(r[m]["longest_gap_days"] for r in rows if r[m]["longest_gap_days"] is not None),
            # baseline: wait to the next look from ANY day of the window (median per town, then median over towns)
            "any_day_to_look_median_days": statistics.median(any_day_wait(r[m]["dates"]) for r in rows),
            "india_wide_longest_gap": india_gap(rows, m),
        }
    out = {
        "made_at": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "window": [START, END],
        "method": __doc__.strip(),
        "sources": {
            "positions": "OpenStreetMap Nominatim (ODbL)",
            "river_flow": "GloFAS v4 via Open-Meteo Flood API (model, not gauge)",
            "nisar": "NASA ASF search API, platform NISAR, processingLevel GCOV (L-band)",
            "sentinel1": "Microsoft Planetary Computer STAC, collection sentinel-1-rtc",
        },
        "points_total": len(rows),
        "points_peak_above_2yr": sum(1 for r in rows if r["peak_vs_2yr"] >= 1),
        "summary": {m: agg(m) for m in ("nisar", "sentinel1", "both")},
        "points": rows,
    }
    (HERE / "results.json").write_text(json.dumps(out, indent=1))
    print(json.dumps(out["summary"], indent=1))
    print("points with peak >= 2-yr level:", out["points_peak_above_2yr"], "of", len(rows))


if __name__ == "__main__":
    main()
