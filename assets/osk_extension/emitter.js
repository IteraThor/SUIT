// SUIT keyboard: sends what the keys produce to the focused app or shell entry.
//
// Text goes through the input method when the focused field speaks it (Wayland
// text-input clients and shell entries): that works for any character, whatever the
// system keyboard layout. Editing keys (Backspace, Return, arrows) and fields without
// an input method get key events from a virtual keyboard device instead.
//
// One round at a time: Mutter hands an input method's text and deletions to the app as
// events and tells it "done" once a round of them is through, and the app applies only the
// last text (and the last deletion) of a round. Two commits in one round (two taps in one
// frame on a busy board, swipes typed together) would keep only the second, so a commit
// or deletion waits until the round before it is done. Key events wait behind them (and
// text a moment behind a key event, which reaches the app another way).
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const KEY_SETTLE_MS = 30;   // text after a key event waits this long (the key goes first)

export class Emitter {
    constructor() {
        const seat = global.stage.context.get_backend().get_default_seat();
        this._device = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._held = new Set();
        this._heldCodes = new Set();
        this._pointer = null;     // technician mode's touchpad (made on first use)
        this._buttons = new Set();
        this._queue = [];         // text, deletions and keys waiting for the round before them
        this._roundId = 0;        // a round of text or deletion is under way
        this._keyId = 0;          // a key event is on its way
    }

    // Runs fn now or after what waits. kind 'im': text or a deletion, which waits for the
    // round under way and for key events on their way; 'key': key events, which only keep
    // their place in the queue (Mutter finishes a round before it hands on a key event).
    _send(kind, fn) {
        if (this._queue.length || (kind === 'im' && (this._roundId || this._keyId))) {
            this._queue.push({kind, fn, focus: Main.inputMethod.currentFocus});
            return;
        }
        this._run(kind, fn);
    }

    _run(kind, fn) {
        fn();
        if (kind === 'im') {
            // the round is done once the events before idle time are through
            this._roundId = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
                this._roundId = 0;
                this._drain();
                return GLib.SOURCE_REMOVE;
            });
        } else {
            // a key event goes through the input thread first
            if (this._keyId)
                GLib.source_remove(this._keyId);
            this._keyId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, KEY_SETTLE_MS, () => {
                this._keyId = 0;
                this._drain();
                return GLib.SOURCE_REMOVE;
            });
        }
    }

    _drain() {
        // the field changed meanwhile: what was meant for the old one goes nowhere
        const focus = Main.inputMethod.currentFocus;
        while (this._queue.length) {
            const op = this._queue[0];
            if (op.kind === 'im' && (this._roundId || this._keyId))
                return;
            this._queue.shift();
            if (op.focus === focus)
                this._run(op.kind, op.fn);
        }
    }

    destroy() {
        for (const id of [this._roundId, this._keyId]) {
            if (id)
                GLib.source_remove(id);
        }
        this._roundId = this._keyId = 0;
        this._queue = [];
        for (const keyval of this._held)
            this._notify(keyval, false);
        this._held.clear();
        this.releaseAllCodes();
        this.releaseButtons();
        // Releases anything the devices still hold right away instead of at garbage collection
        this._device.run_dispose();
        this._device = null;
        this._pointer?.run_dispose();
        this._pointer = null;
    }

    // ---- the touchpad's pointer ---------------------------------------------------------------
    _pointerDevice() {
        if (!this._pointer && this._device) {
            const seat = global.stage.context.get_backend().get_default_seat();
            this._pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        }
        return this._pointer;
    }

    pointerMove(dx, dy) {
        this._pointerDevice()?.notify_relative_motion(GLib.get_monotonic_time(), dx, dy);
    }

    // Mutter hides the cursor at every event of a finger on the screen (the touchpad's
    // finger too) and shows it at pointer events: one after the finger's keeps it in sight
    showPointer() {
        this.pointerMove(0, 0);
    }

    // A finger on the screen takes the pointer's focus away from the window under it (and
    // hides the cursor): without a motion first, a press or scroll would go nowhere
    _wakePointer() {
        const [x, y] = global.get_pointer();
        this._pointerDevice()?.notify_absolute_motion(GLib.get_monotonic_time(), x, y);
    }

    // button: 1 left, 2 middle, 3 right
    button(button, pressed) {
        if (pressed === this._buttons.has(button))
            return;
        if (pressed) {
            this._buttons.add(button);
            this._wakePointer();
        } else {
            this._buttons.delete(button);
        }
        this._pointerDevice()?.notify_button(GLib.get_monotonic_time(), button,
            pressed ? Clutter.ButtonState.PRESSED : Clutter.ButtonState.RELEASED);
    }

    click(button) {
        this.button(button, true);
        this.button(button, false);
    }

    releaseButtons() {
        for (const b of [...this._buttons])
            this.button(b, false);
    }

    // Smooth scrolling as from a touchpad (dx, dy in Clutter's scroll units); end: the fingers
    // lifted (apps may scroll on with momentum)
    scroll(dx, dy, end = false) {
        const F = Clutter.ScrollFinishFlags;
        this._wakePointer();
        this._pointerDevice()?.notify_scroll_continuous(GLib.get_monotonic_time(), dx, dy,
            Clutter.ScrollSource.FINGER, end ? F.HORIZONTAL | F.VERTICAL : F.NONE);
    }

    _notify(keyval, pressed) {
        this._device?.notify_keyval(GLib.get_monotonic_time(), keyval,
            pressed ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
    }

    // Technician mode: raw key codes (Linux input event codes), like a physical keyboard
    pressCode(code) {
        if (this._heldCodes.has(code))
            return;
        this._heldCodes.add(code);
        this._device?.notify_key(GLib.get_monotonic_time(), code, Clutter.KeyState.PRESSED);
    }

    releaseCode(code) {
        if (!this._heldCodes.delete(code))
            return;
        this._device?.notify_key(GLib.get_monotonic_time(), code, Clutter.KeyState.RELEASED);
    }

    releaseAllCodes() {
        for (const code of [...this._heldCodes].reverse())
            this.releaseCode(code);
    }

    press(keyval) {
        this._held.add(keyval);
        this._notify(keyval, true);
    }

    release(keyval) {
        this._held.delete(keyval);
        this._notify(keyval, false);
    }

    // One key stroke, with optional modifier keyvals held around it
    key(keyval, modifiers = []) {
        this._send('key', () => {
            for (const m of modifiers)
                this.press(m);
            this.press(keyval);
            this.release(keyval);
            for (const m of [...modifiers].reverse())
                this.release(m);
        });
    }

    commit(text) {
        if (!text)
            return;
        if (Main.inputMethod.currentFocus) {
            this._send('im', () => Main.inputMethod.commit(text));
            return;
        }
        // No input method focus (X11 apps, some toolkits): type it as key events
        for (const ch of text) {
            const keyval = Clutter.unicode_to_keysym(ch.codePointAt(0));
            if (keyval)
                this.key(keyval);
        }
    }

    // Deletes n characters before the cursor and types `text` instead, in one round (the
    // app applies the deletion first); the field must speak the input method
    replace(n, text) {
        this._send('im', () => {
            Main.inputMethod.delete_surrounding(-n, n);
            if (text)
                Main.inputMethod.commit(text);
        });
    }

    backspace() {
        this.key(Clutter.KEY_BackSpace);
    }

    deleteWord() {
        this.key(Clutter.KEY_BackSpace, [Clutter.KEY_Control_L]);
    }

    enter() {
        this.key(Clutter.KEY_Return);
    }

    left() {
        this.key(Clutter.KEY_Left);
    }

    right() {
        this.key(Clutter.KEY_Right);
    }

    // Grow (dir < 0) or shrink (dir > 0) a selection by one word to the left
    selectWord(dir) {
        this.key(dir < 0 ? Clutter.KEY_Left : Clutter.KEY_Right, [Clutter.KEY_Control_L, Clutter.KEY_Shift_L]);
    }
}
