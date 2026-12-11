#!/usr/bin/env python3
"""Pictures, GIFs and the number file (data.js) for paper/index.html.

Everything is drawn from the real hackathon grid and the result JSONs; no number is typed in here.
Inputs: ~/Desktop/ingarss_finals/after_hackathon/inputs (grid, radar powers, labels, chessboard),
        ../outputs (result JSONs), the leak-proof maps written by
        `python3 ../beat_rf/leakcheck.py --methods rf_ctx7h,mlp_big --save-maps /tmp/leakmaps`.
Run: python3 make_figures.py [--leakmaps /tmp/leakmaps]
"""
import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import distance_transform_cdt

HERE = Path(__file__).resolve().parent
RES = HERE.parent / "outputs"
AH = Path.home() / "Desktop/ingarss_finals/after_hackathon"
INP = AH / "inputs"
FIG = HERE / "fig"
FIG.mkdir(exist_ok=True)
FONT = Path.home() / ".local/share/fonts/Inter"
ap = argparse.ArgumentParser()
ap.add_argument("--leakmaps", default="/tmp/leakmaps")
A = ap.parse_args()

G = json.load(open(INP / "grid.json"))
H, W = G["height"], G["width"]
PX_KM = G["transform"][0] / 1000.0
ACRE_KM2 = 0.004046856
FK = json.load(open(HERE.parent.parent.parent / "sar-dashboard-v3/public/reference/forest_karnataka.json"))
CLASSES = FK["classes_rf_ls"]
ELIG = G["eligible"]
COL = {c["code"]: tuple(int(c["colour"][i:i + 2], 16) for i in (1, 3, 5)) for c in CLASSES}

valid = np.fromfile(INP / "valid.u8", np.uint8).reshape(H, W) == 1
lab = np.fromfile(INP / "labels.u8", np.uint8).reshape(H, W)
sq = np.fromfile(INP / "square.i32", np.int32).reshape(H, W)
test = np.fromfile(INP / "test.u8", np.uint8).reshape(H, W)
train = np.zeros(H * W, bool)
train[np.fromfile(INP / "train_idx.u32", np.uint32)] = True
train = train.reshape(H, W)
elig = np.isin(lab, ELIG) & valid

BG = (20, 21, 24)
NODATA = (44, 46, 52)
OTHER = (92, 94, 100)


def font(size, w="SemiBold"):
    return ImageFont.truetype(str(FONT / f"Inter-{w}.ttf"), size)


def db(name):
    p = np.fromfile(INP / f"{name}.f32", np.float32).reshape(H, W)
    with np.errstate(divide="ignore", invalid="ignore"):
        return 10 * np.log10(p)


def stretch(x, m=valid, lo=2, hi=98):
    a, b = np.nanpercentile(x[m & np.isfinite(x)], [lo, hi])
    return np.nan_to_num(np.clip((x - a) / (b - a), 0, 1))


def classmap(c, mask=None):
    img = np.empty((H, W, 3), np.uint8)
    img[:] = NODATA
    img[valid] = OTHER
    for k, rgb in COL.items():
        img[(c == k) & valid] = rgb
    if mask is not None:
        img[~mask] = NODATA
    return img


def label(im, text, sub=None, pos="tl"):
    d = ImageDraw.Draw(im, "RGBA")
    f1, f2 = font(max(15, im.width // 30)), font(max(12, im.width // 44), "Medium")
    w1 = d.textlength(text, font=f1)
    w2 = d.textlength(sub, font=f2) if sub else 0
    bw, bh = int(max(w1, w2)) + 28, (f1.size + 22 + (f2.size + 6 if sub else 0))
    x, y = (14, 14) if pos == "tl" else (14, im.height - bh - 14)
    d.rounded_rectangle([x, y, x + bw, y + bh], 12, fill=(16, 17, 20, 215))
    d.text((x + 14, y + 10), text, font=f1, fill=(243, 244, 246))
    if sub:
        d.text((x + 14, y + 14 + f1.size), sub, font=f2, fill=(190, 194, 202))
    return im


def save_gif(frames, name, ms):
    pal = [f.convert("RGB").quantize(colors=255, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE) for f in frames]
    pal[0].save(FIG / name, save_all=True, append_images=pal[1:], duration=ms, loop=0, optimize=True)


def small(arr, width, resample=Image.NEAREST):
    im = Image.fromarray(arr)
    return im.resize((width, round(width * im.height / im.width)), resample)


# --------------------------------------------------------------------------- radar pictures
LHH, LHV, SHH, SHV = db("L0902_HHHH_power"), db("L0902_HVHV_power"), db("S0902_HHHH_power"), db("S0902_HVHV_power")


def grey(x):
    g = (stretch(x) * 255).astype(np.uint8)
    img = np.stack([g] * 3, -1)
    img[~valid] = NODATA
    return img


rgb = np.stack([stretch(LHH), stretch(LHV), stretch(SHH)], -1)
rgb = (rgb ** 1.5 * 255).astype(np.uint8)
rgb[~valid] = NODATA
small(rgb, 760, Image.LANCZOS).save(FIG / "radar_rgb.png", optimize=True)
small(classmap(lab), 760).save(FIG / "reference.png", optimize=True)

# a 640 px crop at full 80 m detail, chosen where the reference map is most mixed
def most_mixed(size, where, need=0.4):
    best, bxy = -1, (0, 0)
    for r in range(0, H - size, 40):
        for c in range(0, W - size, 40):
            w = lab[r:r + size, c:c + size][where[r:r + size, c:c + size]]
            cov = len(w) / (size * size)
            if cov < need:
                continue
            p = np.bincount(w, minlength=256)[ELIG] / len(w)
            e = -(p[p > 0] * np.log(p[p > 0])).sum() * cov
            if e > best:
                best, bxy = e, (r, c)
    assert best > 0, "no window found"
    return bxy


r0, c0 = most_mixed(520, elig)
cr = (slice(r0, r0 + 520), slice(c0, c0 + 520))
crop = lambda a: Image.fromarray(np.ascontiguousarray(a[cr])).resize((640, 640), Image.LANCZOS)  # noqa: E731
frames = [label(crop(grey(LHV)), "L-band, HV", "24 cm wave, 2 Sep 2026"),
          label(crop(grey(SHH)), "S-band, HH", "10 cm wave, 2 Sep 2026"),
          label(crop(rgb), "L + S together", "red L-HH, green L-HV, blue S-HH"),
          label(Image.fromarray(np.ascontiguousarray(classmap(lab)[cr])).resize((640, 640), Image.NEAREST), "The answer key", "organisers' forest-type map")]
save_gif(frames, "radar_flip.gif", [1800, 1800, 2200, 2200])

# --------------------------------------------------------------------------- chessboard
cm = classmap(lab)
base = small(cm, 620)
dark = cm.copy()
dark[test == 1] = (dark[test == 1] * 0.28).astype(np.uint8)
dk = small(dark, 620)
tr = dark.copy()
yy, xx = np.nonzero(train)
for dy in (-1, 0, 1):
    for dx in (-1, 0, 1):
        tr[np.clip(yy + dy, 0, H - 1), np.clip(xx + dx, 0, W - 1)] = (255, 255, 255)
trm = small(tr, 620)
te = cm.copy()
te[test != 1] = (te[test != 1] * 0.28).astype(np.uint8)
tem = small(te, 620)
save_gif([label(base.copy(), "1. The map of 14 forest types"),
          label(dk.copy(), "2. Cut it into 5 km squares", "dark squares are hidden from the model"),
          label(trm.copy(), "3. Learn from a few pixels", f"{G['train_pixels']:,} white dots in light squares"),
          label(tem.copy(), "4. Test on the hidden squares", f"{G['test_pixels']:,} pixels never seen")],
         "chessboard.gif", [1800, 2000, 2400, 2400])

# --------------------------------------------------------------------------- growing windows
R = 80
cy, cx = r0 + 300, c0 + 220
win = rgb[cy - R:cy + R, cx - R:cx + R]
SC = 4
frames = []
for w in [1, 3, 7, 15, 31, 61]:
    im = Image.fromarray(np.ascontiguousarray(win)).resize((2 * R * SC, 2 * R * SC), Image.NEAREST)
    d = ImageDraw.Draw(im, "RGBA")
    h = w * SC / 2
    c = R * SC
    for box in () if w == 1 else ([0, 0, 2 * c, c - h], [0, c + h, 2 * c, 2 * c], [0, c - h, c - h, c + h], [c + h, c - h, 2 * c, c + h]):
        if box[2] > box[0] and box[3] > box[1]:
            d.rectangle(box, fill=(16, 17, 20, 120))
    for w2 in [1, 3, 7, 15, 31, 61]:
        if w2 > w:
            break
        h = w2 * SC / 2
        a = 255 if w2 == w else 90
        d.rectangle([R * SC - h, R * SC - h, R * SC + h, R * SC + h], outline=(255, 214, 120, a), width=3 if w2 == w else 1)
    m = w * PX_KM * 1000
    frames.append(label(im, f"{w} × {w} pixels" if w > 1 else "1 pixel", f"{m / 1000:.2f} km wide" if m >= 1000 else f"{m:.0f} m wide"))
save_gif(frames, "windows.gif", [1400, 1100, 1100, 1100, 1300, 2600])

# --------------------------------------------------------------------------- the leak, on real squares
sr, sc_ = sq // 1000, sq % 1000
# a test square fully surrounded by labelled squares
cand = []
for v in np.unique(sq[(test == 1) & elig]):
    r, c = divmod(int(v), 1000)
    nb = [(r + i) * 1000 + (c + j) for i in (-1, 0, 1) for j in (-1, 0, 1)]
    ok = all(((sq == n) & elig).sum() > 2500 for n in nb)
    if ok:
        cand.append(v)
        if len(cand) > 3:
            break
v = cand[0]
rows, cols = np.nonzero((sr >= v // 1000 - 1) & (sr <= v // 1000 + 1) & (sc_ >= v % 1000 - 1) & (sc_ <= v % 1000 + 1))
y0, y1, x0, x1 = rows.min(), rows.max() + 1, cols.min(), cols.max() + 1
Z = 3
tile = cm[y0:y1, x0:x1].copy()
tt = test[y0:y1, x0:x1] == 1
tile[~tt] = (tile[~tt] * 0.38).astype(np.uint8)
ctr = np.nonzero(sq[y0:y1, x0:x1] == v)
ty0, ty1, tx0, tx1 = ctr[0].min(), ctr[0].max() + 1, ctr[1].min(), ctr[1].max() + 1
frames = []
steps = np.linspace(tx0 + (tx1 - tx0) // 2, tx1 - 1, 7).astype(int)
mid_r = (ty0 + ty1) // 2
for k, px in enumerate(list(steps) + [steps[-1]] * 2):
    im = Image.fromarray(np.ascontiguousarray(tile)).resize(((x1 - x0) * Z, (y1 - y0) * Z), Image.NEAREST)
    d = ImageDraw.Draw(im, "RGBA")
    d.rectangle([tx0 * Z, ty0 * Z, tx1 * Z, ty1 * Z], outline=(243, 244, 246, 255), width=3)
    h = 30
    a0, a1, b0, b1 = mid_r - h, mid_r + h + 1, px - h, px + h + 1
    over = max(0, b1 - tx1)
    if over:
        d.rectangle([tx1 * Z, a0 * Z, b1 * Z, a1 * Z], fill=(212, 137, 47, 120))
    d.rectangle([b0 * Z, a0 * Z, b1 * Z, a1 * Z], outline=(255, 214, 120, 255), width=3)
    d.ellipse([px * Z - 6, mid_r * Z - 6, px * Z + 6, mid_r * Z + 6], fill=(255, 255, 255, 255))
    share = over / (b1 - b0)
    t = "Test pixel in the middle" if not over else f"{share:.0%} of its window is in a training square"
    frames.append(label(im, t, "61 × 61 px window = 4.9 km. Bright square = test, dim = training"))
save_gif(frames, "leak.gif", [1500] + [700] * 6 + [2600, 1200])


# --------------------------------------------------------------------------- leak-proof blocks (same formula as leakcheck.py)
def blocks(shift):
    has = sq >= 0
    br, bc = (sr + shift) // 4, (sc_ + shift) // 4
    tb = has & (((br + bc) % 2) == 0)
    dist = distance_transform_cdt(~tb, metric="chessboard")
    pool = elig & has & ~tb & (dist >= 32)
    buf = elig & has & ~tb & (dist < 32)
    return tb, pool, buf


frames = []
for s in (0, 2):
    tb, pool, buf = blocks(s)
    img = cm.copy()
    img[tb] = (img[tb] * 0.3).astype(np.uint8)
    img[buf] = (img[buf] * 0.35 + np.array([212, 137, 47]) * 0.65).astype(np.uint8)
    frames.append(label(small(img, 620), f"Leak-proof test, layout {'A' if s == 0 else 'B'}",
                        "dark = test, orange = 2.6 km gap, bright = may train" if s == 0 else "same rules, blocks moved by 2 squares (10 km)"))
save_gif(frames, "blocks.gif", [2600, 2600])

# --------------------------------------------------------------------------- leak-proof maps: reference vs RF vs MLP
lm = Path(A.leakmaps)
if (lm / "leak_shift0_mlp_big__raw.u8").exists():
    tb0, _, _ = blocks(0)
    rfm = np.fromfile(lm / "leak_shift0_rf_ctx7h__raw.u8", np.uint8).reshape(H, W)
    mlm = np.fromfile(lm / "leak_shift0_mlp_big__raw.u8", np.uint8).reshape(H, W)
    r1, c1 = most_mixed(250, elig & tb0, 0.6)
    cr2 = (slice(r1, r1 + 250), slice(c1, c1 + 250))
    msk = tb0 & elig

    def pic(c):
        im = classmap(c, msk)[cr2]
        return Image.fromarray(np.ascontiguousarray(im)).resize((630, 630), Image.NEAREST)

    agree = lambda m: float(((m == lab) & msk)[cr2].sum() / msk[cr2].sum())  # noqa: E731
    fr = [label(pic(lab), "Answer key (reference map)"),
          label(pic(rfm), "Random forest (hackathon)", f"same class as the key on {agree(rfm):.0%} of these pixels"),
          label(pic(mlm), "Neural network (MLP)", f"same class as the key on {agree(mlm):.0%} of these pixels")]
    save_gif(fr, "maps_compare.gif", [2400, 2400, 2400])
    strip = Image.new("RGB", (630 * 3 + 40, 630), BG)
    for i, f in enumerate(fr):
        strip.paste(f, (i * 650, 0))
    strip.save(FIG / "maps_compare.png", optimize=True)
    MAPCROP = {"pixels_scored": int(msk[cr2].sum()), "rf_same": agree(rfm), "mlp_same": agree(mlm)}
else:
    print("no leak-proof maps; run leakcheck.py --save-maps first")
    MAPCROP = None

# --------------------------------------------------------------------------- numbers for the page (all read from JSON)
cv = {}
for f in ("cv.json", "cv_extra.json", "cv_late.json"):
    cv |= json.load(open(RES / "beat_rf" / f))
pt = json.load(open(RES / "beat_rf/post_test.json"))
lk = {s: json.load(open(RES / f"beat_rf/leakcheck_shift{s}_rf_ctx7h_rf_ms5all_mlp_big_mlp_ens5_mlp_reg.json"))["runs"] for s in (0, 2)}
lk_meta = {s: {k: v for k, v in json.load(open(RES / f"beat_rf/leakcheck_shift{s}_rf_ctx7h_rf_ms5all_mlp_big_mlp_ens5_mlp_reg.json")).items()
               if k in ("train_pixels", "test_pixels", "test_blocks")} for s in (0, 2)}
sel = json.load(open(RES / "beat_rf/selection.json"))
cb = json.load(open(RES / "bootstrap.json"))
tally = {"all": 0, "rf_better": 0, "tie": 0, "rf_worse": 0, "no_tsqda": 0, "no_tsqda_rf_better": 0}
for k, d in cb["differences"].items():
    if " minus RF." not in k or k.startswith("RF."):
        continue
    lo, hi = d["ci95"]
    tally["all"] += 1
    tally["rf_better" if hi < 0 else ("rf_worse" if lo > 0 else "tie")] += 1
    if "tsqda" not in k:
        tally["no_tsqda"] += 1
        tally["no_tsqda_rf_better"] += hi < 0
# feature count of the network's input set, taken from beat_rf.py itself
import ast  # noqa: E402
src = (HERE.parent / "beat_rf/beat_rf.py").read_text()
ns = {}
for node in ast.parse(src).body:
    if (isinstance(node, ast.Assign) and getattr(node.targets[0], "id", "") in ("BANDS", "POW")) or \
            (isinstance(node, ast.FunctionDef) and node.name == "fs_ms"):
        exec(compile(ast.Module([node], []), "beat_rf", "exec"), ns)
n_features = len(ns["fs_ms"]([3, 7, 15, 31, 61], coh=True, extra=True))
tool = sorted((HERE.parent.parent.parent / "sar-gateway/results/hydro").glob("*/out/forest_summary.json"))
tool_f1 = json.load(open(tool[-1]))["agreement"]["macro_f1"] if tool else None
area_km2 = G["common_valid_pixels"] * PX_KM ** 2
D = {
    "grid": {"width": W, "height": H, "pixel_m": int(PX_KM * 1000), "valid_pixels": G["common_valid_pixels"],
             "train_pixels": G["train_pixels"], "test_pixels": G["test_pixels"],
             "area_km2": area_km2, "area_acres": area_km2 / ACRE_KM2,
             "square_km2": 25.0, "square_acres": 25.0 / ACRE_KM2, "block_km2": 400.0, "block_acres": 400.0 / ACRE_KM2},
    "classes": CLASSES,
    "channels": FK["channels_rf"],
    "matrix": FK["methods_ls"],
    "rf_pixel_vs_ctx": {k.split(".")[1]: v for k, v in cb["runs"].items() if k.startswith("RF.")},
    "cov_runs": cb["runs"], "cov_tally": tally,
    "cov_diff": {k: v for k, v in cb["differences"].items() if "tsqda" in k and "minus RF" in k},
    "cv_raw": {k: v["smooth0"]["mean"] for k, v in cv.items()},
    "n_methods": len(cv), "n_features": n_features, "tool_macro_f1": tool_f1,
    "chess_test": {"rf": pt.get("rf_ctx7h__none"), "mlp_big": pt.get("mlp_big__none"), "selected": pt.get("mlp_big__gauss12"),
                   "selected_strict": pt.get("mlp_big__gauss12__strict")},
    "selection": sel["selected"],
    "leak": lk, "leak_meta": lk_meta,
    "mapcrop": MAPCROP,
}
(HERE / "data.js").write_text("// made by make_figures.py from the result JSONs; do not edit\nwindow.PAPER = " + json.dumps(D, indent=1) + ";\n")
# copy for the NISAR Pro dashboard (Forest tab links to /research/forest/index.html)
import shutil  # noqa: E402
PUB = HERE.parent.parent.parent / "sar-dashboard-v3/public/research/forest"
if PUB.parent.parent.exists():
    shutil.rmtree(PUB, ignore_errors=True)
    (PUB / "fig").mkdir(parents=True)
    for f in ("index.html", "paper.css", "paper.js", "data.js"):
        shutil.copy2(HERE / f, PUB / f)
    shutil.copytree(HERE / "fonts", PUB / "fonts")
    for f in FIG.iterdir():
        shutil.copy2(f, PUB / "fig" / f.name)
    print("copied to", PUB)
print("figures:", sorted(p.name for p in FIG.iterdir()))
print("validation raw rf_ctx7h", D["cv_raw"]["rf_ctx7h"], "mlp_big", D["cv_raw"]["mlp_big"], "chess", D["chess_test"])
