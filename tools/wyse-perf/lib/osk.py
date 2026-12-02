#!/usr/bin/python3 -I
"""SUIT Keyboard (osk@suit, floating) on a GTK4 entry:
open: tap entry -> first frame / animation done; typing: key down -> first frame (key feedback),
key up -> character on screen; gnome-shell CPU+GPU per key; swipe smoothness; hide."""
import json, os, random, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa

KEYS = {c: (1025 + 66.4 * i, 467) for i, c in enumerate('qwertyuiop')}
KEYS.update({c: (1057 + 66.4 * i, 549) for i, c in enumerate('asdfghjkl')})
KEYS.update({c: (1124 + 66.4 * i, 631) for i, c in enumerate('zxcvbnm')})
KEYS[' '] = (1356, 712)
if os.environ.get('OSK_KEYS') == 'docked-1080':  # EliteDesk: docked keyboard (height 105 %), English, 1920x1080
    KEYS = {c: (195 + 169.9 * i, 799) for i, c in enumerate('qwertyuiop')}
    KEYS.update({c: (280 + 170 * i, 876) for i, c in enumerate('asdfghjkl')})
    KEYS.update({c: (450 + 169.8 * i, 953) for i, c in enumerate('zxcvbnm')})
    KEYS[' '] = (1044, 1030)
ENTRY, HIDE = (1000, 105), (150, 105)
TEXT = os.environ.get('TEXT', 'the quick brown fox jumps over the lazy dog ') * 2
out = '/tmp/wyseperf-osk.jsonl'
inj, fl = Injector(), Flips()
start_load()
probe = subprocess.Popen(['python3', '-I', f'{HERE}/probe.py', 'text', out], env=ENV)
time.sleep(4)
shell = shell_pid()
res = {}


def burst_end(t, quiet=150e6, limit=2e9):
    """Last frame of the burst of frames that started after t (ends at the first 150 ms without frames)."""
    fr = fl.read(t, t + int(limit))
    last = None
    for ft, n in fr:
        if last is not None and ft - last > quiet:
            break
        last = ft
    return last, [x for x in fr if last and x[0] <= last]


# open / hide x5
opens, opened, hides = [], [], []
for i in range(6):
    t = inj.tap(*ENTRY, 50)
    time.sleep(1.2)
    f = fl.first_after(t)
    end, frames = burst_end(t)
    if i:
        opens.append((f - t) / 1e6 if f else None)
        opened.append(((end - t) / 1e6, frame_stats(frames)))
    t = inj.tap(*HIDE, 50)
    time.sleep(1.2)
    end, _ = burst_end(t)
    if i and end:
        hides.append((end - t) / 1e6)
res['open_first_frame_ms'] = summary([x for x in opens if x])
res['open_done_ms'] = summary([x[0] for x in opened])
res['open_missed_frames'] = sum(x[1].get('missed', 0) for x in opened)
res['hide_done_ms'] = summary(hides)
# typing
inj.tap(*ENTRY, 50)
time.sleep(1.5)
lines0 = sum(1 for _ in open(out))
c0, g0 = proc_ticks(shell), proc_gpu_ms(shell)
samp = Sampler().start()
downs, ups = [], []
random.seed(3)
for ch in TEXT:
    x, y = KEYS[ch]
    td, tu = inj.cmd('tap', x + random.uniform(-12, 12), y + random.uniform(-12, 12), random.randint(45, 80))
    downs.append(td)
    ups.append(tu)
    time.sleep(random.uniform(0.12, 0.28))
time.sleep(1)
st = samp.stop()
n = len(TEXT)
res['shell_cpu_ms_per_key'] = round((proc_ticks(shell) - c0) / n, 1)
res['shell_gpu_ms_per_key'] = round((proc_gpu_ms(shell) - g0) / n, 2)
recs = [json.loads(l) for l in open(out)][lines0:]
feedback, commit = [], []
for td, tu in zip(downs, ups):
    f = fl.first_after(td, 0.3e9)
    if f:
        feedback.append((f - td) / 1e6)
for r in recs:
    tu = max((u for u in ups if u < r['recv']), default=None)
    if tu and r.get('present') and r['recv'] - tu < 400e6:
        commit.append((r['present'] - tu) / 1e6)
res['key_feedback_ms'] = summary(feedback)
res['key_to_text_on_screen_ms'] = summary(commit)
res['chars_typed'] = len(recs)
res['typing_sampler'] = st
# swipe: a gesture over h-e-l-l-o, 700 ms
swipes = []
for i in range(4):
    pts = [KEYS[c] for c in 'hello']
    t0 = inj.cmd('down', *pts[0])[0]
    for (xa, ya), (xb, yb) in zip(pts, pts[1:]):
        for k in range(1, 21):
            time.sleep(0.175 / 20)
            inj.cmd('move', xa + (xb - xa) * k / 20, ya + (yb - ya) * k / 20)
    t1 = inj.cmd('up')[0]
    swipes.append(frame_stats(fl.read(t0, t1)))
    time.sleep(1)
res['swipe'] = {'missed_frames': sum(s.get('missed', 0) for s in swipes), 'smooth_pct': round(sum(s.get('smooth_pct') or 0 for s in swipes) / len(swipes), 1),
                'worst_ms': max(s.get('worst_ms', 0) for s in swipes)}
inj.tap(*HIDE, 50)
time.sleep(1)
probe.terminate()
probe.wait(5)
inj.close()
fl.close()
save('osk', res)
