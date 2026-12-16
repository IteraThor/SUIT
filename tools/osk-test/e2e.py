#!/usr/bin/python3 -I
"""End-to-end tests for the SUIT keyboard in a nested GNOME Shell.

    OSK_TEST_DIR=/some/scratch tools/osk-test/e2e.py [-k name] [--suite core|monitors|lock|chromium|apps|cycles|glide|aids|settings|tech|all]

Drives real touch events through the Clutter seat, reads back what the GTK probe app
(or Chromium, or the lock screen entry) received, and saves screenshots to $OSK_TEST_DIR/shots.
"""
import json
import os
import re
import shutil
import sys
import time
import traceback

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import nested  # noqa: E402
import osk  # noqa: E402

SHOTS = os.environ.get('OSK_SHOTS') or nested.WORK.rstrip('/') + '-shots'
STORE = os.path.join(nested.WORK, 'home', '.local', 'state', 'suit', 'osk-state.json')
CONFIG = os.path.join(nested.WORK, 'home', '.config', 'suit', 'osk.json')


class Fail(AssertionError):
    pass


def expect(cond, msg):
    if not cond:
        raise Fail(msg)


def wait_for(fn, timeout=2.0, step=0.05):
    end = time.time() + timeout
    while True:
        v = fn()
        if v or time.time() > end:
            return v
        time.sleep(step)


class Suite:
    def __init__(self, name, monitors=('1280x800',), after=None):
        self.name = name
        self.monitors = monitors
        self.tests = []
        self.after = after  # runs after each test, also a failed one

    def test(self, fn):
        self.tests.append(fn)
        return fn


def shot(o, name, area=None):
    os.makedirs(SHOTS, exist_ok=True)
    path = os.path.join(SHOTS, f'{name}.png')
    if area:
        o.s.screenshot_area(path, *area)
    else:
        o.s.screenshot(path)
    return path


def settled(o, timeout=2.0):
    """Waits until the keyboard has stopped moving (slid in, the window lifted)."""
    last, end = None, time.time() + timeout
    while time.time() < end:
        i = o.info()
        y = (i['keys'][0]['cx'], i['keys'][0]['cy'])
        if y == last:
            return
        last = y
        time.sleep(0.15)


EXT = 'Main.extensionManager.lookup("osk@suit").stateObj'


def settings_defaults():
    """DEFAULTS of settings.js (one `name: value,` line each, JavaScript literals)."""
    src = open(os.path.join(nested.REPO, 'assets', 'osk_extension', 'settings.js')).read()
    block = src.split('DEFAULTS = Object.freeze({', 1)[1].split('});', 1)[0]
    return {m[1]: json.loads(m[2].replace("'", '"'))
            for m in re.finditer(r"^    (\w+): (.+?),(?:\s*//.*)?$", block, re.M)}


def set_config(o, **kv):
    """Saves osk.json the way SUIT does (a new file moved over the old one) and waits until
    the extension runs with it. Settings left out are back at their defaults."""
    want = {**settings_defaults(), **kv}
    os.makedirs(os.path.dirname(CONFIG), exist_ok=True)
    tmp = CONFIG + '.new'
    with open(tmp, 'w') as f:
        json.dump(kv, f)
    os.replace(tmp, CONFIG)
    got = wait_for(lambda: o.s.eval(f'{EXT}?._config') == want, 2.0)
    expect(got, f'settings not applied: {o.s.eval(f"{EXT}?._config")} want {want}')
    time.sleep(0.1)


def reset_settings(o):
    if os.path.exists(CONFIG):
        with open(CONFIG) as f:
            if f.read().strip() not in ('', '{}'):
                set_config(o)


def key_rows(info):
    return len({round(k['cy']) for k in info['keys']})


def kb_area(o, pad=110):
    i = o.info()
    mon = o.s.eval('(() => { const m = Main.layoutManager.keyboardMonitor; return [m.x, m.y, m.width, m.height]; })()')
    y = max(mon[1], mon[1] + i['Y'] - pad)
    return (mon[0], y, mon[2], mon[1] + mon[3] - y)


def fresh_field(o, field='text'):
    o.clear_probe()
    if not o.shown() or o.probe_state().get('focus') != field:
        o.tap_field(field)
    expect(wait_for(o.shown, 1.5), 'keyboard did not open')
    info = o.info()
    if info['page'] not in ('letters',) and field in ('text', 'password', 'email', 'url', 'bottom'):
        o.tap_key('page:letters')
    if info['shift'] != 'off':
        # (the capital at a sentence start declined; a second tap soon after would lock capitals)
        o.tap_key('shift')
        if o.info()['shift'] != 'off':
            o.tap_key('shift')
        time.sleep(0.4)


# =========================================================================== core
core = Suite('core', ('1280x800',))


@core.test
def first_tap_opens(o):
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'keyboard did not open on the first tap')
    shot(o, 'core-letters-en')
    i = o.info()
    expect(i['page'] == 'letters', f'page {i["page"]}')
    expect(i['W'] == 1280, f'docked width {i["W"]}')


@core.test
def type_basic(o):
    fresh_field(o)
    o.type('Hello world')
    expect(o.text() == 'Hello world', f'typed {o.text()!r}')


@core.test
def taps_in_one_frame(o):
    """Fingers that let go at the same moment (a fast typist, a busy board): every letter
    arrives (an app keeps only the last text of an input-method round)."""
    fresh_field(o)
    info = o.info()
    keys = [o.find(ch, info) for ch in 'asd']
    steps = [[0, 'down', round(k['cx']), round(k['cy']), i] for i, k in enumerate(keys)]
    steps += [[40, 'up', 0, 0, 0], [0, 'up', 0, 0, 1], [0, 'up', 0, 0, 2]]
    o.s.gesture(steps)
    expect(wait_for(lambda: sorted(o.text().lower()) == ['a', 'd', 's'], 1.5), f'typed {o.text()!r}')


@core.test
def shift_and_caps(o):
    fresh_field(o)
    o.tap_key('shift', gap=0.0)
    expect(o.info()['shift'] == 'once', 'shift once')
    shot(o, 'core-shift-once', kb_area(o))
    o.tap_key('shift')
    expect(o.info()['shift'] == 'locked', f'double tap: {o.info()["shift"]}')
    shot(o, 'core-caps', kb_area(o))
    o.type('AB')
    o.tap_key('shift')
    o.type('c')
    expect(o.text() == 'ABc', f'typed {o.text()!r}')


@core.test
def shift_chord(o):
    fresh_field(o)
    sh, h, i = o.find('shift'), o.find('h'), o.find('i')
    o.s.gesture([[0, 'down', sh['cx'], sh['cy'], 0],
                 [120, 'down', h['cx'], h['cy'], 1], [60, 'up', 0, 0, 1],
                 [120, 'down', i['cx'], i['cy'], 1], [60, 'up', 0, 0, 1],
                 [120, 'up', 0, 0, 0]])
    expect(o.text() == 'HI', f'typed {o.text()!r}')
    expect(o.info()['shift'] == 'off', 'shift should let go after the chord')


@core.test
def two_thumb_rollover(o):
    fresh_field(o)
    a, s_, d = o.find('a'), o.find('s'), o.find('d')
    o.s.gesture([[0, 'down', a['cx'], a['cy'], 0],
                 [50, 'down', s_['cx'], s_['cy'], 1],
                 [40, 'up', 0, 0, 0],
                 [30, 'down', d['cx'], d['cy'], 0],
                 [40, 'up', 0, 0, 1],
                 [40, 'up', 0, 0, 0]])
    expect(o.text() == 'asd', f'typed {o.text()!r}')


@core.test
def slide_between_keys(o):
    fresh_field(o)
    q, w = o.find('q'), o.find('w')
    o.s.gesture([[0, 'down', q['cx'], q['cy']], [60, 'move', (q['cx'] + w['cx']) / 2 + 5, q['cy']],
                 [60, 'move', w['cx'], w['cy']], [60, 'up']])
    expect(o.text() == 'w', f'sliding from q to w typed {o.text()!r}')


@core.test
def preview_and_accents(o):
    fresh_field(o)
    k = o.find('g')
    o.s.eval(f"oskTest.down({k['cx']}, {k['cy']}); 1")
    time.sleep(0.12)
    pv = o.s.eval('(() => { const s = Main.keyboard._keyboard._suit; return [s._preview.visible, s._previewLabel.text]; })()')
    shot(o, 'core-preview', kb_area(o))
    o.s.eval('oskTest.up(); 1')
    expect(pv == [True, 'g'], f'preview {pv}')
    o.clear_probe()
    k = o.find('a')
    o.s.eval(f"oskTest.down({k['cx']}, {k['cy']}); 1")
    time.sleep(0.55)
    cells = o.alt_cells()
    expect(cells and cells[0]['label'] == 'à', f'alts {cells}')
    target = next(c for c in cells if c['label'] == 'á')
    o.s.eval(f"oskTest.move({target['cx']}, {target['cy']}); 1")
    time.sleep(0.1)
    shot(o, 'core-accents', kb_area(o, 160))
    o.s.eval('oskTest.up(); 1')
    time.sleep(0.15)
    expect(o.text() == 'á', f'typed {o.text()!r}')
    # Shifted accents
    o.tap_key('shift')
    k = o.find('E')
    o.s.eval(f"oskTest.down({k['cx']}, {k['cy']}); 1")
    time.sleep(0.55)
    cells = o.alt_cells()
    target = next(c for c in cells if c['label'] == 'É')
    o.s.eval(f"oskTest.move({target['cx']}, {target['cy']}); 1")
    time.sleep(0.05)
    o.s.eval('oskTest.up(); 1')
    expect(o.text() == 'áÉ', f'typed {o.text()!r}')
    # Releasing far away from the popup types nothing
    k = o.find('o')
    o.s.eval(f"oskTest.down({k['cx']}, {k['cy']}); 1")
    time.sleep(0.55)
    o.s.eval(f"oskTest.move({k['cx'] + 900 if k['cx'] < 400 else 5}, {k['cy']}); 1")
    time.sleep(0.05)
    o.s.eval('oskTest.up(); 1')
    expect(o.text() == 'áÉ', f'cancelled popup typed {o.text()!r}')


@core.test
def slide_from_symbols_key(o):
    fresh_field(o)
    p = o.find('page:symbols1')
    o.s.eval(f"oskTest.down({p['cx']}, {p['cy']}); 1")
    time.sleep(0.1)
    i = o.info()
    expect(i['page'] == 'symbols1', f'page on press: {i["page"]}')
    bang = o.find('!', i)
    o.s.gesture([[0, 'move', (p['cx'] + bang['cx']) / 2, (p['cy'] + bang['cy']) / 2],
                 [50, 'move', bang['cx'], bang['cy']], [50, 'up']])
    expect(o.text() == '!', f'typed {o.text()!r}')
    expect(o.info()['page'] == 'letters', 'should return to letters')


@core.test
def symbol_pages(o):
    fresh_field(o)
    o.tap_key('page:symbols1')
    shot(o, 'core-symbols1', kb_area(o))
    o.tap_key('#')
    o.tap_key('page:symbols2')
    shot(o, 'core-symbols2', kb_area(o))
    o.tap_key('€')
    o.tap_key('page:numpad')
    shot(o, 'core-numpad', kb_area(o))
    o.tap_key('7')
    o.tap_key('page:letters')
    expect(o.info()['page'] == 'letters', 'back to letters')
    expect(o.text() == '#€7', f'typed {o.text()!r}')


@core.test
def backspace_hold_and_swipe(o):
    fresh_field(o)
    o.type('abcdefghijklmnop')
    bs = o.find('backspace')
    o.s.long_press(round(bs['cx']), round(bs['cy']), 1300)
    t = o.text()
    expect(len(t) <= 16 - 8, f'hold deleted too little: {t!r}')
    o.clear_probe()
    o.type('one two three')
    unit = o.s.eval('Main.keyboard._keyboard._suit._pages.get(Main.keyboard._keyboard._suit._currentPage).geometry.unit')
    thr = max(12, unit * 0.35)
    step = max(18, unit * 0.7)
    dx = thr + step * 1.4
    o.s.drag(round(bs['cx']), round(bs['cy']), round(bs['cx'] - dx), round(bs['cy']), 400, 20)
    expect(o.text().lower() == 'one two ', f'swipe deleted to {o.text()!r}')


@core.test
def space_cursor(o):
    fresh_field(o)
    o.type('abc')
    sp = o.find('space')
    unit = o.s.eval('Main.keyboard._keyboard._suit._pages.get(Main.keyboard._keyboard._suit._currentPage).geometry.unit')
    thr = max(12, unit * 0.35)
    step = max(9, unit * 0.3)
    dx = thr + step * 2 + step * 0.5
    o.s.drag(round(sp['cx']), round(sp['cy']), round(sp['cx'] - dx), round(sp['cy']), 300, 15)
    o.type('X')
    expect(o.text() == 'aXbc', f'cursor moved to {o.text()!r}')


@core.test
def german_layout(o):
    fresh_field(o)
    o.tap_key('globe')
    i = o.info()
    expect(i['layout'] == 'de', f'layout {i["layout"]}')
    shot(o, 'core-letters-de', kb_area(o))
    o.type('Grüne zäh')
    s_ = o.find('s')
    o.s.eval(f"oskTest.down({s_['cx']}, {s_['cy']}); 1")
    time.sleep(0.55)
    sz = next(c for c in o.alt_cells() if c['label'] == 'ß')
    o.s.eval(f"oskTest.move({sz['cx']}, {sz['cy']}); 1")
    time.sleep(0.05)
    o.s.eval('oskTest.up(); 1')
    expect(o.text() == 'Grüne zähß', f'typed {o.text()!r}')
    sp = o.find('space')
    labels = [k['label'] for k in i['keys'] if k['type'] == 'space']
    expect(labels == ['Deutsch'], f'space label {labels}')
    # long press on space: choose the layout from a list
    o.s.eval(f"oskTest.down({sp['cx']}, {sp['cy']}); 1")
    time.sleep(0.55)
    cells = o.alt_cells()
    expect([c['label'] for c in cells] == ['English', 'Deutsch'], f'layout list {cells}')
    shot(o, 'core-layout-list', kb_area(o, 200))
    en = next(c for c in cells if c['label'] == 'English')
    o.s.eval(f"oskTest.move({en['cx']}, {en['cy']}); 1")
    time.sleep(0.05)
    o.s.eval('oskTest.up(); 1')
    time.sleep(0.1)
    expect(o.info()['layout'] == 'en', 'back to English')
    expect(o.text() == 'Grüne zähß', f'space long press typed {o.text()!r}')
    store = json.load(open(STORE)) if os.path.exists(STORE) else {}
    time.sleep(0.6)
    store = json.load(open(STORE))
    expect(store.get('layout') == 'en', f'store {store}')


@core.test
def field_purposes(o):
    o.clear_probe()
    expected = {'number': 'number', 'phone': 'phone', 'pin': 'pin', 'email': 'letters', 'url': 'letters',
                'password': 'letters', 'text': 'letters'}
    for field, page in expected.items():
        o.tap_field(field, wait=0.5)
        expect(wait_for(o.shown, 1.0), f'{field}: not shown')
        i = o.info()
        expect(i['page'] == page, f'{field}: page {i["page"]}, want {page}')
        if field in ('number', 'phone', 'pin', 'email', 'url'):
            shot(o, f'core-purpose-{field}', kb_area(o))
    o.tap_field('number')
    for k in ['1', '2', '.', '5']:
        o.tap_key(k)
    expect(o.text('number') == '12.5', f'number field {o.text("number")!r}')
    o.tap_field('phone')
    o.tap_key('+')
    for k in '4930':
        o.tap_key(k)
    o.tap_key('page:phone_symbols')
    shot(o, 'core-purpose-phone-symbols', kb_area(o))
    o.tap_key('#')
    o.tap_key('page:phone')
    expect(o.text('phone') == '+4930#', f'phone field {o.text("phone")!r}')
    o.tap_field('pin')
    for k in '0815':
        o.tap_key(k)
    expect(o.text('pin') == '0815', f'pin field {o.text("pin")!r}')
    o.tap_field('email')
    o.type('me')
    o.tap_key('@')
    o.type('suit')
    expect(o.text('email') == 'me@suit', f'email field {o.text("email")!r}')
    o.tap_field('url')
    o.type('suit')
    o.tap_key('.com')
    expect(o.text('url') == 'suit.com', f'url field {o.text("url")!r}')
    o.tap_field('password')
    o.type('Secret1')
    expect(o.text('password') == 'Secret1', f'password field {o.text("password")!r}')


@core.test
def focus_switch_keeps_keyboard(o):
    fresh_field(o)
    x, y = o.field_point('password')
    o.s.eval(f'oskTest.tap({x}, {y}, 60); 1')
    seen = []
    for _ in range(20):
        seen.append(o.s.eval('Main.keyboard.visible'))
        time.sleep(0.03)
    expect(all(seen), f'keyboard flickered while switching fields: {seen}')


@core.test
def window_slides_up(o):
    o.clear_probe()
    if o.shown():  # the bottom field is under the open keyboard: hide it first, like a user would
        o.s.tap(*hide_button(o))
        time.sleep(0.6)
    w0 = o.window('osk-probe')
    o.tap_field('bottom', wait=0.9)
    expect(o.shown(), 'not shown for the bottom field')
    w1 = o.window('osk-probe')
    i = o.info()
    shot(o, 'core-slide')
    kb_top = 800 - i['H']
    expect(w1['y'] < w0['y'], f'window did not move up: {w0["y"]} -> {w1["y"]}')
    field_bottom = w1['y'] + w1['h']
    expect(field_bottom <= kb_top + 4, f'bottom field still covered: field ends {field_bottom}, keyboard top {kb_top}')
    o.type('hidden')
    expect(o.text('bottom').lower() == 'hidden', f'bottom field {o.text("bottom")!r}')
    o.s.tap(*hide_button(o))
    time.sleep(0.6)
    w2 = o.window('osk-probe')
    expect(not o.shown(), 'hide button did not hide')
    expect(abs(w2['y'] - w0['y']) <= 1, f'window not restored: {w0["y"]} -> {w2["y"]}')


def hide_button(o):
    return tuple(round(v) for v in o.s.eval('''(() => { const b = Main.keyboard._keyboard._suit._hideButton;
        const [x, y] = b.get_transformed_position(); const [w, h] = b.get_transformed_size(); return [x + w / 2, y + h / 2]; })()'''))


def float_button(o):
    return tuple(round(v) for v in o.s.eval('''(() => { const b = Main.keyboard._keyboard._suit._floatButton;
        const [x, y] = b.get_transformed_position(); const [w, h] = b.get_transformed_size(); return [x + w / 2, y + h / 2]; })()'''))


@core.test
def hide_and_reopen(o):
    fresh_field(o)
    o.s.tap(*hide_button(o))
    expect(wait_for(lambda: not o.shown(), 1.0), 'did not hide')
    o.tap_field('text')
    expect(wait_for(o.shown, 1.0), 'did not reopen on tap')


@core.test
def app_text_change_keeps_it_hidden(o):
    fresh_field(o)
    o.type('hi')
    o.s.tap(*hide_button(o))
    expect(wait_for(lambda: not o.shown(), 1.0), 'did not hide')
    o.clear_probe()  # the app empties the focused field, like a chat after sending
    time.sleep(0.8)
    expect(not o.shown(), 'the keyboard came back when the app changed its field')
    o.tap_field('text')
    expect(wait_for(o.shown, 1.0), 'a tap did not bring it back')


@core.test
def floating_mode(o):
    fresh_field(o)
    o.s.eval(f'oskTest.tap({float_button(o)[0]}, {float_button(o)[1]}, 50); 1')
    time.sleep(0.2)
    shot(o, 'core-morph-mid')
    time.sleep(0.5)
    i = o.info()
    expect(i['floating'] and i['W'] < 700, f'floating {i["floating"]} width {i["W"]}')
    shot(o, 'core-floating')
    o.type('fly')
    expect(o.text() == 'fly', f'typed {o.text()!r}')
    # drag by the handle
    h = o.s.eval('''(() => { const s = Main.keyboard._keyboard._suit; const [x, y] = s._handle.get_transformed_position();
        const [w, hh] = s._handle.get_transformed_size(); return [x + w / 2, y + hh / 2]; })()''')
    x0, y0 = i['X'], i['Y']
    o.s.drag(round(h[0]), round(h[1]), round(h[0]) - 220, round(h[1]) - 160, 350, 20)
    time.sleep(0.6)
    i2 = o.info()
    expect(abs((i2['X'] - x0) + 220) <= 3 and abs((i2['Y'] - y0) + 160) <= 3, f'drag moved by {i2["X"] - x0},{i2["Y"] - y0}')
    store = json.load(open(STORE))
    expect(store.get('floating') is True and 'floatX' in store, f'store {store}')
    shot(o, 'core-floating-moved')
    # hide and reopen keeps the floating position
    o.s.tap(*hide_button(o))
    time.sleep(0.5)
    o.tap_field('text')
    i3 = o.info()
    expect(i3['floating'] and abs(i3['X'] - i2['X']) <= 1 and abs(i3['Y'] - i2['Y']) <= 1, 'floating position not kept')
    o.s.tap(*float_button(o))
    time.sleep(0.7)
    i4 = o.info()
    expect(not i4['floating'] and i4['W'] == 1280, f'docked again: {i4["floating"]} {i4["W"]}')


@core.test
def mouse_does_not_open(o):
    fresh_field(o)
    x, y = o.field_point('password')
    o.s.click(x, y)
    time.sleep(0.6)
    expect(not o.shown(), 'keyboard still shown after mouse input')
    o.s.click(*o.field_point('text'))
    time.sleep(0.6)
    expect(not o.shown(), 'keyboard opened on a mouse click')
    o.tap_field('text')
    expect(wait_for(o.shown, 1.0), 'touch after mouse did not open')


@core.test
def mouse_with_always_on_setting(o):
    # SUIT's Touchscreen Tweaks turn on GNOME's "always show the keyboard": still touch only
    A11Y = "new (imports.gi.Gio.Settings)({schema_id: 'org.gnome.desktop.a11y.applications'})"
    o.s.eval(f"{A11Y}.set_boolean('screen-keyboard-enabled', true); 1")
    try:
        time.sleep(0.3)
        o.s.click(*o.field_point('password'))
        time.sleep(0.6)
        expect(not o.shown(), 'keyboard shown after a mouse click')
        o.s.click(*o.field_point('text'))
        time.sleep(0.6)
        expect(not o.shown(), 'keyboard opened on a mouse click')
        o.tap_field('password')
        expect(wait_for(o.shown, 1.0), 'touch did not open')
        o.type('ab')
        expect(o.text('password') == 'ab', f"password got {o.text('password')!r}")
        # using the mouse puts it away
        o.s.click(*o.field_point('text'))
        expect(wait_for(lambda: not o.shown(), 1.0), 'mouse use did not close')
        o.tap_field('text')
        expect(wait_for(o.shown, 1.0), 'touch after mouse did not open')
    finally:
        o.s.eval(f"{A11Y}.set_boolean('screen-keyboard-enabled', false); 1")


def lock_button(o):
    return tuple(round(v) for v in o.s.eval('''(() => { const b = Main.keyboard._keyboard._suit._lockButton;
        const [x, y] = b.get_transformed_position(); const [w, h] = b.get_transformed_size(); return [x + w / 2, y + h / 2]; })()'''))


@core.test
def lock_keeps_open(o):
    fresh_field(o)
    o.s.tap(*lock_button(o))
    expect(wait_for(lambda: o.s.eval(f'{EXT}._locked') is True, 1.0), 'lock did not come on')
    try:
        expect(o.s.eval('Main.keyboard._keyboard._suit._lockButton.checked'), 'lock key not shown as on')
        # focus leaves the field (a tap on the wallpaper): stays
        o.s.tap(1240, 60)
        time.sleep(0.8)
        expect(o.shown(), 'locked keyboard closed when the field lost the focus')
        # a mouse in use: stays too
        o.s.click(1240, 80)
        time.sleep(0.6)
        expect(o.shown(), 'locked keyboard closed when a mouse was used')
        # still types into the field once it is focused again
        focus_probe(o)
        o.tap_field('text')
        o.type('ok')
        expect(o.text() == 'ok', f'typed {o.text()!r}')
        # the hide key still closes it
        o.s.tap(*hide_button(o))
        expect(wait_for(lambda: not o.shown(), 1.0), 'hide key did not close the locked keyboard')
        o.tap_field('text')
        expect(wait_for(o.shown, 1.5), 'not shown')
        expect(o.s.eval(f'{EXT}._locked') is True, 'lock not kept after hiding')
        o.s.tap(*lock_button(o))
        expect(wait_for(lambda: o.s.eval(f'{EXT}._locked') is False, 1.0), 'lock did not go off')
        o.s.click(1240, 80)
        expect(wait_for(lambda: not o.shown(), 1.5), 'unlocked keyboard stayed open on mouse use')
    finally:
        o.s.eval(f'{EXT}._context().locked = false; 1')


@core.test
def height_setting(o):
    fresh_field(o)
    h0 = o.info()['H']
    os.makedirs(os.path.dirname(CONFIG), exist_ok=True)
    with open(CONFIG, 'w') as f:
        json.dump({'height': 130}, f)
    big = wait_for(lambda: o.info()['H'] > h0 * 1.15, 2.0)
    shot(o, 'core-height-130')
    with open(CONFIG, 'w') as f:
        json.dump({'height': 100}, f)
    back = wait_for(lambda: abs(o.info()['H'] - h0) <= 1, 2.0)
    expect(big, 'height 130% did not grow the keyboard')
    expect(back, 'height 100% did not restore')


# =========================================================================== monitors
monitors = Suite('monitors', ('1280x800', '800x1280'), after=reset_settings)


@monitors.test
def portrait_monitor(o):
    o.s.eval('''(() => { const w = global.display.list_all_windows().find(w => w.get_title() === 'osk-probe');
        w.move_to_monitor(1); return 1; })()''')
    time.sleep(0.8)
    mon = o.s.eval("global.display.list_all_windows().find(w => w.get_title() === 'osk-probe').get_monitor()")
    expect(mon == 1, f'probe not on monitor 2: {mon}')
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown on portrait monitor')
    idx = o.s.eval('Main.layoutManager.keyboardIndex')
    expect(idx == 1, f'keyboard on monitor {idx}')
    i = o.info()
    expect(i['W'] == 800, f'width {i["W"]}')
    shot(o, 'monitors-portrait')
    o.type('Tall')
    expect(o.text() == 'Tall', f'typed {o.text()!r}')
    o.s.tap(*float_button(o))
    time.sleep(0.7)
    shot(o, 'monitors-portrait-floating')
    o.s.tap(*float_button(o))
    time.sleep(0.7)


@monitors.test
def follows_touched_monitor(o):
    o.s.eval('''(() => { const w = global.display.list_all_windows().find(w => w.get_title() === 'osk-probe');
        w.move_to_monitor(0); return 1; })()''')
    time.sleep(0.8)
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown')
    idx = o.s.eval('Main.layoutManager.keyboardIndex')
    expect(idx == 0, f'keyboard on monitor {idx}, touched monitor 0')
    expect(o.info()['W'] == 1280, 'landscape width')
    shot(o, 'monitors-landscape')


@monitors.test
def fixed_screen_setting(o):
    idx = o.s.eval("global.backend.get_monitor_manager().get_monitor_for_connector('Meta-1')")
    expect(idx == 1, f'connector Meta-1 is monitor {idx}')
    o.s.eval('''(() => { const w = global.display.list_all_windows().find(w => w.get_title() === 'osk-probe');
        w.move_to_monitor(0); return 1; })()''')
    time.sleep(0.8)
    if o.shown():
        o.s.tap(*hide_button(o))
        time.sleep(0.6)
    set_config(o, monitor='Meta-1')
    o.clear_probe()
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown')
    idx = o.s.eval('Main.layoutManager.keyboardIndex')
    expect(idx == 1, f'keyboard on monitor {idx}, the setting says Meta-1 (monitor 1)')
    expect(o.info()['W'] == 800, f'width {o.info()["W"]} on the portrait screen')
    shot(o, 'monitors-fixed-screen')
    o.type('ok')
    expect(o.text().lower() == 'ok', f'typed {o.text()!r} from the other screen')
    # a screen that is not connected: back to the touched one
    o.s.tap(*hide_button(o))
    time.sleep(0.6)
    set_config(o, monitor='HDMI-9')
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown')
    idx = o.s.eval('Main.layoutManager.keyboardIndex')
    expect(idx == 0, f'keyboard on monitor {idx} for a missing screen, touched monitor 0')


# =========================================================================== lock screen
lock = Suite('lock', ('1280x800',), after=reset_settings)


@lock.test
def lock_screen_password(o):
    o.s.eval('Main.screenShield.lock(false); 1')
    time.sleep(1.5)
    # Touch the curtain to bring up the password prompt
    o.s.drag(640, 700, 640, 200, 300, 15)
    time.sleep(1.5)
    focus = o.s.eval('(() => { const f = global.stage.key_focus; return f ? f.constructor.name : null; })()')
    shown = wait_for(o.shown, 2.0)
    if not shown:
        # the prompt took focus without a tap: tap the entry like a user would
        pos = o.s.eval('''(() => { const f = global.stage.key_focus; if (!f) return null;
            const [x, y] = f.get_transformed_position(); const [w, h] = f.get_transformed_size(); return [x + w / 2, y + h / 2]; })()''')
        if pos:
            o.s.tap(round(pos[0]), round(pos[1]))
        shown = wait_for(o.shown, 2.0)
    shot(o, 'lock-screen')
    expect(shown, f'keyboard not shown on the lock screen (focus {focus})')
    o.type('pw12')
    text = o.s.eval('(() => { const f = global.stage.key_focus; return f?.text ?? null; })()')
    expect(text == 'pw12', f'lock screen entry got {text!r}')


def lock_and_tap_entry(o):
    o.s.eval('Main.screenShield.lock(false); 1')
    time.sleep(1.5)
    o.s.drag(640, 700, 640, 200, 300, 15)
    time.sleep(1.5)
    if not wait_for(o.shown, 2.0):
        pos = o.s.eval('''(() => { const f = global.stage.key_focus; if (!f) return null;
            const [x, y] = f.get_transformed_position(); const [w, h] = f.get_transformed_size(); return [x + w / 2, y + h / 2]; })()''')
        if pos:
            o.s.tap(round(pos[0]), round(pos[1]))
        wait_for(o.shown, 2.0)


def unlock(o):
    o.s.eval('Main.screenShield.deactivate(false); 1')
    expect(wait_for(lambda: not o.s.eval('Main.sessionMode.isLocked'), 3.0), 'still locked')
    time.sleep(0.8)


@lock.test
def lock_screen_setting_off(o):
    unlock(o)  # from the test before
    gear = 'Main.keyboard._keyboard?._suit?._settingsButton?.visible ?? null'
    set_config(o, lock_screen=False)
    try:
        lock_and_tap_entry(o)
        kind = o.s.eval('Main.keyboard._keyboard ? (Main.keyboard._keyboard._suit ? "suit" : "gnome") : null')
        shot(o, 'lock-screen-gnome-keyboard')
        expect(kind == 'gnome', f'keyboard on the lock screen: {kind}, want GNOME\'s')
        expect(o.shown(), "GNOME's keyboard did not show on the lock screen")
    finally:
        unlock(o)
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown after unlocking')
    kind = o.s.eval('Main.keyboard._keyboard?._suit ? "suit" : "gnome"')
    expect(kind == 'suit', f'after unlocking: {kind}')
    o.type('ok')
    expect(o.text().lower().endswith('ok'), f'typed {o.text()!r}')
    # back on: ours on the lock screen again, without the gear key (SUIT cannot open there)
    set_config(o)
    try:
        lock_and_tap_entry(o)
        kind = o.s.eval('Main.keyboard._keyboard?._suit ? "suit" : "gnome"')
        expect(kind == 'suit' and o.shown(), f'lock screen keyboard: {kind}, shown {o.shown()}')
        expect(o.s.eval(gear) is False, f'gear key on the lock screen: {o.s.eval(gear)}')
    finally:
        unlock(o)


# =========================================================================== chromium
chromium = Suite('chromium', ('1280x800',))

PAGE = '''<!doctype html><meta charset="utf-8"><title>osk-chromium:</title>
<body style="font:24px sans-serif;margin:40px">
<input id="t" style="font-size:28px;width:80%" placeholder="text">
<input id="n" inputmode="numeric" style="font-size:28px;width:80%;margin-top:20px" placeholder="number">
<script>for (const e of document.querySelectorAll('input')) e.addEventListener('input', () =>
 document.title = 'osk-chromium:' + document.getElementById('t').value + '|' + document.getElementById('n').value);</script>'''


@chromium.test
def chromium_text_input(o):
    page = os.path.join(nested.WORK, 'page.html')
    with open(page, 'w') as f:
        f.write(PAGE)
    # No IME flags: Chromium 158 speaks text-input-v3 on Wayland by default
    p = o.s.run(['chromium-browser', '--no-first-run', '--no-default-browser-check', '--disable-gpu', f'--user-data-dir={nested.WORK}/chromium',
                 '--window-position=0,40', '--window-size=1200,700', f'file://{page}'], log_name='chromium.log')
    try:
        win = wait_for(lambda: o.s.eval('''(() => { const w = global.display.list_all_windows().find(w => (w.get_title() ?? '').startsWith('osk-chromium'));
            if (!w) return null; const f = w.get_frame_rect(); return [f.x, f.y, f.width, f.height]; })()'''), 25, 0.5)
        expect(win, 'chromium window did not appear')
        time.sleep(2.0)
        # the text input sits near the top of the page (a page still loading may miss a tap)
        for _ in range(3):
            o.s.tap(win[0] + 200, win[1] + 130)
            shown = wait_for(o.shown, 2.5)
            if shown:
                break
        expect(shown, 'keyboard did not open for a Chromium text field')
        settled(o)
        shot(o, 'chromium')
        o.type('Hi there')
        title = ''
        for _ in range(20):
            title = o.s.eval('global.display.focus_window?.get_title()') or ''
            if 'osk-chromium:Hi there|' in title:
                break
            time.sleep(0.1)
        expect('osk-chromium:Hi there|' in title, f'chromium got {title!r}')

        # swipe typing: the word, a pick from the strip (Chromium deletes the old word
        # through the input method) and backspace taking a swiped word back
        def chromium_text():
            time.sleep(0.3)
            t = o.s.eval('global.display.focus_window?.get_title()') or ''
            return t.split(':', 1)[1].split('|')[0] if t.startswith('osk-chromium:') else t

        expect(wait_for(lambda: o.glide()['ready'], 5.0), 'the word list did not load')
        o.swipe('world')
        expect(chromium_text() == 'Hi there world', f'swiped into chromium: {chromium_text()!r}')
        other = o.glide()['words'][2]
        o.slot(2)
        expect(chromium_text() == f'Hi there {other}', f'picked {other!r} in chromium: {chromium_text()!r}')
        o.tap_key('backspace')
        expect(chromium_text() == 'Hi there ', f'backspace after a swipe in chromium: {chromium_text()!r}')
        # typing aids: a typo corrected at the space, Backspace brings it back
        o.type('teh ')
        expect(chromium_text() == 'Hi there the ', f'autocorrect in chromium: {chromium_text()!r} '
               f'(hints {o.s.eval("Main.inputMethod.content_hints")})')
        o.tap_key('backspace')
        expect(chromium_text() == 'Hi there teh', f'undo in chromium: {chromium_text()!r}')
    finally:
        p.terminate()


# =========================================================================== apps
apps = Suite('apps', ('1280x800',))


@apps.test
def maximized_window_lifts(o):
    # A maximized window cannot move: its picture is lifted instead, and taps follow it
    o.stop_probe()
    o.start_probe(maximize=True)
    try:
        o.tap_field('bottom')
        expect(wait_for(o.shown, 1.5), 'not shown')
        time.sleep(0.5)
        w = o.window('osk-probe')
        kb_top = o.info()['Y']
        expect(w['ay'] + w['h'] - 8 <= kb_top, f'bottom field still under the keyboard: {w}, keyboard at {kb_top}')
        o.type('hi')
        expect(o.text('bottom').lower() == 'hi', f"bottom got {o.text('bottom')!r}")
        # the url field, where it is drawn now
        o.s.tap(640, w['ay'] + 46 + 8 + 20 + 6 * 46)
        time.sleep(0.6)
        o.type('zz')
        expect(o.text('url') == 'zz', f"url got {o.text('url')!r} (taps do not follow the lifted window)")
        o.s.eval('Main.keyboard._keyboard._suit.close(true); 1')
        back = wait_for(lambda: o.window('osk-probe')['ay'] == w['y'], 1.5)
        expect(back, f"window not put back: {o.window('osk-probe')}")
    finally:
        o.stop_probe()
        o.start_probe()


@apps.test
def gnome_settings_search(o):
    if not shutil.which('gnome-control-center'):
        return  # not installed: nothing to check
    p = o.s.run(['gnome-control-center', 'sound'], log_name='gcc.log')
    try:
        win = wait_for(lambda: o.s.eval('''(() => { const w = global.display.focus_window;
            if (!w || w.get_wm_class() !== 'org.gnome.Settings') return null; const f = w.get_frame_rect(); return [f.x, f.y, f.width, f.height]; })()'''), 20, 0.5)
        expect(win, 'Settings did not open')
        time.sleep(1.5)
        # the search button at the top left of the sidebar
        o.s.tap(win[0] + 22, win[1] + 22)
        expect(wait_for(o.shown, 2.0), 'keyboard did not open for the Settings search')
        o.type('audio')
        text = wait_for(lambda: (o.s.eval('Main.inputMethod._surroundingText') or '').lower() == 'audio', 1.5)
        shot(o, 'apps-settings-search')
        expect(text, f"search got {o.s.eval('Main.inputMethod._surroundingText')!r}")
    finally:
        p.terminate()


@apps.test
def shell_dialog_entry(o):
    # Shell dialogs with an entry (polkit, Wi-Fi password, run dialog) take focus on their own:
    # after a touch the keyboard opens for them
    o.s.eval('Main.keyboard._keyboard?._suit.close(true); 1')
    o.s.tap(1200, 400)  # the wallpaper
    time.sleep(0.3)
    o.s.eval('Main.openRunDialog(); 1')
    shown = wait_for(o.shown, 2.0)
    shot(o, 'apps-shell-dialog')
    try:
        expect(shown, 'keyboard did not open for a shell dialog entry')
        o.type('abc')
        text = o.s.eval('global.stage.key_focus?.text ?? null')
        expect(text == 'abc', f'dialog entry got {text!r}')
    finally:
        o.s.eval('oskTest.key(Clutter.KEY_Escape); 1')
        time.sleep(0.6)
    expect(wait_for(lambda: not o.shown(), 1.0), 'keyboard stayed after the dialog closed')


# =========================================================================== cycles
cycles = Suite('cycles', ('1280x800',))


@cycles.test
def enable_disable_cycles(o):
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown')
    for n in range(25):
        o.s.eval('Main.extensionManager.disableExtension("osk@suit"); 1')
        o.s.eval('Main.extensionManager.enableExtension("osk@suit"); 1')
        if n % 5 == 0:
            o.tap_field('text', wait=0.4)
    kids = o.s.eval('Main.layoutManager.keyboardBox.get_n_children()')
    expect(kids <= 1, f'{kids} keyboards in the keyboard box')
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown after cycles')
    o.type('ok')
    expect(o.text().lower().endswith('ok'), f'typed {o.text()!r}')
    # disabled: GNOME's own keyboard comes back
    o.s.eval('Main.extensionManager.disableExtension("osk@suit"); 1')
    time.sleep(0.3)
    name = o.s.eval('Main.keyboard._keyboard ? Main.keyboard._keyboard.name : null')
    expect(name in (None, 'keyboard'), f'stock keyboard not restored: {name}')
    o.s.eval('Main.extensionManager.enableExtension("osk@suit"); 1')


@cycles.test
def lock_unlock_cycles(o):
    for _ in range(3):
        o.s.eval('Main.screenShield.lock(false); 1')
        time.sleep(1.0)
        o.s.eval('Main.screenShield.deactivate(false); 1')
        time.sleep(1.0)
    state = o.s.eval('Main.extensionManager.lookup("osk@suit").state')
    expect(state == 1, f'extension state {state} after lock cycles')
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown after lock cycles')


# =========================================================================== glide
glide = Suite('glide', ('1280x800',))


def glide_field(o, field='text'):
    fresh_field(o, field)
    expect(wait_for(lambda: o.glide()['ready'], 5.0), 'the word list did not load')


@glide.test
def glide_word(o):
    glide_field(o)
    o.swipe('hello')
    expect(o.text() == 'hello', f'swiped {o.text()!r}')
    g = o.glide()
    expect(g['strip'] and g['words'][1] == 'hello', f'strip {g}')
    shot(o, 'glide-strip', kb_area(o))


@glide.test
def glide_sentence(o):
    glide_field(o)
    for w in ('we', 'are', 'going', 'to', 'have', 'a', 'great', 'time'):
        if len(w) > 1:
            o.swipe(w)
        else:
            o.type(w)
    expect(o.text() == 'we are going to have a great time', f'swiped {o.text()!r}')


@glide.test
def glide_trail(o):
    glide_field(o)
    steps = o.swipe_steps('keyboard', speed=1.5)
    ms = o.s.eval(f'oskTest.gesture({json.dumps(steps)})')
    time.sleep(ms / 1000 * 0.75)
    g = o.glide()
    trail = o.s.eval('Main.keyboard._keyboard._suit._glide._trail.area.visible')
    shot(o, 'glide-trail', kb_area(o))
    time.sleep(ms / 1000 * 0.25 + 0.5)
    expect(trail, 'no trail while swiping')
    expect(g['strip'] and g['words'][1], f'no live word while swiping: {g}')
    expect(o.text() == 'keyboard', f'swiped {o.text()!r}')
    trail = o.s.eval('Main.keyboard._keyboard._suit._glide._trail.area.visible')
    expect(not trail, 'the trail stayed after the finger lifted')


@glide.test
def glide_backspace_undo(o):
    glide_field(o)
    o.swipe('hello')
    o.swipe('world')
    o.tap_key('backspace')
    time.sleep(0.2)
    expect(o.text() == 'hello ', f'backspace after a swipe left {o.text()!r}')
    g = o.glide()
    expect(g['last'] is None and 'world' not in g['words'], f'the swiped word\'s strip stayed after undo: {g}')
    o.type('there')
    expect(o.text() == 'hello there', f'typed {o.text()!r}')
    o.tap_key('backspace')
    time.sleep(0.2)
    expect(o.text() == 'hello ther', f'an ordinary backspace took {o.text()!r}')


@glide.test
def glide_pick(o):
    glide_field(o)
    o.swipe('hello')
    o.swipe('world')
    g = o.glide()
    expect(g['strip'] and g['words'][1] == 'world' and g['words'][2], f'strip {g}')
    other = g['words'][2]
    o.slot(2)
    expect(o.text() == f'hello {other}', f'picked {other!r}: {o.text()!r}')
    g = o.glide()
    expect(g['words'][1] == other and 'world' in g['words'], f'the pick goes to the middle: {g}')
    o.slot(0 if g['words'][0] == 'world' else 2)
    expect(o.text() == 'hello world', f'picked back: {o.text()!r}')
    o.swipe('again')
    expect(o.text() == 'hello world again', f'after picks: {o.text()!r}')


@glide.test
def glide_spaces_and_punctuation(o):
    glide_field(o)
    o.swipe('hello')
    o.tap_key(',')
    o.swipe('this')
    o.tap_key('.')
    o.swipe('works')
    o.tap_key('space')
    o.swipe('well')
    o.tap_key('a')
    # a word swiped after a full stop starts a sentence
    expect(o.text() == 'hello, this. Works well a', f'typed {o.text()!r}')


@glide.test
def glide_shift(o):
    glide_field(o)
    o.tap_key('shift')
    o.swipe('hello')
    expect(o.text() == 'Hello', f'shift once: {o.text()!r}')
    words = o.glide()['words']
    expect(all(w[:1].isupper() for w in words if w), f'the other words in the strip: {words}')
    expect(o.info()['shift'] == 'off', 'shift stayed on after the swipe')
    o.tap_key('shift', gap=0.0)
    o.tap_key('shift')
    o.swipe('world')
    o.tap_key('shift')
    expect(o.text() == 'Hello WORLD', f'caps lock: {o.text()!r}')


@glide.test
def glide_not_in_passwords(o):
    glide_field(o, 'password')
    o.swipe('hello')
    expect(o.text('password') == 'o', f'a slide in a password field typed {o.text("password")!r}')
    expect(not o.glide()['strip'], 'strip in a password field')


@glide.test
def glide_field_emptied_by_the_app(o):
    glide_field(o)
    o.swipe('hello')
    o.clear_probe()   # the app empties the field without telling the input method
    time.sleep(0.3)
    expect(not o.glide()['strip'], 'strip stayed after the field was emptied')
    o.swipe('world')
    expect(o.text() == 'world', f'after the app emptied the field: {o.text()!r}')


@glide.test
def glide_learns_typed_words(o):
    glide_field(o)
    o.swipe('glimbo')
    expect(o.text() != 'glimbo', 'an unknown word was swiped before it was learned')
    o.clear_probe()
    o.type('glimbo glimbo ')
    o.clear_probe()
    time.sleep(0.3)
    o.swipe('glimbo')
    expect(o.text() == 'glimbo', f'after typing it twice: {o.text()!r}')
    words = os.path.join(nested.WORK, 'home', '.local', 'state', 'suit', 'osk-words.json')
    expect(wait_for(lambda: os.path.exists(words), 4.0), 'learned words not saved')
    expect(os.stat(words).st_mode & 0o077 == 0, f'osk-words.json is readable by others: {oct(os.stat(words).st_mode)}')


@glide.test
def glide_waits_for_the_word_list(o):
    """Swipes made before the word list has loaded (a slow board, the first seconds of a
    session) wait for it, in order, instead of typing the last key."""
    shared = f'{SUIT}._ctx.glide'
    held = lambda: o.s.eval(f'{GLIDE}._held.length')
    glide_field(o)
    try:
        o.s.eval(f'{shared}.unload(); {shared}.paused = true; 1')
        o.swipe('hello')
        words = o.glide()['words']
        expect(held() == 1 and words[1] == '…', f'the swipe did not wait: strip {words}, text {o.text()!r}')
        shot(o, 'glide-waits', kb_area(o))
        o.swipe('world')
        expect(held() == 2 and o.text() == '', f'typed while loading: {o.text()!r}')
        o.s.eval(f'{shared}.paused = false; 1')
        expect(wait_for(lambda: o.text() == 'hello world', 6.0), f'after loading: {o.text()!r}')
        expect(o.glide()['words'][1] == 'world', f'strip {o.glide()}')
        # a key tapped meanwhile: the loading finishes at once, the swiped word comes first
        o.tap_key('space')
        o.s.eval(f'{shared}.unload(); {shared}.paused = true; 1')
        o.swipe('again')
        expect(held() == 1, 'the swipe did not wait')
        o.tap_key('space')
        o.type('and')
        expect(o.text() == 'hello world again and', f'a key after a waiting swipe: {o.text()!r}')
        expect(held() == 0 and o.glide()['ready'], 'still waiting')
    finally:
        o.s.eval(f'{shared}.paused = false; 1')


@glide.test
def glide_german(o):
    glide_field(o)
    o.tap_key('globe')
    expect(o.info()['layout'] == 'de', 'no German layout')
    expect(wait_for(lambda: o.glide()['ready'], 5.0), 'the German word list did not load')
    for w in ('schön', 'straße', 'heute'):
        o.swipe(w)
    expect(o.text() == 'schön Straße heute', f'swiped {o.text()!r}')
    o.tap_key('globe')


# =========================================================================== aids
# Typing aids for tapped words: suggestions, autocorrect, predictions, capitals
def aids_cleanup(o):
    o.s.eval(f'{ISM}.inputSources[0].activate(true); 1')
    reset_settings(o)


aids = Suite('aids', ('1280x800',), after=aids_cleanup)
GLIDE = 'Main.keyboard._keyboard._suit._glide'


def aids_field(o, field='text', caps=True, layout=None):
    """The field focused and empty (the app told so: focus from another field), the keyboard
    on letters with the word list loaded. caps=False: the capital at the start declined."""
    o.clear_probe()
    o.tap_field('email' if field != 'email' else 'text')
    o.tap_field(field)
    expect(wait_for(o.shown, 1.5), 'keyboard did not open')
    if o.info()['page'] != 'letters':
        o.tap_key('page:letters')
    if layout and o.info()['layout'] != layout:
        o.tap_key('globe')
        expect(wait_for(lambda: o.info()['layout'] == layout, 1.0), f'no {layout} layout')
    expect(wait_for(lambda: o.s.eval(f'!!{GLIDE}._index()'), 5.0), 'the word list did not load')
    time.sleep(0.15)
    if not caps and o.info()['shift'] == 'once':
        o.tap_key('shift')


def strip(o, want=None, timeout=1.0):
    """The strip's words (left, middle, right) once it shows (and has `want`), else []."""
    ok = wait_for(lambda: o.glide()['strip'] and (want is None or want in o.glide()['words']), timeout)
    return o.glide()['words'] if ok else []


def tap_word(o, word):
    words = strip(o, word)
    expect(word in words, f'{word!r} not in the strip: {o.glide()}')
    o.slot(words.index(word))


@aids.test
def aids_capitals(o):
    aids_field(o)
    expect(o.info()['shift'] == 'once', f'shift {o.info()["shift"]} in an empty field')
    o.type('hello. how')
    expect(o.text() == 'Hello. How', f'typed {o.text()!r}')
    expect(o.info()['shift'] == 'off', 'shift stayed on in a word')
    o.type('. ')
    expect(o.info()['shift'] == 'once', 'no capital after a full stop')
    shot(o, 'aids-capital', kb_area(o))
    o.tap_key('shift')
    expect(o.info()['shift'] == 'off', 'a tap on shift did not take the capital back')
    o.type('yes')
    expect(o.text() == 'Hello. How. yes', f'after declining: {o.text()!r}')
    o.type('. ')
    o.tap_key('shift', gap=0.0)
    o.tap_key('shift')
    expect(o.info()['shift'] == 'locked', f'a double tap gave {o.info()["shift"]}, not capitals')
    o.type('yes')
    expect(o.text() == 'Hello. How. yes. YES', f'capitals: {o.text()!r}')
    o.tap_key('shift')
    expect(o.info()['shift'] == 'off', 'capitals did not go off')


@aids.test
def aids_suggestions_and_picks(o):
    aids_field(o, caps=False)
    o.type('than')
    words = strip(o, 'thank')
    expect('thank' in words, f'no suggestions while typing: {o.glide()}')
    shot(o, 'aids-suggestions', kb_area(o))
    tap_word(o, 'thank')
    expect(o.text() == 'thank', f'picked: {o.text()!r}')
    # the next word's predictions; the space comes with what follows
    words = strip(o, 'you')
    expect('you' in words, f'no predictions after a pick: {o.glide()}')
    tap_word(o, 'you')
    expect(o.text() == 'thank you', f'predicted: {o.text()!r}')
    o.type('so much')
    expect(o.text() == 'thank you so much', f'after picks: {o.text()!r}')


@aids.test
def aids_autocorrect_and_undo(o):
    aids_field(o, caps=False)
    o.type('i saw teh')
    words = strip(o, '“teh”')
    expect(words[:2] == ['“teh”', 'the'], f'strip {o.glide()}')
    expect(o.text() == 'I saw teh', f'"i" not corrected: {o.text()!r}')
    shot(o, 'aids-correction', kb_area(o))
    o.tap_key('space')
    expect(o.text() == 'I saw the ', f'space did not correct: {o.text()!r}')
    o.tap_key('backspace')
    expect(o.text() == 'I saw teh', f'Backspace did not undo the correction: {o.text()!r}')
    words = strip(o, 'the')
    expect('the' in words and '“teh”' in words, f'no fixes offered after the undo: {o.glide()}')
    o.type(' cat')
    expect(o.text() == 'I saw teh cat', f'corrected again after the undo: {o.text()!r}')
    o.type(' recieve')
    o.tap_key(',')
    expect(o.text() == 'I saw teh cat receive,', f'a comma did not correct: {o.text()!r}')
    o.tap_key('backspace')
    expect(o.text() == 'I saw teh cat recieve,', f'Backspace after a comma: {o.text()!r}')


@aids.test
def aids_word_as_typed(o):
    # (words kept once stay kept for the session: each test its own typo)
    aids_field(o, caps=False)
    o.type('becuase')
    tap_word(o, '“becuase”')
    expect(o.text() == 'becuase', f'the word as typed changed: {o.text()!r}')
    o.type(' and becuase ')
    expect(o.text() == 'becuase and becuase ', f'a kept word was corrected: {o.text()!r}')


@aids.test
def aids_sentence_start_after_a_full_stop(o):
    aids_field(o, caps=False)
    expect(wait_for(lambda: o.glide()['ready'], 5.0), 'the swipe decoder did not load')
    o.type('it works.')
    words = strip(o)
    expect(words and all(w[:1].isupper() for w in words if w), f'predictions not capitalised: {words}')
    expect(o.info()['shift'] == 'off', 'shift on right after a full stop')
    o.swipe('great')
    expect(o.text() == 'it works. Great', f'swiped after a full stop: {o.text()!r}')


@aids.test
def aids_settings(o):
    set_config(o, suggestions=False)
    aids_field(o, caps=False)
    o.type('waht')
    time.sleep(0.3)
    expect(not o.glide()['strip'], 'suggestions with the setting off')
    o.tap_key('space')
    expect(o.text() == 'what ', f'autocorrect needs no suggestions: {o.text()!r}')
    expect(wait_for(lambda: o.glide()['ready'], 5.0), 'the swipe decoder did not load')
    o.swipe('world')
    expect(o.text() == 'what world' and o.glide()['strip'], f'swiping without suggestions: {o.text()!r} {o.glide()}')

    set_config(o, autocorrect=False)
    aids_field(o, caps=False)
    o.type('adn')
    words = strip(o, 'and')
    expect('and' in words and not any(w.startswith('“') for w in words), f'strip without autocorrect: {words}')
    o.tap_key('space')
    expect(o.text() == 'adn ', f'corrected with the setting off: {o.text()!r}')

    set_config(o, auto_caps=False)
    aids_field(o)
    expect(o.info()['shift'] == 'off', 'a capital with the setting off')
    o.type('hi. ')
    expect(o.info()['shift'] == 'off', 'a capital after a full stop with the setting off')

    set_config(o, glide=False, suggestions=False, autocorrect=False)
    expect(wait_for(lambda: o.s.eval(f'{SUIT}._ctx.glide._entries.size') == 0, 1.0),
           'the word lists stayed with swiping and the typing aids off')


@aids.test
def aids_not_in_passwords_or_the_shell(o):
    aids_field(o, 'password')
    expect(o.info()['shift'] == 'off', 'a capital in a password field')
    o.type('knwo ')
    expect(o.text('password') == 'knwo ', f'password field: {o.text("password")!r}')
    expect(not o.glide()['strip'], 'suggestions in a password field')
    # the shell's own entries (here the run dialog): commands and names, as typed
    o.s.eval('Main.keyboard._keyboard?._suit.close(true); 1')
    o.s.tap(1200, 400)
    time.sleep(0.3)
    o.s.eval('Main.openRunDialog(); 1')
    try:
        expect(wait_for(o.shown, 2.0), 'keyboard did not open for the run dialog')
        settled(o)
        expect(o.info()['shift'] == 'off', 'a capital in a shell entry')
        o.type('knwo ')
        text = o.s.eval('global.stage.key_focus?.text ?? null')
        expect(text == 'knwo ', f'shell entry got {text!r}')
        expect(not o.glide()['strip'], 'suggestions in a shell entry')
    finally:
        o.s.eval('oskTest.key(Clutter.KEY_Escape); 1')
        time.sleep(0.6)
    focus_probe(o)


@aids.test
def aids_german(o):
    aids_field(o, caps=False, layout='de')
    o.type('ich habe ein auto ')
    expect(o.text() == 'ich habe ein Auto ', f'German: {o.text()!r}')
    o.type('und fur ')
    expect(o.text() == 'ich habe ein Auto und für ', f'umlaut: {o.text()!r}')
    expect(wait_for(lambda: o.glide()['ready'], 5.0), 'the German swipe decoder did not load')
    o.swipe('auto')
    expect(o.text() == 'ich habe ein Auto und für Auto', f'swiped: {o.text()!r}')


# =========================================================================== settings
settings = Suite('settings', ('1280x800',), after=reset_settings)


def gear_button(o):
    return tuple(round(v) for v in o.s.eval('''(() => { const b = Main.keyboard._keyboard._suit._settingsButton;
        const [x, y] = b.get_transformed_position(); const [w, h] = b.get_transformed_size(); return [x + w / 2, y + h / 2]; })()'''))


def setting_key(o, act, item=None):
    """Centre of a settings panel key on the page shown now (None: not there)."""
    return o.s.eval(f'''(() => {{ const s = Main.keyboard._keyboard._suit; const p = s._pages.get(s._currentPage);
        const k = p?.keys.find(k => k.spec.type === 'setting' && k.spec.act === {json.dumps(act)} &&
            ({json.dumps(item)} === null || k.spec.item?.id === {json.dumps(item)}));
        if (!k) return null;
        const [x, y] = k.actor.get_transformed_position(); const [w, h] = k.actor.get_transformed_size();
        return [Math.round(x + w / 2), Math.round(y + h / 2)]; }})()''')


def panel_page(o):
    return o.s.eval('Main.keyboard._keyboard._suit._currentPage?.name ?? null')


def find_setting(o, item, act='tap'):
    """Turns the panel's pages until the item shows; its key's centre."""
    for _ in range(4):
        k = setting_key(o, act, item)
        if k:
            return k
        nxt = o.s.eval('''(() => { const s = Main.keyboard._keyboard._suit; const p = s._pages.get(s._currentPage);
            const k = p.keys.find(k => k.spec.act === 'page' && k.spec.dir === 1 && !k.spec.off);
            if (!k) return null; const [x, y] = k.actor.get_transformed_position();
            const [w, h] = k.actor.get_transformed_size(); return [Math.round(x + w / 2), Math.round(y + h / 2)]; })()''')
        expect(nxt, f'setting {item} not in the panel')
        o.s.tap(*nxt)
        time.sleep(0.25)
    raise AssertionError(f'setting {item} not found')


def read_config():
    with open(CONFIG) as f:
        return json.load(f)


@settings.test
def settings_panel(o):
    fresh_field(o)
    o.s.tap(*gear_button(o))
    expect(wait_for(lambda: panel_page(o) == 'settings', 1.0), f'panel did not open: {panel_page(o)}')
    expect(o.s.eval(f'{SUIT}._settingsButton.checked'), 'gear key not shown as on')
    shot(o, 'settings-panel', kb_area(o, 20))
    # a size: +, then a tap on the value goes back to 100 %
    o.s.tap(*setting_key(o, 'inc', 'height'))
    expect(wait_for(lambda: read_config().get('height') == 105, 1.5), f'+ did not save: {read_config()}')
    o.s.tap(*setting_key(o, 'inc', 'height'))
    expect(wait_for(lambda: o.s.eval(f'{EXT}._config.height') == 110, 1.5), 'not applied')
    expect(panel_page(o) == 'settings', 'panel closed after a change')
    shot(o, 'settings-panel-110', kb_area(o, 20))
    o.s.tap(*setting_key(o, 'tap', 'height'))
    expect(wait_for(lambda: read_config().get('height') == 100, 1.5), f'reset did not save: {read_config()}')
    # a switch, on another page maybe
    o.s.tap(*find_setting(o, 'autocorrect'))
    expect(wait_for(lambda: read_config().get('autocorrect') is False, 1.5), f'switch did not save: {read_config()}')
    expect(o.s.eval(f'{EXT}._config.autocorrect') is False, 'switch not applied')
    # the lock from the panel
    o.clear_probe()
    o.s.tap(*find_setting(o, 'lock'))
    expect(wait_for(lambda: o.s.eval(f'{EXT}._locked') is True, 1.0), 'lock from the panel did not come on')
    o.s.tap(*find_setting(o, 'lock'))
    expect(wait_for(lambda: o.s.eval(f'{EXT}._locked') is False, 1.0), 'lock from the panel did not go off')
    # back to the keys, typing works
    o.s.tap(*setting_key(o, 'back'))
    expect(wait_for(lambda: panel_page(o) == 'letters', 1.0), f'back: {panel_page(o)}')
    o.type('ok')
    expect(o.text() == 'ok', f'typed {o.text()!r}')
    # hiding closes it: opens on the keys next time
    o.s.tap(*gear_button(o))
    expect(wait_for(lambda: panel_page(o) == 'settings', 1.0), 'panel did not open again')
    hide_keyboard(o)
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown')
    expect(panel_page(o) == 'letters', f'reopened on {panel_page(o)}')


@settings.test
def minimal_mode(o):
    fresh_field(o)
    h0 = o.info()['H']
    set_config(o, minimal=True)
    try:
        expect(wait_for(lambda: not o.s.eval(f'{SUIT}._toolbar.visible'), 1.0), 'top row still shown')
        expect(o.info()['H'] < h0, f'not shorter without the top row: {h0} -> {o.info()["H"]}')
        o.find('settings')
        expect(not any(k['type'] == 'globe' for k in o.info()['keys']), 'globe key still there')
        shot(o, 'settings-minimal', kb_area(o, 20))
        o.type('min')
        expect(o.text() == 'min', f'typed {o.text()!r}')
        # the settings key opens the panel, with the toolbar's keys first
        o.tap_key('settings')
        expect(wait_for(lambda: panel_page(o) == 'settings', 1.0), 'settings key did not open the panel')
        shot(o, 'settings-minimal-panel', kb_area(o, 20))
        o.s.tap(*setting_key(o, 'tap', 'float'))
        expect(wait_for(lambda: o.info()['floating'], 1.5), 'Float tile did not float')
        time.sleep(0.6)
        expect(not o.s.eval(f'{SUIT}._toolbar.visible'), 'floating has a top row')
        shot(o, 'settings-minimal-floating', kb_area(o, 20))
        # floating: the floating sizes
        expect(setting_key(o, 'tap', 'float_height') or panel_page(o) != 'settings', 'no floating height')
        if panel_page(o) != 'settings':
            o.tap_key('settings')
            expect(wait_for(lambda: panel_page(o) == 'settings', 1.0), 'panel did not open when floating')
        expect(setting_key(o, 'tap', 'float_height'), 'no floating key height in the panel')
        o.s.tap(*setting_key(o, 'tap', 'float'))  # Dock
        expect(wait_for(lambda: not o.info()['floating'], 1.5), 'Dock tile did not dock')
        time.sleep(0.6)
        if panel_page(o) != 'settings':
            o.tap_key('settings')
        o.s.tap(*setting_key(o, 'tap', 'hide'))
        expect(wait_for(lambda: not o.shown(), 1.0), 'Hide tile did not hide')
    finally:
        if o.info()['floating']:
            o.s.eval(f'{SUIT}.setFloating(false); 1')
            time.sleep(0.7)
        set_config(o)
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown')
    expect(o.s.eval(f'{SUIT}._toolbar.visible'), 'top row not back after minimal mode')
    o.find('globe')


@settings.test
def docked_key_size(o):
    fresh_field(o)
    span = lambda: (lambda ks: max(k['x'] + k['w'] for k in ks) - min(k['x'] for k in ks))(
        [k for k in o.info()['keys'] if k['type'] == 'char'])
    w0, h0 = span(), o.info()['H']
    set_config(o, dock_width=70, height=80)
    area = o.s.eval(f'{SUIT}._areaW')
    expect(wait_for(lambda: area * 0.6 < span() <= area * 0.71, 1.5), f'keys {w0} -> {span()} of {area}, want 70 %')
    expect(o.info()['H'] < h0, 'not lower at 80 %')
    expect(o.info()['W'] == 1280, 'docked keyboard no longer spans the screen')
    shot(o, 'settings-dock-70', kb_area(o, 20))
    o.type('narrow')
    expect(o.text() == 'narrow', f'typed {o.text()!r}')
    # technician mode keeps the standard size
    o.s.tap(*tech_button(o))
    expect(wait_for(lambda: o.info()['tech'], 1.0), 'technician mode did not come on')
    time.sleep(0.4)
    pcs = [k for k in o.info()['keys'] if k['type'] == 'pc']
    expect(max(k['x'] + k['w'] for k in pcs) - min(k['x'] for k in pcs) > 1180, 'technician keys narrowed')
    o.s.tap(*tech_button(o))
    expect(wait_for(lambda: not o.info()['tech'], 1.0), 'technician mode did not go off')
    set_config(o)


def hide_keyboard(o):
    if o.shown():
        o.s.tap(*hide_button(o))
        expect(wait_for(lambda: not o.shown(), 1.0), 'did not hide')
        time.sleep(0.3)


def popup_after(o, key, ms):
    """Holds a key for ms: whether its long-press choices are open by then (then lets go far away)."""
    o.s.eval(f"oskTest.down({key['cx']}, {key['cy']}); 1")
    time.sleep(ms / 1000)
    opened = bool(o.alt_cells())
    o.s.eval(f"oskTest.move({key['cx']}, 20); 1")
    time.sleep(0.05)
    o.s.eval('oskTest.up(); 1')
    time.sleep(0.15)
    return opened


@settings.test
def snippets_panel(o):
    fresh_field(o)
    expect(not o.s.eval(f'{SUIT}._snippetButton.visible'), 'snippet key without snippets')
    set_config(o, snippets=[{'name': 'Greeting', 'text': 'Hello there', 'enter': False},
                            {'name': '', 'text': 'ls -la', 'enter': True}])
    expect(wait_for(lambda: o.s.eval(f'{SUIT}._snippetButton.visible'), 1.0), 'no snippet key')
    button = lambda: o.s.eval(f'''(() => {{ const b = {SUIT}._snippetButton;
        const [x, y] = b.get_transformed_position(); const [w, h] = b.get_transformed_size();
        return [Math.round(x + w / 2), Math.round(y + h / 2)]; }})()''')
    tiles = lambda: [k for k in o.info()['keys'] if k['type'] == 'snippet']
    o.s.tap(*button())
    expect(wait_for(lambda: o.info()['page'] == 'snippets', 1.0), 'no snippet panel')
    shot(o, 'snippets', kb_area(o))
    expect(len(tiles()) == 2, f'{len(tiles())} snippet tiles')
    t = tiles()[0]
    o.s.tap(round(t['cx']), round(t['cy']))
    expect(wait_for(lambda: o.text() == 'Hello there', 1.0), f'snippet typed {o.text()!r}')
    expect(o.info()['page'] == 'letters', 'the keys did not come back after a snippet')
    # with Enter after it (a new line in a text view)
    o.tap_field('multi')
    o.s.tap(*button())
    expect(wait_for(lambda: o.info()['page'] == 'snippets', 1.0), 'no snippet panel')
    t = tiles()[1]
    o.s.tap(round(t['cx']), round(t['cy']))
    expect(wait_for(lambda: o.text('multi') == 'ls -la\n', 1.0), f'snippet with Enter typed {o.text("multi")!r}')
    # the way back without typing
    o.s.tap(*button())
    expect(wait_for(lambda: o.info()['page'] == 'snippets', 1.0), 'no snippet panel')
    back = o.find('snipback')
    o.s.tap(round(back['cx']), round(back['cy']))
    expect(wait_for(lambda: o.info()['page'] == 'letters', 1.0), 'the keys did not come back')
    expect(o.text('multi') == 'ls -la\n', f'the way back typed {o.text("multi")!r}')
    # none left: the key goes
    set_config(o)
    expect(wait_for(lambda: not o.s.eval(f'{SUIT}._snippetButton.visible'), 1.0), 'snippet key stayed')


@settings.test
def number_row_off_by_default(o):
    fresh_field(o)
    i = o.info()
    expect(key_rows(i) == 4, f'{key_rows(i)} key rows, want 4')
    expect(not any(k['text'] == '1' for k in i['keys']), 'a digit key on the letters page')
    hints = ''.join(k['hint'] or '' for k in i['keys'])
    expect(hints == '1234567890', f'digit hints {hints!r}')
    shot(o, 'settings-default', kb_area(o))
    q = o.find('q', i)
    o.s.eval(f"oskTest.down({q['cx']}, {q['cy']}); 1")
    time.sleep(o.long_press_ms() / 1000 + 0.2)
    cells = o.alt_cells()
    shot(o, 'settings-digit-popup', kb_area(o, 160))
    o.s.eval('oskTest.up(); 1')
    expect(cells and cells[0]['label'] == '1' and cells[0]['selected'], f'q popup {cells}')
    expect(o.text() == '1', f'long press on q typed {o.text()!r}')
    o.type('a2b')
    expect(o.text() == '1a2b', f'typed {o.text()!r}')


@settings.test
def number_row_setting(o):
    fresh_field(o)
    h4 = o.info()['H']
    set_config(o, number_row=True)
    expect(wait_for(lambda: key_rows(o.info()) == 5, 1.5), 'no number row')
    i = o.info()
    row = o.s.eval('Main.keyboard._keyboard._suit._rowH')
    expect(abs(i['H'] - h4 - row) <= 2, f'height {h4} -> {i["H"]}, want one row ({row:.1f}) more')
    expect(not any(k['hint'] for k in i['keys']), 'digit hints next to a number row')
    shot(o, 'settings-number-row', kb_area(o))
    o.type('7x')
    expect(o.text() == '7x', f'typed {o.text()!r}')
    set_config(o)
    expect(wait_for(lambda: o.info()['H'] == h4 and key_rows(o.info()) == 4, 1.5), 'number row did not go away')


@settings.test
def password_fields_get_number_row(o):
    fresh_field(o)
    h4 = o.info()['H']
    o.tap_field('password')
    expect(wait_for(lambda: key_rows(o.info()) == 5, 1.5), 'no number row in the password field')
    expect(o.info()['H'] > h4, 'keyboard did not grow for the number row')
    shot(o, 'settings-password', kb_area(o))
    o.type('pw12')
    expect(o.text('password') == 'pw12', f'password field {o.text("password")!r}')
    o.tap_field('text')
    expect(wait_for(lambda: key_rows(o.info()) == 4 and o.info()['H'] == h4, 1.5), 'number row stayed after the password field')


@settings.test
def symbol_hints_setting(o):
    set_config(o, symbol_hints=True)
    fresh_field(o)
    i = o.info()
    hints = {k['text']: k['hint'] for k in i['keys'] if k['hint']}
    expect(hints.get('a') == '@' and hints.get('z') == '*' and hints.get('q') == '1', f'hints {hints}')
    shot(o, 'settings-symbol-hints', kb_area(o))
    o.type('a@b?')
    expect(o.text() == 'a@b?', f'typed {o.text()!r}')


@settings.test
def flat_key_style(o):
    fresh_field(o)
    look = lambda: o.s.eval('''(() => { const s = Main.keyboard._keyboard._suit;
        const k = s._pages.get(s._currentPage).keys.find(k => k.spec.text === 'g');
        return [s.actor.has_style_class_name('flat'), k.actor.get_theme_node().get_background_color().alpha]; })()''')
    expect(look() == [False, 255], f'tiles: {look()}')
    set_config(o, key_style='flat')
    expect(wait_for(lambda: look() == [True, 0], 1.5), f'flat: {look()}')
    shot(o, 'settings-flat', kb_area(o))
    g = o.find('g')
    o.s.eval(f"oskTest.down({g['cx']}, {g['cy']}); 1")
    time.sleep(0.1)
    pressed = o.s.eval('''(() => { const s = Main.keyboard._keyboard._suit;
        const k = s._pages.get(s._currentPage).keys.find(k => k.spec.text === 'g');
        return k.actor.get_theme_node().get_background_color().alpha; })()''')
    o.s.eval('oskTest.up(); 1')
    expect(pressed == 255, f'a pressed flat key does not light up (alpha {pressed})')
    o.type('lat')
    expect(o.text() == 'glat', f'typed {o.text()!r}')
    set_config(o)
    expect(wait_for(lambda: look() == [False, 255], 1.5), f'back to tiles: {look()}')


@settings.test
def floating_width_setting(o):
    fresh_field(o)
    o.s.tap(*float_button(o))
    try:
        expect(wait_for(lambda: o.info()['floating'], 1.0), 'did not float')
        time.sleep(0.6)
        w100 = o.info()['W']
        set_config(o, float_width=130)
        expect(wait_for(lambda: abs(o.info()['W'] - w100 * 1.3) <= 2, 1.5), f'130%: {w100} -> {o.info()["W"]}')
        shot(o, 'settings-float-130')
        o.type('wide')
        expect(o.text() == 'wide', f'typed {o.text()!r}')
        set_config(o, float_width=60)
        want = max(300, w100 * 0.6)
        expect(wait_for(lambda: abs(o.info()['W'] - want) <= 2, 1.5), f'60%: {o.info()["W"]}, want {want:.0f}')
        i = o.info()
        expect(i['X'] >= 16 and i['X'] + i['W'] <= 1280 - 16, f'off screen at x {i["X"]} w {i["W"]}')
    finally:
        set_config(o)
        if o.info()['floating']:
            o.s.tap(*float_button(o))
            time.sleep(0.7)
    expect(not o.info()['floating'], 'did not dock again')


@settings.test
def lift_window_setting(o):
    o.clear_probe()
    hide_keyboard(o)
    w0 = o.window('osk-probe')
    set_config(o, lift_window=False)
    o.tap_field('bottom', wait=0.9)
    expect(o.shown(), 'not shown for the bottom field')
    w1 = o.window('osk-probe')
    expect(abs(w1['y'] - w0['y']) <= 1, f'window moved with Lift Windows off: {w0["y"]} -> {w1["y"]}')
    o.type('x')
    expect(o.text('bottom').lower() == 'x', f'bottom field {o.text("bottom")!r}')
    hide_keyboard(o)
    set_config(o)
    o.tap_field('bottom', wait=0.9)
    w2 = o.window('osk-probe')
    expect(w2['y'] < w0['y'], f'window did not lift with the setting on: {w0["y"]} -> {w2["y"]}')
    # turned off while lifted: the window goes back
    set_config(o, lift_window=False)
    expect(wait_for(lambda: abs(o.window('osk-probe')['y'] - w0['y']) <= 1, 2.0),
           f'window stayed lifted: {o.window("osk-probe")["y"]}, was {w0["y"]}')
    hide_keyboard(o)


@settings.test
def long_press_delay_setting(o):
    fresh_field(o)
    a = o.find('a')
    set_config(o, long_press='long')
    expect(not popup_after(o, a, 420), 'long: choices open after 420 ms')
    expect(popup_after(o, a, 720), 'long: no choices after 720 ms')
    set_config(o, long_press='short')
    expect(popup_after(o, a, 330), 'short: no choices after 330 ms')
    set_config(o)
    expect(not popup_after(o, a, 230), 'medium: choices open after 230 ms')
    expect(popup_after(o, a, 480), 'medium: no choices after 480 ms')
    o.clear_probe()


@settings.test
def key_preview_setting(o):
    fresh_field(o)
    set_config(o, preview=False)
    g = o.find('g')
    pv = "Main.keyboard._keyboard._suit._preview.visible"
    o.s.eval(f"oskTest.down({g['cx']}, {g['cy']}); 1")
    time.sleep(0.12)
    off = o.s.eval(pv)
    o.s.eval('oskTest.up(); 1')
    expect(off is False, 'key preview shown with the setting off')
    expect(o.text() == 'g', f'typed {o.text()!r}')
    set_config(o)
    o.s.eval(f"oskTest.down({g['cx']}, {g['cy']}); 1")
    time.sleep(0.12)
    on = o.s.eval(pv)
    o.s.eval('oskTest.up(); 1')
    expect(on is True, 'no key preview with the setting on')


@settings.test
def space_cursor_setting(o):
    fresh_field(o)
    set_config(o, space_cursor=False)
    o.type('abc')
    sp = o.find('space')
    unit = o.s.eval('Main.keyboard._keyboard._suit._pages.get(Main.keyboard._keyboard._suit._currentPage).geometry.unit')
    dx = max(12, unit * 0.35) + max(9, unit * 0.3) * 2.5
    o.s.drag(round(sp['cx']), round(sp['cy']), round(sp['cx'] - dx), round(sp['cy']), 300, 15)
    o.type('X')
    expect(o.text() == 'abc X', f'a slide on space with the setting off: {o.text()!r}')


BS_SPY = '''(() => { const e = Main.keyboard._keyboard._suit._emitter;
    if (!e.__spy) { const f = e.deleteWord.bind(e); e.deleteWord = (...a) => { e.__words++; return f(...a); }; e.__spy = true; }
    e.__words = 0; return 1; })()'''


@settings.test
def backspace_words_setting(o):
    fresh_field(o)
    o.s.eval(BS_SPY)
    set_config(o, backspace_words=False)
    o.type('one two three four five')
    bs = o.find('backspace')
    o.s.long_press(round(bs['cx']), round(bs['cy']), 2400)
    words = o.s.eval('Main.keyboard._keyboard._suit._emitter.__words')
    expect(words == 0, f'{words} whole words deleted with the setting off')
    expect(o.text() == '', f'held Backspace left {o.text()!r}')
    set_config(o)
    o.s.eval(BS_SPY)
    o.type('one two three four five')
    o.s.long_press(round(bs['cx']), round(bs['cy']), 2400)
    words = o.s.eval('Main.keyboard._keyboard._suit._emitter.__words')
    expect(words > 0, 'no whole words deleted with the setting on')


@settings.test
def swipe_typing_setting(o):
    fresh_field(o)
    set_config(o, glide=False)
    o.swipe('hello')
    t = o.text()
    expect(t != 'hello' and len(t) <= 1, f'swiped {t!r} with swipe typing off')
    expect(o.glide()['last'] is None, 'a swiped word with swipe typing off')
    set_config(o)
    o.clear_probe()
    expect(wait_for(lambda: o.glide()['ready'], 5.0), 'the word list did not load again')
    o.swipe('hello')
    expect(o.text() == 'hello', f'swiped {o.text()!r} with swipe typing back on')


@settings.test
def languages_setting(o):
    fresh_field(o)
    set_config(o, layouts=['de'])
    expect(wait_for(lambda: o.info()['layout'] == 'de', 1.5), f'layout {o.info()["layout"]}')
    i = o.info()
    expect(not any(k['type'] == 'globe' for k in i['keys']), 'globe key with one language')
    shot(o, 'settings-only-german', kb_area(o))
    o.type('über')
    expect(o.text() == 'über', f'typed {o.text()!r}')
    set_config(o, layouts=['en'])
    expect(wait_for(lambda: o.info()['layout'] == 'en', 1.5), f'layout {o.info()["layout"]}')
    i = o.info()
    expect(not any(k['type'] == 'globe' for k in i['keys']), 'globe key with one language')
    expect(not any(k['text'] == 'ü' for k in i['keys']), 'German keys on the English layout')
    set_config(o)
    expect(wait_for(lambda: any(k['type'] == 'globe' for k in o.info()['keys']), 1.5), 'no globe key with two languages')


GESTURE = 'Main.keyboard._bottomDragGesture.enabled'


def edge_swipe(o):
    o.s.drag(640, 799, 640, 420, 350, 20)
    time.sleep(0.6)


@settings.test
def edge_swipe_setting(o):
    hide_keyboard(o)
    probe = "global.display.list_all_windows().find(w => w.get_title() === 'osk-probe')"
    o.s.eval(f'{probe}.minimize(); 1')
    try:
        time.sleep(0.6)
        focus = o.s.eval('global.display.focus_window?.get_title() ?? null')
        expect(focus is None, f'a window still has the focus: {focus}')
        expect(o.s.eval(GESTURE) is True, 'the bottom edge gesture is off')
        edge_swipe(o)
        expect(wait_for(o.shown, 1.5), 'a swipe up from the bottom edge did not open the keyboard')
        expect(o.s.eval('!!Main.keyboard._keyboard._suit'), 'not our keyboard')
        shot(o, 'settings-edge-swipe')
        hide_keyboard(o)
        set_config(o, edge_swipe=False)
        expect(wait_for(lambda: o.s.eval(GESTURE) is False, 1.0), 'gesture still on with the setting off')
        edge_swipe(o)
        expect(not o.shown(), 'the edge swipe opened the keyboard with the setting off')
        set_config(o)
        expect(wait_for(lambda: o.s.eval(GESTURE) is True, 1.0), 'gesture not back on')
        edge_swipe(o)
        expect(wait_for(o.shown, 1.5), 'edge swipe did not open the keyboard after turning it back on')
        hide_keyboard(o)
    finally:
        o.s.eval(f'(() => {{ const w = {probe}; w.unminimize(); w.activate(global.get_current_time()); return 1; }})()')
        time.sleep(0.6)


@settings.test
def gear_key_opens_suit(o):
    def gear():
        if panel_page(o) != 'settings':
            o.s.tap(*gear_button(o))
            expect(wait_for(lambda: panel_page(o) == 'settings', 1.0), 'panel did not open')
        return setting_key(o, 'suit') is not None
    lookup = ("(() => imports.gi.Shell.AppSystem.get_default().lookup_app('de.iterathor.suit.gtk.desktop')"
              "?.get_app_info()?.get_filename() ?? null)()")
    focus = lambda: o.s.eval('global.display.focus_window?.get_title() ?? null')
    fresh_field(o)
    expect(gear() is False, 'SUIT key shown without SUIT installed')
    # A stand-in with SUIT's app id and its open-page action (fake-suit.py)
    apps = os.path.join(nested.WORK, 'home', '.local', 'share', 'applications')
    desktop = os.path.join(apps, 'de.iterathor.suit.gtk.desktop')
    out = os.path.join(nested.WORK, 'fake-suit.out')
    with open(desktop, 'w') as f:
        f.write('[Desktop Entry]\nType=Application\nName=SUIT test stand-in\n'
                f'Exec=python3 -I {os.path.join(nested.HERE, "fake-suit.py")} {out}\n')
    events = lambda: open(out).read().splitlines() if os.path.exists(out) else []
    try:
        expect(wait_for(lambda: o.s.eval(lookup) == desktop, 8.0), f'the shell did not see the app: {o.s.eval(lookup)}')
        # Not running: the gear key starts it on the keyboard page
        hide_keyboard(o)
        o.tap_field('text')
        expect(wait_for(o.shown, 1.5), 'not shown')
        expect(gear() is True, 'no SUIT key with SUIT installed')
        shot(o, 'settings-gear-key', kb_area(o, 20))
        o.s.tap(*setting_key(o, 'suit'))
        expect(wait_for(lambda: not o.shown(), 1.0), 'keyboard still open after the gear key')
        expect(wait_for(lambda: events() == ['started keyboard'], 8.0), f'start: {events()}')
        expect(wait_for(lambda: focus() == 'fake-suit', 3.0), f'focus after the start: {focus()}')
        # Running: it switches to the page and comes to the front, no second start
        o.s.eval("(() => { const w = global.display.list_all_windows().find(w => w.get_title() === 'osk-probe'); "
                 "w.activate(global.get_current_time()); return 1; })()")
        expect(wait_for(lambda: focus() == 'osk-probe', 2.0), 'probe did not get the focus back')
        o.tap_field('text')
        expect(wait_for(o.shown, 1.5), 'not shown')
        expect(gear() is True, 'no SUIT key')
        o.s.tap(*setting_key(o, 'suit'))
        expect(wait_for(lambda: events() == ['started keyboard', 'open-page keyboard'], 4.0), f'running: {events()}')
        expect(wait_for(lambda: focus() == 'fake-suit', 3.0), f'SUIT not brought to the front: focus {focus()}')
        notices = o.s.eval('Main.messageTray.getSources().map(s => s.title)')
        expect(not notices, f'notifications: {notices}')
    finally:
        o.s.eval("(() => { global.display.list_all_windows().filter(w => w.get_title() === 'fake-suit')"
                 ".forEach(w => w.delete(global.get_current_time())); return 1; })()")
        os.remove(desktop)
    expect(wait_for(lambda: o.s.eval(lookup) is None, 8.0), 'the shell still sees the app')
    o.s.eval("(() => { const w = global.display.list_all_windows().find(w => w.get_title() === 'osk-probe'); "
             "w.activate(global.get_current_time()); return 1; })()")
    time.sleep(0.5)
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown')
    expect(gear() is False, 'SUIT key stayed after SUIT was removed')

# =========================================================================== technician mode
ISM = 'Main.panel.statusArea.keyboard._inputSourceManager'
SUIT = 'Main.keyboard._keyboard._suit'
HELD = f'[...{SUIT}._emitter._heldCodes]'
UI_INDEX = (f"(() => {{ const g = Main.layoutManager.keyboardBox.get_parent(); "
            f"return Main.uiGroup.get_children().indexOf(g); }})()")


def tech_cleanup(o):
    o.s.eval(f'{ISM}.inputSources[0].activate(true); 1')
    # technician mode is saved now: the next suite's session starts without it
    o.s.eval(f'(() => {{ const e = {EXT}; e._store.tech = false; e._writeStore(); return 1; }})()')
    reset_settings(o)


tech = Suite('tech', ('1280x800',), after=tech_cleanup)


def pc(o, name, **kw):
    return o.tap_key('pc:' + name, **kw)


def pc_key(o, name):
    return o.find('pc:' + name)


def tech_button(o):
    return o.s.eval(f'''(() => {{ const b = {SUIT}._techButton;
        const [x, y] = b.get_transformed_position(); const [w, h] = b.get_transformed_size();
        return [Math.round(x + w / 2), Math.round(y + h / 2)]; }})()''')


def tech_field(o, field='text'):
    """The probe field focused and empty, the keyboard open in technician mode."""
    o.clear_probe()
    if not o.shown() or o.probe_state().get('focus') != field:
        o.tap_field(field)
    expect(wait_for(o.shown, 1.5), 'keyboard did not open')
    if not o.info()['tech']:
        o.s.tap(*tech_button(o))
        expect(wait_for(lambda: o.info()['tech'], 1.0), 'technician mode did not come on')
    settled(o)


def focus_probe(o):
    o.s.eval("(() => { const w = global.display.list_all_windows().find(w => w.get_title() === 'osk-probe'); "
             "w.activate(global.get_current_time()); return 1; })()")
    expect(wait_for(lambda: o.s.eval('global.display.focus_window?.get_title() ?? null') == 'osk-probe', 2.0),
           'probe did not get the focus')


@tech.test
def tech_toggle(o):
    fresh_field(o)
    i = o.info()
    letters_h = i['H']
    expect(i['techButton'] and not i['techChecked'], f'technician key: visible {i["techButton"]} checked {i["techChecked"]}')
    o.s.tap(*tech_button(o))
    expect(wait_for(lambda: o.info()['page'] == 'pc', 1.0), 'the PC keyboard did not show')
    settled(o)
    i = o.info()
    shot(o, 'tech-us')
    expect(i['tech'] and i['techChecked'], 'technician key not shown as on')
    expect(key_rows(i) == 6, f'{key_rows(i)} rows')
    expect(i['H'] > letters_h, f'height {i["H"]} not above the letters keyboard {letters_h}')
    expect(not o.s.eval(f'{SUIT}._floatButton.visible'), 'float key shown in technician mode')
    names = {k['name'] for k in i['keys']}
    for n in ('ESC', 'F1', 'F12', 'SYSRQ', 'DELETE', 'TAB', 'CAPSLOCK', 'LEFTCTRL', 'LEFTMETA', 'LEFTALT',
              'RIGHTALT', 'COMPOSE', 'PAGEUP', 'PAGEDOWN', 'UP', 'DOWN', 'LEFT', 'RIGHT'):
        expect(n in names, f'no {n} key')
    space = pc_key(o, 'SPACE')
    expect(space['label'] == 'English (US)' or space['label'].startswith('English'), f'space bar {space["label"]!r}')
    # off and on again
    o.s.tap(*tech_button(o))
    expect(wait_for(lambda: o.info()['page'] == 'letters', 1.0), 'letters did not come back')
    expect(o.info()['H'] == letters_h, 'height not back')
    expect(o.s.eval(f'{SUIT}._floatButton.visible'), 'float key not back')
    tech_field(o)


@tech.test
def tech_typing(o):
    tech_field(o)
    for c in 'hello':
        pc(o, c.upper())
    expect(o.text() == 'hello', f'typed {o.text()!r}')
    # Shift latches for one key
    pc(o, 'LEFTSHIFT')
    expect(pc_key(o, 'LEFTSHIFT')['latched'], 'shift not latched')
    expect(pc_key(o, '1')['label'] == '!', 'the 1 key does not show ! with shift')
    pc(o, '1')
    expect(o.text() == 'hello!', f'shift 1 typed {o.text()!r}')
    expect(not pc_key(o, 'LEFTSHIFT')['latched'], 'shift still latched')
    # Ctrl+A selects all, the next key replaces it
    pc(o, 'LEFTCTRL')
    pc(o, 'A')
    pc(o, 'X')
    expect(o.text() == 'x', f'ctrl+a, x: {o.text()!r}')
    # Arrows and Fn: ← and Home
    pc(o, 'B')
    pc(o, 'LEFT')
    pc(o, 'C')
    expect(o.text() == 'xcb', f'left: {o.text()!r}')
    pc(o, 'FN')
    expect(pc_key(o, 'LEFT')['label'] == 'Home', 'Fn does not turn ← into Home')
    pc(o, 'LEFT')
    pc(o, 'D')
    expect(o.text() == 'dxcb', f'fn+left: {o.text()!r}')
    pc(o, 'FN')
    pc(o, 'RIGHT')  # End
    # Caps Lock: lit, capitals shown and typed
    pc(o, 'CAPSLOCK')
    expect(wait_for(lambda: pc_key(o, 'CAPSLOCK')['locked'], 1.0), 'caps lock key not lit')
    expect(pc_key(o, 'Q')['label'] == 'Q', 'no capitals with caps lock')
    pc(o, 'Q')
    pc(o, 'CAPSLOCK')
    expect(wait_for(lambda: not pc_key(o, 'CAPSLOCK')['locked'], 1.0), 'caps lock key still lit')
    expect(o.text() == 'dxcbQ', f'caps: {o.text()!r}')
    # Shift tapped twice locks, a third tap lets go
    pc(o, 'LEFTSHIFT', gap=0.0)
    pc(o, 'LEFTSHIFT')
    expect(pc_key(o, 'LEFTSHIFT')['locked'], 'shift not locked by a double tap')
    pc(o, 'Z')
    pc(o, 'Z')
    pc(o, 'LEFTSHIFT')
    pc(o, 'Z')
    expect(o.text() == 'dxcbQZZz', f'shift lock: {o.text()!r}')
    # A held character key types once (no eeeeee when a lift gets lost); a held editing key repeats
    o.clear_probe()
    k = pc_key(o, 'B')
    o.s.tap(round(k['cx']), round(k['cy']), 1300)
    expect(o.text() == 'b', f'held character key typed {o.text()!r}')
    for c in 'cdefghij':
        pc(o, c.upper())
    pc(o, 'LEFT', hold=1300)
    pc(o, 'X')
    expect(o.text() == 'xbcdefghij', f'held arrow did not repeat to the start: {o.text()!r}')
    n = len(o.text())
    # Backspace, Del
    pc(o, 'FN')
    pc(o, 'RIGHT')  # End
    pc(o, 'BACKSPACE')
    expect(len(o.text()) == n - 1, 'backspace')
    pc(o, 'FN')
    pc(o, 'LEFT')
    pc(o, 'DELETE')
    expect(len(o.text()) == n - 2, 'delete')
    expect(o.s.eval(HELD) == [], f'codes still down: {o.s.eval(HELD)}')
    # A finger held on Ctrl works like a physical one: Ctrl+A, Ctrl+X while it stays down
    o.clear_probe()
    for c in 'abc':
        pc(o, c.upper())
    ctrl, a, x = pc_key(o, 'LEFTCTRL'), pc_key(o, 'A'), pc_key(o, 'X')
    o.s.gesture([[0, 'down', ctrl['cx'], ctrl['cy'], 1], [80, 'down', a['cx'], a['cy'], 0], [60, 'up', 0, 0, 0],
                 [80, 'down', x['cx'], x['cy'], 0], [60, 'up', 0, 0, 0], [80, 'up', 0, 0, 1]])
    time.sleep(0.2)
    expect(o.text() == '', f'held ctrl, a, x: {o.text()!r}')
    expect(not pc_key(o, 'LEFTCTRL')['latched'], 'a used held Ctrl latched')
    expect(o.s.eval(HELD) == [], f'codes still down: {o.s.eval(HELD)}')


@tech.test
def tech_tab_moves_focus(o):
    tech_field(o)
    pc(o, 'TAB')
    expect(wait_for(lambda: o.probe_state().get('focus') == 'password', 1.0), f'focus {o.probe_state().get("focus")}')
    pc(o, 'LEFTSHIFT')
    pc(o, 'TAB')
    expect(wait_for(lambda: o.probe_state().get('focus') == 'text', 1.0), f'shift+tab: focus {o.probe_state().get("focus")}')
    expect(o.info()['tech'] and o.shown(), 'keyboard left technician mode')


@tech.test
def tech_super_and_overview(o):
    tech_field(o)
    overview = lambda: o.s.eval('Main.overview.visible')
    pc(o, 'LEFTMETA')
    time.sleep(0.4)
    expect(not overview() and pc_key(o, 'LEFTMETA')['latched'], 'one tap on Super should only latch it')
    pc(o, 'LEFTMETA')
    expect(wait_for(overview, 1.5), 'Super twice did not open the overview')
    time.sleep(0.5)
    expect(o.shown(), 'keyboard closed with the overview')
    for c in 'set':
        pc(o, c.upper())
    expect(wait_for(lambda: o.s.eval('Main.overview.searchEntry.get_text()') == 'set', 1.0), 'search did not get the text')
    shot(o, 'tech-overview')
    pc(o, 'ESC')
    pc(o, 'ESC')
    expect(wait_for(lambda: not overview(), 2.0), 'Esc did not close the overview')
    time.sleep(0.4)
    expect(o.shown() and o.info()['tech'], 'keyboard not there after the overview')
    expect(o.s.eval(HELD) == [], f'codes still down: {o.s.eval(HELD)}')


@tech.test
def tech_alt_tab(o):
    tech_field(o)
    focus = lambda: o.s.eval('global.display.focus_window?.get_title() ?? null')
    out = os.path.join(nested.WORK, 'fake-suit-tech.out')
    other = o.s.run(['python3', '-I', os.path.join(nested.HERE, 'fake-suit.py'), out], log_name='fake-suit-tech.log')
    try:
        expect(wait_for(lambda: focus() == 'fake-suit', 5.0), 'second window did not come up')
        focus_probe(o)
        before = o.s.eval(UI_INDEX)
        # Alt locked, Tab, Tab: the switcher stays open and moves on; Alt off picks the window
        pc(o, 'LEFTALT', gap=0.0)
        pc(o, 'LEFTALT')
        expect(pc_key(o, 'LEFTALT')['locked'], 'alt not locked')
        pc(o, 'TAB')
        expect(wait_for(lambda: o.s.eval('Main.modalCount') == 1, 1.0), 'no window switcher')
        time.sleep(0.4)
        expect(o.s.eval(UI_INDEX) > before, 'keyboard not above the switcher')
        shot(o, 'tech-alt-tab')
        pc(o, 'TAB')
        time.sleep(0.2)
        expect(o.s.eval('Main.modalCount') == 1, 'a second Tab closed the switcher')
        pc(o, 'TAB')
        time.sleep(0.2)
        pc(o, 'LEFTALT')
        expect(wait_for(lambda: o.s.eval('Main.modalCount') == 0, 1.0), 'switcher still open')
        expect(wait_for(lambda: focus() == 'fake-suit', 1.5), f'focus {focus()} after Alt+Tab, Tab, Tab')
        expect(o.s.eval(UI_INDEX) == before, f'keyboard layer not restored: {o.s.eval(UI_INDEX)} want {before}')
        expect(o.s.eval(HELD) == [], f'codes still down: {o.s.eval(HELD)}')
        # A quick Alt+Tab (latched Alt) goes straight back
        pc(o, 'LEFTALT')
        pc(o, 'TAB')
        expect(wait_for(lambda: focus() == 'osk-probe', 1.5), f'quick alt+tab: focus {focus()}')
        expect(o.shown() and o.info()['tech'], 'keyboard gone after switching windows')
    finally:
        other.terminate()
        other.wait(5)
    focus_probe(o)


@tech.test
def tech_german_layout(o):
    tech_field(o)
    o.s.eval(f'{ISM}.inputSources[1].activate(true); 1')
    expect(wait_for(lambda: pc_key(o, 'Y')['label'] == 'z', 1.5), 'legends did not follow the German layout')
    settled(o)
    shot(o, 'tech-de')
    expect(pc_key(o, 'Q')['altgr'] == '@', 'no @ on the q key')
    expect(pc_key(o, 'RIGHTALT')['label'] == 'AltGr', 'no AltGr key')
    expect(pc_key(o, 'MINUS')['label'] == 'ß', 'no ß key')
    expect(pc_key(o, 'SPACE')['label'] == 'Deutsch' or pc_key(o, 'SPACE')['label'].startswith('German'),
           f'space bar {pc_key(o, "SPACE")["label"]!r}')
    for n in ('Z', 'Y', 'LEFTBRACE', 'SEMICOLON', 'APOSTROPHE', 'MINUS', 'KEY_102ND'):
        pc(o, n)
    expect(o.text() == 'yzüöäß<', f'typed {o.text()!r}')
    pc(o, 'RIGHTALT')
    expect(pc_key(o, 'Q')['label'] == '@', 'AltGr does not show @ on q')
    pc(o, 'Q')
    pc(o, 'RIGHTALT')
    pc(o, 'KEY_102ND')
    pc(o, 'RIGHTALT')
    pc(o, 'E')
    expect(o.text() == 'yzüöäß<@|€', f'AltGr: {o.text()!r}')
    pc(o, 'CAPSLOCK')
    expect(wait_for(lambda: pc_key(o, 'MINUS')['label'] == 'ẞ', 1.0), 'caps lock does not show ẞ')
    pc(o, 'MINUS')
    pc(o, 'LEFTBRACE')
    pc(o, 'CAPSLOCK')
    expect(o.text() == 'yzüöäß<@|€ẞÜ', f'caps: {o.text()!r}')
    o.s.eval(f'{ISM}.inputSources[0].activate(true); 1')
    expect(wait_for(lambda: pc_key(o, 'Y')['label'] == 'y', 1.5), 'legends did not go back to US')


@tech.test
def tech_stays_open(o):
    tech_field(o)
    # focus leaves the field (a tap on the wallpaper): the keyboard stays
    o.s.tap(1240, 60)
    time.sleep(0.8)
    expect(o.shown(), 'keyboard closed when the field lost the focus')
    # a mouse in use: stays too
    o.s.click(1240, 80)
    time.sleep(0.6)
    expect(o.shown(), 'keyboard closed when a mouse was used')
    # the hide key closes it and lets go of everything
    pc(o, 'LEFTCTRL', gap=0.0)
    pc(o, 'LEFTCTRL')
    o.s.tap(*hide_button(o))
    expect(wait_for(lambda: not o.shown(), 1.0), 'hide key did not close it')
    expect(o.s.eval(HELD) == [], f'codes still down after hiding: {o.s.eval(HELD)}')
    focus_probe(o)
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown')
    i = o.info()
    expect(i['tech'], 'technician mode not kept')
    expect(not pc_key(o, 'LEFTCTRL')['locked'], 'ctrl lock kept after hiding')


@tech.test
def tech_ends_when_locked(o):
    tech_field(o)
    try:
        lock_and_tap_entry(o)
        expect(o.s.eval(f'{EXT}._tech') is False, 'technician mode still on after locking')
        i = o.info()
        expect(i['page'] == 'letters' and not i['tech'], f'lock screen page {i["page"]}')
        o.type('pw12')
        text = o.s.eval('(() => { const f = global.stage.key_focus; return f?.text ?? null; })()')
        expect(text == 'pw12', f'lock screen entry got {text!r}')
    finally:
        unlock(o)
    focus_probe(o)
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown after unlocking')
    expect(o.info()['tech'], 'technician mode not back after unlocking')


DROP_LIFT = ('(() => { globalThis.__oskDrop = 1; if (!globalThis.__oskDropId) globalThis.__oskDropId = '
             'global.stage.connect("captured-event", (st, e) => { if (globalThis.__oskDrop > 0 && '
             'e.type() === Clutter.EventType.TOUCH_END) { globalThis.__oskDrop--; return Clutter.EVENT_STOP; } '
             'return Clutter.EVENT_PROPAGATE; }); return 1; })()')


@tech.test
def tech_lost_lift_releases_the_key(o):
    """A touchscreen that drops a lift (seen as eeeeeee): the key goes up anyway, it does not repeat."""
    tech_field(o)
    o.s.eval(DROP_LIFT)
    pc(o, 'E', hold=80)
    time.sleep(1.2)  # well past the repeat delay: a stuck key would have typed eeee by now
    expect(o.s.eval(HELD) == [], f'key codes still held: {o.s.eval(HELD)}')
    expect(o.text() == 'e', f'lost lift typed {o.text()!r}')
    # the next touch on that slot finishes the lost one
    pc(o, 'F')
    expect(o.text() == 'ef', f'next tap typed {o.text()!r}')
    expect(o.s.eval(f'{SUIT}._trackers.size') == 0, 'touches still tracked')
    # editing keys still repeat while held
    pc(o, 'BACKSPACE', hold=1200)
    expect(o.text() == '', f'held Backspace left {o.text()!r}')
    expect(o.s.eval(HELD) == [], f'key codes still held: {o.s.eval(HELD)}')


@tech.test
def tech_kept_after_restart(o):
    """Saved: technician mode is back after a reboot (the extension enabled anew), and stays off once off."""
    tech_field(o)
    o.s.tap(*tech_button(o))
    expect(wait_for(lambda: not o.info()['tech'], 1.0), 'technician mode did not go off')
    o.s.tap(*tech_button(o))
    expect(wait_for(lambda: o.info()['tech'], 1.0), 'technician mode did not come on')
    o.s.eval(f'{EXT}._writeStore(); 1')
    expect(json.load(open(STORE)).get('tech') is True, 'technician mode not saved')
    o.s.eval('Main.extensionManager.disableExtension("osk@suit"); 1')
    o.s.eval('Main.extensionManager.enableExtension("osk@suit"); 1')
    focus_probe(o)
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown after the restart')
    expect(wait_for(lambda: o.info()['tech'], 1.0), 'technician mode lost by the restart')
    o.s.tap(*tech_button(o))
    expect(wait_for(lambda: not o.info()['tech'], 1.0), 'technician mode did not go off')
    o.s.eval(f'{EXT}._writeStore(); 1')
    o.s.eval('Main.extensionManager.disableExtension("osk@suit"); 1')
    o.s.eval('Main.extensionManager.enableExtension("osk@suit"); 1')
    expect(o.s.eval(f'{EXT}._tech') is False, 'technician mode back after it was switched off')


@tech.test
def tech_floating_and_setting(o):
    o.tap_field('text')
    expect(wait_for(o.shown, 1.5), 'not shown')
    if o.info()['tech']:
        o.s.tap(*tech_button(o))
        expect(wait_for(lambda: not o.info()['tech'], 1.0), 'technician mode did not go off')
    fresh_field(o)
    expect(o.info()['techButton'], 'no technician key')
    o.s.tap(*float_button(o))
    expect(wait_for(lambda: o.info()['floating'], 1.0), 'not floating')
    time.sleep(0.5)
    expect(not o.info()['techButton'], 'technician key shown while floating')
    o.s.tap(*float_button(o))
    expect(wait_for(lambda: not o.info()['floating'], 1.0), 'not docked')
    time.sleep(0.5)
    tech_field(o)
    # the setting off: the key goes, the keyboard goes back to letters
    set_config(o, technician=False)
    expect(wait_for(lambda: o.info()['page'] == 'letters', 1.0), 'PC keyboard stayed with the setting off')
    expect(not o.info()['techButton'], 'technician key shown with the setting off')
    set_config(o)
    expect(wait_for(lambda: o.info()['techButton'], 1.0), 'technician key not back')
    expect(not o.info()['tech'], 'technician mode came back on by itself')


def center_of(o, actor_js):
    return o.s.eval(f'''(() => {{ const b = {actor_js}; if (!b || !b.visible) return null;
        const [x, y] = b.get_transformed_position(); const [w, h] = b.get_transformed_size();
        return [Math.round(x + w / 2), Math.round(y + h / 2)]; }})()''')


def chip(o, label):
    at = center_of(o, f'{SUIT}._chips.find(c => c.label === {json.dumps(label)})')
    expect(at, f'no {label} chip: {o.s.eval(f"{SUIT}._chips.filter(c => c.visible).map(c => c.label)")}')
    return at


@tech.test
def tech_shortcut_chips(o):
    tech_field(o)
    shown = o.s.eval(f'{SUIT}._chips.filter(c => c.visible).map(c => c.label)')
    for label in ('Ctrl+C', 'Ctrl+V', 'Ctrl+Z', 'Ctrl+A', 'Alt+Tab', 'Alt+F4'):
        expect(label in shown, f'no {label} chip at 1280 px: {shown}')
    expect(not o.glide()['strip'], 'word strip in technician mode')
    shot(o, 'tech-chips', kb_area(o))
    for n in 'HELLO':
        pc(o, n)
    o.s.tap(*chip(o, 'Ctrl+A'))
    o.s.tap(*chip(o, 'Ctrl+X'))
    expect(wait_for(lambda: o.text() == '', 1.5), f'cut: {o.text()!r}')
    o.s.tap(*chip(o, 'Ctrl+V'))
    o.s.tap(*chip(o, 'Ctrl+V'))
    expect(wait_for(lambda: o.text() == 'hellohello', 1.5), f'cut and paste twice: {o.text()!r}')
    # (how much one undo takes back is GTK's business: that it undoes is ours)
    o.s.tap(*chip(o, 'Ctrl+Z'))
    expect(wait_for(lambda: o.text() != 'hellohello', 1.5), f'undo did nothing: {o.text()!r}')
    # German layout: z and y change places, Ctrl+Z still undoes (Ctrl+Y would not)
    o.s.eval(f'{ISM}.inputSources[1].activate(true); 1')
    expect(wait_for(lambda: pc_key(o, 'Y')['label'] == 'z', 1.5), 'legends did not follow the German layout')
    before = o.text()
    for n in 'AB':
        pc(o, n)
    expect(o.text() == before + 'ab', f'typed {o.text()!r}')
    o.s.tap(*chip(o, 'Ctrl+Z'))
    expect(wait_for(lambda: o.text() != before + 'ab', 1.5), f'Ctrl+Z on the German layout did nothing: {o.text()!r}')
    expect(o.s.eval(HELD) == [], f'codes still down: {o.s.eval(HELD)}')


@tech.test
def tech_no_typing_aids(o):
    tech_field(o)
    for n in ('I', 'SPACE', 'T', 'E', 'H', 'SPACE'):
        pc(o, n)
    expect(o.text() == 'i teh ', f'technician mode changed the text: {o.text()!r}')
    expect(not o.glide()['strip'], 'word strip in technician mode')


SUITES = {s.name: s for s in (core, monitors, lock, chromium, apps, cycles, glide, aids, settings, tech)}


def js_errors(log):
    lines = [l for l in log.splitlines() if re.search(r'JS ERROR|JS WARNING|osk@suit|SUIT Keyboard|Gjs-CRITICAL|St-CRITICAL|Clutter-CRITICAL|GLib-GObject-CRITICAL', l)]
    return [l for l in lines if 'osk-test-helper' not in l]


def run_suite(suite, only=None):
    results = []
    s = nested.Session()
    s.start(monitors=suite.monitors)
    o = osk.Osk(s)
    try:
        o.start_probe()
        for t in suite.tests:
            if only and not any(k in t.__name__ for k in only.split(',')):
                continue
            t0 = time.time()
            try:
                t(o)
                results.append((suite.name, t.__name__, 'PASS', '', time.time() - t0))
            except Exception as e:  # noqa: BLE001
                msg = str(e) if isinstance(e, Fail) else traceback.format_exc(limit=3)
                try:
                    shot(o, f'FAIL-{suite.name}-{t.__name__}')
                except Exception:  # noqa: BLE001
                    pass
                results.append((suite.name, t.__name__, 'FAIL', msg, time.time() - t0))
            print(f'{results[-1][2]} {suite.name}.{t.__name__} ({results[-1][4]:.1f}s) {results[-1][3]}', flush=True)
            if suite.after:
                try:
                    suite.after(o)
                except Exception as e:  # noqa: BLE001
                    print(f'   cleanup after {t.__name__} failed: {e}', flush=True)
        errs = js_errors(s.log_tail(5000))
        results.append((suite.name, 'shell-log-clean', 'PASS' if not errs else 'FAIL', '\n'.join(errs[:20]), 0))
        print(f'{results[-1][2]} {suite.name}.shell-log-clean {results[-1][3]}', flush=True)
    finally:
        o.stop_probe()
        s.stop(quiet=True)
    return results


def main(argv):
    only = argv[argv.index('-k') + 1] if '-k' in argv else None
    which = argv[argv.index('--suite') + 1] if '--suite' in argv else 'all'
    names = list(SUITES) if which == 'all' else which.split(',')
    results = []
    for n in names:
        results += run_suite(SUITES[n], only)
    passed = sum(1 for r in results if r[2] == 'PASS')
    print(f'\n{passed}/{len(results)} passed. Screenshots: {SHOTS}')
    os.makedirs(SHOTS, exist_ok=True)
    with open(os.path.join(SHOTS, 'report.json'), 'w') as f:
        json.dump(results, f, indent=1)
    return 0 if passed == len(results) else 1


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
