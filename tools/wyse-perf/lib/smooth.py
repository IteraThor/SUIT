#!/usr/bin/python3 -I
"""UI smoothness from the vblank trace: Chromium touch scrolling (finger-tracking drags and flings) on a
card page, and the GNOME Overview opening/closing over the Chromium window. Missed = refreshes in which
the screen should have changed but did not."""
import os, random, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa


def burst(fl, t, quiet=120e6, limit=3e9):
    fr = fl.read(t, t + int(limit))
    keep, last = [], None
    for x in fr:
        if last is not None and x[0] - last > quiet:
            break
        keep.append(x)
        last = x[0]
    return keep


def merge(stats):
    fr = sum(s.get('frames', 0) for s in stats)
    vb = sum(s.get('vblanks', 0) for s in stats)
    mi = sum(s.get('missed', 0) for s in stats)
    return {'frames': fr, 'missed': mi, 'smooth_pct': round(100 * (vb - mi) / vb, 1) if vb else None,
            'worst_ms': max((s.get('worst_ms', 0) for s in stats), default=None)}


def main():
    inj, fl = Injector(), Flips()
    c = Chromium(f'file://{ROOT}/web/scroll.html')
    c.wait_for('document.readyState=="complete"')
    time.sleep(4)
    res = {}
    samp = Sampler().start()
    # finger-tracking drags: 500 px in 800 ms
    drags, starts = [], []
    for i in range(5):
        c.eval(f'scrollTo(0, {3000 + i * 1500})')
        time.sleep(0.8)
        t0, t1 = inj.drag(960, 900, 960, 400, 800, hz=120)
        fr = fl.read(t0 + int(80e6), t1)
        first = fl.first_after(t0 + int(10e6))
        drags.append(frame_stats(fr))
        time.sleep(1.5)
    res['drag'] = merge(drags)
    # flings: 600 px in 100 ms, released at speed
    flings, dur = [], []
    for i in range(6):
        c.eval(f'scrollTo(0, {2000 + i * 3000})')
        time.sleep(0.8)
        t0, t1 = inj.drag(960, 950, 960, 350, 100, hz=120)
        time.sleep(3.5)
        fr = burst(fl, t0)
        flings.append(frame_stats(fr))
        if fr:
            dur.append((fr[-1][0] - t1) / 1e6)
    res['fling'] = merge(flings)
    res['fling']['scroll_ms'] = summary(dur)
    res['scroll_sampler'] = samp.stop()
    # overview over the Chromium window
    ov = []
    samp = Sampler().start()
    for i in range(5):
        t = inj.key(125)
        time.sleep(1.3)
        ov.append(frame_stats(burst(fl, t)))
        t = inj.key(125)
        time.sleep(1.3)
        ov.append(frame_stats(burst(fl, t)))
    res['overview'] = merge(ov)
    res['overview_sampler'] = samp.stop()
    c.close()
    inj.close()
    fl.close()
    save('smooth', res)


if __name__ == "__main__":  # mempress imports burst/merge
    main()
