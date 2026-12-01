#!/bin/bash
# Each runtime tweak on its own: apply, run the tests it can affect, undo.  ./study.sh [ONLY...]
cd "$(dirname "$0")"
R="raw latency_gtk latency_chrome osk latency_gtk_load3 osk_load3 smooth"
L="raw latency_gtk_load3 latency_chrome_load3 osk_load3"   # scheduler tweaks: only matter under load
BASEF="AllowQt,WaylandLinuxDrmSyncobj,WaylandPerSurfaceScale,WaylandUiScale,AcceleratedVideoDecodeLinuxGL,AcceleratedVideoDecodeLinuxZeroCopyGL,AcceleratedVideoEncoder"
SCALE="--force-device-scale-factor=1.2"
run() { ./run.sh "$@"; }
want() { [ -z "$ONLY" ] || [[ " $ONLY " == *" $1 "* ]]; }
ONLY="$*"
t() {  # t LABEL TWEAK [QUICK] -- TESTS
  local label=$1 tw=$2; shift 2
  want "$label" || return 0
  ./tweak.sh "$tw" on; sleep 3
  run "$label" "$@"
  ./tweak.sh "$tw" off; sleep 3
}
export QUICK=1
t control none $R
t tuned-balanced tuned-balanced $R video youtube
t gpufloor gpufloor $R video youtube autodarts
QUICK= t c1e c1e $R
t c1 c1 $R
QUICK= t poll poll $R
t preempt preempt $L
t slice slice $L
t shellnice shellnice latency_gtk_load3 latency_chrome_load3 osk_load3 osk
QUICK= t rapl rapl raw video youtube
t anim anim osk smooth
t osk-preview osk-preview osk osk_load3
t osk-glide osk-glide osk osk_load3
t zstd zstd mempress
t swappy swappy mempress
t io-none io-none raw launch mempress
t io-mq-deadline io-mq-deadline raw launch mempress
t autogroup autogroup latency_gtk_load3 osk_load3 latency_chrome_load3
t debloat debloat idle mempress launch
t control2 none $R
# Chromium flags (no system change)
c() { local label=$1 flags=$2; shift 2; want "$label" || return 0; WYSE_CHROME_FLAGS="$flags" run "$label" "$@"; }
c chrome-scale "$SCALE" latency_chrome latency_chrome_load3 smooth video youtube autodarts mempress
c chrome-vulkan "$SCALE --enable-features=$BASEF,Vulkan,VulkanFromANGLE,DefaultANGLEVulkan" latency_chrome smooth video youtube
c chrome-graphite "$SCALE --enable-features=$BASEF,SkiaGraphite" latency_chrome smooth video youtube
c chrome-zerocopy "$SCALE --enable-zero-copy" latency_chrome smooth video youtube
c chrome-intel "$SCALE --enable-accelerated-video-decode --enable-features=$BASEF,VaapiIgnoreDriverChecks,UseMultiPlaneFormatForHardwareVideo" smooth video youtube
echo "study done $(date +%T)"
