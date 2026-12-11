"""Figure for the pass-timing study: one row per river town, June-October 2026.

    python3 scripts/pass_timing_study/figure.py   # matplotlib (user site-packages, so no -I); reads results.json, writes pass_timing_2026.png / .svg

Pale blue = days the GloFAS flow was at or above the river's own 2-year level. Black tick = season peak.
Orange circles = NISAR L-band looks (ASF GCOV), violet diamonds = Sentinel-1 looks (Planetary Computer RTC).
Colours checked with the dataviz palette validator (light surface): NISAR #d95926 vs Sentinel-1 #7b61d1 pass
CVD and normal-vision separation; shape differs too, so colour is never the only cue.
"""
import datetime as dt
import json
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.dates as mdates
import matplotlib.pyplot as plt
from matplotlib.patches import Patch
from matplotlib.lines import Line2D

HERE = Path(__file__).resolve().parent
NISAR, S1, HIGH, INK, INK2, GRID, SURF = "#d95926", "#7b61d1", "#cfe0f6", "#0b0b0b", "#52514e", "#e4e3df", "#fcfcfb"


def d(s):
    return dt.date.fromisoformat(s)


def main():
    r = json.loads((HERE / "results.json").read_text())
    pts = r["points"]
    w0, w1 = d(r["window"][0]), d(r["window"][1])
    n = len(pts)
    plt.rcParams.update({"font.family": "DejaVu Sans", "font.size": 8.5, "axes.edgecolor": GRID})
    fig, ax = plt.subplots(figsize=(8.6, 0.27 * n + 1.5), dpi=200)
    fig.patch.set_facecolor(SURF)
    ax.set_facecolor(SURF)
    for i, p in enumerate(pts):
        y = n - 1 - i
        for s in p["spells"]:
            ax.axvspan(d(s["start"]) - dt.timedelta(hours=12), d(s["end"]) + dt.timedelta(hours=12),
                       ymin=(y + 0.08) / n, ymax=(y + 0.92) / n, color=HIGH, lw=0)
        ax.plot([d(p["peak_date"])] * 2, [y - 0.38, y + 0.38], color=INK, lw=1.2, solid_capstyle="butt")
        nd = [d(x) for x in p["nisar"]["dates"]]
        sd = [d(x) for x in p["sentinel1"]["dates"]]
        ax.scatter(nd, [y + 0.17] * len(nd), s=13, marker="o", color=NISAR, edgecolor=SURF, linewidth=0.6, zorder=3)
        ax.scatter(sd, [y - 0.17] * len(sd), s=15, marker="D", color=S1, edgecolor=SURF, linewidth=0.6, zorder=3)
    ax.set_yticks(range(n))
    ax.set_yticklabels([f"{p['name']} ({p['river']})" for p in reversed(pts)], color=INK)
    ax.set_ylim(-0.6, n - 0.4)
    ax.set_xlim(w0, w1 + dt.timedelta(days=1))
    ax.xaxis.set_major_locator(mdates.MonthLocator())
    ax.xaxis.set_major_formatter(mdates.DateFormatter("%b"))
    ax.xaxis.set_minor_locator(mdates.WeekdayLocator(byweekday=mdates.MO))
    ax.grid(axis="x", which="major", color=GRID, lw=0.8)
    ax.tick_params(axis="both", colors=INK2, length=0)
    ax.tick_params(axis="x", which="minor", length=2, colors=GRID)
    for s in ax.spines.values():
        s.set_visible(False)
    ax.set_title("Did a radar look while the river was high? 2026 monsoon, 31 Indian river towns",
                 loc="left", color=INK, fontsize=10.5, fontweight="bold", pad=24)
    ax.text(0, 1.012, "River flow is the GloFAS model, not gauges. A look = the scene covers the river cell.",
            transform=ax.transAxes, color=INK2, fontsize=8)
    leg = [Patch(color=HIGH, label="Flow at or above the river's 2-year level (GloFAS)"),
           Line2D([], [], color=INK, lw=1.2, label="Season peak"),
           Line2D([], [], marker="o", ls="", color=NISAR, markersize=4.5, label="NISAR L-band look"),
           Line2D([], [], marker="D", ls="", color=S1, markersize=4, label="Sentinel-1 look")]
    ax.legend(handles=leg, loc="upper center", bbox_to_anchor=(0.45, -0.035), ncol=4, frameon=False,
              fontsize=7.8, labelcolor=INK2, handlelength=1.4, columnspacing=1.2)
    fig.tight_layout()
    for ext in ("png", "svg"):
        fig.savefig(HERE / f"pass_timing_2026.{ext}", facecolor=SURF)
    print("wrote pass_timing_2026.png / .svg")


if __name__ == "__main__":
    main()
