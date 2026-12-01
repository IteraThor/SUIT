#!/usr/bin/python3 -I
"""Idle desktop for 60 s (no test app open): background CPU, wake-ups, memory - what steals time from the user."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa


def irqs():
    return sum(int(x) for line in open('/proc/interrupts').readlines()[1:] for x in line.split()[1:5] if x.isdigit())


def ctx():
    return next(int(l.split()[1]) for l in open('/proc/stat') if l.startswith('ctxt'))


time.sleep(5)
i0, c0 = irqs(), ctx()
s = Sampler().start()
time.sleep(60)
st = s.stop()
m = meminfo()
save('idle', {'cpu_pct': st['cpu_pct'], 'top_ms_per_s': st['top'], 'irq_per_s': round((irqs() - i0) / 60),
              'ctxsw_per_s': round((ctx() - c0) / 60), 'mem_avail_mb': m['MemAvailable'] // 1024,
              'mem_used_mb': (m['MemTotal'] - m['MemAvailable']) // 1024, 'swap_used_mb': (m['SwapTotal'] - m['SwapFree']) // 1024})
