"""Side-by-side picture of test-split chips: VH radar, hand label, nisar_hydro VH auto map.
Usage: python3 -P figure.py DATA_DIR WORK_DIR OUT.png CHIP [CHIP ...]"""
import sys, numpy as np, rasterio, matplotlib
matplotlib.use("Agg"); import matplotlib.pyplot as plt
D, W, OUT, chips = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]
rd = lambda p, b=1: rasterio.open(p).read(b)
fig, ax = plt.subplots(len(chips), 3, figsize=(9, 3 * len(chips)), dpi=110)
ax = np.atleast_2d(ax)
for i, c in enumerate(chips):
    vh = rd(f"{D}/S1Hand/{c}_S1Hand.tif", 2); lab = rd(f"{D}/LabelHand/{c}_LabelHand.tif"); m = rd(f"{W}/out/VH_auto/{c}/water_{c}.tif")
    def cls(a, nod):
        rgb = np.full(a.shape + (3,), 0.93); rgb[a == 1] = (0.18, 0.35, 0.65); rgb[a == nod] = (0.75, 0.75, 0.75); return rgb
    ax[i, 0].imshow(np.clip(vh, -30, -5), cmap="gray"); ax[i, 1].imshow(cls(lab, -1)); ax[i, 2].imshow(cls(m, 255))
    tp = ((m == 1) & (lab == 1)).sum(); fp = ((m == 1) & (lab == 0)).sum(); fn = ((m == 0) & (lab == 1)).sum()
    ax[i, 0].set_ylabel(c.replace("_", " "), fontsize=9)
    ax[i, 2].set_title(f"IoU {tp / max(tp + fp + fn, 1):.2f}", fontsize=9)
for j, t in enumerate(["Sentinel-1 VH (dB)", "Hand label (water blue)", "nisar_hydro VH auto"]):
    ax[0, j].set_title(t + ("\n" + ax[0, j].get_title() if ax[0, j].get_title() else ""), fontsize=9)
for a in ax.ravel(): a.set_xticks([]); a.set_yticks([])
fig.text(0.5, 0.005, "Sen1Floods11 test split. Grey = no data / not labelled. Agreement with hand labels, not accuracy.", ha="center", fontsize=8)
fig.tight_layout(rect=(0, 0.02, 1, 1)); fig.savefig(OUT)
