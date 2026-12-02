#!/bin/bash
# The Wyse findings on an HP EliteDesk 800 G5 Mini (i5-9500, UHD 630, NVMe, 1920x1080 monitor mirrored to the
# Wireless Screen at 100 Hz). Baseline, each tweak alone between control runs, then all of them together.
cd "$(dirname "$0")"
export SCREEN_H=1080 FLIPS_CRTC=0 OSK_KEYS=docked-1080   # monitor on pipe A, docked English SUIT Keyboard
FULL="raw latency_gtk latency_chrome osk latency_gtk_load3 osk_load3 smooth youtube autodarts launch"
R="latency_gtk latency_chrome osk osk_load3 smooth"
SCALE="--force-device-scale-factor=1.2"
t() { local label=$1 tw=$2; shift 2; ./tweak.sh "$tw" on; sleep 3; ./run.sh "$label" "$@"; ./tweak.sh "$tw" off; sleep 3; }
mkdir -p results/scalecheck; python3 lib/scalecheck.py results/scalecheck/without
WYSE_CHROME_FLAGS="$SCALE" python3 lib/scalecheck.py results/scalecheck/with
QUICK= ./run.sh baseline $FULL
export QUICK=1
t control none $R raw
t gpufloor gpufloor $R youtube autodarts
t qos100 qos100 $R raw
t c1e c1e $R raw
t tuned-balanced tuned-balanced $R youtube
t osk-preview osk-preview osk osk_load3
WYSE_CHROME_FLAGS="$SCALE" ./run.sh chrome-scale latency_chrome smooth youtube autodarts
t control2 none $R raw
# all of it: GPU floor + 100 us limit + Chromium scale flag
./tweak.sh gpufloor on; ./tweak.sh qos100 on; sleep 3
QUICK= WYSE_CHROME_FLAGS="$SCALE" ./run.sh all $FULL
./tweak.sh qos100 off; ./tweak.sh gpufloor off
systemctl --user start autoglow-browser.service
echo "study done $(date +%T)"
