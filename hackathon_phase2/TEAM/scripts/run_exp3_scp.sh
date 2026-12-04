#!/bin/bash
# Experiment 3, S-band CP run, once the S-CP file (..._031_005_D_082_2500_CRNA_...h5) is in $NISAR_DATA.
# 1) calibrated Stokes / m-chi (receive-phase check on calm water, odd-bounce sense on open water from the 18 Sep L-band water map)
# 2) S-CP features on the common grid  3) S_CP_0918 run (pixel + ctx7)  4) summary + bootstrap with the S-CP vs S-DP difference
set -e
D=${NISAR_DATA:-$HOME/Desktop/nisar_data/karnataka}
H=$(cd "$(dirname "$0")/.." && pwd)
SCP=$(ls "$D"/NISAR_S2_PR_GCOV_031_005_D_082_*_CRNA_*.h5 | head -1)
W=$(ls -d "$D"/pol_out/NISAR_L2_PR_GCOV_031_005_D_082_*_water_HH_inc_o3/water.tif | head -1)
cd "$D"
python3 "$H/scripts/nisar_pol.py" cp "$SCP" --water-ref "$W"
cd "$H"
python3 scripts/forest_exp.py prepare
python3 scripts/forest_exp.py run --only S_CP_0918
python3 scripts/forest_exp.py run --only S_CP_0918 --ctx 7
python3 scripts/forest_exp.py summary
python3 scripts/forest_exp.py bootstrap
