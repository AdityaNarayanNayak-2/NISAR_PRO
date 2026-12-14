"""Split each Sen1Floods11 S1Hand chip (2 bands VV, VH in dB, band-separate TIFF) into single-band
float32 GeoTIFFs, because nisar_hydro reads band 1 of pixel-interleaved TIFFs only.
Usage: python3 -P split_bands.py DATA_DIR WORK_DIR"""
import glob, os, sys
import numpy as np, rasterio

data, work = sys.argv[1], sys.argv[2]
for pol in ("VV", "VH"):
    os.makedirs(os.path.join(work, pol), exist_ok=True)
n = 0
for f in sorted(glob.glob(os.path.join(data, "S1Hand", "*_S1Hand.tif"))):
    chip = os.path.basename(f).replace("_S1Hand.tif", "")
    with rasterio.open(f) as s:
        prof = s.profile.copy()
        prof.update(count=1, dtype="float32", nodata=np.nan, compress="deflate", tiled=False, interleave="band")
        prof.pop("blockxsize", None); prof.pop("blockysize", None)
        for b, pol in ((1, "VV"), (2, "VH")):
            out = os.path.join(work, pol, chip + ".tif")
            if os.path.exists(out): continue
            a = s.read(b).astype("float32")
            a[~np.isfinite(a)] = np.nan
            with rasterio.open(out, "w", **prof) as d: d.write(a, 1)
    n += 1
print(n, "chips split")
