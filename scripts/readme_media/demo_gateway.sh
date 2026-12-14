#!/bin/bash
cd /tmp/demo_gw && rm -rf results
R=$HOME/Desktop/sar_analyzer
export NISAR_PORT=3100 NISAR_BIND=127.0.0.1 NISAR_PROCESSOR=$R/sar_science_processor/target/release/sar_science_processor \
 NISAR_HYDRO=$R/sar_science_processor/target/release/nisar_hydro NISAR_DASHBOARD_DIR=$R/sar-dashboard-v3/dist \
 NISAR_DATA_DIRS=/tmp/demo_gw/data NISAR_WATCH=off NISAR_TOKEN_FILE=/tmp/demo_gw/none HOSTNAME=nisar-pro EARTHDATA_TOKEN=
exec $R/sar-gateway/target/release/sar-gateway
