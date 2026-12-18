#!/usr/bin/env python3
"""Score any engine method against v1 (L-band, 31 Aug -> 12 Sep, full scene, erosion 40) on the same references:
  - water 12 Sep vs Sentinel-2 13 Sep (package definition: classes 1-3, NDWI >= 0.0, common L/S support, cloud-free)
  - flood extent (gain, classes 2-3) vs Sentinel-2 change 29 Aug -> 13 Sep (package definition)
  - water 12 Sep vs NASA OPERA DSWx-S1 (classes 1-4, open water, pixels of compare_dswx.py)
v1 must reproduce the package L-band scores (water 12 Sep F1 0.859, gain F1 0.555) as a check of this script.
Usage: eval_methods.py <class.tif> <label>   Writes $DSWX_DIR/eval_<label>.json.
BAND=s scores an S-band run against the S-band v1 reference run (run-a3496444) instead; writes eval_s_<label>.json.
Run the engine first with --method v2|ki|tiled|vote (same inputs as the reference run, see README).
"""
import importlib.util, json, os, sys
import numpy as np, rasterio, requests
from pathlib import Path
from rasterio.enums import Resampling
from rasterio.transform import array_bounds
from rasterio.warp import reproject

HERE = os.environ.get('DSWX_DIR', os.path.expanduser('~/Desktop/nisar_data/dswx_s1')); REPO = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..')
sys.dont_write_bytecode = True  # do not leave __pycache__ in ingarss_2026/
spec = importlib.util.spec_from_file_location('v2', f'{REPO}/ingarss_2026/scripts/validate_sentinel2.py')
pk = importlib.util.module_from_spec(spec); spec.loader.exec_module(pk)
BAND = os.environ.get('BAND', 'l').lower(); assert BAND in ('l', 's')
V1 = f'{REPO}/sar-gateway/results/jobs/' + ('run-8fc6be56/run-8fc6be56' if BAND == 'l' else 'run-a3496444/run-a3496444') + '_flood_class.tif'
V2, LABEL = sys.argv[1], (sys.argv[2] if len(sys.argv) > 2 else 'v2')
with rasterio.open(V1) as s: c1 = s.read(1); grid = dict(shape=s.shape, transform=s.transform, crs=s.crs, bounds=array_bounds(*s.shape, s.transform))
with rasterio.open(V2) as s: c2 = s.read(1); assert s.shape == c1.shape and s.transform == grid['transform']
sup = np.zeros(grid['shape'], np.uint8)
with rasterio.open(f'{REPO}/ingarss_2026/results/LS_fused_aug31_sep12/valid_support.tif') as s:
    reproject(rasterio.band(s, 1), sup, dst_transform=grid['transform'], dst_crs=grid['crs'], resampling=Resampling.nearest)
sup = sup > 0
tok = requests.get(pk.TOKEN, timeout=60, headers={'User-Agent': 'NISAR-Pro'}).json()['token']
n13, k13, _ = pk.build_reference('2026-09-13', grid, tok, Path(HERE) / 'context' / f's2_20260913_nisar_{BAND}_hh.npz')
n29, k29, _ = pk.build_reference('2026-08-29', grid, tok, Path(HERE) / 'context' / f's2_20260829_nisar_{BAND}_hh.npz')
m = np.load(f'{HERE}/masks_nisar_{BAND}_hh.npz'); ok, dswx = m['ok'], m['ref']
T = pk.PRIMARY
w13 = sup & k13 & np.isfinite(n13); both = sup & k13 & k29 & np.isfinite(n13) & np.isfinite(n29)
gain_ref = (n29 < T) & (n13 >= T)
out = {'note': 'agreement, not accuracy; NDWI threshold 0.0', 'scored_km2': {
    'water_12sep_s2': round(int(w13.sum()) * 0.0064, 2), 'gain_s2': round(int(both.sum()) * 0.0064, 2), 'water_12sep_dswx': round(int(ok.sum()) * 0.0064, 2)}}
for name, c in (('v1', c1), (LABEL, c2)):
    out[name] = {'water_12sep_vs_s2': pk.metrics(np.isin(c, (1, 2, 3))[w13], (n13 >= T)[w13]),
                 'gain_vs_s2_change': pk.metrics(np.isin(c, (2, 3))[both], gain_ref[both]),
                 'water_12sep_vs_dswx': pk.metrics(np.isin(c, (1, 2, 3, 4))[ok], dswx[ok]),
                 'flood_extent_km2': round(int(np.isin(c, (2, 3)).sum()) * 0.0064, 2)}
    o = out[name]; print(name, 'water/S2 F1', o['water_12sep_vs_s2']['f1'], '| gain/S2 F1', o['gain_vs_s2_change']['f1'],
                         'P', o['gain_vs_s2_change']['precision'], 'R', o['gain_vs_s2_change']['recall'], '| water/DSWx F1', o['water_12sep_vs_dswx']['f1'], '| extent km2', o['flood_extent_km2'])
json.dump(out, open(f'{HERE}/eval_' + ('' if BAND == 'l' else 's_') + f'{LABEL}.json', 'w'), indent=2)
