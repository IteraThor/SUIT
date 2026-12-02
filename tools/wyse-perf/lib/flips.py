#!/usr/bin/python3 -I
"""Root helper: logs every page flip of the display (i915 drm_vblank_event) as
'MONOTONIC_SECONDS FRAME' lines into OUTFILE until killed (the
vblank timestamp at which each new frame started scanning out). Uses its own tracefs instance."""
import os, re, signal, sys

T = '/sys/kernel/tracing/instances/wyseperf'
if not os.path.isdir(T):
    os.mkdir(T)


def w(p, v):
    with open(f'{T}/{p}', 'w') as f:
        f.write(v)


def stop(*_):
    try:
        w('events/drm/drm_vblank_event/enable', '0')
        w('tracing_on', '0')
    finally:
        os._exit(0)


signal.signal(signal.SIGTERM, stop)
signal.signal(signal.SIGINT, stop)
w('tracing_on', '0')
w('trace_clock', 'mono')
w('buffer_size_kb', '2048')
w('trace', '')
w('events/drm/drm_vblank_event/enable', '1')
w('tracing_on', '1')
# FLIPS_CRTC: only this display pipe (0 = A) when more than one screen is active; default all
rx = re.compile(r'drm_vblank_event: crtc=' + os.environ.get('FLIPS_CRTC', r'\d+') + r', seq=(\d+), time=(\d+)')
out = open(sys.argv[1], 'w', buffering=1)
print('ready', flush=True)
with open(f'{T}/trace_pipe') as f:
    for line in f:
        m = rx.search(line)
        if m:
            out.write(f'{int(m.group(2)) / 1e9:.6f} {m.group(1)}\n')
