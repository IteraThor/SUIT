// SUIT keyboard: a Gboard-style on-screen keyboard for GNOME Shell.
//
// GNOME's KeyboardManager keeps deciding when a keyboard exists and its input method
// keeps saying when a field wants one. This extension only swaps in its own keyboard
// view (keyboard.js) by patching the class the manager builds, and shows the keyboard
// after any touch, not only while GNOME considers the seat to be in "touch mode".
//
// Settings (written by SUIT): ~/.config/suit/osk.json  (settings.js: names and defaults)
// Remembered state:          ~/.local/state/suit/osk-state.json
// The user's own words:      ~/.local/state/suit/osk-words.json (swipe typing)
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension, InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as KeyboardUI from 'resource:///org/gnome/shell/ui/keyboard.js';
import * as IBusManager from 'resource:///org/gnome/shell/misc/ibusManager.js';
import * as InputSources from 'resource:///org/gnome/shell/ui/status/keyboard.js';
import * as SwitcherPopup from 'resource:///org/gnome/shell/ui/switcherPopup.js';

import {SuitKeyboard} from './keyboard.js';
import * as Settings from './settings.js';
import {GlideShared} from './swipe.js';

const LOG_PREFIX = '[SUIT Keyboard]';
const CONFIG_PATH = GLib.build_filenamev([GLib.get_user_config_dir(), 'suit', 'osk.json']);
const STORE_PATH = GLib.build_filenamev([GLib.get_user_state_dir(), 'suit', 'osk-state.json']);
// SUIT: its launcher, and the app action that shows one of its pages when it already runs
const SUIT_APP = 'de.iterathor.suit.gtk.desktop';
const SUIT_BUS_NAME = 'de.iterathor.suit.gtk';
const SUIT_BUS_PATH = '/de/iterathor/suit/gtk';
const SUIT_PAGE = 'keyboard';

// What GNOME's KeyboardManager calls on its keyboard
const FORWARDED = ['open', 'close', 'setCursorLocation', 'gestureProgress', 'gestureActivate',
    'gestureCancel', 'resetSuggestions', 'setSuggestionsVisible', 'addSuggestion'];

function readJson(path) {
    try {
        const [ok, bytes] = GLib.file_get_contents(path);
        if (ok)
            return JSON.parse(new TextDecoder().decode(bytes));
    } catch (e) {
        if (!(e instanceof GLib.Error && e.matches(GLib.FileError, GLib.FileError.NOENT)))
            console.warn(`${LOG_PREFIX} ignoring ${path}: ${e.message}`);
    }
    return null;
}

export default class SuitOskExtension extends Extension {
    enable() {
        this._config = Settings.normalize(readJson(CONFIG_PATH));
        this._store = readJson(STORE_PATH) ?? {};
        // Technician mode: kept here (keyboards come and go) and saved, so it comes back after a
        // reboot; off on the lock screen, back after unlocking
        this._tech = !!this._store.tech;
        this._locked = false;    // the lock key: stays open until the hide key (never saved)
        this._keyboards = new Set();
        this._lastTouch = null;
        this._touchMonitor = -1;

        // GNOME's keyboard box tracks hover, which nothing reads: every touch down and up then
        // restyles and repaints the whole keyboard inside it (two full repaints per tap)
        const box = Main.layoutManager.keyboardBox;
        this._boxHover = box.track_hover;
        box.track_hover = false;

        this._lastCursor = null;
        this._lastTap = null;
        this._lastKind = null; // 'touch' or 'mouse': what was used last
        this._captureId = global.stage.connect('captured-event', (stage, event) => {
            const type = event.type();
            if (type === Clutter.EventType.TOUCH_BEGIN)
                this._noteTouch(...event.get_coords());
            else if (type === Clutter.EventType.TOUCH_UPDATE)
                this._noteTouchMove(...event.get_coords());
            else if (type === Clutter.EventType.TOUCH_END)
                this._noteTouchEnd();
            return Clutter.EVENT_PROPAGATE;
        });
        // Remembered here: a keyboard made later still needs the field's position
        this._cursorId = Main.inputMethod.connect('cursor-location-changed', (im, rect) => {
            this._lastCursor = {x: rect.origin.x, y: rect.origin.y, w: rect.size.width, h: rect.size.height};
        });
        // GNOME keeps the last touched device and asks it for its type on every sync,
        // even after it was unplugged and disposed: forget it when it goes away
        this._seatObj = global.stage.context.get_backend().get_default_seat();
        this._removedId = this._seatObj.connect('device-removed', (seat, device) => {
            if (Main.keyboard._lastDevice === device)
                Main.keyboard._lastDevice = null;
        });
        const last = Main.keyboard._lastDevice;
        if (last && !this._seatObj.list_devices().includes(last))
            Main.keyboard._lastDevice = null;
        if (Main.keyboard._lastDevice)
            this._noteDevice(Main.keyboard._lastDevice);
        // Window clicks never reach the stage: the backend's last device tells mouse from touch
        this._deviceId = global.backend.connect('last-device-changed', (backend, device) =>
            this._noteDevice(device));
        this._glide = new GlideShared(this.path);
        this._watchConfig();
        // GNOME turns its swipe-up gesture back on whenever the keyboard hides: keep it off
        // while the setting says so, so the swipe reaches the app instead
        const gesture = Main.keyboard._bottomDragGesture;
        this._gestureId = gesture.connect('notify::enabled', () => this._syncGesture());
        this._syncGesture();
        this._patchSeat();
        // On the lock screen: ours, or GNOME's own keyboard (lock_screen off)
        this._modeId = Main.sessionMode.connect('updated', () => {
            this._endTechOnLock();
            this._restoreTechOnUnlock();
            this._syncPatched();
        });
        this._patched = false;
        this._syncPatched();
        if (!this._patched)
            this._rebuild();
    }

    disable() {
        Main.sessionMode.disconnect(this._modeId);
        this._modeId = 0;
        Main.keyboard._bottomDragGesture.disconnect(this._gestureId);
        this._gestureId = 0;
        global.stage.disconnect(this._captureId);
        this._captureId = 0;
        Main.inputMethod.disconnect(this._cursorId);
        this._cursorId = 0;
        global.backend.disconnect(this._deviceId);
        this._deviceId = 0;
        this._seatObj.disconnect(this._removedId);
        this._removedId = 0;
        this._seatObj = null;
        this._monitor?.cancel();
        this._monitor = null;
        if (this._saveId) {
            GLib.source_remove(this._saveId);
            this._saveId = 0;
            this._writeStore();
        }
        if (this._patched)
            this._unpatch();
        this._patched = false;
        this._unpatchSeat();
        this._rebuild();
        Main.keyboard._bottomDragGesture.enabled = !Main.keyboard.visible; // as GNOME keeps it
        this._keyboards = null;
        this._glide.destroy();
        this._glide = null;
        Main.layoutManager.keyboardBox.track_hover = this._boxHover;
    }

    // ---- patching GNOME's keyboard -------------------------------------------------------------
    // Ours unless the screen is locked and the settings want GNOME's keyboard there
    _syncPatched() {
        const want = !(Main.sessionMode.isLocked && !this._config.lock_screen);
        if (want === this._patched)
            return;
        if (want)
            this._patch();
        else
            this._unpatch();
        this._patched = want;
        this._rebuild();
    }

    // Technician mode ends when the screen locks: the lock screen gets the normal keyboard. It
    // stays saved, so it comes back after unlocking.
    _endTechOnLock() {
        if (!Main.sessionMode.isLocked)
            return;
        if (this._locked)
            this._context().locked = false;
        if (!this._tech)
            return;
        this._tech = false;
        this._techBeforeLock = true;
        for (const kb of this._keyboards)
            kb.endTech();
    }

    _restoreTechOnUnlock() {
        if (Main.sessionMode.isLocked || !this._techBeforeLock)
            return;
        this._techBeforeLock = false;
        this._tech = true;
        for (const kb of this._keyboards)
            kb.configChanged();
    }

    _syncGesture() {
        const gesture = Main.keyboard._bottomDragGesture;
        if (!this._config.edge_swipe && gesture.enabled)
            gesture.enabled = false;
    }

    _patch() {
        const ext = this;
        const proto = KeyboardUI.Keyboard.prototype;
        this._injections = new InjectionManager();
        this._injections.overrideMethod(proto, '_init', () => function () {
            St.BoxLayout.prototype._init.call(this, {
                name: 'suit-osk',
                reactive: true,
                // Layouts are defined left to right: never mirror them
                text_direction: Clutter.TextDirection.LTR,
                orientation: Clutter.Orientation.VERTICAL,
            });
            this._suit = new SuitKeyboard(this, ext._context());
            ext._keyboards.add(this._suit);
        });
        for (const name of FORWARDED) {
            this._injections.overrideMethod(proto, name, original => function (...args) {
                return this._suit ? this._suit[name](...args) : original.apply(this, args);
            });
        }
        // GNOME drops its keyboard as soon as a mouse is used; an open technician keyboard
        // stays (a mouse but no keyboard is a common way to service a machine)
        this._injections.overrideMethod(KeyboardUI.KeyboardManager.prototype, '_lastDeviceIsTouchscreen',
            original => function () {
                return !!this._keyboard?._suit?.keptShown || original.call(this);
            });
        // Technician mode picks a window like a physical keyboard: Alt held, Tab tapped. The
        // window switcher closes on any touch outside it, and it covers the whole screen
        // above the keyboard: the keyboard counts as inside and goes above it while it is open.
        const switcher = SwitcherPopup.SwitcherPopup.prototype;
        this._injections.overrideMethod(switcher, '_isActorOutside', original => function (actor) {
            if (actor && Main.layoutManager.keyboardBox.contains(actor))
                return false;
            return original.call(this, actor);
        });
        this._injections.overrideMethod(switcher, 'show', original => function (...args) {
            const shown = original.apply(this, args);
            if (shown)
                ext._keyboardOverSwitcher(this);
            return shown;
        });
        // GNOME's keyboard switches IBus to Typing Booster for its word suggestions (when that
        // is installed): its key grid jumps each time it refills them. Ours has its own, so the
        // switch stays off while ours is in place, and one GNOME's keyboard made goes back.
        const ibus = IBusManager.getIBusManager();
        this._injections.overrideMethod(Object.getPrototypeOf(ibus), 'setCompletionEnabled',
            original => function (enabled) {
                return enabled ? Promise.resolve(false) : original.call(this, false);
            });
        if (ibus._oskCompletion)
            ibus.setCompletionEnabled(false).then(() => Main.inputMethod.update()).catch(logError);

        const visible = Object.getOwnPropertyDescriptor(proto, 'visible');
        this._visibleDescriptor = visible;
        Object.defineProperty(proto, 'visible', {
            configurable: true,
            get() {
                return this._suit ? this._suit.visible : visible.get.call(this);
            },
            set(v) {
                visible.set.call(this, v);
            },
        });
    }

    _keyboardOverSwitcher(popup) {
        const kb = Main.keyboard._keyboard?._suit;
        const group = Main.layoutManager.keyboardBox.get_parent();
        const parent = popup.get_parent();
        if (!kb?.techShown || !parent || group?.get_parent() !== parent)
            return;
        const below = group.get_previous_sibling();
        const above = group.get_next_sibling();
        parent.set_child_above_sibling(group, popup);
        // Its window list is centered on the primary monitor: into the space above the keys
        if (Main.layoutManager.keyboardIndex === Main.layoutManager.primaryIndex)
            popup.translation_y = -Math.round(kb.height / 2);
        popup.connect('destroy', () => {
            if (group.get_parent() !== parent)
                return;
            if (above && above.get_parent() === parent)
                parent.set_child_below_sibling(group, above);
            else if (below && below.get_parent() === parent)
                parent.set_child_above_sibling(group, below);
        });
    }

    // GNOME only shows a keyboard while the seat is in "touch mode" (which a USB touch
    // monitor next to a mouse, or a convertible in laptop mode, may never be). Showing
    // it after any touch is what a touch kiosk wants; the last-device check stays. Kept
    // while GNOME's own keyboard serves the lock screen too, or there would be none.
    _patchSeat() {
        this._realSeat = Main.keyboard._seat;
        Main.keyboard._seat = {get_touch_mode: () => true};
    }

    _unpatchSeat() {
        Main.keyboard._seat = this._realSeat;
        this._realSeat = null;
    }

    _unpatch() {
        // Our keyboards go first, while the patches that route to them are still in place
        this._dropKeyboard();
        this._injections.clear();
        this._injections = null;
        Object.defineProperty(KeyboardUI.Keyboard.prototype, 'visible', this._visibleDescriptor);
    }

    _dropKeyboard() {
        const manager = Main.keyboard;
        const kb = manager._keyboard;
        if (!kb)
            return;
        // GNOME's own keyboard (lock screen) leaves its close timer and, while open, a
        // keyboard box handler behind when destroyed
        if (!kb._suit) {
            kb._clearKeyboardRestTimer?.();
            if (kb._keyboardHeightNotifyId) {
                Main.layoutManager.keyboardBox.disconnect(kb._keyboardHeightNotifyId);
                kb._keyboardHeightNotifyId = 0;
            }
        }
        kb.setCursorLocation(null);
        kb.destroy();
        manager._keyboard = null;
        manager._bottomDragGesture.enabled = true; // our notify handler turns it off again if needed
        manager.emit('visibility-changed');
    }

    // Replaces whatever keyboard exists now by one of the current kind
    _rebuild() {
        this._dropKeyboard();
        Main.keyboard._syncEnabled();
    }

    _context() {
        const ext = this;
        return {
            dir: ext.path,
            get config() {
                return ext._config;
            },
            get store() {
                return ext._store;
            },
            saveStore: () => ext._saveStore(),
            get tech() {
                return ext._tech;
            },
            set tech(on) {
                ext._tech = on;
                if (!!ext._store.tech !== on) {
                    ext._store.tech = on;
                    ext._saveStore();
                }
            },
            get locked() {
                return ext._locked;
            },
            set locked(on) {
                ext._locked = on;
                for (const kb of ext._keyboards)
                    kb.lockChanged();
            },
            get glide() {
                return ext._glide;
            },
            touchMonitor: () => ext._touchMonitor,
            lastTouch: () => ext._lastTouch,
            lastCursor: () => ext._lastCursor,
            lastTap: () => ext._lastTap,
            lastKind: () => ext._lastKind,
            defaultLayout: () => ext._defaultLayout(),
            // Not on the lock screen or the login screen: SUIT would open behind them
            canOpenSettings: () => Main.sessionMode.allowSettings &&
                !!Shell.AppSystem.get_default().lookup_app(SUIT_APP),
            openSettings: () => ext._openSettings(),
            // The keyboard's own settings panel: not on the lock or login screen
            canChangeSettings: () => Main.sessionMode.allowSettings,
            setConfig: (key, value) => ext._setConfig(key, value),
            forget: kb => ext._keyboards?.delete(kb),
        };
    }

    // The keyboard's page in SUIT: a running SUIT is asked to show it (its app action) and
    // brought to the front; otherwise SUIT starts on it (SUIT_OPEN_PAGE)
    _openSettings() {
        const app = Shell.AppSystem.get_default().lookup_app(SUIT_APP);
        const info = app?.get_app_info();
        if (!info)
            return;
        const launch = () => {
            const context = global.create_app_launch_context(0, -1);
            context.setenv('SUIT_OPEN_PAGE', SUIT_PAGE);
            try {
                info.launch([], context);
            } catch (e) {
                console.warn(`${LOG_PREFIX} cannot start SUIT: ${e.message}`);
            }
        };
        // A running SUIT switches to the page. The activation token lets its window come to
        // the front (without it GNOME only says the window is ready).
        const platform = {};
        if (app.state === Shell.AppState.RUNNING) {
            try {
                const token = global.create_app_launch_context(0, -1).get_startup_notify_id(info, []);
                if (token)
                    platform['activation-token'] = new GLib.Variant('s', token);
            } catch {}
        }
        const args = new GLib.Variant('(sava{sv})', ['open-page', [new GLib.Variant('s', SUIT_PAGE)], platform]);
        Gio.DBus.session.call(SUIT_BUS_NAME, SUIT_BUS_PATH, 'org.gtk.Actions', 'Activate', args, null,
            Gio.DBusCallFlags.NO_AUTO_START, 3000, null, (conn, res) => {
                try {
                    conn.call_finish(res);
                } catch {
                    launch();
                    return;
                }
                const win = app.get_windows()[0];
                if (win && !win.has_focus())
                    Main.activateWindow(win);
            });
    }

    // ---- touch tracking: the keyboard opens on the monitor that was touched ---------------
    _noteTouch(x, y) {
        this._lastKind = 'touch';
        this._lastTouch = {x, y, time: GLib.get_monotonic_time(), moved: 0};
        const monitors = Main.layoutManager.monitors;
        const i = monitors.findIndex(m => x >= m.x && x < m.x + m.width && y >= m.y && y < m.y + m.height);
        if (i >= 0)
            this._touchMonitor = i;
    }

    // Mouse or touchpad use: the keyboard stays out of the way until the next touch (GNOME
    // does the same unless its "always show" setting is on). Pens count as touch.
    _noteDevice(device) {
        const type = device.get_device_type();
        const T = Clutter.InputDeviceType;
        if (type === T.KEYBOARD_DEVICE)
            return;
        if (type === T.TOUCHSCREEN_DEVICE || type === T.PEN_DEVICE || type === T.ERASER_DEVICE) {
            this._lastKind = 'touch';
            return;
        }
        this._lastKind = 'mouse';
        for (const kb of this._keyboards ?? [])
            kb.mouseUsed();
    }

    _noteTouchMove(x, y) {
        const t = this._lastTouch;
        if (t)
            t.moved = Math.max(t.moved, Math.hypot(x - t.x, y - t.y));
    }

    // A short touch without much movement is a tap: a tap on a field that already has
    // text focus may need to open the keyboard (see SuitKeyboard.tapped). Touch-end events
    // carry no reliable position, so the tap is where the finger went down.
    _noteTouchEnd() {
        const t = this._lastTouch;
        if (!t || GLib.get_monotonic_time() - t.time > 800000 || t.moved > 24)
            return;
        // GNOME may only now be making the keyboard for this first touch: it asks lastTap()
        this._lastTap = {x: t.x, y: t.y, time: GLib.get_monotonic_time()};
        for (const kb of this._keyboards ?? [])
            kb.tapped(t.x, t.y);
    }

    _defaultLayout() {
        try {
            const source = InputSources.getInputSourceManager().currentSource;
            if (source?.xkbId?.startsWith('de'))
                return 'de';
        } catch {}
        return 'en';
    }

    // ---- settings ------------------------------------------------------------------------------
    _watchConfig() {
        const file = Gio.File.new_for_path(CONFIG_PATH);
        try {
            file.get_parent().make_directory_with_parents(null);
        } catch {}
        try {
            this._monitor = file.monitor_file(Gio.FileMonitorFlags.WATCH_MOVES, null);
            this._monitor.connect('changed', (m, f, other, type) => {
                if (type === Gio.FileMonitorEvent.CHANGES_DONE_HINT || type === Gio.FileMonitorEvent.DELETED ||
                    type === Gio.FileMonitorEvent.CREATED || type === Gio.FileMonitorEvent.RENAMED ||
                    type === Gio.FileMonitorEvent.MOVED_IN)
                    this._reloadConfig();
            });
        } catch (e) {
            console.warn(`${LOG_PREFIX} cannot watch ${CONFIG_PATH}: ${e.message}`);
        }
    }

    // One setting from the keyboard's panel: the file keeps the others (and anything it does
    // not know), and the keyboards follow at once instead of waiting for the file monitor
    _setConfig(key, value) {
        const raw = readJson(CONFIG_PATH);
        const cfg = raw && typeof raw === 'object' && !Array.isArray(raw) ? raw : {...this._config};
        cfg[key] = value;
        try {
            GLib.file_set_contents(CONFIG_PATH, `${JSON.stringify(cfg, null, 2)}\n`);
        } catch (e) {
            console.warn(`${LOG_PREFIX} cannot save ${CONFIG_PATH}: ${e.message}`);
        }
        this._reloadConfig();
    }

    _reloadConfig() {
        const old = this._config;
        this._config = Settings.normalize(readJson(CONFIG_PATH));
        // the word lists serve swiping and the typing aids
        const c = this._config;
        if (!c.glide && !c.suggestions && !c.autocorrect)
            this._glide?.unload();
        else if (!c.glide)
            this._glide?.dropDecoders();
        if (this._config.edge_swipe !== old.edge_swipe) {
            // on: as GNOME has it, enabled while no keyboard shows; off: kept off
            Main.keyboard._bottomDragGesture.enabled = !Main.keyboard.visible;
            this._syncGesture();
        }
        this._syncPatched();
        for (const kb of this._keyboards ?? [])
            kb.configChanged();
    }

    _saveStore() {
        if (this._saveId)
            GLib.source_remove(this._saveId);
        this._saveId = GLib.timeout_add(GLib.PRIORITY_LOW, 400, () => {
            this._saveId = 0;
            this._writeStore();
            return GLib.SOURCE_REMOVE;
        });
    }

    _writeStore() {
        try {
            GLib.mkdir_with_parents(GLib.path_get_dirname(STORE_PATH), 0o755);
            GLib.file_set_contents(STORE_PATH, JSON.stringify(this._store));
        } catch (e) {
            console.warn(`${LOG_PREFIX} cannot save ${STORE_PATH}: ${e.message}`);
        }
    }
}
