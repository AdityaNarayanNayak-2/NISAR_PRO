#!/bin/bash
# Overnight queue: one job at a time, each capped at 9 GB (only that job dies if it goes over, not the PC).
D=$(cd "$(dirname "$0")" && pwd)
O=$HOME/Desktop/ingarss_finals/after_hackathon/outputs/beat_rf
L=$O/night_log.txt
cd /tmp
run() { echo "[$(date +%H:%M:%S)] START $*" >> $L
        systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0 python3 "$@" >> $L 2>&1
        echo "[$(date +%H:%M:%S)] END rc=$? $*" >> $L; }
for m in rf_ms5 hgb_ms5 et_ms5 rf_ms5coh hgb_ms5coh rf_ms5all hgb_ms5all et_ms5all rf_ms5mean lda_ms5all qda_ms5all \
         logreg_ms5all mlp_ms5all hgb_ms5all_big rf_ms5all_600; do
  run $D/beat_rf.py cv --only $m
done
while pgrep -f "post.py cv --probs rf_ctx7h" > /dev/null; do sleep 30; done
run $D/fcn.py cv --seeds 1 --steps 2500
run $D/beat_rf.py cv --only svm_ms5all
for s in rank postcv select test boot; do run $D/final.py $s; done
echo "[$(date +%H:%M:%S)] NIGHT DONE" >> $L
