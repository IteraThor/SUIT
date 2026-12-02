#!/usr/bin/python3 -I
"""Speedometer 3.1 (web app responsiveness) and MotionMark 1.3 (graphics) from browserbench.org."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa

WHICH = os.environ.get('BENCH', 'speedometer motionmark').split()
res = {}
c = Chromium('about:blank', port=9336)
if 'speedometer' in WHICH:
    c.cdp.call('Page.navigate', {'url': 'https://browserbench.org/Speedometer3.1/?iterationCount=' + os.environ.get('SP_ITER', '5')})
    c.wait_for('document.querySelector(".start-tests-button")', timeout=60)
    time.sleep(2)
    t = time.time()
    c.eval('document.querySelector(".start-tests-button").click()')
    v = c.wait_for('(e => e && e.offsetParent && parseFloat(e.textContent))(document.querySelector("#result-number"))', timeout=1800, interval=5)
    res['speedometer'] = v
    res['speedometer_secs'] = round(time.time() - t)
if 'motionmark' in WHICH:
    c.cdp.call('Page.navigate', {'url': 'https://browserbench.org/MotionMark1.3/'})
    c.wait_for('window.benchmarkController', timeout=60)
    time.sleep(2)
    t = time.time()
    c.eval('benchmarkController.startBenchmark()')
    v = c.wait_for('(e => e && e.offsetParent && parseFloat(e.textContent))(document.querySelector("#results-score .score, .score"))',
                   timeout=1800, interval=5)
    res['motionmark'] = v
    res['motionmark_detail'] = c.eval('Array.from(document.querySelectorAll("#results-tables tr, #results tr")).map(r=>r.innerText.replace(/\\s+/g," ")).slice(0,12)')
    res['motionmark_secs'] = round(time.time() - t)
c.close()
save('webbench', res)
