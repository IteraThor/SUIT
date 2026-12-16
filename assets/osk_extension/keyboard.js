// SUIT keyboard: the keyboard view and its behaviour.
//
// GNOME Shell's KeyboardManager still decides when a keyboard exists (touch input) and
// GNOME's input method still tells us when a field wants one. Everything the user sees
// and touches is drawn and handled here.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as InputSources from 'resource:///org/gnome/shell/ui/status/keyboard.js';

import {Emitter} from './emitter.js';
import * as Model from './model.js';
import * as Panel from './panel.js';
import * as Pc from './pc.js';
import {LONG_PRESS_MS} from './settings.js';
import * as Snippets from './snippets.js';
import {GlideController} from './swipe.js';

const SHOW_MS = 210;
const HIDE_MS = 170;
const MORPH_MS = 360;
const OPEN_DELAY_MS = 40;
const CLOSE_DELAY_MS = 220;
const PREVIEW_LINGER_MS = 70;
const BS_DELAY_MS = 420;
const BS_FIRST_RATE_MS = 85;
const BS_MIN_RATE_MS = 32;
const BS_WORDS_AFTER = 24; // repeats before Backspace starts deleting whole words
const BS_WORD_RATE_MS = 140;
const SLIDE_MARGIN = 16;
const FLOAT_RADIUS = 22;
const FLOAT_MARGIN = 16;

// Proportions in units of one key row
const TOOLBAR_ROWS = 0.72;
const BOTTOM_PAD_ROWS = 0.14;
const HANDLE_ROWS = 0.42;
const SIDE_PAD_ROWS = 0.12;
// Technician mode: the PC keyboard's six rows (one of them lower) take the height of this
// many letter rows
const PC_KEY_ROWS = 5.4;

const PURPOSES = {
    [Clutter.InputContentPurpose.DIGITS]: 'digits',
    [Clutter.InputContentPurpose.NUMBER]: 'number',
    [Clutter.InputContentPurpose.PHONE]: 'phone',
    [Clutter.InputContentPurpose.URL]: 'url',
    [Clutter.InputContentPurpose.PASSWORD]: 'password',
    [Clutter.InputContentPurpose.EMAIL]: 'email',
    [Clutter.InputContentPurpose.DATE]: 'date',
    [Clutter.InputContentPurpose.TIME]: 'time',
    [Clutter.InputContentPurpose.DATETIME]: 'datetime',
};

// Technician mode's shortcuts: the modifiers they hold
const MOD_KEYVALS = {ctrl: Clutter.KEY_Control_L, shift: Clutter.KEY_Shift_L, alt: Clutter.KEY_Alt_L,
    super: Clutter.KEY_Super_L};

const lerp = (a, b, t) => a + (b - a) * t;
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

function monitorAt(x, y) {
    return Main.layoutManager.monitors.findIndex(m =>
        x >= m.x && x < m.x + m.width && y >= m.y && y < m.y + m.height);
}

function inFocusWindow(x, y) {
    const f = global.display.focus_window?.get_frame_rect();
    return !!f && x >= f.x && x < f.x + f.width && y >= f.y && y < f.y + f.height;
}
const easeInOutCubic = t => (t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2);

export class SuitKeyboard {
    /**
     * @param {St.BoxLayout} actor  GNOME's Keyboard instance, which this object drives
     * @param {object} ctx  from the extension: dir, config, store, touchMonitor()
     */
    constructor(actor, ctx) {
        this.actor = actor;
        this._ctx = ctx;
        this._signals = [];
        this._timeouts = new Set();
        this._trackers = new Map();
        this._pages = new Map();
        this._shown = false;      // visible or animating in
        this._requested = false;  // a field wants the keyboard
        this._shellFocus = null;  // shell entry we opened for
        this._unredirectOff = false;
        this._slide = null;       // {window, startY, offset}
        this._cursorRect = ctx.lastCursor();
        this._morph = ctx.store.floating ? 1 : 0;
        this._floating = !!ctx.store.floating;
        this._suggestionsVisible = true;
        this._shownTech = this._techActive();  // the mode the keys on screen are for
        this._snippetsOpen = false;            // the snippet panel instead of the keys
        this._settingsOpen = false;            // the settings panel instead of the keys
        this._settingsPage = 0;
        this._settingsPages = null;            // built for {cols, rows, sig}
        this._snippetPage = 0;
        this._snippetPages = null;             // built for {cols, rows, list}

        this._state = new Model.KeyboardState(this._cfg.layouts,
            ctx.store.layout ?? ctx.defaultLayout(), this._pageOpts());
        this._emitter = new Emitter();
        // Technician mode: sticky modifiers, modifier key codes held down now, and the
        // modifiers (locked or under a finger) that stay down because a key was typed with them
        this._pcMods = new Pc.PcMods();
        this._pcDownMods = new Set();
        this._pcEngaged = new Set();
        this._keymap = global.stage.context.get_backend().get_default_seat().get_keymap();

        this._build();
        this._glide = new GlideController(this);
        this._syncToolbar();
        this._connectSources();
        this._setPurposeFromIM();

        Main.layoutManager.keyboardBox.add_child(actor);
        Main.layoutManager.trackChrome(actor);
        actor.connect('destroy', () => this._onDestroy());
        this._relayout();

        // GNOME makes a keyboard when the first touch arrives, which can be after that tap ended
        const tap = ctx.lastTap();
        if (tap && GLib.get_monotonic_time() - tap.time < 500000)
            this.tapped(tap.x, tap.y);
    }

    // The settings (settings.js, always complete)
    get _cfg() {
        return this._ctx.config;
    }

    _pageOpts() {
        return {numberRow: this._cfg.number_row, hints: this._cfg.symbol_hints,
            settingsKey: this._cfg.minimal && this._ctx.canChangeSettings()};
    }

    // ---- building ------------------------------------------------------------------------
    _icon(name) {
        return Gio.FileIcon.new(Gio.File.new_for_path(`${this._ctx.dir}/icons/${name}-symbolic.svg`));
    }

    _build() {
        const actor = this.actor;
        actor.add_style_class_name('suit-osk');
        this._applyKeyStyle();
        this._root = new St.Widget({
            layout_manager: new Clutter.FixedLayout(),
            x_expand: true,
            y_expand: true,
        });
        actor.add_child(this._root);

        // The floating shadow fades in with the morph instead of popping in
        this._shadow = new St.Widget({style_class: 'suit-osk-shadow', opacity: 0});
        this._root.add_child(this._shadow);
        this._bg = new St.Widget({style_class: 'suit-osk-bg'});
        this._root.add_child(this._bg);

        this._toolbar = new St.BoxLayout({style_class: 'suit-osk-toolbar', reactive: true});
        this._floatButton = this._toolButton('osk-float', () => this.setFloating(!this._floating));
        this._toolbar.add_child(this._floatButton);
        // Technician mode: a full PC keyboard (docked only)
        this._techButton = this._toolButton('osk-tech', () => this.setTech(!this._ctx.tech));
        this._toolbar.add_child(this._techButton);
        // Saved texts and commands (only when there are some)
        this._snippetButton = this._toolButton('osk-snippets', () => this.setSnippetsOpen(!this._snippetsOpen));
        this._toolbar.add_child(this._snippetButton);
        // The settings panel (not on the lock screen); SUIT's keyboard page from there
        this._settingsButton = this._toolButton('osk-settings', () => this.setSettingsOpen(!this._settingsOpen));
        this._settingsButton.visible = this._ctx.canChangeSettings();
        this._toolbar.add_child(this._settingsButton);
        this._suggestions = new St.BoxLayout({style_class: 'suit-osk-suggestions', x_expand: true,
            x_align: Clutter.ActorAlign.CENTER});
        this._toolbar.add_child(this._suggestions);
        // Technician mode: one-tap shortcuts, as many as fit
        this._shortcuts = new St.BoxLayout({style_class: 'suit-osk-shortcuts', x_expand: true,
            x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER, visible: false});
        this._chips = Pc.SHORTCUTS.map(sc => {
            const chip = new St.Button({style_class: 'suit-osk-chip', label: sc.label, can_focus: false,
                y_align: Clutter.ActorAlign.CENTER});
            chip.connect('clicked', () => this._sendShortcut(sc));
            this._shortcuts.add_child(chip);
            return chip;
        });
        this._toolbar.add_child(this._shortcuts);
        // Lock: taps outside, a mouse or a field losing focus no longer close it (only the hide key)
        this._lockButton = this._toolButton('osk-lock', () => this.setLocked(!this._ctx.locked));
        this._toolbar.add_child(this._lockButton);
        this._hideButton = this._toolButton('osk-hide', () => this._dismiss());
        this._toolbar.add_child(this._hideButton);
        this._root.add_child(this._toolbar);

        this._keyArea = new St.Widget({
            style_class: 'suit-osk-keys',
            layout_manager: new Clutter.FixedLayout(),
            reactive: true,
        });
        this._root.add_child(this._keyArea);

        this._handle = new St.Widget({
            style_class: 'suit-osk-handle-area',
            layout_manager: new Clutter.BinLayout(),
            reactive: true,
        });
        this._handle.add_child(new St.Widget({
            style_class: 'suit-osk-handle',
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.CENTER,
        }));
        this._root.add_child(this._handle);

        this._overlay = new St.Widget({layout_manager: new Clutter.FixedLayout()});
        this._root.add_child(this._overlay);

        this._preview = new St.Widget({
            style_class: 'suit-osk-preview',
            layout_manager: new Clutter.BinLayout(),
            visible: false,
        });
        this._previewLabel = new St.Label({
            style_class: 'suit-osk-preview-label',
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.CENTER,
            x_expand: true,
            y_expand: true,
        });
        this._preview.add_child(this._previewLabel);
        this._overlay.add_child(this._preview);

        this._alts = new St.Widget({
            style_class: 'suit-osk-alts',
            layout_manager: new Clutter.FixedLayout(),
            visible: false,
        });
        this._overlay.add_child(this._alts);

        for (const w of [this._keyArea, this._handle, this._toolbar]) {
            w.connect('touch-event', (a, e) => this._onEvent(w, e));
            w.connect('button-press-event', (a, e) => this._onEvent(w, e));
            w.connect('motion-event', (a, e) => this._onEvent(w, e));
            w.connect('button-release-event', (a, e) => this._onEvent(w, e));
        }
    }

    _toolButton(icon, callback) {
        const button = new St.Button({
            style_class: 'suit-osk-tool',
            can_focus: false,
            child: new St.Icon({gicon: this._icon(icon)}),
        });
        button.connect('clicked', () => callback());
        return button;
    }

    _connect(obj, signal, fn) {
        this._signals.push([obj, obj.connect(signal, fn)]);
    }

    _connectSources() {
        const im = Main.inputMethod;
        this._connect(im, 'input-panel-state', (o, state) => this._onPanelState(state));
        this._connect(im, 'notify::content-purpose', () => this._setPurposeFromIM());
        this._connect(im, 'notify::content-hints', () => {
            this._onHints();
            this._setPurposeFromIM();
        });
        this._connect(im, 'cursor-location-changed', (o, rect) => this._onCursorLocation(rect));
        this._connect(global.stage, 'notify::key-focus', () => this._onKeyFocus());
        this._connect(global.display, 'notify::focus-window', () => this._onFocusWindow());
        this._connect(global.display, 'grab-op-begin', (d, win) => {
            if (this._slide?.window === win)
                this._slide = null; // the user moves it: let go
        });
        this._connect(Main.layoutManager, 'monitors-changed', () => {
            this._pickMonitor();
            this._relayout();
        });
        // Technician mode follows Caps Lock and the system keyboard layout
        this._connect(this._keymap, 'state-changed', () => {
            if (this._onPcPage())
                this._refreshKeys();
        });
        this._connect(InputSources.getInputSourceManager(), 'current-source-changed', () => {
            if (this._techActive())
                this._showPage();
        });
    }

    // ---- public interface (called by GNOME's KeyboardManager) ------------------------------
    get visible() {
        return this._shown;
    }

    // For the extension: the keyboard's height, and whether technician mode is up
    get height() {
        return this._H;
    }

    get techShown() {
        return this._shown && this._techActive();
    }

    // Open and staying open: technician mode or the lock
    get keptShown() {
        return this._shown && this._keptOpen();
    }

    // Minimal mode: no top row (technician mode keeps it for its shortcuts)
    _minimal() {
        return this._cfg.minimal && !this._techActive();
    }

    _keptOpen() {
        return !!this._ctx.locked || this._techActive();
    }

    setLocked(on) {
        this._ctx.locked = on; // shown on every keyboard (lockChanged)
    }

    lockChanged() {
        this._syncToolbar();
        if (this._settingsOpen)
            this._showPage();
    }

    open(immediate = false) {
        this._requested = true;
        this._clearTimeout('close');
        if (this._shown) {
            // GTK asks again after every typed letter: only another screen needs a new layout
            // (a full one repaints the whole keyboard)
            const index = Main.layoutManager.keyboardIndex;
            this._pickMonitor();
            if (Main.layoutManager.keyboardIndex !== index)
                this._relayout();
            this._updateSlide();
            return;
        }
        if (immediate === true) {
            this._show();
            return;
        }
        this._timeout('open', OPEN_DELAY_MS, () => this._show());
    }

    close(immediate = false) {
        this._requested = false;
        this._clearTimeout('open');
        if (!this._shown)
            return;
        if (immediate === true) {
            this._hide();
            return;
        }
        this._timeout('close', CLOSE_DELAY_MS, () => this._hide());
    }

    setCursorLocation(window, x, y, w, h) {
        if (!window)
            this._unslide();
        else
            this._onCursorLocation({origin: {x, y}, size: {width: w, height: h}});
    }

    // GNOME's swipe up from the bottom edge (the extension keeps it off with edge_swipe off)
    gestureProgress(delta) {
        if (this._floating || !this._cfg.edge_swipe)
            return;
        this._gesture = true;
        this._pickMonitor();
        this._relayout();
        Main.layoutManager.keyboardBox.show();
        this.actor.remove_all_transitions();
        const progress = Math.min(delta, this._H) / this._H;
        this.actor.opacity = 255;
        this.actor.translation_y = -this._H * progress;
    }

    gestureActivate() {
        this._gesture = false;
        if (!this._cfg.edge_swipe)
            return;
        this._requested = true;
        this._show();
    }

    gestureCancel() {
        if (this._gesture && !this._shown) {
            this.actor.ease({
                translation_y: 0,
                duration: HIDE_MS,
                mode: Clutter.AnimationMode.EASE_IN_QUAD,
                onComplete: () => {
                    if (!this._shown)
                        Main.layoutManager.keyboardBox.hide();
                },
            });
        }
        this._gesture = false;
    }

    resetSuggestions() {
        this._suggestions.destroy_all_children();
    }

    setSuggestionsVisible(visible) {
        this._suggestionsVisible = visible;
        this._syncToolbar();
    }

    addSuggestion(text, callback) {
        const button = new St.Button({style_class: 'suit-osk-suggestion', label: text, can_focus: false});
        button.connect('clicked', () => callback());
        this._suggestions.add_child(button);
        this._syncToolbar();
    }

    // ---- config ----------------------------------------------------------------------------
    // Letters pages that fit the settings: languages, number row, symbol hints, settings key
    _syncPageOpts() {
        const layouts = this._cfg.layouts;
        const opts = this._pageOpts();
        const was = this._state.pageOpts;
        if (layouts.join() !== this._state.layoutIds.join() || opts.numberRow !== was.numberRow ||
            opts.hints !== was.hints || opts.settingsKey !== was.settingsKey) {
            const old = this._state;
            this._state = new Model.KeyboardState(layouts, old.layoutId, opts);
            this._state.setPurpose(old.purpose);
            if (this._state.layoutId !== old.layoutId) {
                this._glide.reset();
                this._glide.prepare();
            }
            this._showPage();
        }
    }

    configChanged() {
        this._syncPageOpts();
        if (!this._cfg.technician)
            this._ctx.tech = false;
        if (!this._cfg.snippets.length)
            this._snippetsOpen = false;
        this._glide.configChanged();
        this._syncTech();
        // New snippets show at once (and none: the keys come back)
        if (this._snippetsOpen || this._currentPage?.name === 'snippets' || this._settingsOpen)
            this._showPage();
        this._syncToolbar();
        this._applyKeyStyle();
        this._pickMonitor();
        this._relayout();
        this._updateSlide();
    }

    _applyKeyStyle() {
        if (this._cfg.key_style === 'flat')
            this.actor.add_style_class_name('flat');
        else
            this.actor.remove_style_class_name('flat');
    }

    // ---- technician mode ---------------------------------------------------------------------
    // A PC keyboard that sends real key codes (pc.js), switched on with the toolbar key while
    // docked. It stays on until switched off (saved: also after a reboot; off only while the
    // screen is locked), and open until the hide key: a technician works without a text field too.
    _techActive() {
        return this._cfg.technician && !!this._ctx.tech && !this._floating;
    }

    // The PC keys on screen
    _onPcPage() {
        return !!this._currentPage?.tech;
    }

    setTech(on) {
        if (!!this._ctx.tech === on)
            return;
        this._ctx.tech = on;
        this._syncTech();
        this._relayout();
        this._updateSlide();
    }

    // Technician mode was switched off from outside (the screen locked)
    endTech() {
        if (this._shown && this._shownTech)
            this.close(true);
        this._syncTech();
        this._relayout();
    }

    // Shows the page and toolbar that fit the mode
    _syncTech() {
        this._syncToolbar();
        const tech = this._techActive();
        if (this._shownTech === tech)
            return;
        this._shownTech = tech;
        this._snippetsOpen = false;
        this._settingsOpen = false;
        this._cancelAllTrackers();
        this._pcReset();
        this._glide.reset(true);
        this._showPage();
        this._syncToolbar();
    }

    _syncToolbar() {
        const tech = this._techActive();
        this._techButton.visible = this._cfg.technician && !this._floating;
        this._techButton.checked = tech;
        this._snippetButton.visible = this._cfg.snippets.length > 0;
        this._snippetButton.checked = this._snippetsOpen;
        this._settingsButton.checked = this._settingsOpen;
        this._lockButton.checked = !!this._ctx.locked;
        // Floating is for the touch keyboard; suggestions are for text, shortcuts for the PC keys
        this._floatButton.visible = !tech;
        this._suggestions.visible = this._suggestionsVisible && !tech && !this._glide?.stripShown;
        this._shortcuts.visible = tech;
        this._fitShortcuts();
    }

    // As many shortcuts as fit between the toolbar's buttons, the most important ones first
    _fitShortcuts() {
        if (!this._shortcuts.visible || !this._toolH)
            return;
        let avail = this._toolbar.width;
        for (const b of this._toolbar.get_children()) {
            if (b instanceof St.Button && b.visible)
                avail -= b.width;
        }
        const gap = this._chipGap();
        const widths = this._chips.map(c => c.get_preferred_width(-1)[1]);
        const show = Pc.fitShortcuts(widths, avail - 2 * gap, gap);
        this._chips.forEach((c, i) => {
            c.visible = show[i];
        });
    }

    _chipGap() {
        return Math.round(this._toolH * 0.14);
    }

    // A shortcut chip: its keys, with the modifiers that are on (Shift latched, then Alt+Tab:
    // back one window)
    _sendShortcut(sc) {
        const keyval = Clutter[`KEY_${sc.key}`];
        if (!keyval)
            return;
        this._pcPressMods(null);
        this._emitter.key(keyval, sc.mods.map(m => MOD_KEYVALS[m]));
        this._pcSyncMods();
        this._refreshKeys();
    }

    // Hidden with the hide key: it stays hidden until the next touch. Apps that change the
    // text of the focused field (a chat clearing its entry after sending) ask for the panel
    // again, and that alone must not bring it back.
    _dismiss() {
        this._dismissedAt = GLib.get_monotonic_time();
        this.close(true);
    }

    _openSettings() {
        this.close(true);
        this._ctx.openSettings();
    }

    // ---- snippets ------------------------------------------------------------------------------
    // The snippet panel takes the key area until a snippet is typed or the keys come back
    setSnippetsOpen(open) {
        open &&= this._cfg.snippets.length > 0;
        if (this._snippetsOpen === open)
            return;
        this._snippetsOpen = open;
        this._snippetPage = 0;
        if (open)
            this._settingsOpen = false;
        this._cancelAllTrackers();
        this._glide.reset();
        this._showPage();
        this._syncToolbar();
    }

    // The page of tiles for the key area's size now (rows like the key rows, one for the way back)
    _snippetPageNow() {
        const cols = Snippets.snippetColumns(this._areaW || 1000);
        const rows = Math.max(1, Math.round(this._keyRows()) - 1);
        const list = this._cfg.snippets;
        const built = this._snippetPages;
        if (!built || built.cols !== cols || built.rows !== rows || built.list !== list) {
            this._dropSnippetPages();
            this._snippetPages = {cols, rows, list, pages: Snippets.snippetPages(list, cols, rows)};
        }
        const pages = this._snippetPages.pages;
        this._snippetPage = clamp(this._snippetPage, 0, pages.length - 1);
        return pages[this._snippetPage];
    }

    // Old snippet pages go with their keys (the settings changed or the panel's size did)
    _dropSnippetPages() {
        for (const page of this._snippetPages?.pages ?? []) {
            if (page === this._currentPage)
                continue;
            this._pages.get(page)?.container.destroy();
            this._pages.delete(page);
        }
        this._snippetPages = null;
    }

    _typeSnippet(snippet) {
        this.setSnippetsOpen(false);
        this._glide.reset(true);
        this._emitter.commit(snippet.text);
        if (snippet.enter)
            this._emitter.enter();
    }

    // ---- settings panel --------------------------------------------------------------------
    // The common settings as tiles in the key area (panel.js); they save to the same file as
    // SUIT's keyboard page, whose full page is one tap away
    setSettingsOpen(open) {
        open &&= this._ctx.canChangeSettings();
        if (this._settingsOpen === open)
            return;
        this._settingsOpen = open;
        this._settingsPage = 0;
        if (open)
            this._snippetsOpen = false;
        this._cancelAllTrackers();
        this._glide.reset();
        this._showPage();
        this._syncToolbar();
    }

    _settingsPageNow() {
        const cols = Panel.settingsColumns(this._areaW || 1000);
        const rows = Panel.settingsRows(this._keyRows());
        const items = Panel.settingsItems(this._cfg, {
            locked: !!this._ctx.locked, floating: this._floating, minimal: this._minimal(),
            snippets: this._cfg.snippets.length > 0,
        });
        const suit = this._ctx.canOpenSettings();
        const sig = `${cols}x${rows}|${suit}|${Panel.itemsSignature(items)}`;
        if (this._settingsPages?.sig !== sig) {
            this._dropPanelPages(this._settingsPages);
            this._settingsPages = {sig, pages: Panel.settingsPages(items, cols, rows, {suit})};
        }
        const pages = this._settingsPages.pages;
        this._settingsPage = clamp(this._settingsPage, 0, pages.length - 1);
        return pages[this._settingsPage];
    }

    _dropPanelPages(built) {
        for (const page of built?.pages ?? []) {
            if (page === this._currentPage)
                continue;
            this._pages.get(page)?.container.destroy();
            this._pages.delete(page);
        }
    }

    _settingAct(s) {
        switch (s.act) {
        case 'back':
            this.setSettingsOpen(false);
            return;
        case 'page':
            this._settingsPage += s.dir;
            this._showPage();
            return;
        case 'suit':
            this._openSettings();
            return;
        }
        const locked = !!this._ctx.locked;
        const r = Panel.applySetting(this._cfg, s.item, s.act, {locked});
        if (r?.action === 'hide')
            this._dismiss();
        else if (r?.action === 'float')
            this.setFloating(!this._floating);
        else if (r?.action === 'tech')
            this.setTech(true);
        else if (r?.action === 'snippets')
            this.setSnippetsOpen(true);
        else if (r?.lock !== undefined)
            this.setLocked(r.lock);
        else if (r)
            this._ctx.setConfig(r.key, r.value);
    }

    // ---- triggers --------------------------------------------------------------------------
    _onPanelState(state) {
        if (this._inhibited())
            return;
        if (state === Clutter.InputPanelState.ON) {
            // Touch only: with GNOME's "always show" setting on, fields focused by a mouse
            // click or at start-up ask too
            if (!this._shown && this._ctx.lastKind() !== 'touch')
                return;
            if (!this._shown && this._dismissedAt > (this._ctx.lastTouch()?.time ?? 0))
                return;
            // A fresh field starts on its own page; taps inside the same field keep the page
            if (!this._shown) {
                this._state.reset();
                this._glide.reset(true);
                this._showPage();
            }
            this.open();
        } else if (state === Clutter.InputPanelState.OFF) {
            if (!this._keptOpen())
                this.close();
        } else if (state === Clutter.InputPanelState.TOGGLE) {
            if (this._shown)
                this.close(true);
            else
                this.open();
        }
    }

    _inhibited() {
        return (Main.inputMethod.content_hints & Clutter.InputContentHintFlags.INHIBIT_OSK) !== 0;
    }

    _onHints() {
        if (this._shown && this._inhibited())
            this.close(true);
    }

    _purposeFromIM() {
        const im = Main.inputMethod;
        // Mutter has no PIN purpose: GTK's PIN fields arrive as normal fields with hidden,
        // sensitive text (plain hidden entries send no hints, password fields say PASSWORD)
        const hidden = Clutter.InputContentHintFlags.HIDDEN_TEXT;
        if (im.content_purpose === Clutter.InputContentPurpose.NORMAL && (im.content_hints & hidden))
            return 'digits';
        return PURPOSES[im.content_purpose] ?? 'normal';
    }

    _setPurposeFromIM() {
        const purpose = this._purposeFromIM();
        if (purpose === this._state.purpose && this._currentPage)
            return;
        const rows = this._keyRows();
        this._state.setPurpose(purpose);
        this._showPage();
        // A password field adds the number row: the keyboard grows by a row
        if (this._keyRows() !== rows && this._root) {
            this._relayout();
            this._updateSlide();
        }
    }

    _onKeyFocus() {
        const focus = global.stage.key_focus;
        if (focus instanceof Clutter.Text && focus.editable) {
            // The overview grabs its search entry on its own: only a tap there asks for a keyboard
            if (focus === Main.overview.searchEntry?.clutter_text && !this._recentTapOn(Main.overview.searchEntry))
                return;
            if (!this._shown && this._ctx.lastKind() !== 'touch')
                return;
            this._shellFocus = focus;
            this._state.reset();
            this._glide.reset(true);
            this._setPurposeFromIM();
            this._showPage();
            this.open();
        } else if (this._shellFocus) {
            this._shellFocus = null;
            if (!this._keptOpen())
                this.close();
        }
    }

    _recentTapOn(actor) {
        const tap = this._ctx.lastTouch();
        if (!tap || GLib.get_monotonic_time() - tap.time > 1500000)
            return false;
        const [x, y] = actor.get_transformed_position();
        const [w, h] = actor.get_transformed_size();
        return tap.x >= x && tap.x < x + w && tap.y >= y && tap.y < y + h;
    }

    _onFocusWindow() {
        if (this._slide && this._slide.window !== global.display.focus_window)
            this._unslide();
    }

    _onCursorLocation(rect) {
        // Shell entries report NaN while they are laid out (the lock screen prompt does)
        if (![rect.origin.x, rect.origin.y, rect.size.width, rect.size.height].every(Number.isFinite))
            return;
        const prev = this._cursorRect;
        this._cursorRect = {x: rect.origin.x, y: rect.origin.y, w: rect.size.width, h: rect.size.height};
        this._glide.cursorMoved(this._cursorRect);
        // A tap that put the cursor on another line (in practice: another field) starts that
        // field on its own page, like Gboard; taps within a line keep the page
        const tap = this._ctx.lastTouch();
        if (this._shown && prev && tap && tap.time !== this._pageResetTap &&
            GLib.get_monotonic_time() - tap.time < 700000 && !this._touchOnKeyboard(tap) &&
            Math.abs(this._cursorRect.y - prev.y) > Math.max(prev.h, this._cursorRect.h) * 0.5) {
            this._pageResetTap = tap.time;
            this._state.reset();
            this._glide.reset(true);
            this._setPurposeFromIM();
            this._showPage();
        }
        if (!this._shown && this._tappedField(this._cursorRect)) {
            this._state.reset();
            this._glide.reset(true);
            this._setPurposeFromIM();
            this._showPage();
            this.open();
        }
        this._updateSlide();
    }

    // Technician mode and the lock stay: a mouse without a keyboard is one way to service a machine
    mouseUsed() {
        if (this._shown && !this._keptOpen())
            this.close(true);
    }

    _touchOnKeyboard(tap) {
        if (!this._shown)
            return false;
        const [x, y] = this.actor.get_transformed_position();
        const [w, h] = this.actor.get_transformed_size();
        return tap.x >= x && tap.x < x + w && tap.y >= y - this._rowH && tap.y < y + h;
    }

    // A tap on the field that already has text focus (GTK sends no new cursor position then):
    // open when the tap is inside the focused window, on the line of its text cursor.
    // An open keyboard follows a tap into the focused window on another monitor.
    tapped(x, y) {
        if (this._inhibited())
            return;
        if (this._shown) {
            if (!this._touchOnKeyboard({x, y}) && monitorAt(x, y) !== Main.layoutManager.keyboardIndex)
                this._timeout('tap-check', 120, () => this._followTap(x, y));
            return;
        }
        this._timeout('tap-check', 120, () => {
            const r = this._cursorRect;
            if (this._shown || this._requested || !r || !Main.inputMethod.currentFocus)
                return;
            if (global.stage.key_focus instanceof Clutter.Text)
                return; // shell entries open through key focus
            if (!inFocusWindow(x, y))
                return;
            const slack = Math.max(12, r.h * 0.5);
            if (y < r.y - slack || y > r.y + r.h + slack)
                return;
            this._state.reset();
            this._glide.reset(true);
            this._setPurposeFromIM();
            this._showPage();
            this.open();
        });
    }

    _followTap(x, y) {
        const index = monitorAt(x, y);
        if (!this._shown || !this._requested || !Main.inputMethod.currentFocus || index < 0 ||
            index === Main.layoutManager.keyboardIndex || !inFocusWindow(x, y) || this._fixedMonitor() >= 0)
            return;
        // Leave the old monitor at once and slide in on the new one
        this._cancelAllTrackers();
        this._unslide();
        this.actor.remove_all_transitions();
        this.actor.translation_y = 0;
        this._shown = false;
        this._show();
    }

    // GTK 4.24 asks for the keyboard (text-input-v3 show_input_panel) after its last commit
    // of the tap, and Mutter 51 only applies it on the next commit: the first tap on a field
    // would show nothing. So a field that takes text focus right after a tap on its line
    // opens the keyboard by itself. Each tap counts once.
    _tappedField(r) {
        const tap = this._ctx.lastTouch();
        if (!tap || tap.time === this._usedTap || !Main.inputMethod.currentFocus || this._inhibited())
            return false;
        if (GLib.get_monotonic_time() - tap.time > 700000)
            return false;
        if (!inFocusWindow(tap.x, tap.y))
            return false;
        const slack = Math.max(24, r.h);
        if (tap.y < r.y - slack || tap.y > r.y + r.h + slack)
            return false;
        this._usedTap = tap.time;
        return true;
    }

    // ---- show / hide -----------------------------------------------------------------------
    // The screen chosen in the settings, when it is connected (-1: the touched one)
    _fixedMonitor() {
        const connector = this._cfg.monitor;
        if (!connector)
            return -1;
        return global.backend.get_monitor_manager().get_monitor_for_connector(connector);
    }

    _pickMonitor() {
        const monitors = Main.layoutManager.monitors;
        let index = this._fixedMonitor();
        if (index < 0)
            index = this._ctx.touchMonitor();
        if (index < 0 || index >= monitors.length)
            index = Main.layoutManager.focusIndex;
        if (index < 0 || index >= monitors.length)
            index = Main.layoutManager.primaryIndex;
        if (Main.layoutManager.keyboardIndex !== index)
            Main.layoutManager.keyboardIndex = index;
    }

    _show() {
        this._clearTimeouts(['open', 'close']);
        if (!this._requested || this._inhibited())
            return;
        this._settingsButton.visible = this._ctx.canChangeSettings();
        this._syncPageOpts(); // the settings key follows whether settings may change here
        this._pickMonitor();
        this._relayout();
        this._glide.prepare();
        if (!this._unredirectOff) {
            global.compositor.disable_unredirect();
            this._unredirectOff = true;
        }
        const box = Main.layoutManager.keyboardBox;
        const wasHidden = !box.visible || !this._shown;
        box.show();
        this.actor.remove_all_transitions();
        this._shown = true;
        if (this._floating) {
            const [tx, ty] = this._targetTranslation();
            this.actor.translation_x = tx;
            this.actor.translation_y = ty;
            if (wasHidden && !this._gesture) {
                this.actor.opacity = 0;
                this.actor.set_pivot_point(0.5, 1);
                this.actor.scale_x = this.actor.scale_y = 0.94;
            }
            this.actor.ease({
                opacity: 255, scale_x: 1, scale_y: 1,
                duration: SHOW_MS,
                mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
            });
        } else {
            this.actor.opacity = 255;
            this.actor.scale_x = this.actor.scale_y = 1;
            this.actor.translation_x = 0;
            this.actor.ease({
                translation_y: -this._H,
                duration: SHOW_MS,
                mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
            });
        }
        this.actor.emit('visibility-changed');
        this._updateSlide();
    }

    _hide() {
        this._clearTimeouts(['open', 'close']);
        if (!this._shown)
            return;
        this._shown = false;
        this._cancelAllTrackers();
        if (this._settingsOpen) {
            this._settingsOpen = false; // opens on the keys next time
            this._showPage();
            this._syncToolbar();
        }
        this._pcReset();
        this._glide.reset();
        this._unslide();
        this.actor.remove_all_transitions();
        const done = () => {
            if (this._shown)
                return;
            Main.layoutManager.keyboardBox.hide();
            this._restoreUnredirect();
            // It comes back with the keys
            this.setSnippetsOpen(false);
        };
        if (this._floating) {
            this.actor.set_pivot_point(0.5, 1);
            this.actor.ease({
                opacity: 0, scale_x: 0.94, scale_y: 0.94,
                duration: HIDE_MS,
                mode: Clutter.AnimationMode.EASE_IN_CUBIC,
                onStopped: done,
            });
        } else {
            this.actor.ease({
                translation_y: 0,
                duration: HIDE_MS,
                mode: Clutter.AnimationMode.EASE_IN_CUBIC,
                onStopped: done,
            });
        }
        this.actor.emit('visibility-changed');
    }

    _restoreUnredirect() {
        if (this._unredirectOff) {
            global.compositor.enable_unredirect();
            this._unredirectOff = false;
        }
    }

    // ---- geometry --------------------------------------------------------------------------
    get _monitor() {
        return Main.layoutManager.keyboardMonitor ?? Main.layoutManager.primaryMonitor;
    }

    // Key rows of the letters page: 5 with a number row (always in password fields), else 4
    _keyRows() {
        if (this._techActive())
            return PC_KEY_ROWS;
        return Model.hasNumberRow(this._state?.purpose ?? 'normal', this._pageOpts()) ? 5 : 4;
    }

    _metrics() {
        const mon = this._monitor;
        const landscape = mon.width > mon.height;
        // Key sizes of their own when docked and floating; technician mode keeps the standard ones
        const tech = this._techActive();
        const pct = (key, hi) => (tech ? 1 : clamp(this._cfg[key] / 100, 0.6, hi));
        const share = landscape ? 0.40 : 0.30;
        // Row height from a keyboard with a number row; without one it is a row shorter
        const fullRows = 5 + TOOLBAR_ROWS + BOTTOM_PAD_ROWS;
        const rowFor = scale => clamp(mon.height * share * scale / fullRows, 34,
            Math.min(120, mon.height * 0.55 / fullRows));
        const floatScale = pct('float_height', 1.5);
        const dockRowH = rowFor(pct('height', 1.5));
        const floatRowH = rowFor(floatScale);
        const keyRows = this._keyRows();
        const top = this._minimal() ? 0 : TOOLBAR_ROWS;
        const dockH = Math.round(dockRowH * (keyRows + top + BOTTOM_PAD_ROWS));
        const width = pct('float_width', 1.5);
        const baseW = clamp(Math.min(mon.width, mon.height) * 0.62 * Math.sqrt(floatScale), 340, 680);
        const floatW = Math.round(clamp(baseW * width, Math.min(300, mon.width - 2 * FLOAT_MARGIN),
            mon.width - 2 * FLOAT_MARGIN));
        const floatH = Math.round(floatRowH * (keyRows + top + HANDLE_ROWS));
        return {mon, dockRowH, floatRowH, dockH, floatW, floatH, dockKeysW: pct('dock_width', 1)};
    }

    _floatPosition(m) {
        const {mon} = m;
        const store = this._ctx.store;
        let cx = store.floatX ?? 0.5;
        let top = store.floatY ?? (mon.height - m.floatH - 24) / mon.height;
        let x = cx * mon.width - m.floatW / 2;
        let y = top * mon.height;
        x = clamp(x, FLOAT_MARGIN, mon.width - m.floatW - FLOAT_MARGIN);
        y = clamp(y, FLOAT_MARGIN, mon.height - m.floatH - FLOAT_MARGIN);
        return [x, y];
    }

    // Translation of the keyboard actor inside GNOME's keyboard box (which sits just below the monitor)
    _targetTranslation() {
        return [this._X, this._Y - this._monitor.height];
    }

    _relayout() {
        const m = this._metrics();
        const t = easeInOutCubic(this._morph);
        const [fx, fy] = this._floatPosition(m);
        const W = Math.round(lerp(m.mon.width, m.floatW, t));
        const H = Math.round(lerp(m.dockH, m.floatH, t));
        this._X = Math.round(lerp(0, fx, t));
        this._Y = Math.round(lerp(m.mon.height - m.dockH, fy, t));
        this._W = W;
        this._H = H;
        this._rowH = lerp(m.dockRowH, m.floatRowH, t);
        // Docked keys narrower than the screen: centered (the panels keep the whole width)
        this._keysW = lerp(m.dockKeysW, 1, t);

        this.actor.set_size(W, H);
        this._root.set_size(W, H);
        this._bg.set_size(W, H);
        this._shadow.set_size(W, H);
        this._shadow.opacity = Math.round(255 * t);
        const radius = Math.round(FLOAT_RADIUS * t);
        if (radius !== this._radius) {
            this._radius = radius;
            this._bg.set_style(`border-radius: ${radius}px;`);
            this._shadow.set_style(`border-radius: ${radius}px;`);
        }
        if (this._shown && !this._gesture) {
            const [tx, ty] = this._targetTranslation();
            if (!this.actor.get_transition('translation-y')) {
                this.actor.translation_x = tx;
                this.actor.translation_y = ty;
            }
        }

        const rowH = this._rowH;
        const side = Math.round(rowH * SIDE_PAD_ROWS * lerp(1, 0.8, t));
        const toolH = Math.round(rowH * TOOLBAR_ROWS);
        // Minimal mode: no top row, its keys are in the settings panel
        const topH = this._minimal() ? 0 : toolH;
        const bottom = Math.round(lerp(rowH * BOTTOM_PAD_ROWS, rowH * HANDLE_ROWS, t));
        this._toolbar.set_position(side, 0);
        this._toolbar.set_size(W - 2 * side, toolH);
        this._toolbar.visible = topH > 0;
        this._handle.set_position(0, H - bottom);
        this._handle.set_size(W, bottom);
        this._handle.opacity = Math.round(255 * clamp((t - 0.4) / 0.6, 0, 1));
        this._handle.reactive = this._floating;
        const areaW = W - 2 * side;
        const areaH = H - topH - bottom;
        this._keyArea.set_position(side, topH);
        this._keyArea.set_size(areaW, areaH);
        this._overlay.set_position(side, topH);
        this._areaW = areaW;
        this._areaH = areaH;

        const iconSize = Math.round(toolH * 0.56);
        for (const b of [this._floatButton, this._techButton, this._snippetButton, this._lockButton,
            this._settingsButton, this._hideButton]) {
            b.child.icon_size = iconSize;
            b.set_size(Math.round(toolH * 1.25), toolH);
        }
        this._glide?.relayout();
        const floatIcon = this._floating ? 'osk-dock' : 'osk-float';
        if (this._floatIcon !== floatIcon) {
            this._floatIcon = floatIcon;
            this._floatButton.child.gicon = this._icon(floatIcon);
        }
        this._toolH = toolH;
        const chipFont = Math.round(Math.max(12, toolH * 0.3));
        for (const c of this._chips)
            c.set_style(`font-size: ${chipFont}px; height: ${Math.round(toolH * 0.66)}px;` +
                `padding: 0 ${Math.round(chipFont * 0.8)}px;`);
        this._shortcuts.set_style(`spacing: ${this._chipGap()}px;`);
        this._fitShortcuts();
        // The snippet and settings panels' tiles follow the size (columns, rows)
        if (this._snippetsOpen || this._settingsOpen)
            this._showPage();
        this._layoutPage();
    }

    // ---- pages and keys --------------------------------------------------------------------
    // What the key area shows: the settings or snippet panel, technician mode's keys, or the
    // keyboard's current page
    _wantedPage() {
        if (this._settingsOpen)
            return this._settingsPageNow();
        if (this._snippetsOpen && this._cfg.snippets.length)
            return this._snippetPageNow();
        if (this._techActive())
            return Pc.pcPage(this._pcKeymap());
        return this._state.currentPage();
    }

    _showPage() {
        const page = this._wantedPage();
        if (this._currentPage === page) {
            this._refreshKeys();
            return;
        }
        const old = this._currentPage;
        if ((old?.name === 'snippets' && !this._snippetPages?.pages.includes(old)) ||
            (old?.name === 'settings' && !this._settingsPages?.pages.includes(old))) {
            // a panel page of settings or a size that are gone
            this._pages.get(old).container.destroy();
            this._pages.delete(old);
        } else if (old) {
            this._pages.get(old).container.hide();
        }
        this._currentPage = page;
        this._ensurePage(page).container.show();
        this._layoutPage();
        this._refreshKeys();
    }

    _ensurePage(page) {
        let p = this._pages.get(page);
        if (p)
            return p;
        const container = new St.Widget({layout_manager: new Clutter.FixedLayout(), style_class: 'suit-osk-page'});
        const keys = page.rows.flatMap(row => row.keys).map(spec => this._makeKey(spec));
        for (const k of keys)
            container.add_child(k.actor);
        this._keyArea.add_child(container);
        p = {page, container, keys, geometry: null, size: null};
        this._pages.set(page, p);
        return p;
    }

    _makeKey(spec) {
        const classes = ['suit-osk-key'];
        let iconName = null;
        let text = null;
        switch (spec.type) {
        case 'char':
            classes.push([...(spec.label ?? spec.text)].length > 1 ? 'wide-text' : 'char');
            text = spec.label ?? spec.text;
            break;
        case 'shift': classes.push('fn', 'shift'); iconName = 'osk-shift'; break;
        case 'backspace': classes.push('fn'); iconName = 'osk-backspace'; break;
        case 'enter': classes.push('enter'); iconName = 'osk-enter'; break;
        case 'globe': classes.push('fn'); iconName = 'osk-globe'; break;
        case 'settings': classes.push('fn'); iconName = 'osk-settings'; break;
        case 'page': classes.push('fn', 'page'); text = spec.label; break;
        case 'space': classes.push('space'); if (spec.icon) iconName = 'osk-space'; else text = ''; break;
        case 'pc':
            classes.push(spec.cls ?? 'char');
            if (spec.icon)
                iconName = spec.icon;
            else
                text = '';
            break;
        case 'snippet':
            return this._makeSnippetTile(spec);
        case 'setting':
            if (spec.act === 'tap')
                return this._makeSettingTile(spec);
            classes.push('fn', 'setnav', ...spec.act === 'dec' || spec.act === 'inc' ? ['step'] : [],
                ...spec.off ? ['off'] : []);
            if (spec.icon)
                iconName = spec.icon;
            else
                text = spec.label;
            break;
        case 'snipback': classes.push('fn'); iconName = spec.icon; break;
        case 'snipnav': classes.push('fn', 'snipnav', ...spec.off ? ['off'] : []); text = spec.label; break;
        case 'blank': classes.push('blank'); text = spec.label ?? ''; break;
        }
        const actor = new St.Widget({style_class: classes.join(' '), layout_manager: new Clutter.BinLayout()});
        const key = {spec, actor, label: null, icon: null, sub: null};
        if (iconName) {
            key.icon = new St.Icon({
                gicon: this._icon(iconName),
                x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
                x_expand: true, y_expand: true,
            });
            key.iconName = iconName;
            actor.add_child(key.icon);
        } else {
            const box = new St.BoxLayout({
                orientation: Clutter.Orientation.VERTICAL,
                x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
                x_expand: true, y_expand: true,
            });
            const space = spec.type === 'space' || spec.cls === 'space';
            key.label = new St.Label({
                text, style_class: space ? 'suit-osk-space-label' : 'suit-osk-label',
                x_align: Clutter.ActorAlign.CENTER,
            });
            box.add_child(key.label);
            if (spec.sub) {
                key.sub = new St.Label({text: spec.sub, style_class: 'suit-osk-sub', x_align: Clutter.ActorAlign.CENTER});
                box.add_child(key.sub);
            }
            actor.add_child(box);
        }
        // What a long press types, small in the top right corner
        if (spec.hint) {
            actor.add_child(new St.Label({
                text: spec.hint, style_class: 'suit-osk-hint',
                x_align: Clutter.ActorAlign.END, y_align: Clutter.ActorAlign.START,
                x_expand: true, y_expand: true,
            }));
        }
        // PC keys: the shifted character (or the Fn function) top right, AltGr's bottom right
        if (spec.type === 'pc' && key.label && spec.cls !== 'space') {
            key.hint = new St.Label({
                style_class: 'suit-osk-hint', visible: false,
                x_align: Clutter.ActorAlign.END, y_align: Clutter.ActorAlign.START,
                x_expand: true, y_expand: true,
            });
            key.alt = new St.Label({
                style_class: 'suit-osk-hint altgr', visible: false,
                x_align: Clutter.ActorAlign.END, y_align: Clutter.ActorAlign.END,
                x_expand: true, y_expand: true,
            });
            actor.add_child(key.hint);
            actor.add_child(key.alt);
        }
        return key;
    }

    // A snippet: its name, and below it the text (or the text alone); ↵ when Enter follows
    _makeSnippetTile(spec) {
        const actor = new St.Widget({style_class: 'suit-osk-key snippet', layout_manager: new Clutter.BinLayout()});
        const box = new St.BoxLayout({
            orientation: Clutter.Orientation.VERTICAL, style_class: 'suit-osk-snippet-box',
            x_expand: true, y_expand: true, y_align: Clutter.ActorAlign.CENTER,
        });
        const enter = spec.snippet.enter ? '  ↵' : '';
        const title = new St.Label({text: spec.detail ? spec.title : spec.title + enter,
            style_class: 'suit-osk-snippet-title'});
        box.add_child(title);
        if (spec.detail)
            box.add_child(new St.Label({text: spec.detail + enter, style_class: 'suit-osk-snippet-text'}));
        actor.add_child(box);
        return {spec, actor, label: null, icon: null, sub: null};
    }

    // A setting on one line: an icon (the toolbar's keys), its name and its value (sizes and
    // choices); highlighted when on (or not at 100 %)
    _makeSettingTile(spec) {
        const item = spec.item;
        const classes = ['suit-osk-key', 'setting'];
        if (item.on)
            classes.push('on');
        if (spec.off)
            classes.push('off');
        const actor = new St.Widget({style_class: classes.join(' '), layout_manager: new Clutter.BinLayout()});
        const box = new St.BoxLayout({
            style_class: 'suit-osk-setting-box',
            x_expand: true, y_expand: true, y_align: Clutter.ActorAlign.CENTER, x_align: Clutter.ActorAlign.CENTER,
        });
        const key = {spec, actor, label: null, icon: null, sub: null};
        if (item.icon) {
            key.icon = new St.Icon({gicon: this._icon(item.icon), style_class: 'suit-osk-setting-icon',
                y_align: Clutter.ActorAlign.CENTER});
            box.add_child(key.icon);
        }
        box.add_child(new St.Label({text: item.title, style_class: 'suit-osk-setting-title',
            y_align: Clutter.ActorAlign.CENTER}));
        if (item.value) {
            box.add_child(new St.Label({text: item.value, style_class: 'suit-osk-setting-value',
                y_align: Clutter.ActorAlign.CENTER}));
        }
        actor.add_child(box);
        return key;
    }

    _layoutPage() {
        const page = this._currentPage;
        if (!page || !this._areaW)
            return;
        const p = this._ensurePage(page);
        // Docked keys narrower than the area (centered); the panels keep the whole width
        const panel = page.name === 'snippets' || page.name === 'settings';
        const keysW = panel ? this._areaW : Math.round(this._areaW * (this._keysW ?? 1));
        const sizeKey = `${this._areaW}x${this._areaH}x${keysW}`;
        if (p.size === sizeKey)
            return;
        p.size = sizeKey;
        p.geometry = Model.layoutPage(page, this._areaW, this._areaH, {keysWidth: keysW});
        p.container.set_size(this._areaW, this._areaH);
        const rowH = p.geometry.rowH;
        const keyH = rowH - p.geometry.gapY;
        const fontPx = Math.round(clamp(keyH * 0.5, 12, 48));
        if (p.fontPx !== fontPx) {
            p.fontPx = fontPx;
            p.container.set_style(`font-size: ${fontPx}px;`);
            const radius = Math.round(clamp(keyH * 0.16, 4, 14));
            for (const k of p.keys) {
                k.actor.set_style(`border-radius: ${radius}px;`);
                if (k.icon)
                    k.icon.icon_size = Math.round(clamp(keyH * 0.46, 14, 44));
            }
        }
        p.geometry.keys.forEach((g, i) => {
            const k = p.keys[i];
            g.view = k;
            k.geom = g;
            k.actor.set_position(Math.round(g.x), Math.round(g.y));
            k.actor.set_size(Math.round(g.w), Math.round(g.h));
        });
        this._fitLabels(p);
    }

    // Labels longer than their key (.com on a narrow floating keyboard) shrink to fit
    _fitLabels(p) {
        // Sizes need the theme: not before the page is on the stage (_layoutPage comes again)
        if (!p.container.get_stage())
            return;
        for (const k of p.keys) {
            if (!k.label || !k.geom)
                continue;
            if ([...k.label.text].length < 2) {
                if (k.fitted) {
                    k.label.set_style(null);
                    k.fitted = false;
                }
                continue;
            }
            k.label.set_style(null);
            k.fitted = false;
            const [, nat] = k.label.get_preferred_width(-1);
            const max = k.geom.w * 0.84;
            if (nat > max) {
                // in em of the key's font, whatever unit the theme resolved them to
                const em = k.label.get_theme_node().get_font().get_size() /
                    k.actor.get_theme_node().get_font().get_size();
                k.label.set_style(`font-size: ${(em * max / nat).toFixed(3)}em;`);
                k.fitted = true;
            }
        }
    }

    // Labels and icons that depend on the shift state or the layout
    _refreshKeys() {
        this._refreshKeyLabels();
        const p = this._pages.get(this._currentPage);
        if (p?.geometry)
            this._fitLabels(p);
    }

    _refreshKeyLabels() {
        const p = this._pages.get(this._currentPage);
        if (!p)
            return;
        if (this._onPcPage()) {
            this._refreshPcKeys(p);
            return;
        }
        const shift = this._state.shift;
        for (const k of p.keys) {
            const s = k.spec;
            if (s.type === 'char' && k.label && !s.label)
                k.label.text = this._state.textFor(s);
            else if (s.type === 'shift') {
                const name = shift === 'off' ? 'osk-shift' : shift === 'once' ? 'osk-shift-on' : 'osk-caps';
                if (k.iconName !== name) {
                    k.iconName = name;
                    k.icon.gicon = this._icon(name);
                }
                if (shift === 'locked')
                    k.actor.add_style_class_name('locked');
                else
                    k.actor.remove_style_class_name('locked');
            } else if (s.type === 'space' && k.label) {
                k.label.text = this._currentPage.name === 'letters' ? this._state.layout.name : '';
            }
        }
    }

    // ---- technician keys ---------------------------------------------------------------------
    _pcKeymap() {
        return Pc.keymapFor(InputSources.getInputSourceManager().currentSource?.xkbId);
    }

    _pcLabelState() {
        return this._pcMods.labelState(this._keymap.get_caps_lock_state());
    }

    _refreshPcKeys(p) {
        const st = this._pcLabelState();
        const caps = st.caps;
        for (const k of p.keys) {
            const s = k.spec;
            if (s.cls === 'space') {
                // Which system layout the keys type in
                k.label.text = InputSources.getInputSourceManager().currentSource?.displayName ?? '';
                continue;
            }
            if (k.label) {
                const {label, hint, alt} = Pc.labelsFor(s, st);
                k.label.text = label;
                if ([...label].length > 1)
                    k.actor.add_style_class_name('wide-text');
                else
                    k.actor.remove_style_class_name('wide-text');
                k.hint.text = hint ?? '';
                k.hint.visible = !!hint;
                k.alt.text = alt ?? '';
                k.alt.visible = !!alt;
            }
            let lit = s.caps ? (caps ? 'locked' : null) : null;
            if (s.mod)
                lit = this._pcMods.state[s.mod] ?? null;
            for (const cls of ['latched', 'locked']) {
                if (lit === cls)
                    k.actor.add_style_class_name(cls);
                else
                    k.actor.remove_style_class_name(cls);
            }
            if (s.mod === 'shift') {
                const name = st.shift ? 'osk-shift-on' : 'osk-shift';
                if (k.iconName !== name) {
                    k.iconName = name;
                    k.icon.gicon = this._icon(name);
                }
            }
        }
    }

    // A finger on a PC key. Modifiers only change state; any other key goes down at once with
    // the modifiers that are on (pressed first) and comes up when the finger lifts. Character
    // keys come up after a short while at the latest: the app repeats a held key on its own,
    // so a lift that never arrived (cheap touchscreens drop one now and then) typed eeeeeee.
    // Editing keys (arrows, Backspace, Delete...) stay down while the finger does, so they
    // repeat like physical ones.
    _pcDown(tr, key) {
        const s = key.spec;
        if (s.mod) {
            tr.pcMod = s.mod;
            this._pcMods.down(s.mod);
            this._refreshKeys();
            return;
        }
        const st = this._pcLabelState();
        const active = this._pcPressMods(tr);
        tr.pcCode = Pc.codeFor(s, st);
        if (s.legend)
            this._emitter.tapCode(tr.pcCode);
        else
            this._emitter.pressCode(tr.pcCode);
        // The character it types (not for shortcuts)
        if (s.legend && !active.some(id => ['ctrl', 'alt', 'alt2', 'super'].includes(id)))
            this._showPreview(key, Pc.labelsFor(s, st).label);
        this._refreshKeys();
    }

    // A key (or click) goes down: the modifiers that are on go down first (and stay down
    // while tr does). Latched ones are spent; locked or held ones stay engaged. Returns them.
    _pcPressMods(tr) {
        const active = this._pcMods.active();
        const codes = Pc.modCodes(active);
        if (tr)
            tr.pcMods = codes;
        for (const code of codes) {
            this._emitter.pressCode(code);
            this._pcDownMods.add(code);
        }
        this._pcMods.keyPressed();
        for (const id of active) {
            if (this._pcMods.isOn(id))
                this._pcEngaged.add(id);
        }
        return active;
    }

    _pcUp(tr) {
        if (tr.pcMod) {
            if (tr.cancelled) {
                this._pcMods.drop(tr.pcMod);
            } else if (this._pcMods.up(tr.pcMod, GLib.get_monotonic_time() / 1000) === 'alone') {
                // Super tapped twice: Super by itself (the Activities overview)
                const code = Pc.MOD_CODES[tr.pcMod];
                this._emitter.pressCode(code);
                this._emitter.releaseCode(code);
                this._pcDownMods.delete(code);
            }
        } else if (tr.pcCode !== undefined) {
            this._emitter.releaseCode(tr.pcCode);
        }
        this._pcSyncMods();
        this._refreshKeys();
    }

    // Lets go of the modifier codes nothing needs anymore: a modifier stays down while a key
    // typed with it is down, and while it is locked or under a finger once a key used it
    // (Alt locked, then Tab, Tab: the window switcher stays open)
    _pcSyncMods() {
        for (const id of [...this._pcEngaged]) {
            if (!this._pcMods.isOn(id))
                this._pcEngaged.delete(id);
        }
        const want = new Set(Pc.modCodes([...this._pcEngaged]));
        for (const t of this._trackers.values()) {
            for (const code of t.pcMods ?? [])
                want.add(code);
        }
        for (const code of [...this._pcDownMods]) {
            if (!want.has(code)) {
                this._emitter.releaseCode(code);
                this._pcDownMods.delete(code);
            }
        }
    }

    // Everything up and off (hiding, leaving technician mode)
    _pcReset() {
        this._pcMods.clear();
        this._pcEngaged.clear();
        this._pcDownMods.clear();
        this._emitter.releaseAllCodes();
        if (this._onPcPage())
            this._refreshKeys();
    }

    // ---- input events ----------------------------------------------------------------------
    _onEvent(widget, event) {
        const type = event.type();
        let id, phase;
        switch (type) {
        case Clutter.EventType.TOUCH_BEGIN: phase = 'down'; break;
        case Clutter.EventType.TOUCH_UPDATE: phase = 'move'; break;
        case Clutter.EventType.TOUCH_END: phase = 'up'; break;
        case Clutter.EventType.TOUCH_CANCEL: phase = 'cancel'; break;
        case Clutter.EventType.BUTTON_PRESS:
            if (event.get_button() !== Clutter.BUTTON_PRIMARY)
                return Clutter.EVENT_PROPAGATE;
            phase = 'down';
            break;
        case Clutter.EventType.MOTION:
            if (!this._trackers.has('ptr'))
                return Clutter.EVENT_PROPAGATE;
            phase = 'move';
            break;
        case Clutter.EventType.BUTTON_RELEASE:
            if (event.get_button() !== Clutter.BUTTON_PRIMARY)
                return Clutter.EVENT_PROPAGATE;
            phase = 'up';
            break;
        default:
            return Clutter.EVENT_PROPAGATE;
        }
        if (type === Clutter.EventType.TOUCH_BEGIN || type === Clutter.EventType.TOUCH_UPDATE ||
            type === Clutter.EventType.TOUCH_END || type === Clutter.EventType.TOUCH_CANCEL)
            id = `t${event.get_event_sequence()?.get_slot?.() ?? 0}`;
        else
            id = 'ptr';
        // Touch is also reported as emulated pointer events: ignore those
        if (id === 'ptr' && event.get_source_device()?.get_device_type() === Clutter.InputDeviceType.TOUCHSCREEN_DEVICE)
            return Clutter.EVENT_STOP;

        const [sx, sy] = event.get_coords();
        if (phase === 'down') {
            // A touch whose lift never came (dropped by the touchscreen, or delivered elsewhere)
            // still holds this slot: it lifted, so let go of it before the new one starts.
            // Else a technician key would stay down and repeat (eeeeee) until the next tap.
            const old = this._trackers.get(id);
            if (old)
                this._lostUp(old);
            // Toolbar buttons handle their own taps
            const target = global.stage.get_event_actor(event);
            for (let a = target; a && a !== widget; a = a.get_parent()) {
                if (a instanceof St.Button)
                    return Clutter.EVENT_PROPAGATE;
            }
            if (widget === this._keyArea)
                this._keyDown(id, sx, sy);
            else if (this._floating && (widget === this._handle || widget === this._toolbar))
                this._dragDown(id, sx, sy);
            else
                return Clutter.EVENT_PROPAGATE;
        } else {
            const tr = this._trackers.get(id);
            if (!tr)
                return Clutter.EVENT_PROPAGATE;
            if (tr.kind === 'drag')
                this._dragEvent(tr, phase, sx, sy);
            else
                this._keyEvent(tr, phase, sx, sy);
        }
        return Clutter.EVENT_STOP;
    }

    _local(sx, sy) {
        const [ok, x, y] = this._keyArea.transform_stage_point(sx, sy);
        return ok ? [x, y] : [sx, sy];
    }

    _keyAt(x, y) {
        const p = this._pages.get(this._currentPage);
        if (!p?.geometry)
            return null;
        return Model.hitTest(p.geometry, x, y)?.view ?? null;
    }

    _keyDown(id, sx, sy) {
        const [x, y] = this._local(sx, sy);
        const key = this._keyAt(x, y);
        if (!key || key.spec.type === 'blank')
            return;
        // One finger at a time while swiping
        if ([...this._trackers.values()].some(t => t.mode === 'glide'))
            return;
        // A new finger finishes the key the previous finger is still on (fast two-thumb typing)
        for (const other of this._trackers.values()) {
            if (other.kind === 'key' && other.mode === 'key' && other.key?.spec.type === 'char' && !other.done) {
                this._typeChar(other.key.spec);
                other.done = true;
                this._setPressed(other.key, false);
                this._hidePreview();
                this._clearTimeout(`long-${other.id}`);
            }
        }
        const tr = {id, kind: 'key', key, start: key.spec.type, x0: x, y0: y, lx: x, ly: y, mode: 'key', done: false};
        this._trackers.set(id, tr);
        this._setPressed(key, true);
        const s = key.spec;
        switch (s.type) {
        case 'char':
            this._showPreview(key);
            this._armLongPress(tr);
            this._glide.down(tr, x, y);
            break;
        case 'backspace':
            this._backspace();
            this._startRepeat(tr);
            break;
        case 'shift':
            this._state.shiftDown(GLib.get_monotonic_time() / 1000);
            this._refreshKeys();
            break;
        case 'page':
            tr.pageFrom = this._state.page;
            tr.pageKey = key;
            tr.pageHit = {...key.geom.hit};
            this._state.setPage(s.to);
            this._showPage();
            this._setPressed(key, false);
            tr.key = this._keyAt(x, y);
            if (tr.key)
                this._setPressed(tr.key, true);
            break;
        case 'space':
        case 'globe':
            this._armLongPress(tr);
            break;
        case 'pc':
            this._pcDown(tr, key);
            break;
        }
    }

    // Snippet tiles and their page keys act like buttons: they type where the finger lifts
    // only if that is still on them
    _isButtonKey(type) {
        return ['snippet', 'snipnav', 'snipback', 'setting'].includes(type);
    }

    _keyEvent(tr, phase, sx, sy) {
        if (phase === 'cancel') {
            tr.cancelled = true;
            this._endTracker(tr);
            return;
        }
        if (phase === 'move') {
            const [x, y] = this._local(sx, sy);
            tr.lx = x;
            tr.ly = y;
            this._keyMove(tr, x, y);
            return;
        }
        // Up: touch-end events carry no reliable position, so use the last known one
        if (!tr.done)
            this._keyUp(tr, tr.lx, tr.ly);
        this._endTracker(tr);
    }

    _keyMove(tr, x, y) {
        // A PC key stays down wherever the finger goes, like a physical one
        if (tr.start === 'pc')
            return;
        if (this._isButtonKey(tr.start)) {
            const h = tr.key.geom.hit;
            tr.off = !(x >= h.x1 && x < h.x2 && y >= h.y1 && y < h.y2);
            this._setPressed(tr.key, !tr.off);
            return;
        }
        const unit = this._pages.get(this._currentPage)?.geometry?.unit ?? 40;
        const dx = x - tr.x0;
        const s = tr.key?.spec;
        if (tr.done)
            return;
        if (this._glide.move(tr, x, y))
            return;
        if (tr.mode === 'alts') {
            this._selectAlt(x, y);
            return;
        }
        if (tr.mode === 'cursor') {
            const step = Math.max(9, unit * 0.3);
            if (Math.abs(x - tr.cx) >= step)
                this._glide.reset(true);
            while (x - tr.cx >= step) {
                this._emitter.right();
                tr.cx += step;
            }
            while (tr.cx - x >= step) {
                this._emitter.left();
                tr.cx -= step;
            }
            return;
        }
        if (tr.mode === 'select') {
            const step = Math.max(18, unit * 0.7);
            const want = Math.max(0, Math.floor((tr.x0 - x) / step));
            while (tr.selected < want) {
                this._emitter.selectWord(-1);
                tr.selected++;
            }
            while (tr.selected > want) {
                this._emitter.selectWord(1);
                tr.selected--;
            }
            return;
        }
        const threshold = Math.max(12, unit * 0.35);
        // Space and Backspace gestures only for a finger that started on them
        if (tr.start === 'space' && this._cfg.space_cursor && Math.abs(dx) > threshold) {
            tr.mode = 'cursor';
            tr.cx = tr.x0 + Math.sign(dx) * threshold;
            this._clearTimeout(`long-${tr.id}`);
            this._keyMove(tr, x, y);
            return;
        }
        if (tr.start === 'backspace' && dx < -threshold && !tr.repeated) {
            tr.mode = 'select';
            tr.selected = 0;
            tr.x0 -= threshold * 0.5;
            this._clearTimeout(`rep-${tr.id}`);
            this._keyMove(tr, x, y);
            return;
        }
        if (['backspace', 'shift', 'space', 'globe', 'settings', 'enter'].includes(tr.start))
            return;
        // Sliding over the keys: the key under the finger is the one that types
        const key = this._keyAt(x, y);
        if (key && key !== tr.key) {
            if (tr.key)
                this._setPressed(tr.key, false);
            tr.key = key;
            this._setPressed(key, true);
            this._clearTimeout(`long-${tr.id}`);
            if (key.spec.type === 'char') {
                this._showPreview(key);
                this._armLongPress(tr);
            } else {
                this._hidePreview(true);
            }
        }
    }

    _keyUp(tr, x, y) {
        if (tr.start === 'pc')
            return; // let go in _endTracker
        const s = tr.key?.spec;
        if (tr.mode === 'glide') {
            tr.finished = true;
            this._glide.end(tr);
            return;
        }
        if (tr.mode === 'alts') {
            const alt = this._selectedAlt;
            this._hideAlts();
            if (alt?.action)
                alt.action();
            else if (alt)
                this._typeText(alt.text);
            return;
        }
        if (tr.mode === 'cursor')
            return;
        if (tr.mode === 'select') {
            if (tr.selected > 0) {
                this._glide.reset(true);
                this._emitter.backspace();
            }
            return;
        }
        if (!s)
            return;
        if (tr.pageFrom !== undefined) {
            // Released where the page key was: a plain tap, stay on the new page
            const h = tr.pageHit;
            if (x >= h.x1 && x < h.x2 && y >= h.y1 && y < h.y2)
                return;
            // Pressed a page key and slid onto a character: type it and go back
            if (s.type === 'char') {
                this._typeChar(s);
                this._state.setPage(tr.pageFrom);
                this._showPage();
                if (this._glide.textChanged())
                    this._refreshKeys();
            }
            return;
        }
        // A finger that slid here from a character only types: no page or layout switches
        if (tr.start !== s.type && !['char', 'space', 'enter', 'backspace'].includes(s.type))
            return;
        switch (s.type) {
        case 'char':
            this._typeChar(s);
            break;
        case 'backspace':
            if (tr.start !== 'backspace') // its own press already deleted
                this._backspace();
            break;
        case 'space':
            this._typeText(' ');
            break;
        case 'enter':
            this._glide.wordBreak();
            this._emitter.enter();
            break;
        case 'globe':
            this._nextLayout();
            break;
        case 'settings':
            this.setSettingsOpen(true);
            break;
        case 'page':
            this._state.setPage(s.to);
            this._showPage();
            if (this._glide.textChanged())
                this._refreshKeys();
            break;
        case 'snippet':
            if (!tr.off)
                this._typeSnippet(s.snippet);
            break;
        case 'snipnav':
            if (!tr.off && !s.off) {
                this._snippetPage += s.dir;
                this._showPage();
            }
            break;
        case 'snipback':
            if (!tr.off)
                this.setSnippetsOpen(false);
            break;
        case 'setting':
            // Let go of the key first: a change rebuilds the panel and destroys it
            this._setPressed(tr.key, false);
            tr.key = null;
            if (!tr.off && !s.off)
                this._settingAct(s);
            break;
        }
    }

    _endTracker(tr) {
        if (tr.start === 'pc' && this._trackers.get(tr.id) === tr) {
            this._trackers.delete(tr.id);
            this._pcUp(tr);
        }
        this._clearTimeout(`long-${tr.id}`);
        this._clearTimeout(`rep-${tr.id}`);
        if (tr.mode === 'glide' && !tr.finished)
            this._glide.cancel();
        if (tr.key)
            this._setPressed(tr.key, false);
        if (tr.pageKey)
            this._setPressed(tr.pageKey, false);
        if (tr.mode === 'alts')
            this._hideAlts();
        if (tr.key?.spec.type === 'shift' && this._trackers.get(tr.id) === tr) {
            // Released (or cancelled): a shift held while typing lets go like a physical one
            this._state.shiftUp();
            this._refreshKeys();
        }
        this._trackers.delete(tr.id);
        if (![...this._trackers.values()].some(t => t.kind === 'key' && t.key?.spec.type === 'char' && !t.done))
            this._hidePreview();
    }

    // A finger (or button) that went up without telling us
    _lostUp(tr) {
        if (this._trackers.get(tr.id) !== tr)
            return;
        if (tr.kind === 'key')
            this._keyEvent(tr, 'up', 0, 0);
        else
            this._dragEvent(tr, 'up', tr.sx, tr.sy);
        this._trackers.delete(tr.id);
    }

    _cancelAllTrackers() {
        for (const tr of [...this._trackers.values()]) {
            tr.done = true;
            tr.cancelled = true;
            if (tr.kind === 'key')
                this._endTracker(tr);
            else
                this._trackers.delete(tr.id);
        }
        this._hidePreview(true);
        this._hideAlts();
    }

    _setPressed(key, pressed) {
        if (pressed)
            key.actor.add_style_pseudo_class('active');
        else
            key.actor.remove_style_pseudo_class('active');
    }

    // ---- typing ----------------------------------------------------------------------------
    _typeChar(spec) {
        this._typeText(this._state.textFor(spec));
    }

    _typeText(text) {
        this._glide.type(text);
        const before = this._state.shift;
        this._state.afterChar();
        this._glide.textChanged();
        if (this._state.shift !== before)
            this._refreshKeys();
    }

    _backspace() {
        if (!this._glide.backspace())
            this._emitter.backspace();
        if (this._glide.textChanged())
            this._refreshKeys();
    }

    _nextLayout() {
        this._glide.reset();
        this._state.nextLayout();
        this._ctx.store.layout = this._state.layoutId;
        this._ctx.saveStore();
        this._showPage();
        this._glide.prepare();   // the new language's word list starts loading now
    }

    _startRepeat(tr) {
        tr.repeats = 0;
        const tick = rate => {
            this._timeout(`rep-${tr.id}`, rate, () => {
                tr.repeated = true;
                tr.repeats++;
                if (tr.repeats > BS_WORDS_AFTER && this._cfg.backspace_words) {
                    this._glide.reset(true);
                    this._emitter.deleteWord();
                    tick(BS_WORD_RATE_MS);
                } else {
                    this._backspace();
                    tick(Math.max(BS_MIN_RATE_MS, BS_FIRST_RATE_MS - tr.repeats * 4));
                }
            });
        };
        tick(BS_DELAY_MS);
    }

    // ---- preview bubble --------------------------------------------------------------------
    _showPreview(key, text = null) {
        if (!this._cfg.preview)
            return;
        const g = key.geom;
        if (!g)
            return;
        this._clearTimeout('preview-hide');
        text ??= key.spec.label ?? this._state.textFor(key.spec);
        this._previewLabel.text = text;
        const pw = Math.round(Math.max(Math.min(g.w * 1.1, g.h * 1.6), g.h * 0.9) * (text.length > 2 ? 1.6 : 1));
        const ph = Math.round(g.h * 1.3);
        let px = g.x + g.w / 2 - pw / 2;
        px = clamp(px, -this._keyArea.x + 2, this._W - this._keyArea.x - pw - 2);
        const py = g.y - ph - Math.round(g.h * 0.08);
        this._preview.set_position(Math.round(px), Math.round(py));
        this._preview.set_size(pw, ph);
        this._preview.set_style(`border-radius: ${Math.round(clamp(g.h * 0.2, 6, 16))}px;`);
        this._previewLabel.set_style(`font-size: ${Math.round(clamp(ph * 0.52, 16, 64))}px;`);
        this._preview.remove_all_transitions();
        this._preview.opacity = 255;
        this._preview.show();
    }

    _hidePreview(immediate = false) {
        if (!this._preview.visible)
            return;
        if (immediate) {
            this._clearTimeout('preview-hide');
            this._preview.hide();
            return;
        }
        this._timeout('preview-hide', PREVIEW_LINGER_MS, () => {
            this._preview.ease({
                opacity: 0,
                duration: 60,
                mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                onStopped: () => this._preview.hide(),
            });
        });
    }

    // ---- long press: alternatives ----------------------------------------------------------
    _armLongPress(tr) {
        this._timeout(`long-${tr.id}`, LONG_PRESS_MS[this._cfg.long_press], () => {
            if (tr.done || tr.mode !== 'key' || this._trackers.get(tr.id) !== tr)
                return;
            const options = this._altsFor(tr.key.spec);
            if (!options.length)
                return;
            tr.mode = 'alts';
            this._hidePreview(true);
            this._showAlts(tr.key, options, tr);
        });
    }

    _altsFor(spec) {
        if (spec.type === 'char')
            return this._state.altsFor(spec).map(text => ({text, label: text}));
        if (spec.type === 'space' || spec.type === 'globe') {
            if (this._state.layoutIds.length < 2)
                return [];
            return this._state.layoutIds.map(id => ({
                label: Model.LAYOUTS[id].name,
                selected: id === this._state.layoutId,
                action: () => {
                    this._glide.reset();
                    this._state.layoutId = id;
                    this._ctx.store.layout = id;
                    this._ctx.saveStore();
                    this._showPage();
                    this._glide.prepare();
                },
            }));
        }
        return [];
    }

    _showAlts(key, options, tr) {
        const g = key.geom;
        this._alts.destroy_all_children();
        const wordy = options.some(o => o.label.length > 3);
        const cw = Math.round(wordy ? Math.max(g.h * 2.6, 120) : clamp(g.w, g.h * 0.8, g.h * 1.25));
        const ch = Math.round(g.h * 1.04);
        const pad = Math.round(clamp(g.h * 0.1, 4, 10));
        const maxCols = Math.max(1, Math.floor((this._W - 2 * pad) / cw));
        const cols = Math.min(options.length, wordy ? 1 : Math.min(8, maxCols));
        const nRows = Math.ceil(options.length / cols);
        const w = cols * cw + 2 * pad;
        const h = nRows * ch + 2 * pad;
        // First option right above the key, the rest to the right (or left near the edge)
        let x = g.x + g.w / 2 - cw / 2 - pad;
        x = clamp(x, -this._keyArea.x + 4, this._W - this._keyArea.x - w - 4);
        const y = g.y - h - Math.round(g.h * 0.06);
        this._alts.set_position(Math.round(x), Math.round(y));
        this._alts.set_size(w, h);
        this._alts.set_style(`border-radius: ${Math.round(clamp(g.h * 0.22, 8, 18))}px;`);
        const fontPx = Math.round(clamp(ch * (wordy ? 0.32 : 0.44), 13, 40));
        this._altCells = options.map((o, i) => {
            // The row next to the finger fills first
            const col = i % cols;
            const row = nRows - 1 - Math.floor(i / cols);
            const cell = new St.Widget({style_class: 'suit-osk-alt', layout_manager: new Clutter.BinLayout()});
            cell.add_child(new St.Label({
                text: o.label, style_class: 'suit-osk-alt-label',
                x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
                x_expand: true, y_expand: true,
            }));
            cell.set_style(`font-size: ${fontPx}px; border-radius: ${Math.round(clamp(ch * 0.18, 6, 14))}px;`);
            const cx = pad + col * cw;
            const cy = pad + row * ch;
            cell.set_position(cx, cy);
            cell.set_size(cw, ch);
            this._alts.add_child(cell);
            return {option: o, cell, x1: x + cx, x2: x + cx + cw, y1: y + cy, y2: y + cy + ch};
        });
        this._alts.opacity = 0;
        this._alts.show();
        this._alts.ease({opacity: 255, duration: 90, mode: Clutter.AnimationMode.EASE_OUT_QUAD});
        const preselected = this._altCells.findIndex(c => c.option.selected);
        this._selectedAlt = null;
        if (preselected >= 0)
            this._highlightAlt(this._altCells[preselected]);
        else
            this._selectAlt(tr.x0, this._altCells[0].y2 - 1);
    }

    _selectAlt(x, y) {
        const cells = this._altCells ?? [];
        if (!cells.length)
            return;
        // Finger well below the popup (back on the keys): keep the row nearest to it
        const top = Math.min(...cells.map(c => c.y1));
        const bottom = Math.max(...cells.map(c => c.y2));
        const fy = clamp(y, top + 1, bottom - 1);
        let best = null, bestD = Infinity;
        for (const c of cells) {
            const dx = x < c.x1 ? c.x1 - x : x > c.x2 ? x - c.x2 : 0;
            const dy = fy < c.y1 ? c.y1 - fy : fy > c.y2 ? fy - c.y2 : 0;
            const d = dx * dx + dy * dy * 4;
            if (d < bestD) {
                bestD = d;
                best = c;
            }
        }
        // Far past the ends of the popup: nothing selected (release cancels)
        const left = Math.min(...cells.map(c => c.x1));
        const right = Math.max(...cells.map(c => c.x2));
        const slack = (cells[0].x2 - cells[0].x1) * 1.2;
        if (x < left - slack || x > right + slack)
            best = null;
        this._highlightAlt(best);
    }

    _highlightAlt(cell) {
        for (const c of this._altCells ?? []) {
            if (c === cell)
                c.cell.add_style_pseudo_class('selected');
            else
                c.cell.remove_style_pseudo_class('selected');
        }
        this._selectedAlt = cell?.option ?? null;
    }

    _hideAlts() {
        if (!this._alts.visible)
            return;
        this._alts.remove_all_transitions();
        this._alts.hide();
        this._alts.destroy_all_children();
        this._altCells = null;
        this._selectedAlt = null;
    }

    // ---- floating ----------------------------------------------------------------------------
    setFloating(floating) {
        if (floating === this._floating)
            return;
        this._cancelAllTrackers();
        this._floating = floating;
        this._ctx.store.floating = floating;
        this._ctx.saveStore();
        this._syncTech();
        if (floating)
            this._unslide();
        if (floating)
            this.actor.add_style_class_name('floating');
        this._morphTo(floating ? 1 : 0, () => {
            if (!floating)
                this.actor.remove_style_class_name('floating');
            this._updateSlide();
        });
    }

    _morphTo(target, done) {
        this._morphTimeline?.stop();
        const from = this._morph;
        if (!this._shown) {
            this._morph = target;
            this._relayout();
            done?.();
            return;
        }
        this.actor.remove_all_transitions();
        this.actor.opacity = 255;
        this.actor.scale_x = this.actor.scale_y = 1;
        const tl = new Clutter.Timeline({actor: this.actor, duration: Math.round(MORPH_MS * Math.abs(target - from)) || 1});
        tl.connect('new-frame', () => {
            this._morph = lerp(from, target, tl.get_progress());
            this._relayout();
        });
        tl.connect('stopped', (t, finished) => {
            if (this._morphTimeline === tl)
                this._morphTimeline = null;
            if (!finished)
                return;
            this._morph = target;
            this._relayout();
            done?.();
        });
        this._morphTimeline = tl;
        tl.start();
    }

    _dragDown(id, sx, sy) {
        this._trackers.set(id, {id, kind: 'drag', sx, sy, x: this._X, y: this._Y, moved: false});
        this.actor.add_style_pseudo_class('dragging');
    }

    _dragEvent(tr, phase, sx, sy) {
        if (phase === 'move') {
            if (!tr.moved && Math.hypot(sx - tr.sx, sy - tr.sy) < 6)
                return;
            tr.moved = true;
            const m = this._metrics();
            const x = clamp(tr.x + sx - tr.sx, FLOAT_MARGIN, m.mon.width - this._W - FLOAT_MARGIN);
            const y = clamp(tr.y + sy - tr.sy, FLOAT_MARGIN, m.mon.height - this._H - FLOAT_MARGIN);
            this._ctx.store.floatX = (x + this._W / 2) / m.mon.width;
            this._ctx.store.floatY = y / m.mon.height;
            this._relayout();
            return;
        }
        this.actor.remove_style_pseudo_class('dragging');
        this._trackers.delete(tr.id);
        if (tr.moved)
            this._ctx.saveStore();
    }

    // ---- moving the focused window out of the way ------------------------------------------
    _updateSlide() {
        if (!this._shown || this._floating || this._morph > 0 || !this._cursorRect || !this._cfg.lift_window) {
            if (!this._shown || this._floating || !this._cfg.lift_window)
                this._unslide();
            return;
        }
        const win = global.display.focus_window;
        // Windows behind the lock screen stay where they are
        if (!win || this._shellFocus || Main.sessionMode.isLocked) {
            this._unslide();
            return;
        }
        const mon = this._monitor;
        if (win.get_monitor() !== Main.layoutManager.keyboardIndex)
            return;
        const frame = win.get_frame_rect();
        const r = this._cursorRect;
        // Cursor rectangles outside the window are stale
        if (r.x + r.w < frame.x || r.x > frame.x + frame.width || r.y + r.h < frame.y || r.y > frame.y + frame.height)
            return;
        if (this._slide && this._slide.window !== win)
            this._unslide();
        const offset = this._slide?.offset ?? 0;
        const kbTop = mon.y + mon.height - this._H;
        const need = r.y + r.h + SLIDE_MARGIN - kbTop; // relative to where the window is now
        if (need <= 0)
            return;
        const total = Math.min(offset + need, this._H);
        if (total <= offset)
            return;
        if (!this._slide)
            this._slide = {window: win, startY: frame.y, offset: 0};
        this._slide.offset = total;
        this._moveWindow(win, this._slide.startY - total);
    }

    _unslide() {
        const slide = this._slide;
        this._slide = null;
        if (!slide || !slide.window.get_compositor_private())
            return;
        this._moveWindow(slide.window, slide.startY);
    }

    _moveWindow(win, frameY) {
        const actor = win.get_compositor_private();
        if (!actor)
            return;
        const frame = win.get_frame_rect();
        const buffer = win.get_buffer_rect();
        const actorY = frameY - (frame.y - buffer.y);
        actor.remove_transition('y');
        actor.ease({
            y: actorY,
            duration: SHOW_MS,
            mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
            onStopped: () => {
                if (!win.get_compositor_private())
                    return;
                const f = win.get_frame_rect();
                win.move_frame(true, f.x, frameY);
            },
        });
    }

    // ---- timers ------------------------------------------------------------------------------
    _timeout(name, ms, fn) {
        this._clearTimeout(name);
        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            this._timeouts.delete(entry);
            fn();
            return GLib.SOURCE_REMOVE;
        });
        const entry = {name, id};
        this._timeouts.add(entry);
    }

    _clearTimeout(name) {
        for (const e of this._timeouts) {
            if (e.name === name) {
                GLib.source_remove(e.id);
                this._timeouts.delete(e);
            }
        }
    }

    _clearTimeouts(names) {
        for (const n of names)
            this._clearTimeout(n);
    }

    // ---- teardown ----------------------------------------------------------------------------
    _onDestroy() {
        this._destroyed = true;
        this._morphTimeline?.stop();
        for (const e of this._timeouts)
            GLib.source_remove(e.id);
        this._timeouts.clear();
        for (const [obj, id] of this._signals)
            obj.disconnect(id);
        this._signals = [];
        this._unslide();
        this._shown = false;
        this._glide.destroy();
        this._emitter.destroy();
        this._restoreUnredirect();
        Main.layoutManager.untrackChrome(this.actor);
        const box = Main.layoutManager.keyboardBox;
        if (this.actor.get_parent() === box)
            box.remove_child(this.actor);
        box.hide();
        this._ctx.forget(this);
    }
}
