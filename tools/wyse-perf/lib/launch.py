#!/usr/bin/python3 -I
"""Chromium start: exec -> first contentful paint of a local page, cold (page cache dropped) and warm."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa

FCP = ("(()=>{const e=performance.getEntriesByName('first-contentful-paint')[0];"
       "return e ? performance.timeOrigin + e.startTime : 0})()")


def once(cold):
    if cold:
        drop_caches()
        time.sleep(2)
    c = Chromium(f'file://{ROOT}/web/launch.html', port=9335)
    fcp = c.wait_for(FCP, timeout=60, interval=0.05)
    off = time.time_ns() - time.monotonic_ns()
    dt = (fcp * 1e6 - off - c.t_exec * 1e9) / 1e6 if fcp else None
    time.sleep(2)
    c.close()
    time.sleep(2)
    return dt


once(False)  # make sure the profile exists
res = {'cold_ms': summary([once(True) for _ in range(3)], 1, 0), 'warm_ms': summary([once(False) for _ in range(3)], 1, 0)}
save('launch', res)
