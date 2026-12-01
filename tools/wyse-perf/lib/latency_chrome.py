#!/usr/bin/python3 -I
"""Touch -> screen latency in Chromium (kiosk, Wayland): 60 taps on a page that recolours itself on pointerdown.
inject->JS handler (from the page's clock) and inject->first new frame on screen (vblank trace)."""
import json, os, random, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa

N = int(os.environ.get('N', 60))
inj, fl = Injector(), Flips()
start_load()
c = Chromium(f'file://{ROOT}/web/latency.html')
c.wait_for('document.readyState=="complete"')
time.sleep(4)
random.seed(2)
for _ in range(3):
    inj.tap(960, 600, 40)
    time.sleep(0.6)
c.eval('log.length=0')
time.sleep(1)
samp = Sampler().start()
taps = []
for i in range(N):
    taps.append(inj.tap(random.uniform(300, 1600), random.uniform(300, 900), 40))
    time.sleep(random.uniform(0.35, 0.75))
time.sleep(1)
st = samp.stop()
log = c.eval('JSON.stringify(log)')
origin = c.eval('performance.timeOrigin')
off = time.time_ns() - time.monotonic_ns()
log = json.loads(log)
handler, flip = [], []
for t0, r in zip(taps, log):
    h = (origin + r['h']) * 1e6 - off
    if 0 < h - t0 < 500e6:
        handler.append((h - t0) / 1e6)
        f = fl.first_after(int(h))
        if f:
            flip.append((f - t0) / 1e6)
c.close()
inj.close()
fl.close()
save('latency_chrome', {'taps': N, 'events': len(log), 'to_handler_ms': summary(handler), 'to_first_flip_ms': summary(flip),
                        'sampler': st})
