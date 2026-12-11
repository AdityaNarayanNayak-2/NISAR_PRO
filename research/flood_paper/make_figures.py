#!/usr/bin/env python3
"""Pictures, GIFs and data.js for research/flood_paper/index.html (Bihar flood story + the ML test).

Everything comes from real files; no number is typed in:
  * gateway reference runs (sar-gateway/results/jobs/run-*): class GeoTIFFs and report JSONs;
  * L-band dB cache (~/Desktop/nisar_data/dswx_s1/l_db.npz), raw L-band GCOV for the speckle picture;
  * InGARSS package results (ingarss_2026/results, read only) and dashboard reference JSONs;
  * the ML test (research/flood_ml_bihar/outputs/flood_ml.json, maps in ~/Desktop/nisar_data/flood_ml/maps.npz).
Run with the h5py rule: cd /tmp && python3 -E -P ~/Desktop/sar_analyzer/research/flood_paper/make_figures.py
"""
import json
import re
import shutil
from pathlib import Path

import numpy as np
import rasterio
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import label as cc_label

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
FIG = HERE / "fig"
FIG.mkdir(exist_ok=True)
JOBS = REPO / "sar-gateway/results/jobs"
PKG = REPO / "ingarss_2026/results"
REF = REPO / "sar-dashboard-v3/public/reference"
DS = Path.home() / "Desktop/nisar_data/dswx_s1"
NDATA = Path.home() / "Desktop/nisar_data"
FONT = Path.home() / ".local/share/fonts/Inter"
ACRE_KM2 = 0.004046856
RUNS = {"jul_aug": "run-a7a6d672", "aug_sep": "run-8fc6be56", "sep_oct": "run-228ab887", "s_aug_sep": "run-a3496444"}  # S ref run (re-run of run-cbdd2efd, class map byte-identical)
# class colours painted by the dashboard (CLAUDE.md section 3, lib/report.js CLASSES)
CCOL = {1: (47, 90, 166), 2: (61, 141, 240), 3: (130, 184, 244), 4: (194, 219, 247), 5: (212, 137, 47)}
NODATA = (32, 33, 38)


def font(size, w="SemiBold"):
    return ImageFont.truetype(str(FONT / f"Inter-{w}.ttf"), size)


def label(im, text, sub=None):
    d = ImageDraw.Draw(im, "RGBA")
    f1, f2 = font(max(15, im.width // 30)), font(max(12, im.width // 46), "Medium")
    w = max(d.textlength(text, font=f1), d.textlength(sub, font=f2) if sub else 0)
    bh = f1.size + 22 + (f2.size + 6 if sub else 0)
    d.rounded_rectangle([14, 14, 14 + w + 28, 14 + bh], 12, fill=(16, 17, 20, 215))
    d.text((28, 24), text, font=f1, fill=(243, 244, 246))
    if sub:
        d.text((28, 28 + f1.size), sub, font=f2, fill=(190, 194, 202))
    return im


def save_gif(frames, name, ms):
    q = [f.convert("RGB").quantize(colors=255, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE) for f in frames]
    q[0].save(FIG / name, save_all=True, append_images=q[1:], duration=ms, loop=0, optimize=True)


def grey(db, lo=-25, hi=0):
    g = np.clip((db - lo) / (hi - lo), 0, 1)
    img = (np.stack([g] * 3, -1) * 255).astype(np.uint8)
    img[~np.isfinite(db)] = NODATA
    return img


def paint(base, cls, alpha=1.0):
    img = base.copy()
    for k, c in CCOL.items():
        m = cls == k
        img[m] = (img[m] * (1 - alpha) + np.array(c) * alpha).astype(np.uint8)
    return img


def up(a, size):
    return Image.fromarray(np.ascontiguousarray(a)).resize((size, size), Image.NEAREST)


def cls_of(run):
    with rasterio.open(JOBS / run / f"{run}_flood_class.tif") as r:
        return r.read(1)


def report(run):
    return json.load(open(JOBS / run / f"{run}_flood.json"))


L = np.load(DS / "l_db.npz")
D1, D2 = L["d1_HH"], L["d2_HH"]
CHG = D2 - D1
C_AS = cls_of(RUNS["aug_sep"])
H, W = C_AS.shape

# --------------------------------------------------------------------------- choose a flooded crop (most new water)
S = 300
new = np.isin(C_AS, (2, 3, 4)).astype(np.float32)
best, r0, c0 = -1, 0, 0
for r in range(0, H - S, 50):
    for c in range(0, W - S, 50):
        v = new[r:r + S, c:c + S].sum()
        if v > best and np.isfinite(D1[r:r + S, c:c + S]).mean() > 0.97:
            best, r0, c0 = v, r, c
CR = (slice(r0, r0 + S), slice(c0, c0 + S))
PX = 640

# 1. before / after / change / map
dim = (grey(D2[CR]) * 0.45).astype(np.uint8)
t = np.clip(np.nan_to_num(CHG[CR]) / 8, -1, 1)[..., None]  # -8 dB .. +8 dB
neutral, darker, brighter = np.array([118, 120, 126]), np.array([40, 95, 230]), np.array([232, 132, 48])
cimg = np.where(t < 0, neutral + (darker - neutral) * -t, neutral + (brighter - neutral) * t).astype(np.uint8)
save_gif([label(up(grey(D1[CR]), PX), "31 Aug 2026, L-band HH", "before: dark = calm water"),
          label(up(grey(D2[CR]), PX), "12 Sep 2026, L-band HH", "after: more dark patches"),
          label(up(cimg, PX), "Change, 12 Sep minus 31 Aug", "blue = got darker, orange = got brighter"),
          label(up(paint(dim, C_AS[CR]), PX), "NISAR Pro result", "light blues = new water, deep blue = stable, amber = gone")],
         "before_after.gif", [1800, 1800, 2000, 2600])

# 2. the idea of seed + growth on real data (simplified: no median filter, no morphology)
rep = report(RUNS["aug_sep"])["method"]
seed_thr = min(rep["seed_threshold_db"], rep["threshold_db"])
grow_thr = rep["growth_threshold_db"]
c = CHG[CR]
seeds = c < seed_thr
lab, n = cc_label(c < grow_thr)
keep = np.zeros(n + 1, bool)
keep[np.unique(lab[seeds])] = True
keep[0] = False
grown = keep[lab]
f_seed = dim.copy()
f_seed[seeds] = (61, 141, 240)
f_cand = dim.copy()
f_cand[(c < grow_thr)] = (226, 228, 232)
f_cand[seeds] = (61, 141, 240)
f_grow = dim.copy()
f_grow[(c < grow_thr) & ~grown] = (200, 70, 70)
f_grow[grown] = (130, 184, 244)
f_grow[seeds] = (61, 141, 240)
save_gif([label(up(f_seed, PX), f"1. Seeds: darker by more than {abs(seed_thr):.2f} dB", "sure to be new water"),
          label(up(f_cand, PX), f"2. Candidates: darker by more than {abs(grow_thr):.1f} dB", "white = could be water, or just noise"),
          label(up(f_grow, PX), "3. Keep candidates touching a seed", "red = islands with no seed, dropped"),
          label(up(paint(dim, C_AS[CR]), PX), "4. The real engine result", "plus filtering, cleaning and permanent water")],
         "grow.gif", [2000, 2200, 2400, 2600])

# 3. speckle: raw 10 m vs 80 m average (same place)
LH5 = NDATA / "NISAR_L2_PR_GCOV_030_098_A_014_4005_DHDH_A_20260912T233810_20260912T233845_P05023_N_F_J_001.h5"
if LH5.exists():
    import h5py
    wet = np.isin(C_AS, (1, 2, 3, 4)).astype(np.float32)
    best, rr, cc = 9, r0, c0
    for r in range(r0, r0 + S - 80, 10):
        for c in range(c0, c0 + S - 80, 10):
            v = abs(wet[r:r + 80, c:c + 80].mean() - 0.5)
            if v < best:
                best, rr, cc = v, r, c
    with h5py.File(LH5, "r") as f:
        raw = f["science/LSAR/GCOV/grids/frequencyA/HHHH"][rr * 8:(rr + 80) * 8, cc * 8:(cc + 80) * 8].astype(np.float32)
    with np.errstate(divide="ignore", invalid="ignore"):
        rdb = 10 * np.log10(np.where(raw > 0, raw, np.nan))
        mdb = 10 * np.log10(np.nanmean(np.where(raw > 0, raw, np.nan).reshape(80, 8, 80, 8), axis=(1, 3)))
    save_gif([label(up(grey(rdb), PX), "10 m pixels, as delivered", "speckle: every pixel flickers"),
              label(up(grey(mdb), PX), "Average of 8 x 8 = 80 m pixels", "noise drops, water stands out")],
             "speckle.gif", [2200, 2200])

# 4. three periods, whole scene
frames = []
for key, title in (("jul_aug", "26 Jul → 31 Aug"), ("aug_sep", "31 Aug → 12 Sep"), ("sep_oct", "12 Sep → 18 Oct")):
    cl = cls_of(RUNS[key])
    base = np.full(cl.shape + (3,), 26, np.uint8)
    base[cl == 0] = (58, 60, 66)
    base[cl == 255] = NODATA
    a = report(RUNS[key])["areas"]
    im = Image.fromarray(paint(base, cl)).resize((720, round(720 * cl.shape[0] / cl.shape[1])), Image.NEAREST)
    frames.append(label(im, title, f"flood extent {a['total_flood_km2']:,.2f} km² ({a['total_flood_acres']:,.0f} acres)"))
save_gif(frames, "periods.gif", [2600, 2600, 2600])
frames[1].save(FIG / "scene_aug_sep.png", optimize=True)

# 5. L vs S vs L+S on the same place (S grid = L grid shifted 36 rows, 9 columns)
with rasterio.open(PKG / "LS_fused_aug31_sep12/sar-bihar-ls-fused-aug31-sep12_class.tif") as r:
    FUS = r.read(1)
C_S = cls_of(RUNS["s_aug_sep"])
sr = (slice(r0 - 36, r0 - 36 + S), slice(c0 - 9, c0 - 9 + S))
save_gif([label(up(paint(dim, C_AS[CR]), PX), "L-band only", "24 cm wave"),
          label(up(paint(dim, C_S[sr]), PX), "S-band only", "10 cm wave"),
          label(up(paint(dim, FUS[sr]), PX), "L + S fused", "package rules")],
         "l_s_fused.gif", [2200, 2200, 2400])

# 6. ML test maps (test blocks only)
ML = REPO / "research/flood_ml_bihar/outputs/flood_ml.json"
MM = NDATA / "flood_ml/maps.npz"
mlres = json.load(open(ML)) if ML.exists() else None
if MM.exists():
    mz = np.load(MM)
    dsw = np.load(DS / "masks_nisar_l_hh.npz")
    s2 = np.load(DS / "context/s2_20260913_nisar_l_hh.npz")
    eL = mz["shift0_engine_L"]
    test = eL <= 1
    # a test-side crop with the most Sentinel-2 cloud-free pixels and water
    s2ok = s2["clear"] & test
    best, q0, k0 = -1, 0, 0
    for r in range(0, H - 200, 25):
        for c in range(0, W - 200, 25):
            m = s2ok[r:r + 200, c:c + 200]
            v = m.mean() * (s2["ndwi"][r:r + 200, c:c + 200][m] > 0).mean() if m.mean() > 0.6 else -1
            if v > best:
                best, q0, k0 = v, r, c
    Q = (slice(q0, q0 + 200), slice(k0, k0 + 200))
    bg = (grey(D2[Q]) * 0.35).astype(np.uint8)

    def water(m, col=(61, 141, 240)):
        im = bg.copy()
        im[m] = col
        im[~test[Q]] = NODATA
        return up(im, PX)

    s2w = (s2["ndwi"] > 0)[Q] & s2["clear"][Q]
    s2img = bg.copy()
    s2img[s2["clear"][Q] & ~s2w] = (70, 72, 78)
    s2img[s2w] = (61, 141, 240)
    s2img[~s2["clear"][Q]] = NODATA
    save_gif([label(up(s2img, PX), "Judge: Sentinel-2, 13 Sep", "optical water, cloud-free pixels only"),
              label(water(dsw["ref"][Q] & dsw["ok"][Q]), "Teacher: NASA DSWx-S1, 12 Sep", "the model learned from this, elsewhere"),
              label(water(mz["shift0_engine_L"][Q] == 1), "NISAR Pro engine, L-band", "rules, no learning"),
              label(water(mz["shift0_mlp_LS__dswx"][Q] == 1), "Small neural net, L + S", "learned, never saw this block")],
             "ml_maps.gif", [2400, 2400, 2400, 2400])

# --------------------------------------------------------------------------- numbers
valid = np.isfinite(CHG) & (C_AS != 255)
hist, edges = np.histogram(CHG[valid], bins=np.arange(-12, 12.01, 0.25))
runs = {k: {"areas": report(v)["areas"], "method": report(v)["method"], "regions": report(v)["flood_regions"],
            "dates": re.findall(r"_(\d{8})T", json.load(open(JOBS / v / "job.json"))["request"]["slave_file"] + json.load(open(JOBS / v / "job.json"))["request"]["input_file"])}
        for k, v in RUNS.items()}
fused = json.load(open(PKG / "LS_fused_aug31_sep12/sar-bihar-ls-fused-aug31-sep12_flood.json"))
D = {
    "runs": runs,
    "hist": {"edges": edges.tolist(), "counts": hist.tolist(), "seed": seed_thr, "growth": grow_thr, "otsu": rep["raw_otsu_db"],
             "min_change": rep["min_change_db"]},
    "fused": fused["full_scene_comparison"],
    "s2": json.load(open(REF / "sentinel2_validation.json")),
    "dswx": json.load(open(REF / "dswx_s1_agreement.json")),
    "bench": json.load(open(REF / "method_bench.json")),
    "ml": mlres,
    "crop_km": S * 0.08,
}
(HERE / "data.js").write_text("// made by make_figures.py from the result files; do not edit\nwindow.PAPER = " + json.dumps(D) + ";\n")

PUB = REPO / "sar-dashboard-v3/public/research/flood"
if (HERE / "index.html").exists():
    shutil.rmtree(PUB, ignore_errors=True)
    (PUB / "fig").mkdir(parents=True)
    for f in ("index.html", "paper.css", "paper.js", "data.js"):
        if (HERE / f).exists():
            shutil.copy2(HERE / f, PUB / f)
    shutil.copytree(HERE / "fonts", PUB / "fonts")
    for f in FIG.iterdir():
        shutil.copy2(f, PUB / "fig" / f.name)
print("crop", r0, c0, "figures", sorted(p.name for p in FIG.iterdir()))
