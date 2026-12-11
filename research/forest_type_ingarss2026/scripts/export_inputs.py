#!/usr/bin/env python3
"""Export the hackathon inputs for the Rust covariance classifiers (covclass).

Only data movement, no science: the cached multilooked NISAR covariance terms are put on the frozen 80 m common grid
with the SAME functions the hackathon random forest used (forest_exp.layer / to_grid / valid_on_grid), so the Rust
classifiers see exactly the pixels, training sample and test pixels the random forest saw.

Writes raw little-endian files to after_hackathon/inputs/:
  grid.json                      height, width, term list, file list
  <term>.f32                     covariance term on the common grid (linear, NaN = invalid), row-major
  labels.u8 test.u8 square.i32 valid.u8   reference codes, chessboard (1 test / 0 train / 255 none), square id, common_valid
  train_idx.u32                  the exact training pixels of the hackathon RF (<= 3,000 per class, seed 0)
  rf_<run>.u8                    the hackathon RF maps (for paired comparison)
"""
import json
import sys
from pathlib import Path

import numpy as np

TEAM = Path.home() / "Desktop/ingarss_finals/submission/TEAM"
sys.path.insert(0, str(TEAM / "scripts"))
import forest_exp as F  # noqa: E402
from rasterio.warp import Resampling  # noqa: E402
import rasterio  # noqa: E402

OUT = Path(__file__).resolve().parents[1] / "inputs"
OUT.mkdir(parents=True, exist_ok=True)

TERMS = {  # product key -> (h5, looks, [(layer, part)])
    "L0902": (F.LDP, F.LOOKS["LDP"], [("HHHH", "power"), ("HVHV", "power")]),
    "S0902": (F.SDP, F.LOOKS["SDP"], [("HHHH", "power"), ("HVHV", "power"), ("HHHV", "re"), ("HHHV", "im")]),
    "L0918": (F.LFP, F.LOOKS["LFP"], [("HHHH", "power"), ("HVHV", "power"), ("VHVH", "power"), ("VVVV", "power")]
              + [(t, p) for t in ("HHHV", "HHVH", "HHVV", "HVVH", "HVVV", "VHVV") for p in ("re", "im")]),
}


def main():
    prof = F.common_grid()
    H, W = prof["height"], prof["width"]
    files = []
    for key, (h5, lk, terms) in TERMS.items():
        ok = F.valid_on_grid(h5, lk, prof)
        for nm, part in terms:
            x, pr = F.layer(h5, nm, part, lk)
            y = F.to_grid(x, pr, prof, Resampling.bilinear)
            y[~ok] = np.nan
            fn = f"{key}_{nm}_{part}.f32"
            y.astype("<f4").tofile(OUT / fn); files.append(fn)
            print(f"  {fn}", flush=True)
    lab, _, test, elig, allv = F.base_masks()
    sq, _ = F.load("chess_square_id")
    lab.astype(np.uint8).tofile(OUT / "labels.u8")
    test.astype(np.uint8).tofile(OUT / "test.u8")
    sq.astype("<i4").tofile(OUT / "square.i32")
    allv.astype(np.uint8).tofile(OUT / "valid.u8")
    # training sample: copied from forest_exp.cmd_run so it is the same pixels
    pool = elig & allv
    tr_pool = pool & (test == 0)
    rng = np.random.default_rng(0)
    tr = []
    for c in F.ELIGIBLE:
        ii = np.flatnonzero((tr_pool & (lab == c)).ravel())
        tr.append(rng.choice(ii, min(len(ii), 3000), replace=False) if len(ii) else ii)
    tr = np.sort(np.concatenate(tr)).astype("<u4")
    tr.tofile(OUT / "train_idx.u32")
    rf = []
    for f in sorted((TEAM / "outputs/maps").glob("*_forest_type.tif")):
        rn = f.name.replace("_forest_type.tif", "")
        with rasterio.open(f) as r:
            r.read(1).astype(np.uint8).tofile(OUT / f"rf_{rn}.u8")
        rf.append(rn)
    json.dump({"height": H, "width": W, "transform": list(prof["transform"])[:6], "crs": "EPSG:32643",
               "terms": files, "train_pixels": int(len(tr)), "test_pixels": int((pool & (test == 1)).sum()),
               "common_valid_pixels": int(allv.sum()), "rf_runs": rf, "eligible": F.ELIGIBLE}, open(OUT / "grid.json", "w"), indent=1)
    print(f"grid {H}x{W}, train {len(tr)}, test {int((pool & (test == 1)).sum())}, rf maps {len(rf)}")


if __name__ == "__main__":
    main()
