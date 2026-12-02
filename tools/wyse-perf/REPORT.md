# Wyse 5070 performance tweaks: study results

Dell Wyse 5070 (Celeron J4105, UHD 600, 4 GB single-channel DDR4, 32 GB eMMC, BIOS 1.38.0), Fedora 45,
GNOME 51 on Wayland, kernel 7.3.6, Chromium 158, 1920x1200 touch screen with SUIT touch scaling 1.2.
Measured on 192.168.2.211 on 2026-12-01. Harness and raw results: this folder (`README.md`),
`~/wyse-perf/results/` on the device. Every change made on the device: `CHANGES.md`.

## Before / after

**Before**: the device as found (Performance power mode via SUIT, everything else Fedora/SUIT defaults).
**After**: safe items 2-5 below plus GNOME Software off (item 6), applied with `ship/apply.sh`, after a reboot.
Same tests, same order. Lower is better except where marked ↑.

| | Before | After | Change |
|---|---:|---:|---:|
| **Touch and typing** | | | |
| Touch → screen in Chromium (Autodarts, YouTube), mean / p90 | 26.3 / 33.1 ms | 13.5 / 20.0 ms | **−49 %** |
| Touch → screen in a GTK app (SUIT), mean / p90 | 15.7 / 23.0 ms | 12.1 / 18.0 ms | **−23 %** |
| Touch → screen with 3 cores busy, Chromium / GTK | 31.5 / 17.1 ms | 19.5 / 13.9 ms | **−38 % / −19 %** |
| SUIT Keyboard: key → character on screen, mean / p90 | 33.4 / 40.0 ms | 31.1 / 37.8 ms | −7 % |
| SUIT Keyboard: same with 3 cores busy | 38.4 ms | 37.0 ms | within noise |
| SUIT Keyboard: gnome-shell CPU / GPU per key | 49.3 / 9.4 ms | 37.0 / 4.2 ms | **−25 % / −56 %** |
| SUIT Keyboard: open until fully shown | 362 ms | 357 ms | same (slide-in animation) |
| **Smoothness** | | | |
| Scrolling a page by touch: CPU / GPU busy | 9.6 / 26.5 % | 4.4 / 7.1 % | **−54 % / −73 %** |
| Scroll flings: missed frames (6 flings) | 2 | 1 | within noise (0-5) |
| Overview animation: missed frames (10 runs), worst frame | 5, 67 ms | 0, 17 ms | **smooth** |
| **Video** | | | |
| VP9 1080p60 (GPU-decoded): dropped, CPU, GPU | 0.8 %, 17.5 %, 50.7 % | 0.4 %, 5.5 %, 21.8 % | **CPU −69 %** |
| AV1 1080p60 (software): dropped, CPU | 0.5 %, 46.2 % | 0.5 %, 27.8 % | CPU −40 % |
| H.264 1080p60 (software): dropped, CPU | 5.8 %, 42.1 % | 5.4 %, 33.8 % | CPU −20 % |
| YouTube 1080p60: codec, frame rate, CPU | AV1, 25 fps, 31 % | VP9, 60 fps, 11.6 % | see note |
| **Autodarts (play.autodarts.com, logged in)** | | | |
| Play page sitting idle: CPU / GPU | 15.3 / 15.3 % | 8.2 / 7.2 % | **−46 % / −53 %** |
| Reload until main content shown (LCP) | 1212 ms | 1144 ms | −6 % |
| First load (LCP) | 3552 ms | 3600 ms | same (network) |
| **Starting apps, memory** | | | |
| Chromium cold start to first paint | 5.6 s | 4.0 s | **−28 %** |
| Chromium warm start | 2.10 s | 2.07 s | same |
| Low memory: page load, swapped in | 1413 ms, 102 MB | 980 ms, 67 MB | −31 % (noisy test) |
| **Raw** | | | |
| CPU wake-up from idle (timer p50) | 342 µs | 86 µs | −75 % |
| eMMC: 4k random read p50, sequential read, fsync | 643 µs, 211 MB/s, 2.8 ms | 347 µs, 275 MB/s, 1.8 ms | −46 %, +31 % ↑, −36 % |
| 7-Zip 4 threads (60 s sustained), memory copy ↑ | 9574 MIPS, 9.3 GB/s | 9617 MIPS, 9.2 GB/s | same |
| Speedometer 3.1 / MotionMark 1.3 ↑ | 4.83 / 303 | 5.03 / 304 | +4 % / same |
| Boot to desktop | 26.0 s | 26.1 s | same |
| Idle desktop CPU | 0.9 % | 0.5 % | |

YouTube note: on a fresh profile YouTube chose AV1, which this GPU cannot decode, and played the 60 fps test video at 25 fps.
After a few videos Chromium's playback statistics mark AV1 1080p60 as not smooth and YouTube switches to VP9 by itself (the
benchmark profile had learned that by the "after" run). With the same codec (VP9 1080p60, AV1 blocked) the tweaks took dropped frames from 4.3 % to
0.7 %, CPU from 25 % to 11.6 % and GPU from 98 % to 68 %. Item 10 makes YouTube use VP9 from the first video.

### Optional extras on top of "after"

| SUIT Keyboard | After | + Key Preview off | + animations off too |
|---|---:|---:|---:|
| key → character on screen, mean | 31.1 ms | 29.4 ms | 28.8 ms |
| same with 3 cores busy, mean / p90 | 37.0 / 46.4 ms | 34.7 / 40.9 ms | 32.0 / 38.5 ms |
| key press feedback (first frame after touch) | 13.7 ms | 11.8 ms | 12.9 ms |
| gnome-shell CPU / GPU per key | 37.0 / 4.2 ms | 24.4 / 2.1 ms | 16.4 / 1.2 ms |
| open until fully shown | 357 ms | 420 ms (noise) | 90 ms |

Touch → screen in GTK and Chromium did not change with these (11.5-14.2 ms). One run with animations off had 6 missed
frames in scroll flings (identical runs range 0-5), so treat that as noise rather than a cost.

Under full load (all 4 cores busy with 7-Zip) the "after" state still answers a touch in Chromium in 19 ms and in GTK in
15 ms, faster than an idle Wyse before the tweaks.

## Tweaks worth shipping

"Gain" is measured with the tweak alone against a control run from the same session (`study.sh`),
so the gains of different tweaks are not simply additive. The before/after table above has the combined effect.

### Safe for every user

No visible change in behaviour, no lost function. The only cost is power and heat, which do not matter here
(7-Zip on all four cores for 60 s ran at the same speed with every tweak on, so the fanless box does not throttle).

#### 1. Keep the Performance power mode (already SUIT's Power Profile)

GNOME's Balanced mode, Fedora's default, lets busy cores run at half speed during short bursts like a key tap. For
typing it is the biggest single cost found.

- **Gain** (Balanced → Performance, both with the safe set, same session): busy cores run at 2.35 GHz instead of
  1.2 GHz (turbostat). SUIT Keyboard shell CPU per key 85-93 → 38 ms, key → character on screen 40-42 → 31 ms,
  key press feedback 15.5 → 12.3 ms. Touch → screen Chromium 17.5-19.4 → 14.7 ms, GTK 13.3-14.8 → 11.5 ms.
  In the study without the other tweaks: VP9 video CPU 27 → 18 %, scrolling CPU 14 → 10 %, and that one Balanced run had
  half-second stalls on 1 tap in 6 in Chromium (15 of 60 taps lost). The stalls did not come back in four later Balanced
  runs with the safe set, so they may have been a one-off.
- **Risk**: none for a plugged-in box. A user who picks Balanced or Power Saver in GNOME's menu loses it again.
- **Apply**: SUIT Power Profile, or `sudo tuned-adm profile throughput-performance`
  (or GNOME Settings → Power → Power Mode → Performance, which tuned-ppd maps to the same profile)
- **Undo**: `sudo tuned-adm profile balanced`

#### 2. Chromium window exactly the screen size

SUIT's touch scaling sets GNOME's text scaling (1.2). Chromium turns that into its UI scale and rounds its fullscreen
window up by one pixel: 1921x1201 on a 1920x1200 screen. Mutter can only hand a window straight to the display
(direct scanout) when it matches the screen exactly, so instead it composites every Chromium frame on the GPU.
Starting Chromium with the same scale given explicitly gives an exact 1920x1200 window: same size and look, but scanned out directly.

- **Gain**: Chromium touch → screen 26.2 → 16.3 ms mean (−38 %), p90 33.1 → 22.0 ms. Scrolling GPU busy 26 → 14 %,
  CPU 10.3 → 7.3 %. Autodarts idle GPU 15 → 10 %. YouTube 1080p60 (VP9): GPU 98 → 72 %, dropped frames 4.3 → 0.6 %.
- **Same look, checked**: the same test page with and without the flag renders identically (0.24 % of pixels differ,
  anti-aliasing). Chromium's scale is 1.2 with the flag and 1.203 without (its own rounding of the Wayland scale), so CSS
  layout is 1600x1000 instead of 1596x998 px: 0.25 %, not visible. The AutoGlow browser and the SUIT kiosk get the flag too.
- **Risk**: low. Chromium follows a change of the touch scaling only after a restart (it reads the value at start).
  Does nothing when text scaling is 1.0.
- **Apply** (append to `/etc/chromium/chromium.conf`, which Fedora's `/usr/bin/chromium-browser` reads at every start; then restart Chromium):
  ```
  sudo tee -a /etc/chromium/chromium.conf < ship/chromium-scale.conf
  ```
  The block (marker lines included, like SUIT's kiosk block):
  ```
  # >>> SUIT Performance Tweaks >>>
  _suit_scale=$(gsettings get org.gnome.desktop.interface text-scaling-factor 2>/dev/null)
  case "$_suit_scale" in ''|1|1.0) ;; *) CHROMIUM_FLAGS+=" --force-device-scale-factor=$_suit_scale" ;; esac
  unset _suit_scale
  # <<< SUIT Performance Tweaks <<<
  ```
- **Undo**: `sudo sed -i '/SUIT Performance Tweaks >>>/,/SUIT Performance Tweaks <<</d' /etc/chromium/chromium.conf`, restart Chromium

#### 3. GPU clock floor at its top clock (already part of SUIT's Power Profile)

i915 lets the UHD 600 drop to 100-300 MHz between frames and ramps up too late for short bursts like a key tap.

- **Gain**: SUIT Keyboard GPU time per key 12.4 → 4.6 ms (−63 %), key → character under load 39 → 34 ms (−13 %).
  Touch → screen GTK 15.6 → 12.3 ms (−21 %), Chromium 26.2 → 20.9 ms (−20 %). Overview animation: 5 missed frames → 0.
- **Risk**: low. RC6 still powers the GPU down when idle; only the clock while it works is raised.
  On .211 SUIT's Power Profile was on but its udev rule was not installed (`/etc/udev/rules.d/` was empty), so check the rule exists.
- **Apply**:
  ```
  echo 'ACTION=="add", SUBSYSTEM=="drm", KERNEL=="card[0-9]*", ATTR{gt_RP0_freq_mhz}=="?*", ATTR{gt_min_freq_mhz}="%s{gt_RP0_freq_mhz}"' | sudo tee /etc/udev/rules.d/90-suit-gpu-clock.rules
  for f in /sys/class/drm/card*/gt_min_freq_mhz; do cat "${f%min_freq_mhz}RP0_freq_mhz" | sudo tee "$f"; done
  ```
- **Undo**:
  ```
  sudo rm /etc/udev/rules.d/90-suit-gpu-clock.rules
  for f in /sys/class/drm/card*/gt_min_freq_mhz; do cat "${f%min_freq_mhz}RPn_freq_mhz" | sudo tee "$f"; done
  ```

#### 4. No deep CPU sleep (C6 and deeper)

The J4105 parks idle cores in C6-C10 (wake-up 150 µs up to 6 ms). Every touch, key, vblank and eMMC interrupt pays that.
A CPU wake-up limit of 100 µs (PM QoS, `/dev/cpu_dma_latency`) keeps C1/C1E (wake-up ≤ 10 µs) and blocks the rest.
The study measured it as tuned's `force_latency=100`; SUIT holds the same request with a small service instead, because
a tuned *post-loaded* profile breaks tuned-ppd (GNOME's power mode): tuned-ppd then ignores `tuned-adm profile` switches,
its saved mode (`/etc/tuned/ppd_base_profile`) goes stale, and at the next boot or tuned restart it puts that old mode
back, e.g. Balanced instead of the Performance SUIT's Power Profile set. The service does not touch tuned at all.

- **Gain**: wake-up from idle 343 → 86 µs (timer), 100 → 12 µs (thread). eMMC 4k random read 809 → 347 µs (−57 %),
  sequential +30 %, fsync −34 %. Touch → app event 1.48 → 0.98 ms; touch → screen GTK −16 %, Chromium −8 %.
  SUIT Keyboard shell CPU per key 49 → 37 ms (−25 %), key press feedback 13.8 → 12.0 ms. Scrolling CPU −31 %.
- **Risk**: low. More idle power (cores stay in C1E instead of C6+), no effect on top speed. Allowing only C1 or polling
  (no idle state at all) measured the same or worse, so C1E is the sweet spot.
  In Balanced mode the limit neither helps nor hurts (two runs each, both orders; turbostat core C6 89 % → 0 %, so it
  was active); Balanced itself is the cost (item 1).
- **Apply** (`ship/suit-cpu-latency.service`; `/dev/cpu_dma_latency` reads text as hex, `64` = 100 µs):
  ```
  printf '%s\n' '[Unit]' 'Description=SUIT: no deep CPU sleep states' '[Service]' \
    "ExecStart=/bin/sh -c 'exec 3>/dev/cpu_dma_latency && printf 64 >&3 && exec sleep infinity'" \
    '[Install]' 'WantedBy=multi-user.target' | sudo tee /etc/systemd/system/suit-cpu-latency.service
  sudo systemctl daemon-reload; sudo systemctl enable --now suit-cpu-latency.service
  ```
  Check: `sudo od -An -td4 /dev/cpu_dma_latency` prints 100 (2000000000 = no limit). The `cpuidle/state*/disable`
  files stay 0, so do not check those. On the J4105 the kernel never uses C6 (`state3`); the deep state it does use is
  C7s (`state4`), so count all states slower than 100 µs, or use turbostat's `CPU%c6` (core C6 residency, deeper included).
  (The study scripts `final.sh` and `post2.sh` counted only `state3`; their "C6 entries" lines are 0 either way.)
- **Undo**: `sudo systemctl disable --now suit-cpu-latency.service; sudo rm /etc/systemd/system/suit-cpu-latency.service; sudo systemctl daemon-reload`

#### 5. mq-deadline I/O scheduler for the eMMC

Fedora puts BFQ on eMMC and SATA disks. BFQ's per-process fairness costs CPU on every request, and on this slow CPU
that is noticeable.

- **Gain**: eMMC sequential read 178 → 277 MB/s (+55 %), 4k random read −9 %, fsync −14 %.
  Chromium cold start 5.6 → 4.9 s (−12 %). Low-memory test: swapped in 85 → 29 MB, page load −46 % (that test is noisy, ±60 %).
- **Risk**: low. BFQ's fairness only helps when a big background writer competes with an interactive app; on a dart PC
  nothing writes in bulk. `none` measured about the same as mq-deadline on throughput but worse on latency under load.
- **Apply**:
  ```
  echo 'ACTION=="add|change", SUBSYSTEM=="block", ENV{DEVTYPE}=="disk", KERNEL=="mmcblk*[0-9]|msblk*[0-9]|mspblk*[0-9]|sd*[!0-9]|sr*", ATTR{queue/scheduler}="mq-deadline"' | sudo tee /etc/udev/rules.d/61-suit-io-scheduler.rules
  sudo udevadm control --reload; sudo udevadm trigger --subsystem-match=block --action=change
  ```
  (Same devices as Fedora's `/usr/lib/udev/rules.d/60-block-scheduler.rules`, which sets BFQ on `add` only; 61 runs after it.)
- **Undo**:
  ```
  sudo rm /etc/udev/rules.d/61-suit-io-scheduler.rules; sudo udevadm control --reload
  for q in /sys/block/mmcblk*/queue/scheduler /sys/block/sd*/queue/scheduler; do [ -e "$q" ] && echo bfq | sudo tee "$q"; done
  ```

`ship/apply.sh` applies 2-5 plus item 6 below in one go, `ship/undo.sh` reverts them (run both as the desktop user, they use sudo).
Note: `undo.sh` also removes `90-suit-gpu-clock.rules`, which SUIT's Power Profile installs too.

### Optional

Each has a real gain but also a trade-off someone may not want.

#### 6. GNOME Software off (SUIT Fast Boot switch "GNOME Software App")

- **Gain**: about 170 MB of RAM (used memory 1293 → 1464 MB two minutes after GNOME Software started). GNOME Software
  itself takes 130 MB (PSS) and starts dnf5daemon-server, which took 180 MB while refreshing package metadata and stays at
  about 40 MB afterwards. On a 3.7 GB box that is room for one or two more tabs before swapping.
- **Risk**: the GNOME Software app cannot be opened while it is masked (its launcher is D-Bus activated through the
  same unit), and there are no update notifications. SUIT and `dnf` still install and update.
  Was part of the final "after" run.
- **Apply**: SUIT Fast Boot → "GNOME Software App", or `systemctl --user mask --now gnome-software.service`
- **Undo**: `systemctl --user unmask gnome-software.service; systemctl --user start gnome-software.service`

#### 7. SUIT Keyboard: Key Preview off

- **Gain** (on top of the safe set): shell CPU per key 37 → 24 ms (−34 %), GPU per key 4.2 → 2.1 ms, key → character
  on screen 31.1 → 29.4 ms (−5 %), with 3 cores busy 37.0 → 34.7 ms (−6 %), key press feedback 13.7 → 11.8 ms.
- **Risk**: no letter bubble above the finger while typing. Better fixed in code (see follow-ups); then this is not needed.
- **Apply**: SUIT Keyboard → "Key Preview" off (`"preview": false` in `~/.config/suit/osk.json`, applied live)
- **Undo**: switch it on again

#### 8. GNOME animations off

- **Gain** (on top of the safe set and item 7): SUIT Keyboard fully open 357 → 90 ms (no slide-in), shell CPU per key
  24 → 16 ms, key → character with 3 cores busy 34.7 → 32.0 ms. Alone in the study: Overview 5 missed frames → 0.
- **Risk**: everything appears instantly (Overview, windows, keyboard). Some find that harsh; it is a look, not a speed-up of the apps.
- **Apply**: `gsettings set org.gnome.desktop.interface enable-animations false`
  (GNOME Settings → Accessibility → Reduce Animation)
- **Undo**: `gsettings set org.gnome.desktop.interface enable-animations true`

#### 9. zram swap with zstd

- **Gain**: on 384 MB of this box's real memory (Chromium, gnome-shell), zstd packs 5.05:1 against 3.80:1 for Fedora's
  lzo-rle: 76 instead of 101 MB of RAM for the same data, so about a third more fits in zram before the box runs out.
  At idle after the tests 130-470 MB were swapped out, so it matters once several tabs or apps are open.
- **Risk**: swap-in about 1.6x slower (decompression 457 → 277 MB/s, still far above the eMMC); compression uses more CPU
  when memory runs out. The low-memory browser test could not show a difference either way (its noise is ±60 %).
  Worth it only for users who keep many tabs or apps open.
- **Apply**: `sudo mkdir -p /etc/systemd/zram-generator.conf.d; printf '[zram0]\ncompression-algorithm = zstd\n' | sudo tee /etc/systemd/zram-generator.conf.d/suit.conf`, reboot
- **Undo**: `sudo rm /etc/systemd/zram-generator.conf.d/suit.conf`, reboot

#### 10. YouTube without AV1

With a fresh Chromium profile YouTube picks AV1, which the UHD 600 cannot decode in hardware: software decoding
(dav1d) at 31 % CPU, and YouTube served the 1080p60 test video at 25 fps. Once Chromium's playback statistics have marked
AV1 1080p60 as "not smooth", YouTube switches to VP9 by itself, which the GPU decodes: 60 fps at 18 % CPU.
Blocking AV1 gets there from the first video.

- **Gain**: 60 fps instead of 25 fps, CPU 31 → 18 % (with item 2).
- **Risk**: none known; AV1 is not hardware-decoded on this GPU anyway. Needs an extension or a YouTube account setting.
- **Apply**: YouTube → Settings → Playback and performance → AV1 settings → "Prefer AV1 for SD" (per account), or a small
  extension that hides AV1 from `MediaSource.isTypeSupported`, `canPlayType` and `mediaCapabilities.decodingInfo`
  (`lib/youtube.py`, `NOAV1_JS`, is a working example)
- **Undo**: set it back to "Auto" / remove the extension

#### 11. H.264 hardware decoding (tested 2026-12-01)

Fedora's Intel VA-API driver (`libva-intel-media-driver`) leaves out H.264 and HEVC, so Chromium decodes H.264 in
software (FFmpeg). RPM Fusion's full `intel-media-driver` (in **rpmfusion-nonfree**) adds them. Measured on .211 with the
safe set on (`run.sh video`, labels `h264-before`, `h264-after`, `h264-after2`):

| H.264 1080p60 | Fedora driver | RPM Fusion driver |
|---|---|---|
| Decoder | FFmpegVideoDecoder (software) | VaapiVideoDecoder (GPU) |
| Dropped frames | 5.1 % | 0.3-0.5 % |
| CPU | 33.6 % | 6.0-6.6 % |
| GPU render / video engine | 15 % / 0 % | 23 % / 11 % |

VP9 and AV1 are unchanged (AV1 has no hardware decoder on the UHD 600). It matters for H.264-only sites and possibly
WebRTC camera streams; YouTube mostly serves VP9/AV1.

- **Gain**: H.264 CPU −80 %, dropped frames 5 % → under 0.5 %
- **Risk**: a third-party repository (RPM Fusion nonfree); a Fedora update of `libva-intel-media-driver` must not swap it back
- **Apply**: `sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm https://mirrors.rpmfusion.org/nonfree/fedora/rpmfusion-nonfree-release-$(rpm -E %fedora).noarch.rpm`,
  then `sudo dnf swap libva-intel-media-driver intel-media-driver --allowerasing`
- **Undo**: `sudo dnf swap intel-media-driver libva-intel-media-driver --allowerasing`

#### 12. BIOS (not verified)

The Wyse BIOS cannot be read or changed from Linux (`dell-wmi-sysman`: "No such device"), and Dell's manual could not be
fetched, so these are general suggestions, not measured: keep Intel SpeedStep, Turbo Boost and C-States enabled (Linux
limits the C-states itself, item 4); set Fastboot to "Minimal" (firmware takes 8.3-8.5 s of the 25 s boot); turn off
unused devices (Wake on LAN, PXE). Changing settings needs the BIOS setup (F2 at boot).

## Tested, not worth shipping

| Tweak | Result | Why not |
|---|---|---|
| `mitigations=off` (kernel) | memory copy +2 %, wake-up p99 −7 %, everything else within noise | security loss for no felt gain |
| `init_on_alloc=0` (kernel) | all within noise | security hardening off for nothing |
| `i915.enable_dc=0` (display power saving off) | touch within noise, Overview worse (6 missed frames) | no gain |
| Mutter KMS thread realtime (`MUTTER_DEBUG_KMS_SCHEDULING_PRIORITY=realtime`) | within noise, OSK open missed frames 0 → 6 | no gain |
| Mutter KMS in main thread (`MUTTER_DEBUG_KMS_THREAD_TYPE=user`) | Overview 5 missed frames, worst 67 ms | worse |
| `mesa_glthread=true` for gnome-shell | within noise, GPU per key +41 % | no gain |
| tuned `latency-performance` instead of item 4 | same as item 4 | item 4 keeps SUIT's profile check working |
| C1 only / polling idle | same as C1E / Overview worse | item 4 is enough |
| Full preemption instead of lazy (`/sys/kernel/debug/sched/preempt` = full) | under load: GTK +19 %, OSK −8 % | mixed, within noise |
| Shorter scheduler slice (`base_slice_ns` 2.1 → 1 ms) | within noise | no gain |
| sched autogroup off (`kernel.sched_autogroup_enabled=0`) | within noise | no gain |
| gnome-shell threads at nice −10 | all 4 cores busy, with the safe set: Chromium 19.2 → 18.9 ms, GTK 15.0 → 13.4 ms, keyboard 36.9 → 35.4 ms | too small, and needs a way to renice the shell at every login |
| RAPL power limits raised (PL1 10 → 25 W, PL2 25 → 30 W) | sustained 7-Zip unchanged (9610 vs 9574 MIPS) | the CPU never hits its limits |
| `none` I/O scheduler | about the same as mq-deadline | no gain over item 5 |
| `vm.swappiness=180`, `vm.page-cluster=0` (zram-friendly) | low-memory test within noise | no gain |
| lz4 for zram | ratio 3.63 vs 3.8 (lzo-rle), decompression 504 vs 457 MB/s | no gain |
| Chromium Vulkan / Graphite / zero-copy / extra VA-API flags | same as item 2 alone | no gain on top of item 2 |
| Chromium `--num-raster-threads=4` | within noise, Autodarts scroll worse | no gain |
| Chromium `--enable-low-end-device-mode` | Autodarts reload long tasks +34 %, low-memory page load +65 % | worse |
| SUIT Keyboard swipe trail ("glide") off | swipe smoothness 100 → 78 % | worse |
| Background services masked (Evolution data server, fwupd, PackageKit, stratisd, dnf5daemon) beyond item 6 | low-memory test noisy, cold start not faster | only GNOME Software is worth it (item 6); SUIT already has switches for the rest |

## Follow-ups for SUIT

- **Key Preview cost** (`assets/osk_extension/keyboard.js` `_showPreview`): every key press calls `set_style()` on the bubble and its
  label (full CSS restyle of both) and every release starts an opacity ease. Together 13-15 ms shell CPU per key on this box (Key Preview off: 37 → 24 ms per key with the safe set).
  Set the styles only when the key size changes (they depend on the layout, not the key) and hide without easing.
- **Power Profile on .211**: SUIT reported the Power Profile as on, but `/etc/udev/rules.d/90-suit-gpu-clock.rules` was missing,
  so the GPU floor (item 3) was not active. Done: SUIT's check (`is_gpu_clock_floor_set`) now looks for the rule and the live value.
- **Items 2, 4 and 5**: built into SUIT as **System → Extras → Performance Tweaks** (`src/core/performance.rs`, one switch,
  marked recommended on a Wyse 5070): item 2 as a marker block in `/etc/chromium/chromium.conf`, item 4 as
  `suit-cpu-latency.service`, item 5 as `/etc/udev/rules.d/61-suit-io-scheduler.rules` plus the live scheduler switch.
  The tile asks for one browser restart while a running Chromium lacks the scale flag. Tested on .211: on, off and on
  again, then a reboot (power mode stayed Performance, all three parts active).
- **GNOME Software switch**: mark it recommended on low-spec PCs.
- **Warn on Balanced**: Balanced (Fedora's default) was by far the worst setting tested; SUIT could say so when it sees it.

## How it was measured

See `README.md` for every test. In short: a virtual USB touchscreen (uinput) taps and swipes, the kernel's vblank trace tells
when the result reached the screen; GTK, Chromium (CDP) and gnome-shell timings, `/proc` CPU and i915 GPU busy, PSI, turbostat.
The AutoGlow browser was stopped during tests (it would otherwise render Autodarts in the background).

Noise, from repeated control runs: touch → screen ±2 ms, OSK per-key CPU/GPU ±25 %, eMMC ±20 %, scroll flings and
Overview missed frames 0-5 between identical runs, low-memory test ±60 % (not usable for small effects). Gains above are
only claimed when they are well outside these ranges.
