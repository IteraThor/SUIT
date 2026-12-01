#!/usr/bin/python3 -I
"""compare.py RESULTS_DIR LABEL_A LABEL_B [...]: key metrics side by side (first label = reference)."""
import json, os, sys

JSON = '--json' in sys.argv
args = [a for a in sys.argv[1:] if a != '--json']
D, labels = args[0], args[1:]
# (title, file, path, better: 'low'|'high')
M = [
    ('CPU 7-Zip 1 thread (MIPS)', 'raw', '7z_1t_mips', 'high'),
    ('CPU 7-Zip 4 threads (MIPS)', 'raw', '7z_4t_mips', 'high'),
    ('CPU 7-Zip 4 threads, 60 s sustained', 'raw', '7z_4t_sustained_mips', 'high'),
    ('Memory copy (GB/s)', 'raw', 'mem.copy_gbs', 'high'),
    ('Memory latency (ns)', 'raw', 'mem.latency_ns', 'low'),
    ('Wake-up timer p50 (us)', 'raw', 'wake_timer_us.p50', 'low'),
    ('Wake-up timer p99 (us)', 'raw', 'wake_timer_us.p99', 'low'),
    ('Wake-up thread p50 (us)', 'raw', 'wake_pipe_us.p50', 'low'),
    ('Wake-up thread p99 (us)', 'raw', 'wake_pipe_us.p99', 'low'),
    ('Wake-up thread under load p99 (us)', 'raw', 'wake_pipe_load4_us.p99', 'low'),
    ('eMMC sequential read (MB/s)', 'raw', 'emmc_seq_read_mbs', 'high'),
    ('eMMC 4k random read p50 (us)', 'raw', 'emmc_rand4k_read_us.p50', 'low'),
    ('eMMC fsync p50 (ms)', 'raw', 'emmc_fsync_ms.p50', 'low'),
    ('Touch->screen GTK mean (ms)', 'latency_gtk', 'to_first_flip_ms.mean', 'low'),
    ('Touch->screen GTK p90 (ms)', 'latency_gtk', 'to_first_flip_ms.p90', 'low'),
    ('Touch->app event GTK mean (ms)', 'latency_gtk', 'to_app_ms.mean', 'low'),
    ('Touch->screen Chromium mean (ms)', 'latency_chrome', 'to_first_flip_ms.mean', 'low'),
    ('Touch->screen Chromium p90 (ms)', 'latency_chrome', 'to_first_flip_ms.p90', 'low'),
    ('Touch->JS handler Chromium mean (ms)', 'latency_chrome', 'to_handler_ms.mean', 'low'),
    ('Under load: touch->screen GTK mean (ms)', 'latency_gtk_load3', 'to_first_flip_ms.mean', 'low'),
    ('Under load: touch->screen GTK p90 (ms)', 'latency_gtk_load3', 'to_first_flip_ms.p90', 'low'),
    ('Under load: touch->screen Chromium mean (ms)', 'latency_chrome_load3', 'to_first_flip_ms.mean', 'low'),
    ('Under load: OSK key->char mean (ms)', 'osk_load3', 'key_to_text_on_screen_ms.mean', 'low'),
    ('Under load: OSK key->char p90 (ms)', 'osk_load3', 'key_to_text_on_screen_ms.p90', 'low'),
    ('OSK open: first frame (ms)', 'osk', 'open_first_frame_ms.mean', 'low'),
    ('OSK open: fully shown (ms)', 'osk', 'open_done_ms.mean', 'low'),
    ('OSK open: missed frames (5 opens)', 'osk', 'open_missed_frames', 'low'),
    ('OSK key press feedback mean (ms)', 'osk', 'key_feedback_ms.mean', 'low'),
    ('OSK key -> char on screen mean (ms)', 'osk', 'key_to_text_on_screen_ms.mean', 'low'),
    ('OSK key -> char on screen p90 (ms)', 'osk', 'key_to_text_on_screen_ms.p90', 'low'),
    ('OSK gnome-shell CPU per key (ms)', 'osk', 'shell_cpu_ms_per_key', 'low'),
    ('OSK gnome-shell GPU per key (ms)', 'osk', 'shell_gpu_ms_per_key', 'low'),
    ('OSK swipe smoothness (%)', 'osk', 'swipe.smooth_pct', 'high'),
    ('Scroll drag smoothness (%)', 'smooth', 'drag.smooth_pct', 'high'),
    ('Scroll fling missed frames (6 flings)', 'smooth', 'fling.missed', 'low'),
    ('Scroll fling worst frame (ms)', 'smooth', 'fling.worst_ms', 'low'),
    ('Scrolling CPU busy (%)', 'smooth', 'scroll_sampler.cpu_pct', 'low'),
    ('Scrolling GPU busy (%)', 'smooth', 'scroll_sampler.gpu_pct.render', 'low'),
    ('Overview missed frames (10 anims)', 'smooth', 'overview.missed', 'low'),
    ('Overview worst frame (ms)', 'smooth', 'overview.worst_ms', 'low'),
    ('Video H.264 1080p60 dropped (%)', 'video', 'h264_1080p60.mp4.dropped_pct', 'low'),
    ('Video H.264 1080p60 CPU (%)', 'video', 'h264_1080p60.mp4.cpu_pct', 'low'),
    ('Video VP9 1080p60 dropped (%)', 'video', 'vp9_1080p60.webm.dropped_pct', 'low'),
    ('Video VP9 1080p60 CPU (%)', 'video', 'vp9_1080p60.webm.cpu_pct', 'low'),
    ('Video VP9 1080p60 GPU render (%)', 'video', 'vp9_1080p60.webm.gpu.render', 'low'),
    ('Video AV1 1080p60 dropped (%)', 'video', 'av1_1080p60.webm.dropped_pct', 'low'),
    ('Video AV1 1080p60 CPU (%)', 'video', 'av1_1080p60.webm.cpu_pct', 'low'),
    ('Video AV1 1080p30 CPU (%)', 'video', 'av1_1080p30.webm.cpu_pct', 'low'),
    ('YouTube codec', 'youtube', 'codecs', None),
    ('YouTube 1080p60 dropped (%)', 'youtube', 'dropped_pct', 'low'),
    ('YouTube 1080p60 CPU (%)', 'youtube', 'cpu_pct', 'low'),
    ('YouTube 1080p60 GPU render (%)', 'youtube', 'gpu.render', 'low'),
    ('Autodarts first load LCP (ms)', 'autodarts', 'first_load.lcp', 'low'),
    ('Autodarts reload LCP (ms)', 'autodarts', 'reload.lcp', 'low'),
    ('Autodarts reload long tasks (ms)', 'autodarts', 'reload.longtask_ms', 'low'),
    ('Autodarts idle CPU (%)', 'autodarts', 'idle.cpu_pct', 'low'),
    ('Autodarts idle GPU (%)', 'autodarts', 'idle.gpu_pct.render', 'low'),
    ('Autodarts scroll missed frames', 'autodarts', 'fling.missed', 'low'),
    ('Low memory: page load (ms)', 'mempress', 'page_load_ms.mean', 'low'),
    ('Low memory: fling missed frames', 'mempress', 'fling.missed', 'low'),
    ('Low memory: memory stall (PSI some %)', 'mempress', 'psi_some_pct', 'low'),
    ('Low memory: swapped in (MB)', 'mempress', 'swap_in_mb', 'low'),
    ('Chromium cold start to first paint (ms)', 'launch', 'cold_ms.mean', 'low'),
    ('Chromium warm start to first paint (ms)', 'launch', 'warm_ms.mean', 'low'),
    ('Speedometer 3.1 (score)', 'webbench', 'speedometer', 'high'),
    ('MotionMark 1.3 (score)', 'webbench', 'motionmark', 'high'),
]


def get(label, f, path):
    p = os.path.join(D, label, f + '.json')
    try:
        v = json.load(open(p))
    except (OSError, ValueError):
        return None
    for k in path.split('.') if not path.startswith(('h264', 'vp9', 'av1')) else _split(path):
        if not isinstance(v, dict) or k not in v:
            return None
        v = v[k]
    return v


def _split(path):
    a = path.split('.')
    return ['.'.join(a[:2])] + a[2:]


if JSON:
    out = []
    for title, f, path, better in M:
        vals = [get(l, f, path) for l in labels]
        if any(v is not None for v in vals):
            out.append({'metric': title, 'better': better, 'values': dict(zip(labels, vals))})
    print(json.dumps(out, indent=1))
    sys.exit()
w = max(len(m[0]) for m in M)
print(f'{"metric":<{w}} ' + ' '.join(f'{l[:16]:>16}' for l in labels))
for title, f, path, better in M:
    vals = [get(l, f, path) for l in labels]
    if all(v is None for v in vals):
        continue
    ref = vals[0]
    cells = []
    for i, v in enumerate(vals):
        if v is None:
            cells.append(f'{"-":>16}')
        elif isinstance(v, (int, float)) and i and isinstance(ref, (int, float)) and ref:
            d = 100 * (v - ref) / abs(ref)
            good = (d < 0) == (better == 'low') if abs(d) >= 0.5 else None
            mark = '' if good is None else ('+' if good else '-')
            cells.append(f'{v:>9g} {d:+4.0f}%{mark}'.rjust(16))
        else:
            cells.append(f'{str(v)[:16]:>16}')
    print(f'{title:<{w}} ' + ' '.join(cells))
