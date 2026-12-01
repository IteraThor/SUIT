#!/bin/bash
# Wyse 5070 benchmark. usage: ./run.sh LABEL [TEST...]
# TESTs: raw latency_gtk latency_chrome osk smooth video youtube autodarts launch webbench, and *_loadN variants of
# latency_gtk latency_chrome osk (N threads of background CPU load, e.g. osk_load3). Default: all but webbench.
set -u
cd "$(dirname "$0")"
L=$1; shift
T=${*:-raw latency_gtk latency_chrome osk latency_gtk_load3 osk_load3 smooth video youtube autodarts launch}
export WYSE_OUT=$PWD/results/$L
mkdir -p "$WYSE_OUT"
./state.sh > "$WYSE_OUT/state.txt" 2>&1
systemctl --user stop autoglow-browser.service 2>/dev/null
# after a session start GNOME sits in the Overview (blocks direct scanout); SUIT's kiosk launcher closes it too
export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus
gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell --method org.freedesktop.DBus.Properties.Set \
  org.gnome.Shell OverviewActive "<false>" >/dev/null 2>&1
sleep 3
for t in $T; do
  echo "== $L $t $(date +%T)"
  case $t in *_load[0-9]) export LOAD=${t##*_load}; s=${t%_load*};; *) export LOAD=0; s=$t;; esac
  timeout 2400 python3 -I lib/$s.py > "$WYSE_OUT/$t.log" 2>&1 || echo "   FAILED: $(tail -2 "$WYSE_OUT/$t.log")"
  pkill -f 'user-data-dir=/home/autodarts/wyse-perf/profile' ; sudo -n pkill -f 'wyse-perf/lib/(flips|inject).py'
  sleep 2
done
echo "== $L done $(date +%T)"
