#!/usr/bin/env python3
"""InGARSS 2026 Phase II: forest-type classification with NISAR L2 GCOV, Experiments 1-3 (six runs + optional extras).

  python scripts/forest_exp.py prepare     # common grid, labels, chessboard, features of every product -> outputs/features
  python scripts/forest_exp.py run         # all runs that have their inputs -> outputs/metrics, outputs/maps
  python scripts/forest_exp.py run --only S_CP_0918
  python scripts/forest_exp.py summary     # comparison table and plots

Fixed choices (identical for every run):
  * Common grid: EPSG:32643 (UTM 43N, the CRS of all four NISAR products), 80 m pixels, covering the reference raster,
    on the 80 m lattice of the NISAR products. SAR layers are multilooked to 80 m (block mean of linear power) in their
    own grid, then resampled to the common grid bilinearly (linear power) before dB.
  * Labels: Forest_Type_20201.tif (EPSG:32644, 24 m) to the common grid with NEAREST neighbour, original codes kept.
    14 eligible classes; 0, 201, 202, 203, 255 and the 7 classes under 10,000 pixels are masked out.
  * Chessboard: 208 x 208 reference pixels (5 km) from the top-left corner of the reference raster, built in the
    reference grid and carried to the common grid with nearest neighbour. Test (dark) squares = (square row + square
    col) even; this is the parity that gives every class 43-62 % of its pixels in test, as stated in the briefing.
  * Pixels: only pixels valid (NISAR mask + finite features) in ALL products are used, so every run has the same
    training pool and the same test pixels.
  * Model: random forest, 300 trees, sqrt features, min 2 samples per leaf, class_weight balanced_subsample,
    random_state 0; training = up to 3,000 random pixels per class from light squares (same pixels for every run).
    No tuning on test squares; no tuning at all (same defaults for every run).
"""
import argparse
import json
import sys
import time
from pathlib import Path
from types import SimpleNamespace

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
KIT = Path(__file__).resolve().parent  # nisar_pol.py (NISAR GCOV reader) is shipped next to this script
sys.path.insert(0, str(KIT))
import nisar_pol as P  # noqa: E402  (multilook reader for NISAR GCOV, cached GeoTIFFs)
import rasterio  # noqa: E402
from rasterio.warp import reproject, Resampling, transform_bounds  # noqa: E402
from rasterio.transform import from_origin  # noqa: E402

import os
DATA = Path(os.environ.get("NISAR_DATA", Path.home() / "Desktop/nisar_data/karnataka"))  # folder with the .h5 files and organiser_ref/
REF = DATA / "organiser_ref/Forest_Type_20201.tif"
LDP = DATA / "NISAR_L2_PR_GCOV_029_113_A_008_4005_DHDH_A_20260902T003305_20260902T003340_P05023_N_F_J_001.h5"
SDP = DATA / "NISAR_S2_PR_GCOV_029_113_A_008_3700_DHNA_A_20260902T003305_20260902T003341_P00500_M_F_I_001.h5"
LFP = DATA / "NISAR_L2_PR_GCOV_031_005_D_082_2005_QPDH_A_20260918T132738_20260918T132813_P05023_F_F_J_001.h5"
SCP = sorted(DATA.glob("NISAR_S2_PR_GCOV_031_005_D_082_*_CRNA_*.h5"))
SCP = SCP[0] if SCP else None
LOOKS = {"LDP": 8, "SDP": 8, "LFP": 4, "SCP": 4}  # 10 m x 8 = 80 m; 20 m x 4 = 80 m
FEAT = ROOT / "outputs/features"
MET = ROOT / "outputs/metrics"
MAPS = ROOT / "outputs/maps"
RES = 80.0
ELIGIBLE = [5, 14, 16, 29, 33, 34, 36, 37, 83, 85, 90, 93, 126, 127]
NAMES = {5: "West Coast tropical evergreen", 14: "West Coast semi-evergreen", 16: "Secondary evergreen Dipterocarp",
         29: "Lateritic semi-evergreen", 33: "Very moist teak", 34: "Moist teak", 36: "Southern moist mixed deciduous",
         37: "Secondary moist mixed deciduous", 83: "Dry teak", 85: "Southern dry mixed deciduous", 90: "Dry deciduous scrub",
         93: "Dry grassland", 126: "Nilgiri subtropical hill", 127: "Sub-tropical hill savannah"}
COLORS = {5: "#00441b", 14: "#238b45", 16: "#74c476", 29: "#c7e9c0", 33: "#8c510a", 34: "#bf812d", 36: "#dfc27d",
          37: "#f6e8c3", 83: "#e31a1c", 85: "#fb9a99", 90: "#ff7f00", 93: "#ffff99", 126: "#1f78b4", 127: "#a6cee3"}
ARGS = SimpleNamespace(bbox=None, center=None, km=None, out=str(DATA / "pol_out"), cache=str(DATA / "pol_out/_layers"), no_mask=False)

# run name -> (experiment, description, list of feature names)
DP = lambda p: [f"{p}_HH_dB", f"{p}_HV_dB", f"{p}_HVHH_ratio_dB"]
RUNS = {
    "L_DP_0902": ("1", "L-band DP HH+HV, 2 Sep, T113/F8 asc", DP("L0902")),
    "S_DP_0902": ("1, 3", "S-band DP HH+HV, 2 Sep, T113/F8 asc", DP("S0902")),
    "LS_DP_0902": ("1", "L-DP + S-DP fused (feature stacking on the common grid), 2 Sep", DP("L0902") + DP("S0902")),
    "L_DPfromFP_0918": ("2", "L-band HH+HV taken from the FP product, 18 Sep, T5/F82 desc", DP("L0918")),
    "L_FP_0918": ("2", "L-band FP HH+HV+VH+VV + |rho_HHVV| + H/A/alpha, 18 Sep",
                  DP("L0918") + ["L0918_VH_dB", "L0918_VV_dB", "L0918_VVHH_ratio_dB", "L0918_rhoHHVV", "L0918_H", "L0918_A", "L0918_alpha"]),
    "S_CP_0918": ("3", "S-band CP RH+RV + Stokes / m-chi descriptors, 18 Sep, T5/F82 desc",
                  ["S0918_RH_dB", "S0918_RV_dB", "S0918_RVRH_ratio_dB", "S0918_m", "S0918_mchi_odd", "S0918_mchi_even", "S0918_mchi_vol", "S0918_CPR_dB"]),
    # optional extras (ablation, reported separately)
    "L_FP4pow_0918": ("2 (extra)", "L-band FP four powers only (HH, HV, VH, VV), no phase descriptors, 18 Sep",
                      DP("L0918") + ["L0918_VH_dB", "L0918_VV_dB", "L0918_VVHH_ratio_dB"]),
}
MAIN = ["L_DP_0902", "S_DP_0902", "LS_DP_0902", "L_DPfromFP_0918", "L_FP_0918", "S_CP_0918"]


def common_grid():
    with rasterio.open(REF) as r:
        b = transform_bounds(r.crs, "EPSG:32643", *r.bounds, densify_pts=101)
    x0 = np.floor(b[0] / RES) * RES; y1 = np.ceil(b[3] / RES) * RES
    W = int(np.ceil((b[2] - x0) / RES)); H = int(np.ceil((y1 - b[1]) / RES))
    prof = {"driver": "GTiff", "crs": rasterio.crs.CRS.from_epsg(32643), "transform": from_origin(x0, y1, RES, RES),
            "width": W, "height": H, "count": 1}
    return prof


def to_grid(arr, src_prof, prof, resampling, nodata=np.nan, dtype=np.float32):
    out = np.full((prof["height"], prof["width"]), nodata, dtype)
    reproject(arr, out, src_transform=src_prof["transform"], src_crs=src_prof["crs"], dst_transform=prof["transform"],
              dst_crs=prof["crs"], resampling=resampling, src_nodata=nodata, dst_nodata=nodata)
    return out


def save(name, arr, prof, dtype="float32", nodata=None):
    p = dict(prof); p.update(dtype=dtype, compress="deflate", count=1)
    if nodata is not None:
        p["nodata"] = nodata
    with rasterio.open(FEAT / f"{name}.tif", "w", **p) as o:
        o.write(arr.astype(dtype), 1)


def layer(h5, name, part, looks, resample=None):
    a, pr = P.read_layer(str(h5), name, part, looks, ARGS, ARGS.cache, resample=resample)
    return a, pr


def db(x):
    with np.errstate(divide="ignore", invalid="ignore"):
        return np.where(x > 0, 10 * np.log10(x), np.nan).astype(np.float32)


def valid_on_grid(h5, looks, prof):
    m, pr = layer(h5, "mask", "raw", looks, resample="mode")
    ok = (np.isfinite(m) & (m != 0) & (m != 255)).astype(np.float32)
    g = to_grid(ok, pr, prof, Resampling.nearest, nodata=-1)
    return g == 1


def cmd_prepare(a):
    FEAT.mkdir(parents=True, exist_ok=True)
    prof = common_grid()
    log = {"grid": {"crs": "EPSG:32643", "pixel_m": RES, "width": prof["width"], "height": prof["height"],
                    "transform": list(prof["transform"])[:6]}}
    # labels and chessboard (nearest neighbour, codes kept)
    with rasterio.open(REF) as r:
        ref = r.read(1); rp = r.profile
    R, C = ref.shape
    sq = ((np.arange(R) // 208)[:, None] * 1000 + (np.arange(C) // 208)[None, :]).astype(np.int32)
    lab = to_grid(ref, rp, prof, Resampling.nearest, nodata=255, dtype=np.uint8)
    sqg = to_grid(sq, rp, prof, Resampling.nearest, nodata=-1, dtype=np.int32)
    save("labels_ref_codes", lab, prof, "uint8", 255)
    save("chess_square_id", sqg, prof, "int32", -1)
    test = np.where(sqg >= 0, ((sqg // 1000 + sqg % 1000) % 2 == 0).astype(np.uint8), 255)
    save("chess_test1_train0", test, prof, "uint8", 255)
    # SAR features
    feats = {}
    t = time.time()
    if not a.scp_only:  # --scp-only: keep the existing L/S features, build only the S-CP ones
        for key, h5, pre in (("LDP", LDP, "L0902"), ("SDP", SDP, "S0902")):
            lk = LOOKS[key]
            hh, pr = layer(h5, "HHHH", "power", lk); hv, _ = layer(h5, "HVHV", "power", lk)
            ok = valid_on_grid(h5, lk, prof)
            HH = to_grid(hh, pr, prof, Resampling.bilinear); HV = to_grid(hv, pr, prof, Resampling.bilinear)
            HH[~ok] = np.nan; HV[~ok] = np.nan
            feats[f"{pre}_HH_dB"] = db(HH); feats[f"{pre}_HV_dB"] = db(HV); feats[f"{pre}_HVHH_ratio_dB"] = db(HV) - db(HH)
            print(f"  {key} done {time.time() - t:.0f} s", flush=True)
        lk = LOOKS["LFP"]
        ok = valid_on_grid(LFP, lk, prof)
        g = {}
        for nm, part in (("HHHH", "power"), ("HVHV", "power"), ("VHVH", "power"), ("VVVV", "power"), ("HHVV", "re"), ("HHVV", "im")):
            x, pr = layer(LFP, nm, part, lk)
            y = to_grid(x, pr, prof, Resampling.bilinear); y[~ok] = np.nan
            g[nm + part] = y
        feats["L0918_HH_dB"] = db(g["HHHHpower"]); feats["L0918_HV_dB"] = db(g["HVHVpower"])
        feats["L0918_HVHH_ratio_dB"] = feats["L0918_HV_dB"] - feats["L0918_HH_dB"]
        feats["L0918_VH_dB"] = db(g["VHVHpower"]); feats["L0918_VV_dB"] = db(g["VVVVpower"])
        feats["L0918_VVHH_ratio_dB"] = feats["L0918_VV_dB"] - feats["L0918_HH_dB"]
        with np.errstate(all="ignore"):
            feats["L0918_rhoHHVV"] = (np.hypot(g["HHVVre"], g["HHVVim"]) / np.sqrt(g["HHHHpower"] * g["VVVVpower"])).astype(np.float32)
        haa = DATA / "pol_out/NISAR_L2_PR_GCOV_031_005_D_082_2005_QPDH_A_20260_fp/entropy_anisotropy_alpha.tif"
        with rasterio.open(haa) as s:
            for i, nm in enumerate(("H", "A", "alpha"), 1):
                y = to_grid(s.read(i).astype(np.float32), s.profile, prof, Resampling.bilinear); y[~ok] = np.nan
                feats[f"L0918_{nm}"] = y
        print(f"  LFP done {time.time() - t:.0f} s", flush=True)
    cpd_any = sorted((DATA / "pol_out").glob("NISAR_S2_PR_GCOV_031_005_*_cp")) + sorted(DATA.glob("**/NISAR_S2_PR_GCOV_031_005_*_cp"))
    if SCP is not None or cpd_any:
        # S-band CP: calibrated Stokes and m-chi from the kit `cp` command (receive-phase check on calm water,
        # odd-bounce sense fixed on open water), multilooked to 80 m in the product grid, then bilinear to the common grid.
        if not cpd_any:
            sys.exit("run first: python scripts/nisar_pol.py cp S_CP.h5 --water-ref <18 Sep water.tif>  (see README)")
        cpd = cpd_any[0]
        print(f"  S-CP from {cpd}", flush=True)
        if SCP is not None:
            ok = valid_on_grid(SCP, LOOKS["SCP"], prof)
        else:  # only the cp output folder is here (made on another computer): the kit already applied the NISAR mask (NaN = invalid)
            with rasterio.open(cpd / "stokes_s0_s1_s2_s3.tif") as s:
                ok = to_grid(np.isfinite(s.read(1)).astype(np.float32), s.profile, prof, Resampling.nearest, nodata=-1) == 1
        st = {}
        with rasterio.open(cpd / "stokes_s0_s1_s2_s3.tif") as s:
            for i, nm in enumerate(("S0", "S1", "S2", "S3"), 1):
                y = to_grid(s.read(i).astype(np.float32), s.profile, prof, Resampling.bilinear); y[~ok] = np.nan; st[nm] = y
        with rasterio.open(cpd / "m_chi_odd_even_vol.tif") as s:
            for i, nm in enumerate(("odd", "even", "vol"), 1):
                y = to_grid(s.read(i).astype(np.float32), s.profile, prof, Resampling.bilinear); y[~ok] = np.nan; st[nm] = y
        RH = (st["S0"] + st["S1"]) / 2; RV = (st["S0"] - st["S1"]) / 2
        feats["S0918_RH_dB"] = db(RH); feats["S0918_RV_dB"] = db(RV)
        feats["S0918_RVRH_ratio_dB"] = feats["S0918_RV_dB"] - feats["S0918_RH_dB"]
        with np.errstate(all="ignore"):
            feats["S0918_m"] = np.clip(np.sqrt(st["S1"] ** 2 + st["S2"] ** 2 + st["S3"] ** 2) / st["S0"], 0, 1).astype(np.float32)
            for nm in ("odd", "even", "vol"):
                feats[f"S0918_mchi_{nm}"] = (st[nm] / st["S0"]).astype(np.float32)
            feats["S0918_CPR_dB"] = db(st["even"] + st["vol"] / 2) - db(st["odd"] + st["vol"] / 2)
        json.dump(json.load(open(cpd / "cp_summary.json")), open(FEAT / "cp_summary_used.json", "w"), indent=1)
        print(f"  SCP done {time.time() - t:.0f} s", flush=True)
    for k, v in feats.items():
        save(k, v, prof)
    log["features"] = sorted(feats)
    json.dump(log, open(FEAT / ("prepare_log_scp.json" if a.scp_only else "prepare_log.json"), "w"), indent=1)
    print(f"features: {len(feats)} written to {FEAT}")


def load(name):
    with rasterio.open(FEAT / f"{name}.tif") as s:
        return s.read(1), s.profile


def ctx_feature(name, kind, w):
    """Neighbourhood mean ('m') or standard deviation ('s') of a feature over w x w pixels (NaN-aware), cached."""
    out = FEAT / f"{name}_{kind}{w}.tif"
    if out.exists():
        return load(out.stem)[0]
    from scipy.ndimage import uniform_filter
    x, prof = load(name)
    ok = np.isfinite(x); x0 = np.where(ok, x, 0).astype(np.float64)
    n = uniform_filter(ok.astype(np.float64), w, mode="constant")
    with np.errstate(all="ignore"):
        mu = uniform_filter(x0, w, mode="constant") / n
        if kind == "m":
            y = mu
        else:
            y = np.sqrt(np.maximum(uniform_filter(x0 ** 2, w, mode="constant") / n - mu ** 2, 0))
    y = np.where(ok, y, np.nan).astype(np.float32)
    save(out.stem, y, prof)
    return y


def feature_matrix(fn, ctx):
    if not ctx:
        return np.stack([load(f)[0].ravel() for f in fn], 1), fn
    cols, names = [], []
    for f in fn:
        cols.append(ctx_feature(f, "m", ctx).ravel()); names.append(f"{f}_mean{ctx}")
        if f.endswith("_dB") and "ratio" not in f:
            cols.append(ctx_feature(f, "s", ctx).ravel()); names.append(f"{f}_std{ctx}")
    return np.stack(cols, 1), names


def base_masks():
    lab, prof = load("labels_ref_codes")
    test, _ = load("chess_test1_train0")
    elig = np.isin(lab, ELIGIBLE)
    # pixels valid in every product that exists (same pixels for every run)
    # The common pixel set is frozen the first time (file common_valid.tif), so runs added later (S-CP) are scored on
    # exactly the same pixels. A later product missing at some of them is reported in its metrics (missing_share_test).
    if (FEAT / "common_valid.tif").exists():
        return lab, prof, test, elig, load("common_valid")[0] == 1
    allv = np.ones(lab.shape, bool)
    for f in ("L0902_HH_dB", "L0902_HV_dB", "S0902_HH_dB", "S0902_HV_dB", "L0918_HH_dB", "L0918_VV_dB", "L0918_H", "S0918_RH_dB", "S0918_RV_dB", "S0918_m"):
        if (FEAT / f"{f}.tif").exists():
            x, _ = load(f); allv &= np.isfinite(x)
    save("common_valid", allv.astype(np.uint8), prof, "uint8")
    return lab, prof, test, elig, allv


def metrics(y, p, labels):
    k = len(labels); idx = {l: i for i, l in enumerate(labels)}
    M = np.zeros((k, k), np.int64)
    np.add.at(M, (np.vectorize(idx.get)(y), np.vectorize(idx.get)(p)), 1)
    n = M.sum(); tp = np.diag(M).astype(float)
    sup = M.sum(1); pred = M.sum(0)
    rec = np.divide(tp, sup, out=np.full(k, np.nan), where=sup > 0)
    pre = np.divide(tp, pred, out=np.full(k, np.nan), where=pred > 0)
    f1 = np.where((rec + pre) > 0, 2 * rec * pre / (rec + pre), 0.0)
    f1 = np.where(np.isnan(pre), 0.0, f1)
    oa = tp.sum() / n
    pe = (sup * pred).sum() / n ** 2
    return {"labels": labels, "names": [NAMES[l] for l in labels], "confusion_rows_ref_cols_map": M.tolist(),
            "test_pixels": int(n), "overall_accuracy": oa, "kappa": (oa - pe) / (1 - pe),
            "balanced_accuracy": float(np.nanmean(rec)), "macro_f1": float(f1.mean()), "weighted_f1": float((f1 * sup).sum() / sup.sum()),
            "per_class": {int(l): {"name": NAMES[l], "test_pixels": int(sup[i]), "producers_accuracy_recall": None if np.isnan(rec[i]) else float(rec[i]),
                                   "users_accuracy_precision": None if np.isnan(pre[i]) else float(pre[i]), "f1": float(f1[i])} for i, l in enumerate(labels)}}


def cmd_run(a):
    from sklearn.ensemble import RandomForestClassifier
    MET.mkdir(parents=True, exist_ok=True); MAPS.mkdir(parents=True, exist_ok=True)
    lab, prof, test, elig, allv = base_masks()
    pool = elig & allv
    tr_pool = pool & (test == 0); te = pool & (test == 1)
    rng = np.random.default_rng(0)
    tr_idx = []
    counts = {}
    for c in ELIGIBLE:
        ii = np.flatnonzero((tr_pool & (lab == c)).ravel())
        take = rng.choice(ii, min(len(ii), a.per_class), replace=False) if len(ii) else ii
        tr_idx.append(take)
        counts[c] = {"name": NAMES[c], "train_pool_pixels": int(len(ii)), "train_used": int(len(take)),
                     "test_pixels": int((te & (lab == c)).sum())}
    tr_idx = np.sort(np.concatenate(tr_idx))
    json.dump({"pixel_m": RES, "common_valid_pixels": int(allv.sum()), "eligible_valid_pixels": int(pool.sum()),
               "per_class": counts}, open(MET / "sample_counts.json", "w"), indent=1)
    with open(MET / "sample_counts.csv", "w", encoding="utf-8") as f:
        f.write("code,class,train_pool_pixels_light_squares,train_pixels_used,test_pixels_dark_squares\n")
        for c, v in counts.items():
            f.write(f"{c},{v['name']},{v['train_pool_pixels']},{v['train_used']},{v['test_pixels']}\n")
    te_idx = np.flatnonzero(te.ravel())
    runs = a.only.split(",") if a.only else list(RUNS)
    for rn in runs:
        exp, desc, fn = RUNS[rn]
        if not all((FEAT / f"{f}.tif").exists() for f in fn):
            print(f"skip {rn}: features missing"); continue
        t = time.time()
        X, fn = feature_matrix(fn, a.ctx)
        rn = rn + (f"_ctx{a.ctx}" if a.ctx else "")
        y = lab.ravel()
        clf = RandomForestClassifier(n_estimators=300, max_features="sqrt", min_samples_leaf=2, class_weight="balanced_subsample",
                                     n_jobs=4, random_state=0)
        clf.fit(X[tr_idx], y[tr_idx])
        pte = clf.predict(X[te_idx])
        res = metrics(y[te_idx], pte, ELIGIBLE)
        res["missing_share_test"] = round(float((~np.isfinite(X[te_idx])).any(1).mean()), 5)  # pixels where an input is missing (RF handles NaN)
        res.update(run=rn, experiment=exp, description=desc, features=fn, train_pixels=int(len(tr_idx)),
                   feature_importance=dict(zip(fn, [round(float(v), 4) for v in clf.feature_importances_])),
                   model="RandomForest(300 trees, sqrt, min_samples_leaf=2, balanced_subsample, random_state=0)")
        # full map over all valid pixels (eligible or not), classes = 14 forest types
        mp = np.full(lab.size, 255, np.uint8)
        vi = np.flatnonzero(allv.ravel())
        for i in range(0, len(vi), 400000):
            mp[vi[i:i + 400000]] = clf.predict(X[vi[i:i + 400000]])
        mp = mp.reshape(lab.shape)
        p = dict(prof); p.update(dtype="uint8", nodata=255, compress="deflate")
        with rasterio.open(MAPS / f"{rn}_forest_type.tif", "w", **p) as o:
            o.write(mp, 1)
        res["seconds"] = round(time.time() - t, 1)
        json.dump(res, open(MET / f"{rn}_metrics.json", "w"), indent=1)
        with open(MET / f"{rn}_confusion.csv", "w", encoding="utf-8") as f:
            f.write("ref\\map," + ",".join(str(l) for l in ELIGIBLE) + ",test_pixels\n")
            for l, row in zip(ELIGIBLE, res["confusion_rows_ref_cols_map"]):
                f.write(f"{l}," + ",".join(map(str, row)) + f",{sum(row)}\n")
        draw_map(rn, mp, lab, test, allv, res, desc)
        print(f"{rn:18} macro-F1 {res['macro_f1']:.3f}  OA {res['overall_accuracy']:.3f}  kappa {res['kappa']:.3f}  "
              f"weighted-F1 {res['weighted_f1']:.3f}  ({res['seconds']} s)", flush=True)


def draw_map(rn, mp, lab, test, allv, res, desc):
    import matplotlib; matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.colors import ListedColormap, BoundaryNorm
    from matplotlib.patches import Patch
    codes = ELIGIBLE
    cmap = ListedColormap([COLORS[c] for c in codes])
    norm = BoundaryNorm(np.arange(len(codes) + 1) - 0.5, len(codes))
    idx = np.full(mp.shape, -1)
    for i, c in enumerate(codes):
        idx[mp == c] = i
    show = np.ma.masked_where((idx < 0) | ~np.isin(lab, ELIGIBLE), idx)
    fig, axs = plt.subplots(1, 2, figsize=(13, 8.6), dpi=130)
    axs[0].imshow(show, cmap=cmap, norm=norm, interpolation="nearest")
    axs[0].set_title(f"{rn}: map (shown on eligible reference pixels)\nmacro-F1 {res['macro_f1']:.3f}, OA {res['overall_accuracy']:.3f} (dark squares)", fontsize=9)
    ridx = np.full(lab.shape, -1)
    for i, c in enumerate(codes):
        ridx[lab == c] = i
    axs[1].imshow(np.ma.masked_where((ridx < 0) | ~allv, ridx), cmap=cmap, norm=norm, interpolation="nearest")
    tt = np.ma.masked_where(test != 1, np.ones(test.shape))
    axs[1].imshow(tt, cmap=ListedColormap(["black"]), alpha=0.18, interpolation="nearest")
    axs[1].set_title("Reference (Forest_Type_20201, nearest to 80 m); shaded = test squares", fontsize=9)
    for ax in axs:
        ax.axis("off")
    fig.legend(handles=[Patch(color=COLORS[c], label=f"{c} {NAMES[c]}") for c in codes], loc="lower center", ncol=5, fontsize=7.5, frameon=False)
    fig.suptitle(desc + " — EPSG:32643, 80 m", fontsize=10)
    fig.tight_layout(rect=(0, 0.08, 1, 0.97))
    fig.savefig(MAPS / f"{rn}_forest_type.png"); plt.close(fig)


def cmd_summary(a):
    import matplotlib; matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    rows = []
    for suf in ("", "_ctx7"):
        for rn in RUNS:
            f = MET / f"{rn}{suf}_metrics.json"
            if f.exists():
                rows.append(json.load(open(f)))
    with open(MET / "summary_all_runs.csv", "w", encoding="utf-8") as fo:
        fo.write("run,experiment,features,macro_f1,weighted_f1,overall_accuracy,kappa,balanced_accuracy,test_pixels," + ",".join(f"F1_{c}" for c in ELIGIBLE) + "\n")
        for r in rows:
            fo.write(f"{r['run']},\"{r['experiment']}\",\"{' '.join(r['features'])}\",{r['macro_f1']:.4f},{r['weighted_f1']:.4f},{r['overall_accuracy']:.4f},"
                     f"{r['kappa']:.4f},{r['balanced_accuracy']:.4f},{r['test_pixels']}," + ",".join(f"{r['per_class'][str(c)]['f1']:.4f}" for c in ELIGIBLE) + "\n")
    for r in rows:
        print(f"{r['run']:18} exp {r['experiment']:10} macro-F1 {r['macro_f1']:.3f} weighted-F1 {r['weighted_f1']:.3f} OA {r['overall_accuracy']:.3f} kappa {r['kappa']:.3f} n={r['test_pixels']}")
    # plot 1: macro-F1 and weighted-F1 per run
    fig, ax = plt.subplots(figsize=(10, 4.8), dpi=150)
    y = np.arange(len(rows))[::-1]
    ax.barh(y + 0.19, [r["macro_f1"] for r in rows], 0.36, color="#2a78d6", label="macro-F1 (lead metric)")
    ax.barh(y - 0.19, [r["overall_accuracy"] for r in rows], 0.36, color="#eb6834", label="overall accuracy")
    for yi, r in zip(y, rows):
        ax.text(r["macro_f1"] + 0.005, yi + 0.19, f"{r['macro_f1']:.3f}", va="center", fontsize=8)
        ax.text(r["overall_accuracy"] + 0.005, yi - 0.19, f"{r['overall_accuracy']:.3f}", va="center", fontsize=8)
    ax.set_yticks(y); ax.set_yticklabels([f"{r['run']} (exp {r['experiment']})" for r in rows], fontsize=8)
    ax.set_xlim(0, 1); ax.legend(loc="lower right", fontsize=8, frameon=False)
    for s in ("top", "right"):
        ax.spines[s].set_visible(False)
    ax.set_title(f"All runs, same {rows[0]['test_pixels']:,} test pixels (dark 5 km squares), 14 classes", fontsize=10, loc="left")
    fig.tight_layout(); fig.savefig(MET / "summary_macroF1_OA.png"); plt.close(fig)
    # plot 2: per-class F1 heat table
    F = np.array([[r["per_class"][str(c)]["f1"] for c in ELIGIBLE] for r in rows])
    fig, ax = plt.subplots(figsize=(12, 0.5 * len(rows) + 2.2), dpi=150)
    ax.imshow(F, cmap="Blues", vmin=0, vmax=1, aspect="auto")
    for i in range(F.shape[0]):
        for j in range(F.shape[1]):
            ax.text(j, i, f"{F[i, j]:.2f}", ha="center", va="center", fontsize=7, color="white" if F[i, j] > 0.55 else "#222")
    sup = rows[0]["per_class"]
    ax.set_xticks(range(len(ELIGIBLE)))
    ax.set_xticklabels([f"{c}\n{NAMES[c][:18]}\nn={sup[str(c)]['test_pixels']:,}" for c in ELIGIBLE], fontsize=6)
    ax.set_yticks(range(len(rows))); ax.set_yticklabels([r["run"] for r in rows], fontsize=8)
    ax.set_title("Per-class F1 on test squares (n = test pixels per class, same for every run)", fontsize=10, loc="left")
    fig.tight_layout(); fig.savefig(MET / "summary_perclass_F1.png"); plt.close(fig)


def cmd_bootstrap(a):
    """95 % intervals of macro-F1 and of paired differences, resampling whole test squares (spatial blocks), 1000 times."""
    lab, prof, test, elig, allv = base_masks()
    sq, _ = load("chess_square_id")
    te = elig & allv & (test == 1)
    y = lab[te].astype(np.int64); s = sq[te]
    us, inv = np.unique(s, return_inverse=True)
    K = len(ELIGIBLE); ci = {c: i for i, c in enumerate(ELIGIBLE)}
    yi = np.vectorize(ci.get)(y)
    runs = {}
    for f in sorted(MAPS.glob("*_forest_type.tif")):
        rn = f.name.replace("_forest_type.tif", "")
        with rasterio.open(f) as r:
            p = r.read(1)[te].astype(np.int64)
        runs[rn] = np.vectorize(lambda v: ci.get(v, K))(p)
    # per-square confusion counts, so a bootstrap replicate is a weighted sum
    def sq_conf(pi):
        M = np.zeros((len(us), K, K + 1), np.int64)
        np.add.at(M, (inv, yi, pi), 1)
        return M
    C = {rn: sq_conf(pi) for rn, pi in runs.items()}
    def mf1(M):
        M = M[:, :K]; tp = np.diag(M); sup = M.sum(1); pr = M.sum(0)
        with np.errstate(all="ignore"):
            f1 = np.where(sup + pr > 0, 2 * tp / (sup + pr), 0.0)
        return f1.mean()
    rng = np.random.default_rng(0)
    W = np.stack([np.bincount(rng.integers(0, len(us), len(us)), minlength=len(us)) for _ in range(1000)])
    boot = {rn: np.array([mf1(np.tensordot(w, M, 1)) for w in W]) for rn, M in C.items()}
    out = {"method": f"block bootstrap over {len(us)} test squares, 1000 replicates, seed 0", "runs": {}, "differences": {}}
    for rn, b in boot.items():
        out["runs"][rn] = {"macro_f1": round(float(mf1(C[rn].sum(0))), 4), "ci95": [round(float(np.percentile(b, 2.5)), 4), round(float(np.percentile(b, 97.5)), 4)]}
    pairs = [("LS_DP_0902", "L_DP_0902"), ("LS_DP_0902", "S_DP_0902"), ("S_DP_0902", "L_DP_0902"), ("L_FP_0918", "L_DPfromFP_0918"),
             ("L_FP4pow_0918", "L_DPfromFP_0918"), ("L_FP_0918", "L_FP4pow_0918"), ("S_CP_0918", "S_DP_0902")]
    for suf in ("", "_ctx7"):
        for x, z in pairs:
            if x + suf in boot and z + suf in boot:
                d = boot[x + suf] - boot[z + suf]
                out["differences"][f"{x}{suf} minus {z}{suf}"] = {
                    "delta_macro_f1": round(out["runs"][x + suf]["macro_f1"] - out["runs"][z + suf]["macro_f1"], 4),
                    "ci95": [round(float(np.percentile(d, 2.5)), 4), round(float(np.percentile(d, 97.5)), 4)],
                    "share_of_replicates_above_0": round(float((d > 0).mean()), 3)}
    json.dump(out, open(MET / "bootstrap_macroF1.json", "w"), indent=1)
    for k, v in out["runs"].items():
        print(f"{k:22} macro-F1 {v['macro_f1']:.3f}  95% CI {v['ci95'][0]:.3f}-{v['ci95'][1]:.3f}")
    for k, v in out["differences"].items():
        print(f"{k:48} delta {v['delta_macro_f1']:+.3f}  95% CI {v['ci95'][0]:+.3f} to {v['ci95'][1]:+.3f}")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sp = ap.add_subparsers(dest="cmd", required=True)
    pp = sp.add_parser("prepare")
    pp.add_argument("--scp-only", action="store_true", help="labels + chessboard + S-CP features only (L/S features and common_valid.tif already exist)")
    r = sp.add_parser("run"); r.add_argument("--only"); r.add_argument("--per-class", type=int, default=3000)
    r.add_argument("--ctx", type=int, default=0, help="add w x w neighbourhood mean (+ std of dB powers) instead of the pixel values; same for every run")
    sp.add_parser("summary")
    sp.add_parser("bootstrap")
    a = ap.parse_args()
    {"prepare": cmd_prepare, "run": cmd_run, "summary": cmd_summary, "bootstrap": cmd_bootstrap}[a.cmd](a)


if __name__ == "__main__":
    main()
