#!/usr/bin/python3 -I
"""Low memory: a memory hog leaves ~250 MB available, then Chromium scrolling and page loads plus GTK touch
latency are measured while the system swaps (zram). Reports swap traffic and memory pressure stall time (PSI)."""
import mmap, os, random, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa
from smooth import burst, merge  # noqa

TARGET_MB = int(os.environ.get('MEM_LEFT', 250))


def psi():
    d = {}
    for line in open('/proc/pressure/memory'):
        k, *kv = line.split()
        d[k] = int(dict(x.split('=') for x in kv)['total'])
    return d


inj, fl = Injector(), Flips()
c = Chromium(f'file://{ROOT}/web/scroll.html')
c.wait_for('document.readyState=="complete"')
time.sleep(3)
# hog: 1/4 random (incompressible), 3/4 a repeated text pattern (compresses well), like real app memory
chunks = []
pattern = (b'Autodarts SUIT Wyse 5070 ' * 2100000)[:48 << 20]
random.seed(5)
while meminfo()['MemAvailable'] // 1024 > TARGET_MB + 64:
    m = mmap.mmap(-1, 64 << 20)
    m[:16 << 20] = os.urandom(16 << 20)
    m[16 << 20:] = pattern
    chunks.append(m)
hog_mb = len(chunks) * 64
time.sleep(3)
p0, s = psi(), Sampler().start()
t_start = time.monotonic()
# page loads (navigate away and back = renderer has to page memory back in)
loads = []
for i in range(4):
    t = time.monotonic()
    c.cdp.call('Page.navigate', {'url': f'file://{ROOT}/web/{"launch" if i % 2 == 0 else "scroll"}.html'})
    c.wait_for('document.readyState=="complete"', timeout=60, interval=0.05)
    loads.append((time.monotonic() - t) * 1000)
    time.sleep(1)
flings = []
for i in range(4):
    c.eval(f'scrollTo(0, {2000 + i * 3000})')
    time.sleep(0.8)
    t0, _ = inj.drag(960, 950, 960, 350, 100)
    time.sleep(3)
    flings.append(frame_stats(burst(fl, t0)))
st = s.stop()
p1 = psi()
dt = time.monotonic() - t_start
del chunks
c.close()
inj.close()
fl.close()
save('mempress', {'hog_mb': hog_mb, 'page_load_ms': summary(loads, 1, 0), 'fling': merge(flings),
                  'psi_some_pct': round((p1['some'] - p0['some']) / 1e4 / dt, 1), 'psi_full_pct': round((p1['full'] - p0['full']) / 1e4 / dt, 1),
                  'swap_in_mb': round(st['swap_in_pages'] * 4 / 1024), 'swap_out_mb': round(st['swap_out_pages'] * 4 / 1024),
                  'majflt': st['majflt'], 'cpu_pct': st['cpu_pct']})
