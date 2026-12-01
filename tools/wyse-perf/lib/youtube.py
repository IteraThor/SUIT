#!/usr/bin/python3 -I
"""YouTube in Chromium kiosk: a 1080p60 video in fullscreen; codec YouTube picked, decoder, dropped frames, CPU, GPU."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa

VID = os.environ.get('YT', 'LXb3EKWsInQ')
Q = os.environ.get('YTQ', 'hd1080')
SECS = float(os.environ.get('SECS', 20))
NOAV1_JS = r'''(() => {
  const bad = t => /av01|av1/i.test(t || '');
  for (const MS of [window.MediaSource, window.ManagedMediaSource]) if (MS) {
    const o = MS.isTypeSupported.bind(MS); MS.isTypeSupported = t => bad(t) ? false : o(t); }
  const cpt = HTMLMediaElement.prototype.canPlayType;
  HTMLMediaElement.prototype.canPlayType = function (t) { return bad(t) ? '' : cpt.call(this, t); };
  const mc = navigator.mediaCapabilities;
  if (mc) { const d = mc.decodingInfo.bind(mc);
    mc.decodingInfo = c => c && c.video && bad(c.video.contentType)
      ? Promise.resolve({supported: false, smooth: false, powerEfficient: false}) : d(c); }
})();'''
fl = Flips()
c = Chromium('about:blank', port=9337)
c.cdp.call('Media.enable')
if os.environ.get('NOAV1'):  # what a "no AV1" browser extension does: the page sees AV1 as unsupported -> VP9
    c.cdp.call('Page.addScriptToEvaluateOnNewDocument', {'source': NOAV1_JS})
c.cdp.call('Page.navigate', {'url': f'https://www.youtube.com/watch?v={VID}'})
time.sleep(4)
# EU consent page: reject everything non-essential
for _ in range(10):  # consent page or in-page dialog
    if c.eval('(b => b ? (b.click(), 1) : 0)([...document.querySelectorAll("button")].find(b => '
              '/^\\s*(Alle ablehnen|Reject all)\\s*$/i.test(b.textContent)))'):
        time.sleep(4)
        break
    time.sleep(1)
ok = c.wait_for('(p => p && p.getPlayerState && 1)(document.getElementById("movie_player"))', timeout=40)
c.eval(f'(p => {{p.mute(); p.setPlaybackQualityRange("{Q}","{Q}"); p.playVideo();}})(document.getElementById("movie_player"))')
time.sleep(1)
c.cdp.call('Input.dispatchKeyEvent', {'type': 'keyDown', 'key': 'f', 'code': 'KeyF', 'text': 'f', 'windowsVirtualKeyCode': 70})
c.cdp.call('Input.dispatchKeyEvent', {'type': 'keyUp', 'key': 'f', 'code': 'KeyF', 'windowsVirtualKeyCode': 70})
# wait for the main video (after any ad) to play a few seconds
c.wait_for('(p => !document.querySelector(".ad-showing") && p.getPlayerState() == 1 && p.getCurrentTime() > 3)'
           '(document.getElementById("movie_player"))', timeout=90, interval=1)
c.eval(f'document.getElementById("movie_player").setPlaybackQualityRange("{Q}","{Q}")')
time.sleep(4)
QJ = '(q => [q.totalVideoFrames, q.droppedVideoFrames])(document.querySelector("video").getVideoPlaybackQuality())'
q0 = c.eval(QJ)
t0 = time.monotonic_ns()
s = Sampler().start()
time.sleep(SECS)
st = s.stop()
t1 = time.monotonic_ns()
q1 = c.eval(QJ)
nerd = c.eval('(s => s && {codecs: s.codecs, res: s.resolution, vp: s.optimal_res, fmt: s.video_id_and_cpn})'
              '(document.getElementById("movie_player").getStatsForNerds())') or {}
c.cdp.drain(0.3)
props = {}
for ev in c.cdp.events:
    if ev['method'] == 'Media.playerPropertiesChanged':
        for p in ev['params']['properties']:
            props[p['name']] = p['value']
tot, drop = q1[0] - q0[0], q1[1] - q0[1]
c.close()
fl.close()
save('youtube', {'video': VID, 'quality': Q, 'codecs': nerd.get('codecs'), 'resolution': nerd.get('res'), 'frames': tot,
                 'dropped': drop, 'dropped_pct': round(100 * drop / tot, 1) if tot else None,
                 'screen_fps': round(len(fl.read(t0, t1)) / SECS, 1), 'decoder': props.get('kVideoDecoderName'),
                 'hw': props.get('kIsPlatformVideoDecoder'), 'cpu_pct': st['cpu_pct'], 'cpu_ms_s': st['cpu_ms_per_s'],
                 'gpu': st['gpu_pct']})
