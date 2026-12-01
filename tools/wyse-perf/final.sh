#!/bin/bash
# After the study: apply the safe set (ship/apply.sh), reboot, check it is active, run the same suite as the
# baseline, then the optional extras on top. Driven from another PC:  ./final.sh USER@HOST
set -u
H=$1
s() { ssh -o ConnectTimeout=10 -o ServerAliveInterval=15 -o BatchMode=yes "$H" "$@"; }
reboot_wait() {
  s 'sudo -n systemctl reboot' || true
  sleep 40
  until s true 2>/dev/null; do sleep 5; done
  until s 'pgrep -u autodarts -x gnome-shell >/dev/null && [ -S /run/user/1000/wayland-0 ]' 2>/dev/null; do sleep 5; done
  sleep 60
}
UENV='export XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus'
echo "== zram compressors on real memory $(date +%T)"
s "sudo -n python3 -I ~/wyse-perf/lib/zramratio.py /tmp/zramratio.json && cp /tmp/zramratio.json ~/wyse-perf/results/zramratio.json"
echo "== apply safe set $(date +%T)"
s "$UENV; ~/wyse-perf/ship/apply.sh && echo \"\$(date +%T) final: ship/apply.sh (safe set)\" >> ~/wyse-perf/tweaks.log"
reboot_wait
echo "== check $(date +%T)"
s "$UENV; mkdir -p ~/wyse-perf/results/after; {
  echo tuned: \$(cat /etc/tuned/active_profile) + \$(cat /etc/tuned/post_loaded_profile)
  a=\$(awk '{s+=\$1} END {print s}' /sys/devices/system/cpu/cpu*/cpuidle/state3/usage); sleep 5
  b=\$(awk '{s+=\$1} END {print s}' /sys/devices/system/cpu/cpu*/cpuidle/state3/usage); echo C6 entries in 5 s: \$((b-a))
  echo gpu min: \$(cat /sys/class/drm/card*/gt_min_freq_mhz) of \$(cat /sys/class/drm/card*/gt_RP0_freq_mhz)
  echo io: \$(cat /sys/block/mmcblk0/queue/scheduler)
  echo gnome-software: \$(systemctl --user is-enabled gnome-software.service 2>&1) running: \$(pgrep -c -x gnome-software)
  echo autoglow chromium flags: \$(pgrep -af 'chromium-browser.*autoglow' | grep -o 'force-device-scale-factor=[0-9.]*' | sort -u)
} | tee ~/wyse-perf/results/after/check.txt; ~/wyse-perf/boot.sh > ~/wyse-perf/results/after/boot.txt 2>&1"
echo "== after (safe set), full suite $(date +%T)"
s "~/wyse-perf/run.sh after raw latency_gtk latency_chrome osk latency_gtk_load3 latency_chrome_load3 osk_load3 smooth video youtube autodarts launch mempress webbench idle"
echo "== shell priority under full load $(date +%T)"
s "export QUICK=1; ~/wyse-perf/run.sh after-load4 osk_load4 latency_chrome_load4 latency_gtk_load4
   ~/wyse-perf/tweak.sh shellnice on; ~/wyse-perf/run.sh after-load4-shellnice osk_load4 latency_chrome_load4 latency_gtk_load4; ~/wyse-perf/tweak.sh shellnice off"
echo "== optional extras on top $(date +%T)"
s "export QUICK=1; ~/wyse-perf/tweak.sh osk-preview on; ~/wyse-perf/run.sh after-nopreview osk osk_load3
   ~/wyse-perf/tweak.sh anim on; ~/wyse-perf/run.sh after-optional latency_gtk latency_chrome osk osk_load3 smooth
   ~/wyse-perf/tweak.sh anim off; ~/wyse-perf/tweak.sh osk-preview off"
s "systemctl --user start autoglow-browser.service; echo \"\$(date +%T) final: autoglow-browser.service started again\" >> ~/wyse-perf/tweaks.log"
echo "final done $(date +%T)"
