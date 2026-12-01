#!/bin/bash
# Checks after final.sh, on the device (safe set applied):
#  1. Balanced power mode again: with the shipped post-loaded profile, then without it (repeat of the study's one run)
#  2. memory GNOME Software (and the dnf5daemon it starts) takes when it is not masked
#  3. which Chromium process carries an empty --force-device-scale-factor
#  4. does zram-generator read /etc/systemd/zram-generator.conf.d/
set -u
cd ~/wyse-perf
export QUICK=1 XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus
L=~/wyse-perf/tweaks.log
log() { echo "$(date +%T) post: $*" >> $L; }

echo "== 1. Balanced"
./tweak.sh tuned-balanced on; tuned-adm active
./run.sh balanced-shipped latency_chrome latency_gtk osk
P=$(cat /etc/tuned/post_loaded_profile)
: | sudo -n tee /etc/tuned/post_loaded_profile >/dev/null; sudo -n systemctl restart tuned; log "post_loaded_profile emptied (was $P)"
tuned-adm active; grep -H . /sys/devices/system/cpu/cpu0/cpuidle/state3/disable
./run.sh balanced-plain latency_chrome latency_gtk osk
echo "$P" | sudo -n tee /etc/tuned/post_loaded_profile >/dev/null; log "post_loaded_profile restored ($P)"
./tweak.sh tuned-balanced off; sudo -n systemctl restart tuned; tuned-adm active
grep -H . /sys/devices/system/cpu/cpu0/cpuidle/state3/disable

echo "== 2. GNOME Software memory"
mem() { free -m | awk '/Mem:/{print "used", $3, "avail", $7}'; for p in gnome-software dnf5daemon-serv packagekitd; do
  pgrep -x "$p" >/dev/null && echo "$p rss_mb $(ps -o rss= -C "$p" | awk '{s+=$1} END {print int(s/1024)}') pss_mb $(for i in $(pgrep -x "$p"); do sudo -n awk '/^Pss:/{s+=$2} END {print s}' /proc/$i/smaps_rollup; done | awk '{s+=$1} END {print int(s/1024)}')"; done; }
echo "masked:"; mem
systemctl --user unmask gnome-software.service; systemctl --user start gnome-software.service; log "gnome-software unmasked + started for a memory check"
sleep 120; echo "running 120 s:"; mem
systemctl --user mask --now gnome-software.service; log "gnome-software masked again"
sleep 5; echo "masked again:"; mem; systemctl is-active dnf5daemon-server.service

echo "== 3. Chromium flags"
systemctl --user start autoglow-browser.service; sleep 25
for p in $(pgrep -f 'chromium-browser.*autoglow'); do f=$(tr '\0' ' ' < /proc/$p/cmdline | grep -o 'force-device-scale-factor=[^ ]*'); [ -n "$f" ] && echo "$p $(cat /proc/$p/comm) $f $(tr '\0' ' ' < /proc/$p/cmdline | grep -o -- '--type=[a-z-]*')"; done | sort -k3 | uniq -f2 -c

echo "== 5. same look with the scale fix?"
mkdir -p results/scalecheck
python3 lib/scalecheck.py results/scalecheck/with
sudo -n cp /etc/chromium/chromium.conf /tmp/chromium.conf.wyseperf
sudo -n sed -i '/>>> SUIT Wyse performance/,/<<< SUIT Wyse performance/d' /etc/chromium/chromium.conf; log "chromium.conf block removed for scalecheck"
python3 lib/scalecheck.py results/scalecheck/without
sudo -n cp /tmp/chromium.conf.wyseperf /etc/chromium/chromium.conf; log "chromium.conf restored"
grep -c "SUIT Wyse performance" /etc/chromium/chromium.conf

echo "== 4. zram-generator drop-ins"
rpm -q zram-generator; man zram-generator.conf 2>/dev/null | grep -i -m5 -E "conf\.d|drop"
echo "post done"
