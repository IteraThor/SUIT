// SUIT keyboard: technician mode, a PC keyboard for servicing a machine without a real one.
// Pure JavaScript (no GNOME imports) so it runs in the unit tests under plain gjs.
//
// Every key sends its real key code (Linux input event codes), like a USB keyboard: the
// system keyboard layout turns it into text, shortcuts and dead keys work, and a held key
// repeats. The legends follow the system layout (US or German); other layouts get the US
// legends. Modifiers are sticky (vboard style): tap Ctrl, then C. Double-tap locks one,
// a finger held on one works too. Fn turns ← and → into Home and End and Del into Ins.

// linux/input-event-codes.h
export const KEY = {
    ESC: 1, 1: 2, 2: 3, 3: 4, 4: 5, 5: 6, 6: 7, 7: 8, 8: 9, 9: 10, 0: 11, MINUS: 12, EQUAL: 13,
    BACKSPACE: 14, TAB: 15, Q: 16, W: 17, E: 18, R: 19, T: 20, Y: 21, U: 22, I: 23, O: 24, P: 25,
    LEFTBRACE: 26, RIGHTBRACE: 27, ENTER: 28, LEFTCTRL: 29, A: 30, S: 31, D: 32, F: 33, G: 34,
    H: 35, J: 36, K: 37, L: 38, SEMICOLON: 39, APOSTROPHE: 40, GRAVE: 41, LEFTSHIFT: 42,
    BACKSLASH: 43, Z: 44, X: 45, C: 46, V: 47, B: 48, N: 49, M: 50, COMMA: 51, DOT: 52, SLASH: 53,
    RIGHTSHIFT: 54, LEFTALT: 56, SPACE: 57, CAPSLOCK: 58, F1: 59, F2: 60, F3: 61, F4: 62, F5: 63,
    F6: 64, F7: 65, F8: 66, F9: 67, F10: 68, KEY_102ND: 86, F11: 87, F12: 88, RIGHTCTRL: 97,
    SYSRQ: 99, RIGHTALT: 100, HOME: 102, UP: 103, PAGEUP: 104, LEFT: 105, RIGHT: 106, END: 107,
    DOWN: 108, PAGEDOWN: 109, INSERT: 110, DELETE: 111, LEFTMETA: 125, COMPOSE: 127,
};

// The modifier keys: what each one presses
export const MOD_CODES = {ctrl: KEY.LEFTCTRL, shift: KEY.LEFTSHIFT, alt: KEY.LEFTALT, alt2: KEY.RIGHTALT,
    altgr: KEY.RIGHTALT, super: KEY.LEFTMETA, fn: null};
// Pressed in this order before a key (and let go the other way round)
const MOD_ORDER = ['ctrl', 'alt', 'alt2', 'altgr', 'super', 'shift', 'fn'];

// Character keys: [code, base, shifted, AltGr] per system layout
const LEGENDS = {
    us: [
        ['GRAVE', '`', '~'], ['1', '1', '!'], ['2', '2', '@'], ['3', '3', '#'], ['4', '4', '$'],
        ['5', '5', '%'], ['6', '6', '^'], ['7', '7', '&'], ['8', '8', '*'], ['9', '9', '('],
        ['0', '0', ')'], ['MINUS', '-', '_'], ['EQUAL', '=', '+'],
        ['LEFTBRACE', '[', '{'], ['RIGHTBRACE', ']', '}'], ['BACKSLASH', '\\', '|'],
        ['SEMICOLON', ';', ':'], ['APOSTROPHE', '\'', '"'],
        ['COMMA', ',', '<'], ['DOT', '.', '>'], ['SLASH', '/', '?'],
    ],
    de: [
        ['GRAVE', '^', '°'], ['1', '1', '!'], ['2', '2', '"', '²'], ['3', '3', '§', '³'], ['4', '4', '$'],
        ['5', '5', '%'], ['6', '6', '&'], ['7', '7', '/', '{'], ['8', '8', '(', '['], ['9', '9', ')', ']'],
        ['0', '0', '=', '}'], ['MINUS', 'ß', '?', '\\'], ['EQUAL', '´', '`'],
        ['RIGHTBRACE', '+', '*', '~'], ['BACKSLASH', '#', '\''], ['KEY_102ND', '<', '>', '|'],
        ['COMMA', ',', ';'], ['DOT', '.', ':'], ['SLASH', '-', '_'],
        ['Q', 'q', 'Q', '@'], ['E', 'e', 'E', '€'], ['M', 'm', 'M', 'µ'],
    ],
};
const LETTERS = {
    us: {Q: 'q', W: 'w', E: 'e', R: 'r', T: 't', Y: 'y', U: 'u', I: 'i', O: 'o', P: 'p', A: 'a', S: 's',
        D: 'd', F: 'f', G: 'g', H: 'h', J: 'j', K: 'k', L: 'l', Z: 'z', X: 'x', C: 'c', V: 'v', B: 'b',
        N: 'n', M: 'm'},
};
LETTERS.de = {...LETTERS.us, Y: 'z', Z: 'y', LEFTBRACE: 'ü', SEMICOLON: 'ö', APOSTROPHE: 'ä'};
// Caps Lock on a key that is not a letter (German ß becomes the capital ẞ)
const CAPS = {us: {}, de: {MINUS: 'ẞ'}};

export const KEYMAPS = ['us', 'de'];
// German and Austrian QWERTZ variants (not Neo, Bone, Dvorak and the like)
const QWERTZ_VARIANTS = ['', 'nodeadkeys', 'deadacute', 'deadgraveacute', 'deadtilde', 'e1', 'e2', 'T3',
    'mac', 'mac_nodeadkeys'];

// The legends for a GNOME input source (its xkb id, 'de+nodeadkeys'): German QWERTZ gets the
// German legends, everything else the US ones
export function keymapFor(xkbId) {
    const [layout, variant = ''] = (xkbId ?? '').split('+');
    return ['de', 'at'].includes(layout) && QWERTZ_VARIANTS.includes(variant) ? 'de' : 'us';
}

function legendTable(keymap) {
    const table = {};
    for (const [name, ch] of Object.entries(LETTERS[keymap]))
        table[name] = {base: ch, shift: ch.toUpperCase(), letter: true};
    for (const [name, base, shift, altgr] of LEGENDS[keymap])
        table[name] = {...table[name], base, shift, ...altgr ? {altgr} : {}};
    for (const [name, caps] of Object.entries(CAPS[keymap]))
        table[name].caps = caps;
    return table;
}

const k = (name, extra = {}) => ({type: 'pc', code: KEY[name], name, ...extra});
const mod = (name, id, label, w, extra = {}) => k(name, {mod: id, label, w, cls: 'fn', ...extra});
const special = (name, label, w = 1, extra = {}) => k(name, {label, w, cls: 'fn', ...extra});
const withFn = (name, label) => ({fn: {code: KEY[name], label}});

// The function key row is lower, like on a laptop
const FKEY_ROW_H = 0.8;

function buildPage(keymap) {
    const legends = legendTable(keymap);
    const ch = name => k(name, {legend: legends[name]});
    const iso = keymap === 'de';
    const fkeys = Array.from({length: 12}, (_, i) => special(`F${i + 1}`, `F${i + 1}`));
    const rows = [
        [special('ESC', 'Esc'), ...fkeys, special('SYSRQ', 'PrtSc'), special('DELETE', 'Del', 1, withFn('INSERT', 'Ins'))],
        [...['GRAVE', '1', '2', '3', '4', '5', '6', '7', '8', '9', '0', 'MINUS', 'EQUAL'].map(ch),
            special('BACKSPACE', null, 2, {icon: 'osk-backspace'})],
        [special('TAB', 'Tab', 1.5), ...[...'QWERTYUIOP'].map(ch), ch('LEFTBRACE'), ch('RIGHTBRACE'),
            {...ch('BACKSLASH'), w: 1.5}],
        [special('CAPSLOCK', 'Caps', 1.75, {caps: true}), ...[...'ASDFGHJKL'].map(ch), ch('SEMICOLON'),
            ch('APOSTROPHE'), k('ENTER', {icon: 'osk-enter', w: 2.25, cls: 'enter'})],
        // Shift is sticky, so one is enough: PgUp, ↑ and PgDn sit above ←, ↓ and →
        [mod('LEFTSHIFT', 'shift', null, iso ? 1 : 2, {icon: 'osk-shift'}), ...iso ? [ch('KEY_102ND')] : [],
            ...[...'ZXCVBNM'].map(ch), ch('COMMA'), ch('DOT'), ch('SLASH'),
            special('PAGEUP', 'PgUp'), special('UP', '↑'), special('PAGEDOWN', 'PgDn')],
        [mod('LEFTCTRL', 'ctrl', 'Ctrl', 1.25), {type: 'pc', code: null, name: 'FN', mod: 'fn', label: 'Fn', w: 1, cls: 'fn'},
            mod('LEFTMETA', 'super', 'Super', 1.25), mod('LEFTALT', 'alt', 'Alt', 1.25),
            k('SPACE', {w: 'fill', cls: 'space', label: ''}),
            iso ? mod('RIGHTALT', 'altgr', 'AltGr', 1.25) : mod('RIGHTALT', 'alt2', 'Alt', 1.25),
            special('COMPOSE', 'Menu'), special('LEFT', '←', 1, withFn('HOME', 'Home')),
            special('DOWN', '↓'), special('RIGHT', '→', 1, withFn('END', 'End'))],
    ];
    return {name: 'pc', tech: true, keymap, columns: 15, maxUnitAspect: 3,
        rows: rows.map((keys, i) => (i === 0 ? {keys, h: FKEY_ROW_H} : {keys}))};
}

const _pages = new Map();
export function pcPage(keymap) {
    if (!LETTERS[keymap])
        keymap = 'us';
    if (!_pages.has(keymap))
        _pages.set(keymap, buildPage(keymap));
    return _pages.get(keymap);
}

// What a key shows now. st: {shift, caps, altgr, fn} (booleans).
// Returns {label, hint (small, top right), alt (small, bottom right)}.
export function labelsFor(spec, st) {
    if (spec.fn && st.fn)
        return {label: spec.fn.label, hint: null, alt: null};
    const lg = spec.legend;
    if (!lg)
        return {label: spec.label ?? '', hint: spec.fn?.label ?? null, alt: null};
    if (st.altgr && lg.altgr)
        return {label: lg.altgr, hint: null, alt: null};
    const shifted = lg.letter ? st.shift !== st.caps : st.shift;
    const capital = lg.caps && st.caps && !st.shift;
    return {
        label: capital ? lg.caps : shifted ? lg.shift : lg.base,
        hint: !lg.letter && !shifted ? lg.shift : null,
        alt: st.altgr ? null : lg.altgr ?? null,
    };
}

// The key code a key sends now (Fn picks the second function of the arrows and Del)
export function codeFor(spec, st) {
    return spec.fn && st.fn ? spec.fn.code : spec.code;
}

// Modifier key codes to press, in order, for the active modifiers
export function modCodes(active) {
    const codes = [];
    for (const id of MOD_ORDER) {
        const code = MOD_CODES[id];
        if (active.includes(id) && code !== null && !codes.includes(code))
            codes.push(code);
    }
    return codes;
}

export const DOUBLE_TAP_MS = 350;

// Sticky modifiers. A tap latches one for the next key; a second quick tap locks it; another
// tap lets go. A finger held on a modifier while other keys are typed acts like a real one
// and lets go with the finger. A second tap on a latched Super sends Super alone (Activities).
export class PcMods {
    constructor() {
        this.state = {};          // id -> 'latched' | 'locked'
        this._held = new Map();   // id -> used while held
        this._lastTap = {};
    }

    down(id) {
        this._held.set(id, false);
    }

    // Returns 'alone' when the modifier should be sent by itself now
    up(id, now) {
        const used = this._held.get(id);
        this._held.delete(id);
        if (used) {
            if (this.state[id] !== 'locked')
                delete this.state[id];
            return null;
        }
        const cur = this.state[id];
        if (!cur) {
            this.state[id] = 'latched';
            this._lastTap[id] = now;
        } else if (cur === 'latched' && id === 'super') {
            delete this.state[id];
            return 'alone';
        } else if (cur === 'latched' && now - (this._lastTap[id] ?? -Infinity) <= DOUBLE_TAP_MS) {
            this.state[id] = 'locked';
        } else {
            delete this.state[id];
        }
        return null;
    }

    // A touch on a modifier was cancelled: as if it never happened
    drop(id) {
        this._held.delete(id);
    }

    isOn(id) {
        return this._held.has(id) || !!this.state[id];
    }

    active() {
        return [...new Set([...this._held.keys(), ...Object.keys(this.state)])];
    }

    // A key was pressed: held modifiers count as used, latched ones are spent
    keyPressed() {
        for (const id of this._held.keys())
            this._held.set(id, true);
        for (const [id, s] of Object.entries(this.state)) {
            if (s === 'latched')
                delete this.state[id];
        }
    }

    clear() {
        this.state = {};
        this._held.clear();
    }

    // The state the labels follow
    labelState(caps) {
        return {shift: this.isOn('shift'), caps: !!caps, altgr: this.isOn('altgr'), fn: this.isOn('fn')};
    }
}

// ---- shortcuts --------------------------------------------------------------------------------
// One-tap shortcuts in technician mode's toolbar. key: a keyval name (Clutter.KEY_<key>) rather
// than a key code, so a shortcut hits the right key on any layout (Ctrl+Z on a German keyboard
// is the key labelled Z). prio: which ones stay when not all fit (1 first).
export const SHORTCUTS = [
    {label: 'Ctrl+C', mods: ['ctrl'], key: 'c', prio: 1},
    {label: 'Ctrl+V', mods: ['ctrl'], key: 'v', prio: 2},
    {label: 'Ctrl+X', mods: ['ctrl'], key: 'x', prio: 7},
    {label: 'Ctrl+Z', mods: ['ctrl'], key: 'z', prio: 5},
    {label: 'Ctrl+A', mods: ['ctrl'], key: 'a', prio: 6},
    // Copy and paste in a terminal
    {label: 'Ctrl+Shift+C', mods: ['ctrl', 'shift'], key: 'c', prio: 9},
    {label: 'Ctrl+Shift+V', mods: ['ctrl', 'shift'], key: 'v', prio: 10},
    {label: 'Alt+Tab', mods: ['alt'], key: 'Tab', prio: 4},
    {label: 'Alt+F4', mods: ['alt'], key: 'F4', prio: 3},
    // GNOME's Run a Command
    {label: 'Alt+F2', mods: ['alt'], key: 'F2', prio: 8},
    // GNOME's app grid
    {label: 'Super+A', mods: ['super'], key: 'a', prio: 11},
];

// Which shortcuts fit in `avail` px, the most important first (a narrow one further down
// still takes a gap a wide one left). widths: px per shortcut in SHORTCUTS order; gap: px
// between two. Returns a boolean per shortcut.
export function fitShortcuts(widths, avail, gap = 0) {
    const order = SHORTCUTS.map((s, i) => i).sort((a, b) => SHORTCUTS[a].prio - SHORTCUTS[b].prio);
    const show = SHORTCUTS.map(() => false);
    let used = 0, n = 0;
    for (const i of order) {
        const need = widths[i] + (n ? gap : 0);
        if (used + need > avail)
            continue;
        used += need;
        n++;
        show[i] = true;
    }
    return show;
}

// ---- touchpad -----------------------------------------------------------------------------------
// The touchpad page: the pad over the key area, below it the modifiers (Ctrl-, Shift- and
// Alt-clicks; they are the same sticky ones as on the keys) and the two buttons. Holding the
// left button while a finger moves on the pad drags.
const mouseButton = (button, w) => ({type: 'pc', code: null, name: button === 1 ? 'MOUSE_LEFT' : 'MOUSE_RIGHT',
    mouse: button, label: '', w, cls: 'mouse'});

let _padPage = null;
export function padPage() {
    _padPage ??= {
        name: 'pad', tech: true, columns: 15, maxUnitAspect: 3,
        rows: [
            // As high as the key rows above the bottom one, so the buttons sit where Ctrl and Alt were
            {keys: [{type: 'pc', code: null, name: 'PAD', pad: true, w: 'fill', cls: 'pad', icon: 'osk-touchpad'}],
                h: FKEY_ROW_H + 4},
            {keys: [mod('LEFTCTRL', 'ctrl', 'Ctrl', 1.5), mod('LEFTSHIFT', 'shift', null, 1.5, {icon: 'osk-shift'}),
                mod('LEFTALT', 'alt', 'Alt', 1.5), mouseButton(1, 'fill'), mouseButton(3, 3.5)]},
        ],
    };
    return _padPage;
}

export const PAD = {
    TAP_MS: 300,        // a touch (or two) lifted within this and without moving: a click
    SCROLL_GAIN: 1.25,  // content px per finger px (finger scrolling: apps take a unit as a px)
};

// Pointer speed from finger speed (px/ms): precise when slow, up to 3.2x for fast flicks
export function padGain(speed) {
    const t = Math.min(1, Math.max(0, (speed - 0.12) / (1.4 - 0.12)));
    return 1 + 2.2 * t * t * (3 - 2 * t);
}

// Touchpad gestures. Feed it the touches on the pad (px, ms); each call returns what to send:
// {move: [dx, dy]} pointer motion, {click: button}, {scroll: [dx, dy]} finger px (scrolling
// follows the fingers' direction; the caller applies natural scrolling), {scrollEnd: true}.
// One finger moves the pointer, a tap clicks, a two-finger tap right-clicks, a three-finger
// tap middle-clicks, two fingers moving together scroll.
export class PadGestures {
    // slop: px a finger may move and still tap
    constructor(slop = 10) {
        this.slop = slop;
        this._touches = new Map();
        this._g = null;
    }

    get active() {
        return this._touches.size > 0;
    }

    _centroid() {
        const ts = [...this._touches.values()].slice(0, 2);
        return [ts.reduce((a, t) => a + t.x, 0) / ts.length, ts.reduce((a, t) => a + t.y, 0) / ts.length];
    }

    down(id, x, y, t) {
        if (!this._touches.size)
            this._g = {t0: t, max: 0, moved: false, mode: null, speed: 0, last: t, sum: [0, 0]};
        this._touches.set(id, {x, y, x0: x, y0: y});
        const g = this._g;
        g.max = Math.max(g.max, this._touches.size);
        if (this._touches.size >= 2)
            g.c = this._centroid();
        return [];
    }

    move(id, x, y, t) {
        const touch = this._touches.get(id);
        const g = this._g;
        if (!touch || !g)
            return [];
        const dx = x - touch.x, dy = y - touch.y;
        touch.x = x;
        touch.y = y;
        if (!g.moved && Math.hypot(x - touch.x0, y - touch.y0) > this.slop) {
            g.moved = true;
            // The pointer starts moving from here: the slop would make it jump
            if (g.max === 1)
                return [];
        }
        if (this._touches.size >= 2) {
            const c = this._centroid();
            const cdx = c[0] - g.c[0], cdy = c[1] - g.c[1];
            g.c = c;
            if (g.mode === 'scroll')
                return [{scroll: [cdx, cdy]}];
            g.sum[0] += cdx;
            g.sum[1] += cdy;
            if (Math.hypot(g.sum[0], g.sum[1]) <= this.slop)
                return [];
            g.mode = 'scroll';
            g.moved = true;
            return [{scroll: [...g.sum]}];
        }
        // One finger left of two (or more): it does nothing until it lifts
        if (g.max > 1 || !g.moved)
            return [];
        g.mode = 'move';
        const dt = Math.max(4, t - g.last);
        g.last = t;
        const v = Math.hypot(dx, dy) / dt;
        g.speed = g.speed ? g.speed * 0.6 + v * 0.4 : v;
        const gain = padGain(g.speed);
        return [{move: [dx * gain, dy * gain]}];
    }

    up(id, t, cancelled = false) {
        const g = this._g;
        if (!this._touches.delete(id) || !g)
            return [];
        if (cancelled)
            g.cancelled = true;
        if (this._touches.size >= 2)
            g.c = this._centroid();
        if (this._touches.size)
            return [];
        this._g = null;
        if (g.mode === 'scroll')
            return [{scrollEnd: true}];
        if (g.cancelled || g.moved || t - g.t0 > PAD.TAP_MS)
            return [];
        return [{click: g.max === 1 ? 1 : g.max === 2 ? 3 : 2}];
    }

    reset() {
        this._touches.clear();
        this._g = null;
    }
}
