"""README preview for Phase 2 (forest types): radar in -> multi-scale features -> why the chessboard leaks ->
leak-proof blocks -> random forest vs neural network maps -> scores.

No organisers' forest map is drawn. Labels are used nowhere in the pictures; the prediction maps are our models'
output on the leak-proof test blocks. Every number is read from the result JSONs.

Inputs: ~/Desktop/ingarss_finals/after_hackathon/inputs (grid, radar powers, chessboard), the leak-proof maps from
`research/forest_type_ingarss2026/beat_rf/leakcheck.py --methods rf_ctx7h,mlp_big --save-maps /tmp/leakmaps`,
research/forest_type_ingarss2026/outputs/beat_rf/*.json, hackathon_phase2/TEAM/outputs/metrics.
Usage: python3 build_phase2_preview.py OUT.webp [LEAKMAPS_DIR]
"""
import json, os, sys
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import distance_transform_cdt, uniform_filter

OUT = sys.argv[1]
LM = Path(sys.argv[2] if len(sys.argv) > 2 else "/tmp/leakmaps")
REPO = Path(__file__).resolve().parents[2]
RES = REPO / "research/forest_type_ingarss2026/outputs/beat_rf"
INP = Path.home() / "Desktop/ingarss_finals/after_hackathon/inputs"
FONT = Path.home() / ".local/share/fonts/Inter"
W, H, FPS = 800, 450, 15
BG, INK, MUTED, ACC = (11, 12, 14), (243, 244, 246), (160, 163, 170), (212, 137, 47)
NODATA = (30, 31, 35)

def font(s, w="SemiBold"): return ImageFont.truetype(str(FONT / f"Inter-{w}.ttf"), s)

# ------------------------------------------------------------------ data
G = json.load(open(INP / "grid.json")); GH, GW = G["height"], G["width"]
PX_M = G["transform"][0]
valid = np.fromfile(INP / "valid.u8", np.uint8).reshape(GH, GW) == 1
sq = np.fromfile(INP / "square.i32", np.int32).reshape(GH, GW)
test = np.fromfile(INP / "test.u8", np.uint8).reshape(GH, GW) == 1
has = sq >= 0
sr, sc = sq // 1000, sq % 1000

def db(n):
    p = np.fromfile(INP / f"{n}.f32", np.float32).reshape(GH, GW)
    with np.errstate(divide="ignore", invalid="ignore"): return 10 * np.log10(p)
L = {k: db(f"{k[0]}0902_{k[1:]}_power") for k in ("LHHHH", "LHVHV", "SHHHH")}

def stretch(x, lo, hi): return np.nan_to_num(np.clip((x - lo) / (hi - lo), 0, 1))
LIM = {}

def rgb_at(win):
    ch = []
    for k in ("LHHHH", "LHVHV", "SHHHH"):
        x = np.where(valid & np.isfinite(L[k]), L[k], np.nanmedian(L[k][valid]))
        if win > 1: x = uniform_filter(x, win, mode="nearest")
        ch.append(stretch(x, *LIM[k]))
    img = (np.stack(ch, -1) ** 1.25 * 255).astype(np.uint8)
    img[~valid] = NODATA
    return img

# leak-proof blocks (same rule as beat_rf/leakcheck.py: 4 x 4 squares, 32 px gap), layout A
br, bc = sr // 4, sc // 4
tb = has & (((br + bc) % 2) == 0)
dist = distance_transform_cdt(~tb, metric="chessboard")
buf = has & ~tb & (dist < 32)

rfm = np.fromfile(LM / "leak_shift0_rf_ctx7h__raw.u8", np.uint8).reshape(GH, GW)
mlm = np.fromfile(LM / "leak_shift0_mlp_big__raw.u8", np.uint8).reshape(GH, GW)
FK = json.load(open(REPO / "sar-dashboard-v3/public/reference/forest_karnataka.json"))
COL = {c["code"]: tuple(int(c["colour"][i:i + 2], 16) for i in (1, 3, 5)) for c in FK["classes_rf_ls"]}
def classmap(c, m):
    img = np.empty(c.shape + (3,), np.uint8); img[:] = NODATA
    for k, rgb in COL.items(): img[(c == k) & m] = rgb
    return img

# numbers (read, never typed)
A = json.load(open(RES / "leakcheck_shift0_rf_ctx7h_rf_ms5all_mlp_big_mlp_ens5_mlp_reg.json"))["runs"]
B = json.load(open(RES / "leakcheck_shift2_rf_ctx7h_rf_ms5all_mlp_big_mlp_ens5_mlp_reg.json"))["runs"]
POST = json.load(open(RES / "post_test.json"))
SEL = json.load(open(RES / "selection.json"))
HACK = json.load(open(REPO / "hackathon_phase2/TEAM/outputs/metrics/LS_DP_0902_ctx7_metrics.json"))["macro_f1"]

# ------------------------------------------------------------------ crop: a 400 px (32 km) window, valid, half test blocks
S = 400
best, rc = -1, (0, 0)
for r in range(0, GH - S, 25):
    for c in range(0, GW - S, 25):
        v = valid[r:r + S, c:c + S].mean(); t = tb[r:r + S, c:c + S].mean()
        if v > 0.97 and abs(t - 0.5) < 0.12:
            sc_ = v - abs(t - 0.5)
            if sc_ > best: best, rc = sc_, (r, c)
R0, C0 = rc
CR = (slice(R0, R0 + S), slice(C0, C0 + S))
VIS = 430  # picture size on screen
for k, v in L.items():
    sub = v[CR][valid[CR] & np.isfinite(v[CR])]
    LIM[k] = np.percentile(sub, [1, 99])

def pic(arr):
    return Image.fromarray(np.ascontiguousarray(arr[CR])).resize((VIS, VIS), Image.NEAREST)

# ------------------------------------------------------------------ frame layout: text left, picture right
class F:
    def __init__(self, picture, *a, **k): self.picture, self.a, self.k = picture, a, k
    def render(self, picture=None): return _frame(self.picture if picture is None else picture, *self.a, **self.k)

def frame(picture, *a, **k): return F(picture, *a, **k)

def _frame(picture, step, title, body, alpha=1.0, extra=None):
    im = Image.new("RGB", (W, H), BG); d = ImageDraw.Draw(im, "RGBA")
    if picture is not None:
        mask = Image.new("L", picture.size, 0); ImageDraw.Draw(mask).rounded_rectangle((0, 0, *[s - 1 for s in picture.size]), 16, fill=255)
        im.paste(picture, (W - VIS - 10, 10), mask)
    x = 26
    d.text((x, 30), "NISAR PRO · PHASE 2", font=font(13, "Bold"), fill=MUTED)
    if step:
        d.ellipse((x, 64, x + 26, 90), fill=INK); d.text((x + 13, 77), step, font=font(15, "ExtraBold"), fill=BG, anchor="mm")
    y = 104
    for line in title.split("\n"):
        d.text((x, y), line, font=font(25, "ExtraBold"), fill=INK); y += 33
    y += 8
    for line in body.split("\n"):
        d.text((x, y), line, font=font(15, "Medium"), fill=MUTED); y += 22
    if extra: extra(d)
    return im

frames = []
def hold(f, sec):
    img = f.render(); frames.extend([img] * int(sec * FPS))
def xfade(a, b, sec=0.4):
    n = int(sec * FPS)
    pa = a.picture or Image.new("RGB", (VIS, VIS), BG); pb = b.picture or Image.new("RGB", (VIS, VIS), BG)
    for i in range(1, n + 1):
        frames.append(b.render(Image.blend(pa, pb, i / n)) if (a.picture or b.picture) else b.render())

radar = rgb_at(1)
# 0. title
f0 = frame(pic(radar), "", "14 forest types from\nradar alone",
           "Central Western Ghats, India\nNISAR L-band + S-band, 2 Sep 2026\nInGARSS 2026 hackathon finale,\nthen what we learned after it")
hold(f0, 2.6)
# 1. radar in
f1 = frame(pic(radar), "1", "Radar in", "L-band HH, HV and S-band HH\nas red, green, blue.\n80 m grid, monsoon season,\nthrough cloud.")
xfade(f0, f1); hold(f1, 1.8)
# 2. multi-scale features
prev = f1
for win in (3, 7, 15, 31, 61):
    km = win * PX_M / 1000
    fi = frame(pic(rgb_at(win)), "2", "Look at every pixel\nat 6 scales",
               f"Window means of the radar,\nfrom 1 to 61 pixels.\nNow: {win} px = {km:.1f} km wide.",
               extra=None)
    xfade(prev, fi, 0.3); hold(fi, 0.7); prev = fi
# 3. chessboard leak
cb = radar.copy()
cb[has & test] = (cb[has & test] * 0.35).astype(np.uint8)
def leak_extra(k):
    def ex(d):
        # a 61 px window around a test pixel near a square edge, drawn on the picture
        sx, sy = W - VIS - 10, 10
        sc_px = VIS / S
        # find a test pixel inside the crop that is 8 px from a training square
        dd = distance_transform_cdt(~(has & ~test)[CR], metric="chessboard")
        cand = np.argwhere((dd == 8) & (has & test)[CR])
        r, c = cand[len(cand) // 2]
        half = 30 * sc_px
        cx, cy = sx + c * sc_px, sy + r * sc_px
        d.rectangle((cx - half, cy - half, cx + half, cy + half), outline=ACC + (255,), width=3)
        d.ellipse((cx - 4, cy - 4, cx + 4, cy + 4), fill=ACC)
    return ex
f3 = frame(pic(cb), "3", "The chessboard leaks",
           "Organisers' split: 5 km squares.\nDark = test, bright = training.\nA 61 px window (orange) on a\ntest pixel reaches into training\nland next door: it can copy.",
           extra=leak_extra(1))
xfade(prev, f3); hold(f3, 3.0)
# 4. leak-proof blocks
bl = radar.copy()
bl[tb] = (bl[tb] * 0.3).astype(np.uint8)
bl[buf] = (bl[buf] * 0.35 + np.array(ACC) * 0.65).astype(np.uint8)
f4 = frame(pic(bl), "4", "Leak-proof test",
           "20 km blocks. Dark = test,\norange = 2.6 km gap, nothing\ntrains there. Bright = training.\nNo window can reach a test pixel.")
xfade(f3, f4); hold(f4, 3.0)
# 5. maps
m = tb & valid
fr = frame(pic(classmap(rfm, m)), "5", "Random forest\n(our hackathon model)", "Predicted forest types on\nthe test blocks. Colours = classes.")
fm = frame(pic(classmap(mlm, m)), "5", "Small neural network\non the 6-scale features", "Same test blocks, same training\npixels, only the model changes.")
xfade(f4, fr); hold(fr, 2.2); xfade(fr, fm, 0.5); hold(fm, 2.2)
# 6. scores
rfA, mlA = A["rf_ctx7h__raw"]["macro_f1"], A["mlp_big__raw"]
rfB, mlB = B["rf_ctx7h__raw"]["macro_f1"], B["mlp_big__raw"]
sel_key = f"{SEL['selected']['probs']}__{SEL['selected']['post']}"
leaky = POST[sel_key]
def bars(k):
    def ex(d):
        x0, y0, bw, gap, hmax = W - VIS + 30, 380, 70, 26, 250
        groups = [("Layout A", rfA, mlA["macro_f1"]), ("Layout B", rfB, mlB["macro_f1"])]
        top = 0.30
        for g, (name, a, b) in enumerate(groups):
            gx = x0 + g * (2 * bw + gap + 60)
            for j, (v, col, lab) in enumerate([(a, (150, 153, 160), "RF"), (b, INK, "MLP")]):
                h = hmax * v / top * k
                bx = gx + j * (bw + 8)
                d.rounded_rectangle((bx, y0 - h, bx + bw, y0), 6, fill=col)
                d.text((bx + bw / 2, y0 - h - 16), f"{v * k:.3f}", font=font(15, "Bold"), fill=INK, anchor="mm")
                d.text((bx + bw / 2, y0 + 14), lab, font=font(13, "SemiBold"), fill=MUTED, anchor="mm")
            d.text((gx + bw + 4, y0 + 36), name, font=font(13, "SemiBold"), fill=MUTED, anchor="mm")
        d.line((x0 - 10, y0, W - 20, y0), fill=(70, 72, 80), width=1)
        d.text((x0 - 10, 30), "Macro-F1 on the leak-proof test blocks", font=font(14, "SemiBold"), fill=INK)
    return ex
lo, hi = mlA["minus_rf_raw_ci95"]; lo2, hi2 = mlB["minus_rf_raw_ci95"]
body = (f"MLP minus RF:\nA {mlA['minus_rf_raw']:+.3f} (95%: {lo:+.3f} to {hi:+.3f})\n"
        f"B {mlB['minus_rf_raw']:+.3f} (95%: {lo2:+.3f} to {hi2:+.3f})\n\n"
        f"On the chessboard it showed\n{leaky:.2f} vs {HACK:.2f}: mostly leakage,\nso we never quote that.")
prev = fm
for i in range(1, 13):
    fi = frame(None, "6", "The network wins,\nhonestly", body, extra=bars(i / 12))
    frames.append(fi.render())
hold(fi, 4.0)
end = frame(None, "", "Code, results and\nthe full write-up", "gitlab.com/Aditya-Narayan-Nayak/nisar_pro\nresearch/forest_type_ingarss2026\n\nScores are agreement with the\norganisers' reference map,\nnot accuracy on the ground.")
xfade(fi, end); hold(end, 2.5)

frames[0].save(OUT, save_all=True, append_images=frames[1:], duration=int(1000 / FPS), loop=0, quality=78, method=4)
print(len(frames), "frames,", round(len(frames) / FPS, 1), "s,", os.path.getsize(OUT) // 1000, "kB; crop", R0, C0)

# optional: also write the same frames as an MP4 (for LinkedIn etc.): FRAMES_TO=dir saves PNGs
if os.environ.get("FRAMES_TO"):
    d = os.environ["FRAMES_TO"]; os.makedirs(d, exist_ok=True)
    for i, fr in enumerate(frames): fr.save(os.path.join(d, f"{i:05d}.png"))
