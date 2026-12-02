"""Score `nisar_hydro water` maps for 12 Sep 2026 against NASA OPERA DSWx-S1 (open water).

Uses the reference masks and scored pixels that compare_dswx.py saved (masks_<map>.npz: ref, ok,
pred = the engine's water on the later date, transform). Each nisar_hydro water GeoTIFF
(1 water, 0 dry, 255 no data) is put on that 80 m grid (nearest) and scored on exactly the same
pixels, so the engine and nisar_hydro numbers compare directly. Agreement, not accuracy.

  python3 scripts/dswx_check/score_hydro_water.py nisar_l_hh=/tmp/l/water_20260912.tif \
      nisar_s_hh=/tmp/s/water_20260912.tif sentinel1_vv=/tmp/c/water_20260912.tif
Writes hydro_water_agreement.json in $DSWX_DIR.
"""
import json, os, sys
import numpy as np, rasterio
from affine import Affine
from rasterio.enums import Resampling
from rasterio.warp import reproject

HERE = os.environ.get('DSWX_DIR', os.path.expanduser('~/Desktop/nisar_data/dswx_s1'))
ACRE_KM2 = 0.004046856


def scores(pred, ref, ok, px_km2):
    p, r = pred[ok], ref[ok]
    tp = int((p & r).sum()); fp = int((p & ~r).sum()); fn = int((~p & r).sum())
    sd = lambda a, b: round(a / b, 4) if b else None
    return dict(f1=sd(2 * tp, 2 * tp + fp + fn), iou=sd(tp, tp + fp + fn), precision=sd(tp, tp + fp), recall=sd(tp, tp + fn),
                water_km2=round(p.sum() * px_km2, 2), water_acres=round(p.sum() * px_km2 / ACRE_KM2),
                dswx_water_km2=round(r.sum() * px_km2, 2), dswx_water_acres=round(r.sum() * px_km2 / ACRE_KM2))


out = {'reference': 'NASA OPERA DSWx-S1 B01_WTR open water, 12 Sep 2026 00:11 UTC (see compare_dswx.py)',
       'note': 'Agreement with another model product, not accuracy. Same scored pixels as dswx_s1_agreement.json.', 'maps': {}}
for arg in sys.argv[1:]:
    name, path = arg.split('=', 1)
    z = np.load(f'{HERE}/masks_{name}.npz')
    ref, ok, T = z['ref'], z['ok'], Affine(*z['transform'])
    px_km2 = abs(T.a * T.e) / 1e6
    with rasterio.open(path) as s:
        dst = np.full(ref.shape, 255, np.uint8)
        reproject(s.read(1), dst, src_transform=s.transform, src_crs=s.crs, dst_transform=T, dst_crs=s.crs,
                  resampling=Resampling.nearest, src_nodata=255, dst_nodata=255)
    res = {'file': path, 'scored_km2': round(ok.sum() * px_km2, 2), 'scored_acres': round(ok.sum() * px_km2 / ACRE_KM2),
           'engine_later_date_water': scores(z['pred'], ref, ok, px_km2), 'nisar_hydro_water': scores(dst == 1, ref, ok, px_km2)}
    out['maps'][name] = res
    print(name, 'engine F1', res['engine_later_date_water']['f1'], '| nisar_hydro F1', res['nisar_hydro_water']['f1'],
          '| water', res['nisar_hydro_water']['water_km2'], 'km2 vs DSWx', res['nisar_hydro_water']['dswx_water_km2'])
json.dump(out, open(f'{HERE}/hydro_water_agreement.json', 'w'), indent=2)
print('wrote', f'{HERE}/hydro_water_agreement.json')
