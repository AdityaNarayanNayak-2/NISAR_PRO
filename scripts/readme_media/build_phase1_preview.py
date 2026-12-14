"""README preview for Phase 1: pick two NISAR scenes -> run the flood pipeline -> result, then the existing
3D map + situation report clip (Docs/media/nisar_pro_preview.webp).

Input: a CDP screencast of the real dashboard (frames + log.json) recorded against an isolated gateway
(S-band 31 Aug -> 12 Sep 2026, full scene, v1 defaults). Output: animated WebP, 800 x 450, 15 fps.
Usage: python3 build_phase1_preview.py FRAMES_DIR OLD_PREVIEW.webp OUT.webp RUN_SECONDS
"""
import json, sys, os
from PIL import Image, ImageDraw, ImageFont

FR, OLD, OUT, RUN_S = sys.argv[1], sys.argv[2], sys.argv[3], float(sys.argv[4])
W, H, FPS = 800, 450, 15
FONT = os.path.expanduser("~/.local/share/fonts/Inter/Inter-SemiBold.ttf")
FONTB = os.path.expanduser("~/.local/share/fonts/Inter/Inter-ExtraBold.ttf")
f_cap, f_num, f_big, f_sub = ImageFont.truetype(FONT, 17), ImageFont.truetype(FONTB, 17), ImageFont.truetype(FONTB, 34), ImageFont.truetype(FONT, 18)

log = json.load(open(f"{FR}/log.json")); ts = log["ts"]; T0 = ts[0]
marks = {}
for tag, t in log["marks"]: marks.setdefault(tag, t - T0)
frames = sorted(f for f in os.listdir(FR) if f.endswith(".jpg"))
def src_at(t):  # last screencast frame at or before t
    lo, hi = 0, len(ts) - 1
    while lo < hi:
        mid = (lo + hi + 1) // 2
        if ts[mid] - T0 <= t: lo = mid
        else: hi = mid - 1
    return frames[lo]

# ---- output timeline: (source start, source end, speed, caption)
run0, res = marks["click_run"] + 0.4, marks["result"]
SEGS = [
    (0.0, marks["click_run"] + 0.4, 1.0, ("1", "Pick two NISAR scenes from this computer")),
    (run0, res, (res - run0) / 4.5, ("2", f"Run the full scene: {RUN_S:.0f} s on this PC, shown faster")),
    (res, res + 3.4, 1.0, ("3", "Flood extent, S-band, 31 Aug → 12 Sep 2026")),
]
# ---- camera keyframes in source seconds: (t, x, y, w) on the 1600 x 900 recording
CAM = [(0, 0, 0, 1600), (marks["click_new"] + 0.3, 0, 0, 1600), (marks["panel"] + 0.2, 1010, 28, 590),
       (marks["pick2"] + 0.6, 1010, 28, 590), (marks["click_run"] - 0.6, 1010, 572, 590),
       (run0 + 0.3, 1010, 572, 590), (run0 + 1.2, 1010, 0, 590), (res - 0.2, 1010, 0, 590),
       (res + 0.5, 0, 22, 760), (res + 3.4, 0, 22, 760)]
def ease(x): x = max(0, min(1, x)); return x * x * (3 - 2 * x)
def cam(t):
    for (a, *ca), (b, *cb) in zip(CAM, CAM[1:]):
        if a <= t <= b:
            k = ease((t - a) / max(b - a, 1e-6))
            return [u + (v - u) * k for u, v in zip(ca, cb)]
    return CAM[-1][1:]

def pill(img, num, text, alpha=1.0):
    d = ImageDraw.Draw(img, "RGBA")
    tw = d.textlength(text, font=f_cap)
    x, y, h = 14, 14, 36
    d.rounded_rectangle((x, y, x + tw + 64, y + h), 18, fill=(14, 15, 18, int(225 * alpha)), outline=(255, 255, 255, int(60 * alpha)))
    d.ellipse((x + 7, y + 7, x + 29, y + 29), fill=(243, 244, 246, int(255 * alpha)))
    d.text((x + 18, y + 18), num, font=f_num, fill=(14, 15, 18, int(255 * alpha)), anchor="mm")
    d.text((x + 40, y + 18), text, font=f_cap, fill=(243, 244, 246, int(255 * alpha)), anchor="lm")

out = []
for s0, s1, speed, (num, cap) in SEGS:
    n = int(round((s1 - s0) / speed * FPS))
    for i in range(n):
        t = s0 + i / FPS * speed
        im = Image.open(f"{FR}/{src_at(t)}").convert("RGB")
        x, y, w = cam(t); h = w * 9 / 16
        im = im.crop((int(x), int(y), int(x + w), int(y + h))).resize((W, H), Image.LANCZOS)
        pill(im, num, cap, min(1, i / 6 + 0.2))
        out.append(im)
for _ in range(int(0.8 * FPS)): out.append(out[-1])

# ---- inside the pipeline: real L-band pictures from the flood paper (research/flood_paper/fig), same dates
REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIG = os.path.join(REPO, "research/flood_paper/fig")
SCENE = os.path.join(REPO, "sar-dashboard-v3/public/demo/runs/bihar-l-2026-08-31-2026-09-12/baseline.webp")
BG, INK, MUTED, ACC = (11, 12, 14), (243, 244, 246), (160, 163, 170), (212, 137, 47)
VIS = 430
f_t, f_b, f_k = ImageFont.truetype(FONTB, 25), ImageFont.truetype(FONT.replace("SemiBold", "Medium"), 15), ImageFont.truetype(FONTB.replace("ExtraBold", "Bold"), 13)

def gif_frame(name, i):
    g = Image.open(os.path.join(FIG, name)); g.seek(i)
    return g.convert("RGB").resize((VIS, VIS), Image.LANCZOS)

def step_frame(pic, num, title, body):
    im = Image.new("RGB", (W, H), BG); d = ImageDraw.Draw(im)
    if pic is not None:
        m = Image.new("L", pic.size, 0); ImageDraw.Draw(m).rounded_rectangle((0, 0, pic.width - 1, pic.height - 1), 16, fill=255)
        im.paste(pic, (W - VIS - 10, 10), m)
    d.text((26, 30), "INSIDE THE PIPELINE \u00b7 L-BAND", font=f_k, fill=MUTED)
    if num:
        d.ellipse((26, 64, 52, 90), fill=INK); d.text((39, 77), num, font=f_num, fill=BG, anchor="mm")
    y = 104
    for line in title.split("\n"): d.text((26, y), line, font=f_t, fill=INK); y += 33
    y += 8
    for line in body.split("\n"): d.text((26, y), line, font=f_b, fill=MUTED); y += 22
    return im

def add(img, sec): out.extend([img] * int(sec * FPS))
def fade_to(img, sec=0.35):
    a = out[-1]; n = int(sec * FPS)
    for i in range(1, n + 1): out.append(Image.blend(a, img, i / n))

# bridge card
card = Image.new("RGB", (W, H), BG); d = ImageDraw.Draw(card)
d.text((W // 2, H // 2 - 26), "What happens inside those seconds", font=f_big, fill=INK, anchor="mm")
d.text((W // 2, H // 2 + 22), "Same pipeline, shown on the L-band pair of 31 Aug \u2192 12 Sep 2026", font=f_sub, fill=MUTED, anchor="mm")
fade_to(card); add(card, 1.6)

# 1. streaming in strips (drawn on the real scene preview; reading order only, not exact strip edges)
sc = Image.open(SCENE).convert("RGBA")
bgc = Image.new("RGBA", sc.size, BG + (255,)); bgc.alpha_composite(sc)
sc = bgc.convert("RGB").resize((VIS, VIS), Image.LANCZOS)
ROWS, STRIP = 33696, 1024
n_strips = -(-ROWS // STRIP)
body1 = ("A full scene is 33,696 x 34,344 pixels.\nIt is never loaded whole: the Rust engine\nreads 1,024-row strips, decompresses\n"
         "chunks in parallel and averages them\non the fly. 2 x 1.157 billion values,\nabout 1 GB of RAM.")
nf = int(2.6 * FPS)
for i in range(nf):
    k = (i + 1) / nf
    done = int(k * n_strips)
    pic = sc.copy(); dd = ImageDraw.Draw(pic, "RGBA")
    y_done = int(VIS * done / n_strips); y1 = int(VIS * min(done + 1, n_strips) / n_strips)
    dd.rectangle((0, y_done, VIS, VIS), fill=(11, 12, 14, 170))
    dd.rectangle((0, y_done, VIS, y1), fill=ACC + (150,))
    dd.rectangle((10, VIS - 40, 250, VIS - 10), fill=(14, 15, 18, 220))
    dd.text((20, VIS - 25), f"strip {min(done + 1, n_strips)} of {n_strips}  \u00b7  row {min(done * STRIP, ROWS):,}", font=f_k, fill=INK, anchor="lm")
    img = step_frame(pic, "1", "Stream the scene\nin strips", body1)
    if i == 0: fade_to(img)
    else: out.append(img)
add(out[-1], 0.8)

STEPS = [
    (("speckle.gif", 0), "2", "Average 8 x 8 pixels\nto 80 m", "Raw 10 m radar flickers (speckle).\nAveraging 64 pixels calms it,\nwater stands out as dark."),
    (("speckle.gif", 1), "2", "Average 8 x 8 pixels\nto 80 m", "Raw 10 m radar flickers (speckle).\nAveraging 64 pixels calms it,\nwater stands out as dark."),
    (("before_after.gif", 0), "3", "Two passes,\nsame place", "Earlier pass: 31 Aug.\nCalm water reflects the radar away,\nso it looks dark."),
    (("before_after.gif", 1), "3", "Two passes,\nsame place", "Later pass: 12 Sep.\nNew dark patches appear."),
    (("before_after.gif", 2), "4", "Measure the change", "Later minus earlier, in dB.\nBlue = got darker (water came),\norange = got brighter (water left)."),
    (("grow.gif", 0), "5", "Seeds: surely\nnew water", "Pixels that got much darker.\nThe threshold is in the picture."),
    (("grow.gif", 1), "6", "Candidates", "Pixels that got a little darker:\nwater, or just noise."),
    (("grow.gif", 2), "6", "Grow from the seeds", "Keep candidates connected to a seed,\ndrop the islands (red)."),
    (("grow.gif", 3), "7", "Clean up and classify", "Filter, remove small specks,\nmark permanent water and\nwater that left. Then areas in\nkm\u00b2 and acres, map, report."),
]
prev_pic = pic
for (g, i), num, title, body in STEPS:
    new_pic = gif_frame(g, i)
    n = int(0.35 * FPS)
    for j in range(1, n + 1):
        out.append(step_frame(Image.blend(prev_pic, new_pic, j / n), num, title, body))
    add(out[-1], 2.0); prev_pic = new_pic

old = Image.open(OLD)
for i in range(old.n_frames):
    old.seek(i); out.append(old.convert("RGB").resize((W, H)))

out[0].save(OUT, save_all=True, append_images=out[1:], duration=int(1000 / FPS), loop=0, quality=62, method=6)
print(len(out), "frames,", round(len(out) / FPS, 1), "s,", os.path.getsize(OUT) // 1000, "kB")

# optional: also write the same frames as an MP4 (for LinkedIn etc.): FRAMES_TO=dir saves PNGs
if os.environ.get("FRAMES_TO"):
    d = os.environ["FRAMES_TO"]; os.makedirs(d, exist_ok=True)
    for i, fr in enumerate(out): fr.save(os.path.join(d, f"{i:05d}.png"))
