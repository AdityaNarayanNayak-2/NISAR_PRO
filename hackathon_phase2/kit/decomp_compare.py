#!/usr/bin/env python3
"""Compare two 3-component decompositions (surface/odd, double/even, volume power) on the SAME pixels, overall and per class.

  python decomp_compare.py L_cpsim/m_chi_odd_even_vol.tif S_cp/m_chi_odd_even_vol.tif --names "L (sim. CP)" "S (CP)" \
      --classes worldcover_on_grid.tif --class-names "10:trees;20:shrub;30:grass;40:crop;50:built;60:bare;80:water;90:wetland;95:mangrove" \
      --out pol_out/mchi_L_vs_S_0918
Works for Freeman-Durden (freeman_durden_ps_pd_pv.tif) too. The grid is the first file; the second is averaged onto it.
Output: JSON + PNG (stacked share of power per class, one bar pair per class). Shares are share of total power (sum over pixels).
"""
import sys
import argparse, json
from pathlib import Path
import numpy as np
import rasterio
from rasterio.warp import reproject, Resampling
for _s in (sys.stdout, sys.stderr):  # Windows: pipes and redirects default to cp1252, which cannot print some signs
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:  # noqa: BLE001
        pass

ACRE = 0.004046856
MECH = ["surface / odd", "double / even", "volume"]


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
    ap.add_argument("a"); ap.add_argument("b"); ap.add_argument("--names", nargs=2, default=["A", "B"])
    ap.add_argument("--classes"); ap.add_argument("--class-names", default="10:trees;20:shrub;30:grass;40:crop;50:built;60:bare;80:water;90:wetland;95:mangrove")
    ap.add_argument("--min-km2", type=float, default=20, help="skip classes smaller than this on the common pixels")
    ap.add_argument("--out", required=True)
    a = ap.parse_args(_argv_globbed())
    with rasterio.open(a.a) as s:
        A = s.read().astype(np.float64); prof = s.profile
    B = np.full(A.shape, np.nan)
    with rasterio.open(a.b) as s:
        for i in range(3):
            tmp = np.full(A.shape[1:], np.nan, np.float32)
            reproject(s.read(i + 1).astype(np.float32), tmp, src_transform=s.transform, src_crs=s.crs, dst_transform=prof["transform"],
                      dst_crs=prof["crs"], resampling=Resampling.average, src_nodata=np.nan, dst_nodata=np.nan)
            B[i] = tmp
    ok = np.all(np.isfinite(A), 0) & np.all(np.isfinite(B), 0) & (A.sum(0) > 0) & (B.sum(0) > 0)
    px = abs(prof["transform"].a * prof["transform"].e) / 1e6
    groups = {"all": ok}
    names = {}
    if a.classes:
        c = np.full(ok.shape, np.nan, np.float32)
        with rasterio.open(a.classes) as s:
            reproject(s.read(1).astype(np.float32), c, src_transform=s.transform, src_crs=s.crs, dst_transform=prof["transform"],
                      dst_crs=prof["crs"], resampling=Resampling.nearest)
        for part in a.class_names.split(";"):
            k, v = part.split(":"); names[int(k)] = v
            g = ok & (c == int(k))
            if g.sum() * px >= a.min_km2:
                groups[v] = g
    res = {"a": a.a, "b": a.b, "names": a.names, "common_km2": round(ok.sum() * px, 2), "common_acres": round(ok.sum() * px / ACRE), "groups": {}}
    print(f"common valid pixels: {ok.sum() * px:,.2f} km2 ({ok.sum() * px / ACRE:,.0f} acres)")
    print(f"{'class':10} {'km2':>10}  " + "  ".join(f"{n[:14]:>14} s/d/v %" for n in a.names))
    for gname, g in groups.items():
        sa = A[:, g].sum(1); sb = B[:, g].sum(1)
        sa = sa / sa.sum(); sb = sb / sb.sum()
        res["groups"][gname] = {"km2": round(g.sum() * px, 2), "acres": round(g.sum() * px / ACRE),
                                a.names[0]: dict(zip(MECH, map(float, sa))), a.names[1]: dict(zip(MECH, map(float, sb)))}
        print(f"{gname:10} {g.sum() * px:>10,.1f}  " + "  ".join(" / ".join(f"{100 * x:4.1f}" for x in s_) + "        " for s_ in (sa, sb)))
    o = Path(a.out); o.mkdir(parents=True, exist_ok=True)
    json.dump(res, open(o / "decomp_compare.json", "w"), indent=1)
    try:
        import matplotlib; matplotlib.use("Agg"); import matplotlib.pyplot as plt
        gs = list(res["groups"]); x = np.arange(len(gs)); w = 0.38
        cols = ["#2563eb", "#dc2626", "#16a34a"]
        fig, ax = plt.subplots(figsize=(max(6, 1.3 * len(gs)), 4.2))
        for j, (nm, off, hatch) in enumerate(((a.names[0], -w / 2 - 0.01, None), (a.names[1], w / 2 + 0.01, "//"))):
            bottom = np.zeros(len(gs))
            for i, mech in enumerate(MECH):
                v = np.array([res["groups"][g][nm][mech] for g in gs]) * 100
                ax.bar(x + off, v, w, bottom=bottom, color=cols[i], edgecolor="white", linewidth=1, hatch=hatch,
                       label=mech if j == 0 else None)
                bottom += v
        ax.set_xticks(x); ax.set_xticklabels(gs); ax.set_ylabel("share of power (%)"); ax.set_ylim(0, 100)
        ax.set_title(f"{a.names[0]} (left, plain) vs {a.names[1]} (right, hatched), same pixels")
        ax.legend(loc="upper center", bbox_to_anchor=(0.5, -0.12), ncol=3, frameon=False)
        for s_ in ("top", "right"):
            ax.spines[s_].set_visible(False)
        ax.grid(axis="y", color="#e5e7eb"); ax.set_axisbelow(True)
        fig.tight_layout(); fig.savefig(o / "decomp_compare.png", dpi=130); plt.close(fig)
    except Exception as e:  # noqa: BLE001
        print("no picture:", e)
    print("->", o / "decomp_compare.json")


if __name__ == "__main__":
    main()
