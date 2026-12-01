# Wyse 5070 performance harness

Benchmarks for the "Performance tweaks Wyse 5070" study (Celeron J4105, UHD 600, 4 GB single-channel DDR4,
eMMC, Fedora 45, GNOME 51 on Wayland, 1920x1200 touchscreen). Runs on the device itself:

    rsync -a --exclude results tools/wyse-perf/ wyse:wyse-perf/
    ssh wyse '~/wyse-perf/run.sh LABEL [TEST...]'      # results in ~/wyse-perf/results/LABEL/*.json
    ssh wyse '~/wyse-perf/compare.py ~/wyse-perf/results baseline LABEL'

Needs passwordless `sudo -n` (uinput, tracefs, sysfs), python3-evdev, GTK 4 + PyGObject, Chromium, 7z,
turbostat. Test videos go to `videos/` (made with ffmpeg on another PC, see the report).

## How things are measured

- **Touch -> screen**: a virtual USB touchscreen (uinput, `lib/inject.py`) taps; the kernel's
  `drm_vblank_event` trace (`lib/flips.py`) gives the vblank at which each new frame reached the screen.
  Latency = first new frame after the tap. Checked against GTK's own presentation timestamps (identical).
  The USB touch controller itself (a few ms) is not included.
- **GTK app** (`latency_gtk`): fullscreen GTK 4 window that changes colour on touch.
- **Chromium** (`latency_chrome`): kiosk Chromium page that changes colour on `pointerdown`.
- **OSK** (`osk`): the SUIT Keyboard on a GTK entry. Open/hide timing, key press feedback
  (first frame after the key goes down), key -> character on screen (from key up), gnome-shell CPU and GPU per key, swipe smoothness.
- **Smoothness** (`smooth`): touch drags and flings on a card page with images in Chromium, Overview over Chromium.
  "Missed" counts refreshes where the screen should have changed but did not.
- **Video** (`video`): 1080p60 H.264/VP9/AV1 and 1080p30 AV1 files in Chromium: dropped frames, decoder, CPU, GPU.
- **YouTube** (`youtube`): a 1080p60 video fullscreen (consent dialog: "Alle ablehnen").
- **Autodarts** (`autodarts`): play.autodarts.com in the logged-in profile: page load, idle cost, scrolling.
- **Launch** (`launch`): Chromium exec -> first contentful paint, cold (page cache dropped) and warm.
- **Low memory** (`mempress`): a memory hog leaves ~250 MB free, then page loads and flings in Chromium.
- **Raw** (`raw`): 7-Zip single/multi thread, 60 s sustained with turbostat, memory bandwidth/latency,
  wake-up latency (`c/wakelat`), eMMC sequential/random/fsync.
- `*_load3` variants run with three 7-Zip threads in the background.
- **Web** (`webbench`): Speedometer 3.1 and MotionMark 1.3 from browserbench.org.

`tweak.sh NAME on|off` applies/undoes one runtime tweak; `study.sh` runs each tweak alone with the tests it can affect.

## Scripts

| Script | Runs on | What it does |
|---|---|---|
| `run.sh LABEL TEST...` | device | runs tests into `results/LABEL/` (`QUICK=1` for shorter runs, `TEST_loadN` with N busy cores) |
| `tweak.sh NAME on\|off` | device | applies / undoes one runtime tweak, logs to `tweaks.log`, old values in `saved/` |
| `study.sh`, `study2.sh` | device | each tweak alone with the tests it can affect, between control runs |
| `shellenv.sh NAME on\|off` | device | gnome-shell environment drop-in (Mutter/Mesa variables), needs a reboot |
| `rounds.sh USER@HOST` | other PC | reboot rounds: shell env drop-ins and kernel arguments, one at a time, cleaned up after |
| `final.sh USER@HOST` | other PC | zram compressor test, `ship/apply.sh`, reboot, full suite, optional extras on top |
| `post.sh`, `post2.sh` | device | Balanced power mode checks, GNOME Software memory, scale-fix screenshots (`lib/scalecheck.py`) |
| `compare.py DIR LABEL...` | anywhere | table of metrics across result labels (copy `results/` with rsync to compare off the device) |
| `ship/apply.sh`, `ship/undo.sh` | device | the safe set (see `REPORT.md`) |

Results and the tweak list: `REPORT.md`. Every change made on the test device: `CHANGES.md`.
