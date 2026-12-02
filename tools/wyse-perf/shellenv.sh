#!/bin/bash
# gnome-shell environment tweaks (take effect at the next login/boot): ./shellenv.sh NAME on|off | ./shellenv.sh show
# They live in a systemd drop-in for gnome-shell's user unit, so only gnome-shell sees them.
set -u
D=$HOME/.config/systemd/user/org.gnome.Shell@user.service.d
export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus XDG_RUNTIME_DIR=/run/user/$(id -u)
if [ "$1" = show ]; then
  pid=$(pgrep -u "$(id -u)" -x gnome-shell)
  echo "gnome-shell $pid env: $(sudo -n cat /proc/$pid/environ | tr '\0' '\n' | grep -E 'MUTTER_DEBUG|mesa_' | tr '\n' ' ')"
  ps -T -o tid,cls,rtprio,ni,comm -p "$pid" | grep -E "KMS|gnome-shell$"
  exit 0
fi
N=$1; A=$2; F=$D/50-wyseperf-$N.conf
case $N in
  kms-rt)   E=MUTTER_DEBUG_KMS_SCHEDULING_PRIORITY=realtime;;   # KMS thread SCHED_RR instead of nice -15
  kms-user) E=MUTTER_DEBUG_KMS_THREAD_TYPE=user;;               # KMS work on the main thread
  glthread) E=mesa_glthread=true;;                              # Mesa runs GL driver work in a 2nd thread
  *) echo "unknown $N" >&2; exit 2;;
esac
if [ "$A" = on ]; then mkdir -p "$D"; printf '[Service]\nEnvironment=%s\n' "$E" > "$F"; else rm -f "$F"; fi
systemctl --user daemon-reload
echo "$(date +%T) shellenv $N $A" >> "$HOME/wyse-perf/tweaks.log"
