#!/usr/bin/env bash
# One command: download Sen1Floods11 hand-labelled chips (~705 MB, public, no account), run nisar_hydro water,
# score against the hand labels. Usage: scripts/sen1floods11_check/run.sh [DATA_DIR] [WORK_DIR]
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
DATA=${1:-$HOME/nisar_data/sen1floods11}; WORK=${2:-$HOME/nisar_data/sen1floods11_work}
B=https://storage.googleapis.com/sen1floods11/v1.1
mkdir -p "$DATA"
for f in bolivia test train valid; do
  [ -s "$DATA/splits_flood_${f}_data.csv" ] || curl -sf -A NISAR-Pro -o "$DATA/splits_flood_${f}_data.csv" "$B/splits/flood_handlabeled/flood_${f}_data.csv"
done
for p in S1Hand LabelHand S1OtsuLabelHand JRCWaterHand; do
  mkdir -p "$DATA/$p"
  curl -sf -A NISAR-Pro "https://storage.googleapis.com/storage/v1/b/sen1floods11/o?prefix=v1.1/data/flood_events/HandLabeled/$p/&maxResults=1000&fields=items(name)" \
    | python3 -c "import sys,json;[print(i['name'].split('HandLabeled/')[1]) for i in json.load(sys.stdin)['items']]"
done | xargs -P 8 -I{} sh -c "test -s '$DATA/{}' || curl -sf -A NISAR-Pro -o '$DATA/{}' '$B/data/flood_events/HandLabeled/{}'"
cd /tmp   # python -P and a neutral working directory: no module is imported from the data folders
python3 -P "$HERE/split_bands.py" "$DATA" "$WORK"
"$HERE/run_hydro.sh" "$DATA" "$WORK"
python3 -P "$HERE/score.py" "$DATA" "$WORK" "$HERE/results" > /dev/null
python3 -P "$HERE/figure.py" "$DATA" "$WORK" "$HERE/results/test_chips.png" India_80221 India_1018327 India_747992 2>/dev/null || true
echo "results in $HERE/results (results.json, per_chip.json, test_chips.png)"
