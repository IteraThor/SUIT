#!/bin/bash
# Boot timing after a reboot: systemd-analyze + when the GNOME session and Chromium came up.
export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus
systemd-analyze 2>&1 | head -2
b=$(cut -d' ' -f22 /proc/self/stat)  # unused; keep it simple
up=$(awk '{print $1}' /proc/uptime)
shell=$(ps -o etimes= -p $(pgrep -x gnome-shell) | tr -d ' ')
chrome=$(ps -o etimes= -p $(pgrep -o -f 'chromium-browser.*autoglow' 2>/dev/null) 2>/dev/null | tr -d ' ')
echo "gnome-shell started at ${up%.*}-${shell} = $(( ${up%.*} - shell )) s after kernel start"
[ -n "$chrome" ] && echo "autoglow chromium started $(( ${up%.*} - chrome )) s after kernel start"
systemd-analyze critical-chain graphical.target 2>/dev/null | head -12
