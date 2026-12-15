import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import St from 'gi://St';
import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import { QuickSettingsItem, SystemIndicator } from 'resource:///org/gnome/shell/ui/quickSettings.js';
import { frameOnMonitor } from './placement.js';

const LOG_PREFIX = '[SUIT Kiosk Screens]';

// Written by SUIT (Kiosk Mode page, `suit kiosk-screens`), read here
const CONFIG_DIR = GLib.build_filenamev([GLib.get_user_config_dir(), 'suit']);
const CONFIG_NAME = 'kiosk_screens.json';
// Each kiosk screen's browser runs with --user-data-dir=.../suit/kiosk-screens/<screen id>
const PROFILE_MARK = '/suit/kiosk-screens/';
const USER_DATA_DIR = '--user-data-dir=';

const RELOAD_DELAY_MS = 120;
// a new window is placed once shown, or after this at the latest
const SHOW_TIMEOUT_MS = 1500;
// a move by position may land a moment later on Wayland: checked once more after this
const MOVE_CHECK_MS = 250;
const SCENES_ICON = 'video-display-symbolic';
const MIRROR_ICON = 'view-mirror-symbolic';
const MIRROR_CHECK_MS = 3000;
// scene buttons per row in the scenes card
const SCENES_PER_ROW = 3;

// Windows the guard places; menus, tooltips and the like stay with their parent
const PLACED_TYPES = [
    Meta.WindowType.NORMAL,
    Meta.WindowType.DIALOG,
    Meta.WindowType.MODAL_DIALOG,
    Meta.WindowType.UTILITY,
    Meta.WindowType.SPLASHSCREEN,
];

// GNOME builds the quick settings indicators asynchronously after the panel exists
const QS_RETRY_MS = 250;
const QS_MAX_RETRIES = 40;

function readConfig() {
    try {
        const [, bytes] = GLib.file_get_contents(GLib.build_filenamev([CONFIG_DIR, CONFIG_NAME]));
        const cfg = JSON.parse(new TextDecoder().decode(bytes));
        return cfg && typeof cfg === 'object' ? cfg : {};
    } catch (e) {
        return {};
    }
}

/* The kiosk screen a process belongs to ('' for none): its browser profile is SUIT's profile of that screen.
   Chromium rewrites its process title, so its arguments are separated by spaces, not NULs: search the text. */
function screenOfPid(pid) {
    if (!(pid > 0))
        return '';
    let cmd;
    try {
        const [, bytes] = GLib.file_get_contents(`/proc/${pid}/cmdline`);
        cmd = new TextDecoder().decode(bytes).replaceAll('\0', ' ');
    } catch (e) {
        return ''; // the process is gone
    }
    const flag = cmd.indexOf(USER_DATA_DIR);
    if (flag < 0)
        return '';
    const rest = cmd.slice(flag + USER_DATA_DIR.length);
    const at = rest.indexOf(PROFILE_MARK);
    if (at < 0 || rest.slice(0, at).includes(' --'))
        return '';
    const match = rest.slice(at + PROFILE_MARK.length).match(/^([a-z0-9-]+)(?:[ /]|$)/);
    return match ? match[1] : '';
}

/* Calls `callback(quickSettings)` once GNOME has built its quick settings indicators.
   Returns a function that cancels the wait. */
function whenQuickSettingsReady(callback) {
    let retries = 0;
    let retryId = 0;
    const check = () => {
        retryId = 0;
        const qs = Main.panel.statusArea.quickSettings;
        if (qs?._doNotDisturb || retries++ >= QS_MAX_RETRIES) {
            callback(qs);
            return;
        }
        retryId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, QS_RETRY_MS, () => {
            check();
            return GLib.SOURCE_REMOVE;
        });
    };
    check();
    return () => {
        if (retryId)
            GLib.source_remove(retryId);
        retryId = 0;
    };
}

/* The config, reloaded whenever SUIT saves it; listeners run after each reload. */
class ConfigState {
    constructor() {
        this.cfg = readConfig();
        this._listeners = [];
        this._reloadId = 0;
        this._monitor = Gio.File.new_for_path(CONFIG_DIR).monitor_directory(Gio.FileMonitorFlags.WATCH_MOVES, null);
        this._monitor.connect('changed', (monitor, file, other) => {
            if (file?.get_basename() === CONFIG_NAME || other?.get_basename() === CONFIG_NAME)
                this._queueReload();
        });
    }

    listen(fn) {
        this._listeners.push(fn);
    }

    /* Change the config here at once (SUIT writes the file a moment later). */
    patch(changes) {
        Object.assign(this.cfg, changes);
        this._notify();
    }

    /* Run `suit kiosk-screens ARGS`, which updates the config. Afterwards the config is read again (a patch
       that did not happen goes), and an error shows as a notification. */
    runSuit(args) {
        if (!this.cfg.suit)
            return;
        try {
            const proc = Gio.Subprocess.new([this.cfg.suit, 'kiosk-screens', ...args],
                Gio.SubprocessFlags.STDOUT_SILENCE | Gio.SubprocessFlags.STDERR_PIPE);
            proc.communicate_utf8_async(null, null, (p, res) => {
                if (this._destroyed)
                    return;
                let err = '';
                try {
                    [, , err] = p.communicate_utf8_finish(res);
                } catch (e) {
                    err = e.message;
                }
                if (!p.get_successful() && err?.trim())
                    Main.notify('SUIT', err.trim().split('\n').at(-1));
                this._queueReload();
            });
        } catch (e) {
            console.warn(`${LOG_PREFIX} could not run SUIT: ${e.message}`);
        }
    }

    _queueReload() {
        if (this._reloadId)
            return;
        this._reloadId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, RELOAD_DELAY_MS, () => {
            this._reloadId = 0;
            this.cfg = readConfig();
            this._notify();
            return GLib.SOURCE_REMOVE;
        });
    }

    _notify() {
        for (const fn of this._listeners) {
            try {
                fn(this.cfg);
            } catch (e) {
                console.error(`${LOG_PREFIX} ${e.message}`);
            }
        }
    }

    destroy() {
        this._destroyed = true;
        if (this._reloadId)
            GLib.source_remove(this._reloadId);
        this._reloadId = 0;
        this._monitor.cancel();
        this._listeners = [];
    }
}

/* Keeps each kiosk page fullscreen on its screen, and every other window off the kiosk screens: a window
   that opens, is moved or dragged there goes to the touchscreen (the primary display). A page whose screen
   is gone (TV off or unplugged) is minimized so it never covers the touchscreen, and comes back with it. */
/* kiosk: screen id -> monitor index of the connected kiosk screens; used: those indexes; home: where everything else goes */
function kioskMonitors(cfg) {
    const manager = global.backend.get_monitor_manager();
    const kiosk = new Map();
    // while mirroring the kiosk is off and every screen shows the desktop
    for (const screen of cfg.mirror ? [] : cfg.screens ?? []) {
        const index = screen.connector ? manager.get_monitor_for_connector(screen.connector) : -1;
        if (index >= 0)
            kiosk.set(screen.id, index);
    }
    const used = new Set(kiosk.values());
    let home = global.display.get_primary_monitor();
    if (used.has(home)) {
        home = -1;
        for (let i = 0; i < global.display.get_n_monitors(); i++) {
            if (!used.has(i)) {
                home = i;
                break;
            }
        }
    }
    return { kiosk, used, home };
}

/* GNOME's own dialogs (keep display settings, password, log out) open where the pointer is: never on a kiosk
   screen, where nobody can tap them */
class DialogGuard {
    constructor(state) {
        this._state = state;
        Main.layoutManager.modalDialogGroup.connectObject('child-added', (group, dialog) => this._watch(dialog), this);
    }

    /* a dialog picks its screen right before it starts opening (state OPENING) */
    _watch(dialog) {
        dialog.connectObject?.('notify::state', () => {
            const constraint = dialog._monitorConstraint;
            if (!constraint)
                return;
            const { used, home } = kioskMonitors(this._state.cfg);
            if (used.has(constraint.index) && home >= 0)
                constraint.index = home;
        }, this);
    }

    destroy() {
        Main.layoutManager.modalDialogGroup.disconnectObject(this);
        for (const dialog of Main.layoutManager.modalDialogGroup.get_children())
            dialog.disconnectObject?.(this);
    }
}

class WindowGuard {
    constructor(state) {
        this._state = state;
        this._kioskWindows = new Map(); // screen id -> its page's window
        this._queued = new Set();
        this._idleId = 0;
        this._grabbing = false;
        this._showWaits = new Map(); // new window -> { handler id, timeout id }, until it shows
        this._moveChecks = new Map(); // moved window -> timeout id of its second look

        global.display.connectObject(
            'window-created', (display, win) => this._onCreated(win),
            'window-entered-monitor', (display, index, win) => this._queue(win),
            'grab-op-begin', () => (this._grabbing = true),
            'grab-op-end', (display, win) => {
                this._grabbing = false;
                this._queue(win);
            },
            this);
        Main.layoutManager.connectObject('monitors-changed', () => this.applyAll(), this);
        state.listen(() => this.applyAll());
        this.applyAll();
    }

    applyAll() {
        for (const actor of global.get_window_actors())
            this._queue(actor.meta_window);
    }

    /* A new window is placed once it shows: touching it earlier races its own requests (Chromium's
       fullscreen request then never completes). */
    _onCreated(win) {
        if (this._showWaits.has(win))
            return;
        const done = () => {
            const wait = this._showWaits.get(win);
            if (!wait)
                return;
            win.disconnect(wait.handler);
            GLib.source_remove(wait.timeout);
            this._showWaits.delete(win);
            this._queue(win);
        };
        const handler = win.connect('shown', done);
        const timeout = GLib.timeout_add(GLib.PRIORITY_DEFAULT, SHOW_TIMEOUT_MS, () => {
            done();
            return GLib.SOURCE_REMOVE;
        });
        this._showWaits.set(win, { handler, timeout });
    }

    _queue(win) {
        if (!win)
            return;
        this._queued.add(win);
        if (this._idleId)
            return;
        this._idleId = GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
            this._idleId = 0;
            const wins = [...this._queued];
            this._queued.clear();
            const monitors = this._monitors();
            for (const w of wins) {
                try {
                    this._apply(w, monitors);
                } catch (e) {
                    console.warn(`${LOG_PREFIX} could not place a window: ${e.message}`);
                }
            }
            return GLib.SOURCE_REMOVE;
        });
    }

    _monitors() {
        return kioskMonitors(this._state.cfg);
    }

    _apply(win, monitors) {
        if (!win.get_compositor_private() || this._showWaits.has(win) || win.is_override_redirect() || !PLACED_TYPES.includes(win.get_window_type()))
            return;
        const id = screenOfPid(win.get_pid());
        if (id && this._isPage(win, id)) {
            this._placePage(win, id, monitors);
            return;
        }
        if (this._grabbing || monitors.home < 0)
            return;
        if (monitors.used.has(win.get_monitor()))
            this._moveToMonitor(win, monitors.home);
    }

    /* move_to_monitor() can do nothing at all (seen with a normal Chromium window that GNOME kept on the
       kiosk screen, behind the page): every move is checked, and moved by position when it did not happen. */
    _moveToMonitor(win, index) {
        const from = win.get_monitor();
        if (from === index)
            return;
        win.move_to_monitor(index);
        if (win.get_monitor() === index)
            return;
        const what = `${win.get_wm_class() ?? '?'} (pid ${win.get_pid()}) from monitor ${from} to ${index}`;
        console.log(`${LOG_PREFIX} move_to_monitor had no effect on ${what}, moving it by position`);
        // a fullscreen or maximized window keeps its size: out of that state, moved, back in
        const fullscreen = win.is_fullscreen();
        const maximized = win.get_maximize_flags?.() ?? 0;
        if (fullscreen)
            win.unmake_fullscreen();
        if (maximized) {
            try {
                win.unmaximize(); // GNOME 49 and later
            } catch (e) {
                win.unmaximize(Meta.MaximizeFlags.BOTH);
            }
        }
        const old = win.get_frame_rect();
        const fromArea = from >= 0 ? win.get_work_area_for_monitor(from) : null;
        const to = frameOnMonitor(old, fromArea, win.get_work_area_for_monitor(index));
        if (to.width < old.width || to.height < old.height)
            win.move_resize_frame(true, to.x, to.y, to.width, to.height);
        else
            win.move_frame(true, to.x, to.y);
        if (maximized)
            win.set_maximize_flags ? win.set_maximize_flags(maximized) : win.maximize();
        if (fullscreen)
            win.make_fullscreen();
        if (win.get_monitor() !== index)
            this._checkMoveLater(win, index, what);
    }

    _checkMoveLater(win, index, what) {
        if (this._moveChecks.has(win))
            return;
        this._moveChecks.set(win, GLib.timeout_add(GLib.PRIORITY_DEFAULT, MOVE_CHECK_MS, () => {
            this._moveChecks.delete(win);
            if (win.get_compositor_private() && win.get_monitor() !== index)
                console.warn(`${LOG_PREFIX} could not move ${what}, it is on monitor ${win.get_monitor()}`);
            return GLib.SOURCE_REMOVE;
        }));
    }

    /* The first normal window of a screen's browser is its page; its popups and dialogs are not. */
    _isPage(win, id) {
        const page = this._kioskWindows.get(id);
        if (page)
            return page === win;
        if (win.get_window_type() !== Meta.WindowType.NORMAL || win.get_transient_for())
            return false;
        this._kioskWindows.set(id, win);
        win.connectObject('unmanaged', () => {
            if (this._kioskWindows.get(id) === win)
                this._kioskWindows.delete(id);
        }, this);
        return true;
    }

    _placePage(win, id, monitors) {
        if (!win.is_always_on_all_workspaces())
            win.stick();
        const target = monitors.kiosk.get(id);
        if (target === undefined) {
            if (!win.minimized)
                win.minimize();
            return;
        }
        if (win.minimized)
            win.unminimize();
        this._moveToMonitor(win, target);
        if (!win.is_fullscreen())
            win.make_fullscreen();
        // a page on the main screen at login: GNOME opens its overview over it
        if (target === global.display.get_primary_monitor() && Main.overview.visible)
            Main.overview.hide();
    }

    destroy() {
        if (this._idleId)
            GLib.source_remove(this._idleId);
        this._idleId = 0;
        for (const [win, wait] of this._showWaits) {
            win.disconnect(wait.handler);
            GLib.source_remove(wait.timeout);
        }
        this._showWaits.clear();
        for (const id of this._moveChecks.values())
            GLib.source_remove(id);
        this._moveChecks.clear();
        for (const win of this._kioskWindows.values())
            win.disconnectObject(this);
        this._kioskWindows.clear();
        global.display.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
    }
}

/* The scenes in quick settings (the power menu): one wide card under SUIT's Autodarts and AutoGlow buttons,
   with a numbered button per scene like a segmented switch. The scene shown now is lit, a tap shows another.
   A card, not round toggles, so it never looks like the buttons that open a page. */
const ScenesCard = GObject.registerClass(
class ScenesCard extends QuickSettingsItem {
    _init(title) {
        // the card itself takes no clicks: its scene buttons do
        super._init({ style_class: 'suit-scenes-card', reactive: false, can_focus: false, x_expand: true });
        const box = new St.BoxLayout({ orientation: Clutter.Orientation.VERTICAL, x_expand: true, style_class: 'suit-scenes-box' });
        const head = new St.BoxLayout({ style_class: 'suit-scenes-head', x_expand: true });
        head.add_child(new St.Icon({ icon_name: SCENES_ICON, style_class: 'suit-scenes-head-icon' }));
        head.add_child(new St.Label({ text: title, style_class: 'suit-scenes-title', y_align: Clutter.ActorAlign.CENTER, x_expand: true }));
        box.add_child(head);
        this._rows = new St.BoxLayout({ orientation: Clutter.Orientation.VERTICAL, x_expand: true, style_class: 'suit-scenes-rows' });
        box.add_child(this._rows);
        this.set_child(box);
        this.buttons = [];
        this.mirrorButton = null;
    }

    /* A last row with one switch: kiosk off and the touchscreen on every screen, lit while on. */
    addMirror(label, onTap) {
        const row = new St.BoxLayout({ x_expand: true, style_class: 'suit-scenes-row' });
        const content = new St.BoxLayout({ x_align: Clutter.ActorAlign.CENTER, style_class: 'suit-scene-content' });
        content.add_child(new St.Icon({ icon_name: MIRROR_ICON, style_class: 'suit-mirror-icon', y_align: Clutter.ActorAlign.CENTER }));
        const text = new St.Label({ text: label, style_class: 'suit-scene-name', y_align: Clutter.ActorAlign.CENTER });
        content.add_child(text);
        this.mirrorButton = new St.Button({ style_class: 'suit-scene-button', x_expand: true, can_focus: true, toggle_mode: false, child: content });
        this.mirrorButton.label_actor = text;
        this.mirrorButton.connect('clicked', onTap);
        row.add_child(this.mirrorButton);
        this._rows.add_child(row);
    }

    setMirror(on) {
        if (on)
            this.mirrorButton?.add_style_pseudo_class('checked');
        else
            this.mirrorButton?.remove_style_pseudo_class('checked');
    }

    setScenes(names, onPick) {
        this._rows.destroy_all_children();
        this.buttons = [];
        let row = null;
        names.forEach((name, i) => {
            if (i % SCENES_PER_ROW === 0) {
                row = new St.BoxLayout({ x_expand: true, style_class: 'suit-scenes-row' });
                this._rows.add_child(row);
            }
            const content = new St.BoxLayout({ x_align: Clutter.ActorAlign.CENTER, style_class: 'suit-scene-content' });
            content.add_child(new St.Label({ text: `${i + 1}`, style_class: 'suit-scene-number', y_align: Clutter.ActorAlign.CENTER }));
            const label = new St.Label({ text: name, style_class: 'suit-scene-name', y_align: Clutter.ActorAlign.CENTER });
            content.add_child(label);
            const button = new St.Button({ style_class: 'suit-scene-button', x_expand: true, can_focus: true, toggle_mode: false, child: content });
            button.label_actor = label;
            button.sceneName = name;
            button.connect('clicked', () => onPick(name));
            row.add_child(button);
            this.buttons.push(button);
        });
    }

    setShown(name) {
        for (const b of this.buttons) {
            if (b.sceneName === name)
                b.add_style_pseudo_class('checked');
            else
                b.remove_style_pseudo_class('checked');
        }
    }
});

/* Ends the mirroring when the screens no longer show the same picture: the TV was switched off and on again,
   another screen was plugged in, or the layout was changed in GNOME Settings. The kiosk then comes back.
   With the TV only gone, mirroring stays on until it is back. */
class MirrorWatch {
    constructor(state) {
        this._state = state;
        this._checkId = 0;
        Main.layoutManager.connectObject('monitors-changed', () => this._queue(), this);
    }

    // later: SUIT itself changes the layout and the config one after the other
    _queue() {
        if (this._checkId)
            GLib.source_remove(this._checkId);
        this._checkId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, MIRROR_CHECK_MS, () => {
            this._checkId = 0;
            // an empty list is the menu's own patch, SUIT is still at it
            if (this._state.cfg.mirror?.length > 0 && global.display.get_n_monitors() > 1) {
                this._state.patch({ mirror: null });
                this._state.runSuit(['mirror', 'off']);
            }
            return GLib.SOURCE_REMOVE;
        });
    }

    destroy() {
        if (this._checkId)
            GLib.source_remove(this._checkId);
        this._checkId = 0;
        Main.layoutManager.disconnectObject(this);
    }
}

class ScenesMenu {
    constructor(state) {
        this._state = state;
        this._indicator = null;
        this._card = null;
        this._qs = null;
        this._shown = '';
        this._cancelWait = whenQuickSettingsReady(qs => this._add(qs));
    }

    _add(qs) {
        if (!qs)
            return;
        this._qs = qs;
        this._indicator = new SystemIndicator();
        qs.addExternalIndicator(this._indicator);
        this._sync(this._state.cfg);
        this._state.listen(cfg => this._sync(cfg));
        // the mirror switch shows with a second screen
        Main.layoutManager.connectObject('monitors-changed', () => this._sync(this._state.cfg), this);
    }

    _toggleMirror() {
        this._qs.menu.close();
        const on = !this._state.cfg.mirror;
        this._state.patch({ mirror: on ? [] : null });
        this._state.runSuit(['mirror', on ? 'on' : 'off']);
    }

    _pick(name) {
        this._qs.menu.close();
        // a scene tapped while mirroring ends it, the scene shown before too
        if (this._state.cfg.scene === name && !this._state.cfg.mirror)
            return;
        this._state.patch({ scene: name, mirror: null });
        this._state.runSuit(['scene', name]);
    }

    _sync(cfg) {
        if (!this._indicator)
            return;
        const scenes = (cfg.screens ?? []).length > 0 ? (cfg.scenes ?? []).map(s => s.name) : [];
        const title = cfg.labels?.scenes ?? 'Scenes';
        const mirror = scenes.length > 0 && (!!cfg.mirror || global.display.get_n_monitors() > 1) ? cfg.labels?.mirror ?? 'Mirror Touchscreen' : '';
        // rebuilt only when the list changes; the lit one follows the config
        const key = JSON.stringify([scenes, title, mirror]);
        if (key !== this._shown) {
            this._shown = key;
            this._card?.destroy();
            this._card = null;
            this._indicator.quickSettingsItems.length = 0;
            if (scenes.length > 0) {
                this._card = new ScenesCard(title);
                this._card.setScenes(scenes, name => this._pick(name));
                if (mirror)
                    this._card.addMirror(mirror, () => this._toggleMirror());
                this._indicator.quickSettingsItems.push(this._card);
                // where GNOME puts external tiles, the full width: after SUIT's Autodarts and AutoGlow buttons
                this._qs.menu.insertItemBefore(this._card, this._qs._backgroundApps?.quickSettingsItems?.at(-1) ?? null, 2);
            }
        }
        // while mirroring no scene is shown; a tap on one ends the mirroring
        this._card?.setShown(cfg.mirror ? '' : cfg.scene);
        this._card?.setMirror(!!cfg.mirror);
    }

    destroy() {
        this._cancelWait();
        Main.layoutManager.disconnectObject(this);
        if (!this._indicator)
            return;
        this._card?.destroy();
        this._card = null;
        this._indicator.destroy();
        this._indicator = null;
    }
}

// Independent parts: one that breaks on a GNOME update must not take the others down
const PARTS = {
    'window guard': WindowGuard,
    'dialog guard': DialogGuard,
    'scenes menu': ScenesMenu,
    'mirror watch': MirrorWatch,
};

export default class KioskScreensExtension extends Extension {
    enable() {
        this._state = new ConfigState();
        this._parts = [];
        for (const [name, Part] of Object.entries(PARTS)) {
            try {
                this._parts.push(new Part(this._state));
            } catch (e) {
                console.error(`${LOG_PREFIX} ${name} failed to start: ${e.message}`);
            }
        }
    }

    disable() {
        for (const part of this._parts) {
            try {
                part.destroy();
            } catch (e) {
                console.error(`${LOG_PREFIX} cleanup failed: ${e.message}`);
            }
        }
        this._parts = null;
        this._state.destroy();
        this._state = null;
    }
}
