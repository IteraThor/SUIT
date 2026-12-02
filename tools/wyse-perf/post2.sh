#!/bin/bash
# Balanced power mode with and without the deep-sleep limit, reverse order of post.sh, plus Performance as control.
# turbostat logs clocks and C-state residency during each run. Ends with Performance + suit-low-latency (the shipped state).
set -u
cd ~/wyse-perf
export QUICK=1 XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus
L=~/wyse-perf/tweaks.log
log() { echo "$(date +%T) post2: $*" >> $L; }
c6() { awk '{s+=$1} END {print s}' /sys/devices/system/cpu/cpu*/cpuidle/state3/usage; }
state() { tuned-adm active | tr '\n' ' '; a=$(c6); sleep 3; echo "| C6 entries in 3 s: $(( $(c6) - a ))"; }
measure() {  # LABEL
  sudo -n turbostat --quiet --Summary --interval 2 --show Avg_MHz,Busy%,Bzy_MHz,CPU%c1,CPU%c6,PkgWatt -o /tmp/ts-$1.txt &
  ./run.sh "$1" osk latency_chrome latency_gtk
  sudo -n pkill -x turbostat; sleep 1
  mkdir -p results/$1; cp /tmp/ts-$1.txt results/$1/turbostat.txt
  awk 'NR>1 && $1+0>0 {n++; for(i=1;i<=NF;i++) s[i]+=$i} NR==1 {h=$0} END {print "turbostat mean: " h; for(i=1;i<=NF;i++) printf "%.1f ", s[i]/n; print ""}' /tmp/ts-$1.txt
}

echo "== A: Balanced, no limit"
: | sudo -n tee /etc/tuned/post_loaded_profile >/dev/null; sudo -n systemctl restart tuned; sudo -n tuned-adm profile balanced
log "Balanced, post_loaded_profile empty"; state; measure balanced-plain2

echo "== B: Balanced + suit-low-latency"
echo suit-low-latency | sudo -n tee /etc/tuned/post_loaded_profile >/dev/null; sudo -n systemctl restart tuned
log "Balanced + suit-low-latency"; state; measure balanced-shipped2

echo "== C: Performance + suit-low-latency (shipped state)"
sudo -n tuned-adm profile throughput-performance; log "throughput-performance + suit-low-latency"; state; measure perf-shipped2
echo "post_loaded_profile: $(cat /etc/tuned/post_loaded_profile)"
systemctl --user start autoglow-browser.service; log "autoglow-browser.service started"
echo "post2 done"
