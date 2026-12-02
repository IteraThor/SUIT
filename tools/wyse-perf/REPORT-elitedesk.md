# Wyse learnings on an HP EliteDesk 800 G5 Mini

Do the Wyse 5070 tweaks (`REPORT.md`) help a faster PC too? Same harness, run with `study-hp.sh`.

HP EliteDesk 800 G5 Mini (Core i5-9500, 6 cores, UHD 630, 16 GB, NVMe), Fedora 45, GNOME on Wayland,
HKC 1920x1080@60 monitor with SUIT text scaling 1.2, Wireless Screen mirror on a second output (100 Hz).
Power mode Performance (throughput-performance). Measured on 192.168.2.110 on 2026-12-01 with virtual
uinput touch, only the monitor's display pipe counted. Compare table: `results-elitedesk/compare.txt`;
raw results in `~/wyse-perf/results/` on the device.
Every change on the device: `CHANGES-elitedesk.md`.

Method: baseline, then each tweak alone between two control runs (control, control2), then all SUIT
Performance Tweaks together (GPU floor + 100 µs CPU limit + Chromium scale flag). Lower is better.

## Result

| Metric | Baseline | All tweaks | Change |
|---|---|---|---|
| Touch → screen in Chromium, mean | 19.1 ms | 11.0 ms | −42 % |
| Touch → screen in Chromium, p90 | 25.0 ms | 17.1 ms | −32 % |
| Scrolling in Chromium, GPU busy | 25.8 % | 4.0 % | −84 % |
| Scroll fling, missed frames (6 flings) | 3 | 0 | |
| Autodarts idle, GPU busy | 12.9 % | 3.9 % | −70 % |
| Autodarts idle, CPU | 7.0 % | 5.4 % | −23 % |
| Autodarts scroll, missed frames | 15 | 9 | −40 % |
| SUIT Keyboard, gnome-shell CPU per key | 29.5 ms | 23.5 ms | −20 % |
| SUIT Keyboard, gnome-shell GPU per key | 10.4 ms | 4.2 ms | −60 % |
| SUIT Keyboard, key → char on screen | 18.6 ms | 18.6 ms | same |
| Touch → screen in GTK (SUIT) | 10.6 ms | 11.6 ms | same (control runs 11.0–11.6) |
| Chromium cold start | 1178 ms | 1157 ms | same |

The EliteDesk is already fast where you feel it (touch → screen in SUIT and the keyboard stay ~11 and
~19 ms either way), so the gain is mostly in Chromium and in load: less GPU and CPU per frame, fewer
dropped frames when scrolling.

## Each Wyse learning on this PC

| Wyse learning | On the EliteDesk | Ship? |
|---|---|---|
| Chromium scale flag (exact fullscreen size → direct scanout) | Same bug: dpr 1.203125, window 1597x898 CSS px instead of 1600x900. With the flag: Chromium touch → screen −32 %, scrolling GPU −66 %, Autodarts idle GPU −40 %. | Yes, biggest win |
| GPU floor (SUIT Power Profile rule) | Shell GPU per key −60 %, scrolling GPU −46 %, YouTube 1080p GPU −35 %, Chromium touch → screen −15 %. No GPU rule was on before. | Yes |
| 100 µs CPU wake-up limit | Timer wake-up 379 → 181 µs, shell CPU per key −20 %. Smaller than on the Wyse: this CPU's C3/C6 wake in 70–85 µs, so the limit only blocks C7s–C10. | Yes, harmless |
| Only C1E (10 µs limit, not shipped) | Wake-up −82 %, but touch and keyboard numbers no better than 100 µs. | No |
| mq-deadline for eMMC/SATA | Not applicable: NVMe already uses `none`; SUIT's rule does not touch NVMe. | n/a |
| Balanced power mode is slow | Confirmed: Chromium touch → screen +25 %, shell CPU per key ×3.2, key → char +49 %. | Keep Performance |
| Key Preview off | Shell CPU per key −29 %, GPU −45 %, key → char unchanged. | Optional (as on the Wyse) |

Noise: control vs control2 differ by up to 9 % on touch means; the overview animation (missed frames
0–7 across runs) is too noisy to judge. Disk numbers (NVMe) moved within noise.

## Not measured

- YouTube from the tuned-balanced run on: the video no longer started (0 frames, no codec), most likely
  YouTube refusing the automated player after several plays. Baseline and GPU floor ran fine
  (AV1 software decode, 0 % dropped).
- The `video` test (local files live on .211, which was offline).
- The Wireless Screen stream itself (Sunshine encoding) with and without the tweaks.

## For SUIT

The Performance Tweaks switch is useful on this PC too, so SUIT now offers it on the Dell Wyse 5070 and
the HP EliteDesk 800 (all Intel), "Recommended for this …", and hides it on other PCs until they are
measured (AMD, laptops, other graphics; `tested_pc` in src/core/performance.rs). The GPU floor is
not part of that switch: it comes from Power Profile → Apply, which this EliteDesk had not had.
