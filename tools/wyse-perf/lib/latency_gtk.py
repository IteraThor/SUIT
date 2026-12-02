#!/usr/bin/python3 -I
"""Touch -> screen latency on a native GTK4 window: 60 taps through a virtual touchscreen.
Reports inject->app event, inject->presented (GTK's own presentation time) and inject->first flip."""
import json, os, random, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa

N = int(os.environ.get('N', 60))
out = '/tmp/wyseperf-probe.jsonl'
inj, fl = Injector(), Flips()
start_load()
probe = subprocess.Popen(['python3', '-I', f'{HERE}/probe.py', 'tap', out], env=ENV)
time.sleep(4)
shell = shell_pid()
random.seed(1)
for _ in range(3):  # warm-up (cursor hide, first-touch setup)
    inj.tap(960, 600, 40)
    time.sleep(0.5)
time.sleep(1)
open(out, 'w').close() if False else None
lines_before = sum(1 for _ in open(out))
c0, g0 = proc_ticks(shell), proc_gpu_ms(shell)
samp = Sampler().start()
taps = []
for i in range(N):
    x, y = random.uniform(300, 1600), random.uniform(300, 900)
    taps.append(inj.tap(x, y, 40))
    time.sleep(random.uniform(0.35, 0.75))
time.sleep(1)
st = samp.stop()
shell_cpu, shell_gpu = proc_ticks(shell) - c0, proc_gpu_ms(shell) - g0
recs = [json.loads(l) for l in open(out)][lines_before:]
probe.terminate()
probe.wait(5)
recv, pres, flip = [], [], []
for t0, r in zip(taps, recs):
    if not (0 < r['recv'] - t0 < 300e6):
        continue
    recv.append((r['recv'] - t0) / 1e6)
    if r.get('present'):
        pres.append((r['present'] - t0) / 1e6)
    f = fl.first_after(t0)
    if f:
        flip.append((f - t0) / 1e6)
inj.close()
fl.close()
save('latency_gtk', {'taps': N, 'matched': len(recv), 'to_app_ms': summary(recv, 1, 2), 'to_present_ms': summary(pres),
                     'to_first_flip_ms': summary(flip), 'shell_cpu_ms_per_tap': round(shell_cpu / N, 1),
                     'shell_gpu_ms_per_tap': round(shell_gpu / N, 2), 'sampler': st})
