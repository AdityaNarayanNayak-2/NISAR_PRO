#!/usr/bin/env python3
"""Forest type map from NISAR features (quad-pol, dual-pol, L and S, any dates), trained on a reference map or polygons.

  python forest_type.py FEAT.tif [MORE.tif ...] --ref REF --ref-classes "50:1;60,61,62:2;100,10,11,12,20,30,40,70:3" \
         --names evergreen,deciduous,mosaic --within worldcover.tif --within-codes 10 --mask forest.tif --out pol_out/forest_type

What it does (numpy only, no scikit-learn):
  1. Stacks the feature rasters on the grid of the first one (others re-gridded by averaging). Add ":db" after a file
     to turn its bands from linear power into dB.
  2. Averages every --agg x --agg pixels into one cell (4 x 80 m = 320 m, close to a 300 m reference like ESA CCI)
     and adds the standard deviation of the --tex bands inside the cell as texture.
  3. Labels a cell only if at least --min-share of its pixels carry the same reference class (and, with --within,
     only pixels that are e.g. WorldCover trees count). REF can be a GeoTIFF, shapefile/zip, GeoJSON, KML or CSV points.
  4. Gaussian maximum likelihood with class priors. Whole blocks of --block cells go to training (70 %) or are
     held out (30 %) and scored, so a test cell never has a training cell next to it.
  5. Classifies every cell, keeps only forest pixels (--mask, e.g. a radar HV forest map or WorldCover trees),
     and writes the map at the cell size and at the pixel size, with areas in km2 and acres.

Scores are agreement with the reference, not accuracy, unless the reference is ground truth.
"""
import argparse
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import nisar_pol as P  # noqa: E402  (helpers: reading, re-gridding, scoring, saving)

COLS = ["#14532d", "#ca8a04", "#86efac", "#7c3aed", "#0891b2", "#be185d", "#a3a3a3", "#f97316"]


def stack(paths):
    files, db = [], []
    for p in paths:
        f = p[:-3] if p.endswith(":db") else p
        files.append(f)
        with P.rasterio.open(f) as s:
            db += [p.endswith(":db")] * s.count
    X, prof = P.stack_tifs(files)
    names = []
    for f in files:
        with P.rasterio.open(f) as s:
            names += [d or f"{Path(f).stem}[{i + 1}]" for i, d in enumerate(s.descriptions)]
    for i, d in enumerate(db):
        if d:
            with np.errstate(divide="ignore", invalid="ignore"):
                X[i] = np.where(X[i] > 0, 10 * np.log10(X[i]), np.nan)
            names[i] += " dB"
    return X, prof, names


def blocks(a, f):
    H, W = a.shape[-2] // f * f, a.shape[-1] // f * f
    a = a[..., :H, :W]
    return a.reshape(*a.shape[:-2], H // f, f, W // f, f)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("feats", nargs="+", help="feature rasters (first one sets the grid); FILE.tif:db for linear power")
    ap.add_argument("--ref", required=True, help="reference map or polygons/points with forest types")
    ap.add_argument("--label-field", help="attribute with the class (polygons/points)")
    ap.add_argument("--ref-classes", required=True, help='reference code -> class, e.g. "50:1;60,61,62:2;100:3" (others ignored)')
    ap.add_argument("--names", required=True, help="class names in order, e.g. evergreen,deciduous,mosaic")
    ap.add_argument("--within", help="only use reference pixels where this raster has --within-codes (e.g. WorldCover trees)")
    ap.add_argument("--within-codes", default="10")
    ap.add_argument("--mask", help="forest mask for the output map (pixels with --mask-codes); default: --within")
    ap.add_argument("--mask-codes", default="1")
    ap.add_argument("--agg", type=int, default=4, help="pixels per cell side (4 x 80 m = 320 m)")
    ap.add_argument("--min-share", type=float, default=0.75, help="share of a cell's pixels that must carry one class to label it")
    ap.add_argument("--tex", default="", help="1-based band numbers whose within-cell std is added as texture, e.g. 2,11")
    ap.add_argument("--score-on", help="score only cells valid in this raster too (to compare feature sets on the same cells)")
    ap.add_argument("--block", type=int, default=16, help="hold-out block size in cells (16 x 320 m = 5.1 km)")
    ap.add_argument("--no-prior", action="store_true", help="equal class priors")
    ap.add_argument("--out", default="pol_out/forest_type")
    a = ap.parse_args(P._argv_globbed())

    o = Path(a.out); o.mkdir(parents=True, exist_ok=True)
    names = [n.strip() for n in a.names.split(",")]
    k = len(names)
    X, prof, fnames = stack(a.feats)
    f = a.agg
    P.log(f"{len(fnames)} features on a {prof['width']} x {prof['height']} grid; cells of {f} x {f} pixels")

    # cell features: mean of each band (+ texture)
    with np.errstate(all="ignore"):
        import warnings
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            B = blocks(X, f)
            nfin = np.isfinite(B).all(0).sum(axis=(-3, -1))
            Z = [np.nanmean(B, axis=(-3, -1))]
            tex = [int(t) - 1 for t in a.tex.split(",") if t.strip()]
            for t in tex:
                Z.append(np.nanstd(B[t], axis=(-3, -1))[None])
            Z = np.concatenate(Z, 0)
    zn = fnames + [f"{fnames[t]} texture (std)" for t in tex]
    cell_ok = (nfin >= f * f / 2) & np.isfinite(Z).all(0)

    # reference on the pixel grid, then the majority class per cell
    ref, rnames = P.ref_on_grid(a.ref, prof, a.label_field)
    ref = P.remap(ref, P.parse_map(a.ref_classes), keep_others=False)
    if a.within:
        w, _ = P.ref_on_grid(a.within, prof)
        ref = np.where(np.isin(w, [int(c) for c in a.within_codes.split(",")]), ref, 0)
    R = blocks(ref, f)
    cnt = np.stack([(R == c).sum(axis=(-3, -1)) for c in range(1, k + 1)])
    lab = np.where(cnt.max(0) >= a.min_share * f * f, cnt.argmax(0) + 1, 0)
    lab[~cell_ok] = 0
    if a.score_on:
        S, _ = P.stack_tifs([a.score_on])
        sv = np.isfinite(blocks(S, f)).all(0).sum(axis=(-3, -1)) >= f * f / 2
        lab[~sv] = 0

    yy, xx = np.nonzero(lab)
    y = lab[yy, xx]
    F = Z[:, yy, xx].T.astype(np.float64)
    mu, sd = F.mean(0), F.std(0) + 1e-9
    rng = np.random.default_rng(1)
    bid = (yy // a.block) * (Z.shape[2] // a.block + 1) + (xx // a.block)
    ub = np.unique(bid)
    is_te = np.zeros(bid.max() + 1, bool)
    is_te[rng.choice(ub, int(round(len(ub) * 0.3)), replace=False)] = True
    te = is_te[bid]
    Ftr, ytr = (F[~te] - mu) / sd, y[~te]
    model = []
    for c in range(1, k + 1):
        Zc = Ftr[ytr == c]
        if len(Zc) < Zc.shape[1] + 2:
            sys.exit(f"class {c} ({names[c - 1]}) has only {len(Zc)} training cells; merge it or lower --min-share")
        cv = np.cov(Zc.T) + np.eye(Zc.shape[1]) * 1e-3
        prior = 0.0 if a.no_prior else np.log(len(Zc) / len(ytr))
        model.append((Zc.mean(0), np.linalg.inv(cv), np.linalg.slogdet(cv)[1], prior))

    def predict(Fx):
        Zx = (Fx - mu) / sd
        ll = [-0.5 * (np.einsum("ij,jk,ik->i", Zx - m, ic, Zx - m) + ld) + pr for m, ic, ld, pr in model]
        return np.argmax(ll, 0) + 1

    pt = predict(F[te])
    res = P.confusion(pt, y[te], np.ones(len(pt), bool))
    res["ref_names"] = {i + 1: n for i, n in enumerate(names)}
    res["cells_scored"] = res.pop("pixels")
    res["cells_train"] = int((~te).sum())
    res["cell_size_m"] = round(abs(prof["transform"].a) * f, 2)
    res["method"] = (f"Gaussian maximum likelihood{'' if a.no_prior else ' with class priors'} on {len(zn)} cell features "
                     f"({f} x {f} pixel means{' + texture' if tex else ''}); {a.block} x {a.block} cell blocks: 70 % train, 30 % held out")

    # classify every valid cell, then keep forest pixels
    cls_c = np.zeros(cell_ok.shape, np.uint8)
    cy, cx = np.nonzero(cell_ok)
    for i in range(0, len(cy), 500000):
        cls_c[cy[i:i + 500000], cx[i:i + 500000]] = predict(Z[:, cy[i:i + 500000], cx[i:i + 500000]].T.astype(np.float64))
    H, W = prof["height"], prof["width"]
    cls_p = np.zeros((H, W), np.uint8)
    cls_p[:cls_c.shape[0] * f, :cls_c.shape[1] * f] = np.kron(cls_c, np.ones((f, f), np.uint8))
    if a.mask or a.within:
        mpath, mcodes = (a.mask, a.mask_codes) if a.mask else (a.within, a.within_codes)
        m, _ = P.ref_on_grid(mpath, prof)
        forest = np.isin(m, [int(c) for c in mcodes.split(",")])
    else:
        forest = np.ones((H, W), bool)
    out = np.where(cls_p == 0, 255, np.where(forest, cls_p, 0)).astype(np.uint8)
    px = P.px_area(prof)
    areas = {names[c - 1]: P.area((out == c).sum() * px) for c in range(1, k + 1)}
    tot = sum(v["km2"] for v in areas.values())

    P.save_tif(o / "forest_type.tif", out, prof, "uint8", 255)
    cprof = dict(prof)
    cprof.update(width=cls_c.shape[1], height=cls_c.shape[0], transform=prof["transform"] * prof["transform"].scale(f, f))
    fshare = blocks(forest, f).mean(axis=(-3, -1))  # a cell counts as forest if at least half its pixels are forest
    P.save_tif(o / "forest_type_cells.tif", np.where(cell_ok, np.where(fshare >= 0.5, cls_c, 0), 255).astype(np.uint8),
               cprof, "uint8", 255)
    pic = np.where(out == 0, 255, out)
    P.save_classes(o / "forest_type.png", pic, names, COLS, "Forest type (radar classes, trained on the reference)", px)
    summary = {"features": zn, "inputs": a.feats, "reference": a.ref, "ref_classes": a.ref_classes, "within": a.within,
               "mask": a.mask or a.within, "class_names": names, "areas_in_forest_mask": areas,
               "forest_mask_classified": P.area(tot), "holdout_score": res,
               "note": "Agreement with the reference on held-out blocks, not accuracy (the reference is a map, not ground truth)."}
    P.write_json(o / "forest_type_summary.json", summary)

    P.log(f"held-out cells {res['cells_scored']:,} (trained on {res['cells_train']:,}, {res['cell_size_m']:.0f} m cells): "
          f"overall agreement {res['overall_accuracy']:.3f}, kappa {res['kappa']:.3f}")
    for c, v in res["per_class"].items():
        f1 = "—" if v["f1"] is None else f"{v['f1']:.3f}"
        P.log(f"  {names[c - 1]:22} F1 {f1}   reference cells {v['ref_pixels']:,}   map cells {v['map_pixels']:,}")
    P.log("areas inside the forest mask:")
    for n, v in areas.items():
        P.log(f"  {n:22} {P.atxt(v['km2'])}")
    P.log(f"  {'total':22} {P.atxt(tot)}")
    P.log(f"outputs in {o}")


if __name__ == "__main__":
    main()
