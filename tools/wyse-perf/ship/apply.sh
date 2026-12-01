#!/bin/bash
# Wyse 5070 performance tweaks: the set that is safe for every user.  sudo needed.  Undo: ./undo.sh
# Run as the desktop user (not root): the GNOME Software mask is a user unit.
set -eu
D=$(cd "$(dirname "$0")" && pwd)
# 1. No deep CPU sleep (a service holds a 100 us CPU wake-up limit; independent of tuned and the power mode)
sudo install -m 644 "$D/suit-cpu-latency.service" /etc/systemd/system/suit-cpu-latency.service
sudo systemctl daemon-reload; sudo systemctl enable --now suit-cpu-latency.service
# 2. GPU at its top clock while it works (same rule as SUIT's Power Profile)
sudo install -m 644 "$D/90-suit-gpu-clock.rules" /etc/udev/rules.d/90-suit-gpu-clock.rules
for f in /sys/class/drm/card*/gt_min_freq_mhz; do cat "${f%min_freq_mhz}RP0_freq_mhz" | sudo tee "$f" >/dev/null; done
# 3. mq-deadline I/O scheduler for eMMC/SATA
sudo install -m 644 "$D/61-suit-io-scheduler.rules" /etc/udev/rules.d/61-suit-io-scheduler.rules
sudo udevadm control --reload; sudo udevadm trigger --subsystem-match=block --action=change
# 4. Chromium window exactly the screen size when GNOME text scaling is on (restart Chromium afterwards)
grep -q 'SUIT Performance Tweaks >>>' /etc/chromium/chromium.conf || cat "$D/chromium-scale.conf" | sudo tee -a /etc/chromium/chromium.conf >/dev/null
# 5. GNOME Software (and the package daemon it starts) not in the background (SUIT Fast Boot: "GNOME Software App")
systemctl --user mask --now gnome-software.service
echo "applied; restart Chromium (or log out and in) for 4"
