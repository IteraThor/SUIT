#!/usr/bin/python3 -I
"""Video playback in Chromium (kiosk, fullscreen 1920x1200): dropped frames, decoder (hardware or not), CPU, GPU."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa

FILES = os.environ.get('VIDEOS', 'h264_1080p60.mp4 vp9_1080p60.webm av1_1080p60.webm av1_1080p30.webm').split()
SECS = float(os.environ.get('SECS', 15))
fl = Flips()
c = Chromium('about:blank')
c.cdp.call('Media.enable')
res = {}
for name in FILES:
    c.cdp.events.clear()
    c.cdp.call('Page.navigate', {'url': f'file://{ROOT}/videos/{name}'.replace('/videos/', '/web/video.html?src=../videos/') if False else
                                 f'file://{ROOT}/web/video.html?src=../videos/{name}'})
    if not c.wait_for('document.getElementById("v") && document.getElementById("v").currentTime > 1.5', timeout=20):
        res[name] = {'error': 'did not play'}
        continue
    q0 = c.eval('(q => [q.totalVideoFrames, q.droppedVideoFrames])(document.getElementById("v").getVideoPlaybackQuality())')
    t0 = time.monotonic_ns()
    s = Sampler().start()
    time.sleep(SECS)
    st = s.stop()
    t1 = time.monotonic_ns()
    q1 = c.eval('(q => [q.totalVideoFrames, q.droppedVideoFrames])(document.getElementById("v").getVideoPlaybackQuality())')
    c.cdp.drain(0.3)
    props = {}
    for ev in c.cdp.events:
        if ev['method'] == 'Media.playerPropertiesChanged':
            for p in ev['params']['properties']:
                props[p['name']] = p['value']
    fr = fl.read(t0, t1)
    tot, drop = q1[0] - q0[0], q1[1] - q0[1]
    res[name] = {'frames': tot, 'dropped': drop, 'dropped_pct': round(100 * drop / tot, 1) if tot else None,
                 'screen_fps': round(len(fr) / (SECS), 1), 'decoder': props.get('kVideoDecoderName'),
                 'hw': props.get('kIsPlatformVideoDecoder'), 'cpu_pct': st['cpu_pct'],
                 'chromium_cpu_ms_s': st['cpu_ms_per_s'].get('chromium'), 'shell_cpu_ms_s': st['cpu_ms_per_s'].get('gnome-shell'),
                 'gpu': st['gpu_pct']}
c.close()
fl.close()
save('video', res)
