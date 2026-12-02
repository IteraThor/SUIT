#!/bin/bash
# Second batch, no reboot: YouTube without AV1, more Chromium flags.  ./study2.sh [ONLY...]
cd "$(dirname "$0")"
ONLY="$*"
want() { [ -z "$ONLY" ] || [[ " $ONLY " == *" $1 "* ]]; }
SCALE="--force-device-scale-factor=1.2"
export QUICK=1
t() { local l=$1 tw=$2; shift 2; want "$l" || return 0; ./tweak.sh "$tw" on; sleep 3; ./run.sh "$l" "$@"; ./tweak.sh "$tw" off; sleep 3; }
r() { local l=$1 f=$2; shift 2; want "$l" || return 0; WYSE_CHROME_FLAGS="$f" ./run.sh "$l" "$@"; }
# memory: repeat (page loads under pressure are noisy; swappy ran without swap in study.sh)
t mem-control none mempress
t zstd2 zstd mempress
t swappy2 swappy mempress
want tuned-latency && { ./tweak.sh tuned-latency-performance on; sleep 3
  ./run.sh tuned-latency raw latency_gtk latency_chrome osk latency_gtk_load3 osk_load3 smooth; ./tweak.sh tuned-latency-performance off; }
NOAV1=1 r yt-noav1 "" youtube
NOAV1=1 r yt-noav1-scale "$SCALE" youtube
r yt-scale "$SCALE" youtube
r chrome-raster4 "$SCALE --num-raster-threads=4" latency_chrome smooth autodarts
r chrome-lowend "$SCALE --enable-low-end-device-mode" smooth autodarts mempress
echo "study2 done $(date +%T)"
