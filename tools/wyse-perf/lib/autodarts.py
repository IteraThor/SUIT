#!/usr/bin/python3 -I
"""The real thing: play.autodarts.com in the logged-in profile. Page loads (FCP, LCP, long tasks),
idle cost of the start page, touch scrolling on it."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa
from smooth import burst, merge  # noqa

PROFILE = os.path.expanduser(os.environ.get('AD_PROFILE', '~/.autoglow-browser'))
URL = 'https://play.autodarts.com/'
OBS = ("window.__lt=[];window.__lcp=0;"
       "new PerformanceObserver(l=>{for(const e of l.getEntries())__lt.push(e.duration)}).observe({type:'longtask',buffered:true});"
       "new PerformanceObserver(l=>{for(const e of l.getEntries())__lcp=e.startTime}).observe({type:'largest-contentful-paint',buffered:true});")
MET = ("(()=>{const n=performance.getEntriesByType('navigation')[0]||{};const f=performance.getEntriesByName('first-contentful-paint')[0];"
       "return {dcl:Math.round(n.domContentLoadedEventEnd||0),load:Math.round(n.loadEventEnd||0),fcp:f?Math.round(f.startTime):null,"
       "lcp:Math.round(__lcp),longtasks:__lt.length,tbt:Math.round(__lt.reduce((a,d)=>a+Math.max(0,d-50),0)),"
       "longtask_ms:Math.round(__lt.reduce((a,d)=>a+d,0))}})()")
fl = Flips()
inj = Injector()
c = Chromium('about:blank', profile=PROFILE, port=9334)
c.cdp.call('Page.enable')
c.cdp.call('Page.addScriptToEvaluateOnNewDocument', {'source': OBS})
loads = []
for i in range(4):
    c.cdp.call('Page.navigate', {'url': URL})
    time.sleep(1)
    c.wait_for('document.readyState=="complete"', timeout=60)
    time.sleep(7)
    loads.append(c.eval(MET))
res = {'first_load': loads[0], 'reload': {k: sorted(l[k] for l in loads[1:])[1] for k in loads[1]}}
time.sleep(3)
s = Sampler().start()
t0 = time.monotonic_ns()
time.sleep(20)
t1 = time.monotonic_ns()
res['idle'] = s.stop()
res['idle']['screen_fps'] = round(len(fl.read(t0, t1)) / 20, 1)
# touch scrolling on the start page
s = Sampler().start()
flings = []
for i in range(4):
    c.eval('scrollTo(0,0)')
    time.sleep(1)
    t, _ = inj.drag(700, 1000, 700, 450, 100)
    time.sleep(3)
    flings.append(frame_stats(burst(fl, t)))
res['fling'] = merge(flings)
res['scroll_sampler'] = s.stop()
c.close()
inj.close()
fl.close()
save('autodarts', res)
