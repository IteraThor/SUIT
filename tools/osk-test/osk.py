"""Keyboard-level helpers on top of nested.Session: find keys, tap them, read state."""
import json
import math
import os
import time

import nested

# Returns the current page's keys in stage coordinates
KEYS_JS = r'''
(() => {
  const s = Main.keyboard._keyboard?._suit;
  if (!s) return null;
  const p = s._pages.get(s._currentPage);
  const [ax, ay] = s._keyArea.get_transformed_position();
  return {page: s._currentPage.name, layout: s._state.layoutId, shift: s._state.shift,
    shown: s._shown, floating: s._floating, W: s._W, H: s._H, X: s._X, Y: s._Y,
    tech: s._techActive(), techButton: s._techButton.visible, techChecked: s._techButton.checked,
    keys: p.keys.map(k => ({type: k.spec.type, text: k.spec.text ?? null, label: k.label?.text ?? null, hint: k.spec.hint ?? null,
      name: k.spec.name ?? null, corner: k.hint?.visible ? k.hint.text : null, altgr: k.alt?.visible ? k.alt.text : null,
      latched: k.actor.has_style_class_name('latched'), locked: k.actor.has_style_class_name('locked'),
      to: k.spec.to ?? null, cx: ax + k.geom.x + k.geom.w / 2, cy: ay + k.geom.y + k.geom.h / 2,
      x: ax + k.geom.x, y: ay + k.geom.y, w: k.geom.w, h: k.geom.h}))};
})()
'''


class Osk:
    def __init__(self, session=None):
        self.s = session or nested.Session()
        self.probe_out = os.path.join(nested.WORK, 'probe.json')
        self.probe = None

    # ---- probe app ----------------------------------------------------------------------
    def start_probe(self, maximize=False):
        argv = ['python3', '-I', os.path.join(nested.HERE, 'probe.py')] + (['--maximize'] if maximize else [])
        self.probe = self.s.run(argv, log_name='probe.log', extra_env={'OSK_PROBE_OUT': self.probe_out})
        last = None
        for _ in range(60):
            time.sleep(0.2)
            w = self.window('osk-probe')
            # wait until the window is placed and sized, and has stopped moving
            if w and w['w'] > 100 and w == last:
                time.sleep(0.4)
                return self.probe
            last = w
        raise RuntimeError('probe window did not appear')

    def stop_probe(self):
        if self.probe:
            self.probe.terminate()
            self.probe.wait(5)
            self.probe = None

    def clear_probe(self):
        with open(self.probe_out + '.cmd', 'w') as f:
            json.dump({'clear': True}, f)
        for _ in range(30):
            time.sleep(0.05)
            if not os.path.exists(self.probe_out + '.cmd'):
                break
        time.sleep(0.15)

    def text(self, field='text'):
        time.sleep(0.15)
        return self.probe_state().get(field)

    def alt_cells(self):
        return self.s.eval('''(() => { const s = Main.keyboard._keyboard?._suit;
            const [ox, oy] = s._overlay.get_transformed_position();
            const [ax, ay] = s._keyArea.get_transformed_position();
            return (s._altCells ?? []).map(c => ({label: c.option.label, cx: ax + (c.x1 + c.x2) / 2, cy: ay + (c.y1 + c.y2) / 2,
              selected: c.cell.has_style_pseudo_class('selected')})); })()''')

    def probe_state(self):
        try:
            with open(self.probe_out) as f:
                return json.load(f)
        except (OSError, ValueError):
            return {}

    def window(self, title):
        return self.s.eval(f'''(() => {{ const w = global.display.list_all_windows().find(w => w.get_title() === {json.dumps(title)});
            if (!w) return null; const f = w.get_frame_rect(); const a = w.get_compositor_private();
            return {{x: f.x, y: f.y, w: f.width, h: f.height, ay: a?.y ?? null, max: w.get_maximized?.() ?? null}}; }})()''')

    # Center of a probe entry, from the GTK layout in probe.py (row pitch 46 px)
    FIELD_ROWS = ['text', 'password', 'number', 'phone', 'pin', 'email', 'url']

    def field_point(self, name):
        w = self.window('osk-probe')
        if name == 'bottom':
            return w['x'] + w['w'] // 2, w['y'] + w['h'] - 22
        if name == 'multi':
            return w['x'] + w['w'] // 2, w['y'] + 46 + 8 + 7 * 46 + 60
        i = self.FIELD_ROWS.index(name)
        return w['x'] + w['w'] // 2 + 60, w['y'] + 46 + 8 + 20 + i * 46

    def tap_field(self, name, wait=0.7):
        self.s.tap(*self.field_point(name))
        time.sleep(wait)

    # ---- keyboard -------------------------------------------------------------------------
    def info(self):
        return self.s.eval(KEYS_JS)

    def find(self, name, info=None):
        info = info or self.info()
        for k in info['keys']:
            if name in (k['text'], k['label']) or (k['type'] == name) or (k['type'] == 'page' and name == f"page:{k['to']}") \
                    or (k['name'] and name == f"pc:{k['name']}"):
                return k
        raise KeyError(f'no key {name!r} on page {info["page"]}: ' + ' '.join(str(k['text'] or k['type']) for k in info['keys']))

    def tap_key(self, name, hold=50, gap=0.06):
        k = self.find(name)
        self.s.tap(round(k['cx']), round(k['cy']), hold)
        time.sleep(gap)
        return k

    def type(self, text, gap=0.04):
        """Types plain text on the letters/symbol pages, switching shift and pages as needed."""
        for ch in text:
            info = self.info()
            if ch == ' ':
                self.tap_key('space')
                continue
            target = None
            for k in info['keys']:
                if k['type'] == 'char' and (k['label'] == ch or k['text'] == ch):
                    target = k
                    break
            if target is None and ch.lower() != ch:
                self.tap_key('shift')
                target = self.find(ch)
            if target is None:
                # without a number row: a long press on the key that shows the digit (or symbol)
                hinted = next((k for k in info['keys'] if k['hint'] == ch), None)
                if hinted is None:
                    raise KeyError(ch)
                self.long_press(hinted)
                time.sleep(gap)
                continue
            self.s.tap(round(target['cx']), round(target['cy']), 40)
            time.sleep(gap)

    def long_press_ms(self):
        return self.s.eval('(() => { const s = Main.keyboard._keyboard._suit; return {short: 250, medium: 350, long: 550}[s._cfg.long_press]; })()')

    def long_press(self, key, extra=250):
        """Holds a key until its long-press choices open, then lets go: types the first choice."""
        self.s.tap(round(key['cx']), round(key['cy']), self.long_press_ms() + extra)
        time.sleep(0.1)

    def swipe_steps(self, word, speed=3.2, ms=16):
        """Gesture steps of a finger gliding through the key centers of `word` at `speed`
        key widths per 100 ms (letters without a key of their own: their base letter)."""
        info = self.info()
        keys = {k['text']: k for k in info['keys'] if k['type'] == 'char' and k['text']}
        fold = {'ß': 's'}
        pts = [(keys[fold.get(c, c)]['cx'], keys[fold.get(c, c)]['cy']) for c in word.lower()]
        unit = keys['q']['w']
        steps = [[0, 'down', pts[0][0], pts[0][1], 0]]
        for (x1, y1), (x2, y2) in zip(pts, pts[1:]):
            d = math.dist((x1, y1), (x2, y2)) / unit
            if d == 0:
                # a double letter: a small wiggle on the key
                steps += [[ms, 'move', x1 + unit * 0.25, y1 - unit * 0.1, 0], [ms, 'move', x1, y1, 0]]
                continue
            n = max(2, round(d / (speed * ms / 100)))
            steps += [[ms, 'move', x1 + (x2 - x1) * i / n, y1 + (y2 - y1) * i / n, 0] for i in range(1, n + 1)]
        steps.append([ms * 2, 'up', 0, 0, 0])
        return steps

    def swipe(self, word, speed=3.2):
        self.s.gesture(self.swipe_steps(word, speed))
        time.sleep(0.15)

    def glide(self):
        """The swipe typing state: the strip's words (left, middle, right), whether it shows."""
        return self.s.eval('''(() => { const g = Main.keyboard._keyboard._suit._glide;
            return {strip: g._strip.visible, words: g._slots.map(b => b.label), last: g._last?.word ?? null,
                ready: !!g._decoder()}; })()''')

    def slot(self, i):
        """Taps word i (0 left, 1 middle, 2 right) of the swipe typing strip."""
        x, y = self.s.eval(f'''(() => {{ const b = Main.keyboard._keyboard._suit._glide._slots[{i}];
            const [x, y] = b.get_transformed_position(); return [x + b.width / 2, y + b.height / 2]; }})()''')
        self.s.tap(round(x), round(y))
        time.sleep(0.15)

    def shown(self):
        return self.s.eval('Main.keyboard.visible')
