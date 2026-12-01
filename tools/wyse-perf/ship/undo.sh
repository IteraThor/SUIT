#!/bin/bash
# Undo apply.sh
set -u
sudo systemctl disable --now suit-cpu-latency.service; sudo rm -f /etc/systemd/system/suit-cpu-latency.service; sudo systemctl daemon-reload
sudo rm -f /etc/udev/rules.d/90-suit-gpu-clock.rules /etc/udev/rules.d/61-suit-io-scheduler.rules
for f in /sys/class/drm/card*/gt_min_freq_mhz; do cat "${f%min_freq_mhz}RPn_freq_mhz" | sudo tee "$f" >/dev/null; done
sudo udevadm control --reload
for q in /sys/block/mmcblk*/queue/scheduler /sys/block/sd*/queue/scheduler; do [ -e "$q" ] && echo bfq | sudo tee "$q" >/dev/null; done   # Fedora's default (set on add only)
sudo sed -i '/SUIT Performance Tweaks >>>/,/SUIT Performance Tweaks <<</d' /etc/chromium/chromium.conf
systemctl --user unmask gnome-software.service; systemctl --user start gnome-software.service
echo "undone; restart Chromium"
