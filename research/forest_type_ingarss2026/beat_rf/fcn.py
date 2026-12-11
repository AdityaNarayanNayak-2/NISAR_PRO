#!/usr/bin/env python3
"""Small fully-convolutional network (U-Net style) on the 2 Sep L+S dual-pol image, trained with sparse labels.

Inputs per pixel: the six dB bands (L/S HH, HV, HV-HH), S-band HH-HV coherence magnitude and real part (80 m), and a
valid flag; standardised on valid pixels. No coordinates.
Training: random 64 x 64 crops centred on fitted training pixels; the loss is class-weighted cross-entropy on the
fitted training pixels inside the crop only (every other pixel has no label). Flips / 90 degree turns. Fixed schedule,
no early stopping, so nothing is tuned on scored pixels. Several seeds are averaged.
Receptive field is about 70 pixels (5.6 km) through three 2x poolings.

  python3 fcn.py cv    [--seeds 2 --steps 3000]   -> cache/cvprob_fcn_f{0,1}.npy + fcn_cv.json (validation macro-F1)
  python3 fcn.py test  [--seeds 2 --steps 3000]   -> cache/testprob_fcn.npy
"""
import argparse
import json
import sys
import time
from pathlib import Path

import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

sys.path.insert(0, str(Path(__file__).resolve().parent))
import beat_rf as B  # noqa: E402

torch.set_num_threads(4)
H, W, K = B.H, B.W, B.K


def image():
    X, ix = B.bank()
    chans = B.BANDS + ["S_coh_mag_w1", "S_coh_re_w1"]
    img = np.zeros((len(chans) + 1, B.N), np.float32)
    for j, c in enumerate(chans):
        v = np.asarray(X[:, ix[c]], np.float32)
        v = np.where(np.isfinite(v), v, np.nanmedian(v))
        img[j, B.VI] = (v - v.mean()) / (v.std() + 1e-6)
    img[-1, B.VI] = 1.0
    return img.reshape(-1, H, W)


def block(i, o):
    return nn.Sequential(nn.Conv2d(i, o, 3, padding=1), nn.BatchNorm2d(o), nn.ReLU(inplace=True),
                         nn.Conv2d(o, o, 3, padding=1), nn.BatchNorm2d(o), nn.ReLU(inplace=True))


class UNet(nn.Module):
    def __init__(self, cin, k, w=(24, 32, 48, 64)):
        super().__init__()
        self.e0, self.e1, self.e2, self.e3 = block(cin, w[0]), block(w[0], w[1]), block(w[1], w[2]), block(w[2], w[3])
        self.d2, self.d1, self.d0 = block(w[3] + w[2], w[2]), block(w[2] + w[1], w[1]), block(w[1] + w[0], w[0])
        self.drop = nn.Dropout2d(0.2)
        self.out = nn.Conv2d(w[0], k, 1)

    def forward(self, x):
        a = self.e0(x)
        b = self.e1(F.avg_pool2d(a, 2))
        c = self.e2(F.avg_pool2d(b, 2))
        d = self.drop(self.e3(F.avg_pool2d(c, 2)))
        c = self.d2(torch.cat([F.interpolate(d, size=c.shape[-2:]), c], 1))
        b = self.d1(torch.cat([F.interpolate(c, size=b.shape[-2:]), b], 1))
        a = self.d0(torch.cat([F.interpolate(b, size=a.shape[-2:]), a], 1))
        return self.out(self.drop(a))


def train_predict(img, fit_pix, seed, steps, crop=64, batch=16):
    torch.manual_seed(seed)
    rng = np.random.default_rng(seed)
    lab = np.full(B.N, -1, np.int64)
    lab[fit_pix] = B.CI[B.LAB[fit_pix]]
    lab = lab.reshape(H, W)
    cnt = np.bincount(lab[lab >= 0], minlength=K).astype(np.float64)
    wts = torch.tensor(cnt.sum() / (K * np.maximum(cnt, 1)), dtype=torch.float32)
    rr, cc = np.unravel_index(fit_pix, (H, W))
    imt = torch.from_numpy(img)
    net = UNet(img.shape[0], K)
    opt = torch.optim.AdamW(net.parameters(), lr=2e-3, weight_decay=1e-4)
    sched = torch.optim.lr_scheduler.OneCycleLR(opt, max_lr=2e-3, total_steps=steps, pct_start=0.1)
    half = crop // 2
    net.train()
    t = time.time()
    for step in range(steps):
        pick = rng.integers(0, len(fit_pix), batch)
        xs, ys = [], []
        for p in pick:
            r0 = int(np.clip(rr[p] + rng.integers(-half + 4, half - 4) - half, 0, H - crop))
            c0 = int(np.clip(cc[p] + rng.integers(-half + 4, half - 4) - half, 0, W - crop))
            x = imt[:, r0:r0 + crop, c0:c0 + crop]
            y = torch.from_numpy(lab[r0:r0 + crop, c0:c0 + crop].copy())
            k = int(rng.integers(4))
            x, y = torch.rot90(x, k, (1, 2)), torch.rot90(y, k, (0, 1))
            if rng.random() < 0.5:
                x, y = torch.flip(x, (2,)), torch.flip(y, (1,))
            xs.append(x); ys.append(y)
        x = torch.stack(xs); y = torch.stack(ys)
        loss = F.cross_entropy(net(x), y, weight=wts, ignore_index=-1)
        opt.zero_grad(); loss.backward(); opt.step(); sched.step()
        if step % 500 == 0:
            print(f"    seed {seed} step {step} loss {loss.item():.3f} ({time.time() - t:.0f} s)", flush=True)
    # tiled inference with a margin
    net.eval()
    P = np.zeros((K, H, W), np.float32)
    tile, m = 512, 64
    with torch.no_grad():
        for r in range(0, H, tile):
            for c in range(0, W, tile):
                r0, c0 = max(r - m, 0), max(c - m, 0)
                r1, c1 = min(r + tile + m, H), min(c + tile + m, W)
                pr = F.softmax(net(imt[None, :, r0:r1, c0:c1]), 1)[0].numpy()
                P[:, r:min(r + tile, H), c:min(c + tile, W)] = pr[:, r - r0:r - r0 + min(tile, H - r), c - c0:c - c0 + min(tile, W - c)]
    return P.reshape(K, -1)[:, B.VI].T.copy()


def run(fit_pix, seeds, steps):
    img = image()
    acc = None
    for s in range(seeds):
        P = train_predict(img, fit_pix, s, steps)
        acc = P if acc is None else acc + P
    return acc / seeds


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["cv", "test"])
    ap.add_argument("--seeds", type=int, default=2)
    ap.add_argument("--steps", type=int, default=3000)
    ap.add_argument("--name", default="fcn")
    a = ap.parse_args()
    if a.cmd == "cv":
        sc = {w: [] for w in B.SMOOTH}
        for fold in (0, 1):
            fit = B.TR[B.FOLD[B.TR] == fold]
            val = np.flatnonzero(B.POOL & (B.TEST == 0) & (B.FOLD == 1 - fold))
            P = run(fit, a.seeds, a.steps)
            np.save(B.CACHE / f"cvprob_{a.name}_f{fold}.npy", P.astype(np.float16))
            for w in B.SMOOTH:
                sc[w].append(B.macro_f1(B.LAB[val], B.classes(B.smooth(P, B.ROW[fit], w))[B.ROW[val]]))
            print(f"  fold {fold}: raw {sc[0][-1]:.4f}", flush=True)
        f = B.OUT / "cv.json"
        res = json.load(open(f)) if f.exists() else {}
        res[a.name] = {f"smooth{w}": {"folds": [round(v, 4) for v in sc[w]], "mean": round(float(np.mean(sc[w])), 4)} for w in B.SMOOTH}
        json.dump(res, open(f, "w"), indent=1)
        print(f"{a.name:16} val macro-F1 raw {np.mean(sc[0]):.4f}  smooth25 {np.mean(sc[25]):.4f}", flush=True)
    else:
        P = run(B.TR, a.seeds, a.steps)
        np.save(B.CACHE / f"testprob_{a.name}.npy", P.astype(np.float16))
        print(f"{a.name} test posteriors saved (scored later by final.py, after selection)", flush=True)


if __name__ == "__main__":
    main()
