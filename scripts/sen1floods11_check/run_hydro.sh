#!/usr/bin/env bash
# Run nisar_hydro water on every Sen1Floods11 hand-labelled chip, VV and VH, thresholds auto / otsu / ki.
# Usage: run_hydro.sh DATA_DIR WORK_DIR   (split_bands.py must have filled WORK_DIR/VV and WORK_DIR/VH)
set -euo pipefail
DATA=$1; WORK=$2
HERE=$(cd "$(dirname "$0")" && pwd)
H=${NISAR_HYDRO:-$HERE/../../sar_science_processor/target/release/nisar_hydro}
for pol in VV VH; do
  for thr in auto otsu ki; do
    for f in "$WORK/$pol"/*.tif; do
      chip=$(basename "$f" .tif)
      out="$WORK/out/${pol}_${thr}/$chip"
      [ -s "$out/water_summary.json" ] && continue
      "$H" water "$f" --pol "$pol" --scale db --looks 1 --edge 0 --thr "$thr" --out "$out" > /dev/null
    done
    echo "$pol $thr done"
  done
done
