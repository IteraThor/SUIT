// Test-only helper for the SUIT keyboard tests. Never installed outside the nested test session.
// Turns on unsafe mode (Shell.Eval + Screenshot D-Bus) and exposes globalThis.oskTest with
// virtual touch / pointer / keyboard devices that go through the real Clutter seat.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// Virtual pointers take Clutter's button numbers (Mutter maps them to evdev codes)
const BTN_LEFT = Clutter.BUTTON_PRIMARY;

class OskTest {
    constructor() {
        const seat = global.stage.context.get_backend().get_default_seat();
        this._touch = seat.create_virtual_device(Clutter.InputDeviceType.TOUCHSCREEN_DEVICE);
        this._pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        this._keys = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._timeouts = new Set();
        this._down = new Set();
        this.log = [];
    }

    _now() {
        return GLib.get_monotonic_time();
    }

    down(x, y, slot = 0) {
        // Mutter aborts on a second touch-down in a slot that is still down
        if (this._down.has(slot))
            this.up(slot);
        this._down.add(slot);
        this._touch.notify_touch_down(this._now(), slot, x, y);
    }

    move(x, y, slot = 0) {
        this._touch.notify_touch_motion(this._now(), slot, x, y);
    }

    up(slot = 0) {
        if (!this._down.delete(slot))
            return;
        this._touch.notify_touch_up(this._now(), slot);
    }

    releaseAll() {
        for (const slot of [...this._down])
            this.up(slot);
    }

    // steps: [[delayMs, 'down'|'move'|'up', x, y, slot?], ...], delays relative to the previous step
    gesture(steps) {
        let t = 0;
        for (const [delay, kind, x, y, slot = 0] of steps) {
            t += delay;
            const id = GLib.timeout_add(GLib.PRIORITY_HIGH, Math.max(1, t), () => {
                this._timeouts.delete(id);
                try {
                    if (kind === 'down')
                        this.down(x, y, slot);
                    else if (kind === 'move')
                        this.move(x, y, slot);
                    else
                        this.up(slot);
                } catch (e) {
                    this.log.push(`${e}`);
                }
                return GLib.SOURCE_REMOVE;
            });
            this._timeouts.add(id);
        }
        return t;
    }

    tap(x, y, holdMs = 60) {
        return this.gesture([[0, 'down', x, y], [holdMs, 'up']]);
    }

    // A finger moving from (x1, y1) to (x2, y2) in `n` steps over `ms`, after holding `holdMs`
    drag(x1, y1, x2, y2, ms = 300, n = 15, holdMs = 0) {
        const steps = [[0, 'down', x1, y1]];
        if (holdMs)
            steps.push([holdMs, 'move', x1, y1]);
        for (let i = 1; i <= n; i++)
            steps.push([ms / n, 'move', x1 + (x2 - x1) * i / n, y1 + (y2 - y1) * i / n]);
        steps.push([30, 'up']);
        return this.gesture(steps);
    }

    // A mouse click with real pauses between move, press and release; returns its duration
    click(x, y) {
        const steps = [
            // a fresh virtual pointer crosses one monitor edge per absolute move: repeat it
            ...[0, 5, 10, 15, 20].map(t => [t, () => this._pointer.notify_absolute_motion(this._now(), x, y)]),
            [40, () => this._pointer.notify_button(this._now(), BTN_LEFT, Clutter.ButtonState.PRESSED)],
            [100, () => this._pointer.notify_button(this._now(), BTN_LEFT, Clutter.ButtonState.RELEASED)],
        ];
        for (const [t, fn] of steps) {
            const id = GLib.timeout_add(GLib.PRIORITY_HIGH, Math.max(1, t), () => {
                this._timeouts.delete(id);
                fn();
                return GLib.SOURCE_REMOVE;
            });
            this._timeouts.add(id);
        }
        return 100;
    }

    pointerTo(x, y) {
        this._pointer.notify_absolute_motion(this._now(), x, y);
    }

    key(keyval) {
        const t = this._now();
        this._keys.notify_keyval(t, keyval, Clutter.KeyState.PRESSED);
        this._keys.notify_keyval(t + 1000, keyval, Clutter.KeyState.RELEASED);
    }

    destroy() {
        this.releaseAll();
        for (const id of this._timeouts)
            GLib.source_remove(id);
        this._timeouts.clear();
        for (const d of [this._touch, this._pointer, this._keys])
            d.run_dispose();
    }
}

export default class OskTestHelper {
    enable() {
        global.context.unsafe_mode = true;
        globalThis.Main = Main;
        globalThis.Clutter = Clutter;
        globalThis.oskTest = new OskTest();
    }

    disable() {
        globalThis.oskTest?.destroy();
        delete globalThis.oskTest;
    }
}
