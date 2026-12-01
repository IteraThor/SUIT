# Changes on the HP EliteDesk 800 G5 Mini (192.168.2.110), 2026-12-01

Device log: `~/wyse-perf/tweaks.log`.

| Time | Change | Undo |
|---|---|---|
| 18:08 | Harness copied to `~/wyse-perf` | `rm -r ~/wyse-perf` |
| 18:08 | SUIT Keyboard installed (`~/.local/share/gnome-shell/extensions/osk@suit`) and added to enabled-extensions | `gsettings set org.gnome.shell enabled-extensions "$(cat ~/wyse-perf/enabled-extensions.before)"`, then `rm -r ~/.local/share/gnome-shell/extensions/osk@suit` and log out/in |
| 18:09 | SUIT in `~/suit-wireless-test` updated to 4f9f481 (latest main + Performance Tweaks); camera-keeper and wireless-screen services restarted | Old build in `~/suit-backup-20261201` |
| 18:09 | Reboot | — |
| 18:11 | `~/.config/suit/osk.json` created by stray test taps in the keyboard settings; now height 105 %, autocorrect and auto caps off, layouts `["en"]` | `rm ~/.config/suit/osk.json` (did not exist before) |
| 18:18–19:33 | Study: autoglow-browser stopped; GPU floor, 100 µs / 10 µs CPU limit, Balanced mode, Key Preview off, Chromium scale flag each turned on for one run and off again | All off again at 19:33 (GPU min 350 MHz, throughput-performance, no wyseperf units); autoglow-browser started again |

Left in place: harness, SUIT Keyboard extension, osk.json, the updated SUIT build. No SUIT Performance
Tweaks and no GPU rule are on.
