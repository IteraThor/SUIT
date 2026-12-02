#!/usr/bin/python3
"""Same look with --force-device-scale-factor? Opens a test page in kiosk Chromium (through /usr/bin/chromium-browser,
so /etc/chromium/chromium.conf applies) and reports the scale, viewport, window size and a screenshot.
Usage: scalecheck.py OUT_PREFIX   -> OUT_PREFIX.json, OUT_PREFIX.png"""
import base64, json, os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from common import Chromium

PAGE = ('data:text/html,<html><body style="margin:0;font:16px sans-serif">'
        '<div style="position:fixed;inset:0;border:4px solid red;box-sizing:border-box"></div>'
        '<h1 style="margin:40px">Autodarts SUIT 1234567890</h1>'
        '<p style="margin:40px;width:600px">The quick brown fox jumps over the lazy dog. Button below is 200x60 CSS px.</p>'
        '<button style="margin:40px;width:200px;height:60px;font-size:20px">Start game</button></body></html>')
out = sys.argv[1]
c = Chromium(PAGE, port=9341)
try:
    time.sleep(4)
    info = c.eval('JSON.stringify({dpr: devicePixelRatio, inner: [innerWidth, innerHeight], outer: [outerWidth, outerHeight],'
                  ' screen: [screen.width, screen.height], vv: [visualViewport.width, visualViewport.height],'
                  ' font: getComputedStyle(document.body).fontSize, h1: document.querySelector("h1").getBoundingClientRect().height})')
    info = json.loads(info)
    with open(f'/proc/{c.p.pid}/cmdline', 'rb') as f:
        info['flags'] = [a for a in f.read().decode().split('\0') if 'scale' in a]
    shot = c.cdp.call('Page.captureScreenshot', {'format': 'png'})
    open(out + '.png', 'wb').write(base64.b64decode(shot['data']))
    json.dump(info, open(out + '.json', 'w'), indent=1)
    print(json.dumps(info))
finally:
    c.close()
