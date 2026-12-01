#!/usr/bin/python3 -I
"""Root helper: a virtual USB touchscreen + keyboard (uinput), driven by lines on stdin.
  tap X Y HOLD_MS | down X Y | move X Y | up | key CODE | quit
X/Y are screen pixels (SCREEN_W x SCREEN_H). Each command answers one line on stdout with the
CLOCK_MONOTONIC time (ns) right before the first event was written: 'ok T_NS [T2_NS]'."""
import os, sys, time
from evdev import UInput, AbsInfo, ecodes as e

W, H = int(os.environ.get('SCREEN_W', 1920)), int(os.environ.get('SCREEN_H', 1200))
MAXV = 4095
ax = AbsInfo(0, 0, MAXV, 0, 0, 12)
touch = UInput({e.EV_KEY: [e.BTN_TOUCH],
                e.EV_ABS: [(e.ABS_X, ax), (e.ABS_Y, ax), (e.ABS_MT_SLOT, AbsInfo(0, 0, 9, 0, 0, 0)),
                           (e.ABS_MT_TRACKING_ID, AbsInfo(0, 0, 65535, 0, 0, 0)),
                           (e.ABS_MT_POSITION_X, ax), (e.ABS_MT_POSITION_Y, ax)]},
               name='wyseperf-touch', bustype=e.BUS_USB, vendor=0x1d50, product=0x6189, version=1,
               input_props=[e.INPUT_PROP_DIRECT])
kbd = UInput({e.EV_KEY: [e.KEY_LEFTMETA, e.KEY_A, e.KEY_ESC, e.KEY_E, e.KEY_ENTER, e.KEY_SPACE, e.KEY_LEFTCTRL,
                         e.KEY_LEFTALT, e.KEY_TAB, e.KEY_F11, e.KEY_PAGEDOWN, e.KEY_PAGEUP]},
             name='wyseperf-kbd', bustype=e.BUS_USB, vendor=0x1d50, product=0x618a, version=1)
tid = 1


def now():
    return time.monotonic_ns()


def pos(x, y):
    return int(float(x) * MAXV / (W - 1)), int(float(y) * MAXV / (H - 1))


def down(x, y):
    global tid
    px, py = pos(x, y)
    tid += 1
    for c, v in ((e.ABS_MT_SLOT, 0), (e.ABS_MT_TRACKING_ID, tid), (e.ABS_MT_POSITION_X, px), (e.ABS_MT_POSITION_Y, py)):
        touch.write(e.EV_ABS, c, v)
    touch.write(e.EV_KEY, e.BTN_TOUCH, 1)
    touch.write(e.EV_ABS, e.ABS_X, px)
    touch.write(e.EV_ABS, e.ABS_Y, py)
    t = now()
    touch.syn()
    return t


def move(x, y):
    px, py = pos(x, y)
    touch.write(e.EV_ABS, e.ABS_MT_SLOT, 0)
    touch.write(e.EV_ABS, e.ABS_MT_POSITION_X, px)
    touch.write(e.EV_ABS, e.ABS_MT_POSITION_Y, py)
    touch.write(e.EV_ABS, e.ABS_X, px)
    touch.write(e.EV_ABS, e.ABS_Y, py)
    t = now()
    touch.syn()
    return t


def up():
    touch.write(e.EV_ABS, e.ABS_MT_SLOT, 0)
    touch.write(e.EV_ABS, e.ABS_MT_TRACKING_ID, -1)
    touch.write(e.EV_KEY, e.BTN_TOUCH, 0)
    t = now()
    touch.syn()
    return t


time.sleep(1.5)  # let libinput/Mutter pick the devices up
print('ready', flush=True)
for line in sys.stdin:
    a = line.split()
    if not a:
        continue
    c = a[0]
    if c == 'tap':
        t0 = down(a[1], a[2])
        time.sleep(float(a[3]) / 1000)
        t1 = up()
        print(f'ok {t0} {t1}', flush=True)
    elif c == 'down':
        print(f'ok {down(a[1], a[2])}', flush=True)
    elif c == 'move':
        print(f'ok {move(a[1], a[2])}', flush=True)
    elif c == 'up':
        print(f'ok {up()}', flush=True)
    elif c == 'key':
        code = int(a[1])
        kbd.write(e.EV_KEY, code, 1)
        t = now()
        kbd.syn()
        time.sleep(0.03)
        kbd.write(e.EV_KEY, code, 0)
        kbd.syn()
        print(f'ok {t}', flush=True)
    elif c == 'quit':
        break
touch.close()
kbd.close()
