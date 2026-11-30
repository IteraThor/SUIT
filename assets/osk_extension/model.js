// SUIT keyboard: layouts, key geometry and the shift/page state machine.
// Pure JavaScript (no GNOME imports) so it runs in the unit tests under plain gjs.

// ---- key specs -------------------------------------------------------------------------
// Rows are lists of keys. A key is {type, ...}:
//   char      {text, alts?, sub?, hint?}  types `text` (shifted on the letters page); `hint`
//                                         shows in the corner and is its first long-press option
//   shift / backspace / enter / space / globe
//   page      {to, label}            switches page (acts on press, see keyboard.js)
// `w` is the width: a number of units, or 'fill' (shares what the row leaves over).
// A row is {keys, fill?}: fill rows scale their keys to the full page width.

const c = (text, extra = {}) => ({type: 'char', text, ...extra});
const chars = s => [...s].map(ch => c(ch));
const fillRow = keys => ({fill: true, keys});

const NUMBER_ALTS = {
    1: ['¹', '½', '⅓', '¼', '⅛'], 2: ['²', '⅔'], 3: ['³', '¾', '⅜'], 4: ['⁴'], 5: ['⅝'],
    7: ['⅞'], 0: ['ⁿ', '∅'],
};
const PERIOD_ALTS = ['?', '!', ',', '\'', '"', '-', ':', ';', '/', '@', '&', '%', '#', '(', ')', '+'];
const COMMA_ALTS = [';', ':', '\'', '"', '-', '_'];

export const SYMBOL_ALTS = {
    '$': ['€', '£', '¥', '¢', '₹', '₽', '₩', '₿'],
    '€': ['$', '£', '¥', '¢', '₹', '₽', '₩', '₿'],
    '-': ['_', '–', '—', '·'],
    '+': ['±'],
    '(': ['<', '{', '['],
    ')': ['>', '}', ']'],
    '*': ['†', '‡', '★'],
    '"': ['„', '“', '”', '«', '»'],
    '\'': ['‚', '‘', '’', '‹', '›'],
    '!': ['¡'],
    '?': ['¿', '‽'],
    '%': ['‰', '℅'],
    '#': ['№'],
    '&': ['§'],
    '=': ['≠', '≈', '∞'],
    '<': ['≤', '«', '‹'],
    '>': ['≥', '»', '›'],
    '°': ['′', '″'],
    '/': ['\\'],
    '.': PERIOD_ALTS,
    ',': COMMA_ALTS,
    ...NUMBER_ALTS,
};

const ACCENTS = {
    en: {
        a: 'àáâäæãåā', c: 'çćč', e: 'èéêëēėę', i: 'îïíīįì', l: 'ł', n: 'ñń',
        o: 'ôöòóœøōõ', s: 'ßśš', u: 'ûüùúū', y: 'ÿ', z: 'žźż',
    },
    de: {
        a: 'àáâæãåā', c: 'çćč', e: 'éèêëėēę', i: 'îïíīįì', l: 'ł', n: 'ñń',
        o: 'ôòóœøōõ', s: 'ßśš', u: 'ûùúū', y: 'ÿ', z: 'žźż', 'ä': 'æ', 'ö': 'œø',
    },
};

const TLDS = {en: ['.com', '.net', '.org', '.de', '.eu', '.io'], de: ['.de', '.com', '.at', '.ch', '.net', '.org', '.eu']};

// Uppercase that JavaScript gets "wrong" for a single key
const UPPER = {'ß': 'ẞ'};
export function upper(text) {
    return UPPER[text] ?? text.toUpperCase();
}

function bottomRow(id, purpose, layoutCount, opts = {}) {
    const keys = [{type: 'page', to: 'symbols1', label: '?123', w: 1.5}];
    if (purpose === 'email')
        keys.push(c('@'));
    else if (purpose === 'url')
        keys.push(c('/'));
    else
        keys.push(c(',', {alts: COMMA_ALTS}));
    // Minimal mode: the settings key instead of the globe (a held space bar switches languages)
    if (opts.settingsKey)
        keys.push({type: 'settings'});
    else if (layoutCount > 1)
        keys.push({type: 'globe'});
    keys.push({type: 'space', w: 'fill'});
    if (purpose === 'url')
        keys.push(c(TLDS[id][0], {alts: TLDS[id].slice(1), label: TLDS[id][0], noShift: true}));
    keys.push(c('.', {alts: PERIOD_ALTS}));
    keys.push({type: 'enter', w: 1.5});
    return {keys};
}

const LETTER_ROWS = {
    en: [
        'qwertyuiop',
        'asdfghjkl',
        'zxcvbnm',
    ],
    de: [
        'qwertzuiopü',
        'asdfghjklöä',
        'yxcvbnm',
    ],
};

export const LAYOUTS = {
    en: {id: 'en', name: 'English', short: 'EN', columns: 10, currency: '$'},
    de: {id: 'de', name: 'Deutsch', short: 'DE', columns: 11, currency: '€'},
};
export const LAYOUT_IDS = Object.keys(LAYOUTS);

function withAlts(id, key) {
    if (key.type !== 'char' || key.alts)
        return key;
    const acc = ACCENTS[id]?.[key.text];
    let alts = acc ? [...acc] : SYMBOL_ALTS[key.text] ?? null;
    if (key.hint)
        alts = [key.hint, ...(alts ?? []).filter(a => a !== key.hint)];
    return alts ? {...key, alts} : key;
}

// Hints on the letter keys, like Gboard: the digits on the top row (when there is no number
// row) and, with symbol hints on, the symbols of the ?123 page on the rows below
const HINT_ROWS = {
    en: ['1234567890', '@#$_&-+()', '*"\':;!?'],
    de: ['1234567890', '@#€_&-+()/', '*"\':;!?'],
};

function hintedChars(letters, hints, on) {
    const h = [...hints];
    return [...letters].map((ch, i) => (on && h[i] ? c(ch, {hint: h[i]}) : c(ch)));
}

// Password fields always get the number row (like Gboard): passwords often mix in digits
export function hasNumberRow(purpose, opts = {}) {
    return opts.numberRow !== false || purpose === 'password';
}

function lettersPage(id, purpose, layoutCount, opts) {
    const [r1, r2, r3] = LETTER_ROWS[id];
    const [h1, h2, h3] = HINT_ROWS[id];
    const numberRow = hasNumberRow(purpose, opts);
    const symbols = !!opts.hints;
    const rows = [
        {keys: hintedChars(r1, h1, !numberRow)},
        {keys: hintedChars(r2, h2, symbols)},
        {keys: [{type: 'shift', w: 'fill'}, ...hintedChars(r3, h3, symbols), {type: 'backspace', w: 'fill'}]},
        bottomRow(id, purpose, layoutCount, opts),
    ];
    if (numberRow)
        rows.unshift(fillRow(chars('1234567890')));
    return {
        columns: LAYOUTS[id].columns,
        shiftable: true,
        // the row of the first letters: swipe typing measures rows from it
        letterRow: numberRow ? 1 : 0,
        rows,
    };
}

function symbolsPages(id) {
    const cur = LAYOUTS[id].currency;
    const other = cur === '$' ? '€' : '$';
    const bottom = (left, right) => ({
        keys: [
            {type: 'page', to: 'letters', label: 'ABC', w: 1.5},
            c(left),
            {type: 'page', to: 'numpad', label: '1234', w: 1.2},
            {type: 'space', w: 'fill'},
            c(right),
            {type: 'enter', w: 1.5},
        ],
    });
    return {
        symbols1: {
            columns: 10,
            rows: [
                fillRow(chars('1234567890')),
                {keys: chars(`@#${cur}_&-+()/`)},
                {keys: [{type: 'page', to: 'symbols2', label: '=\\<', w: 'fill'}, ...chars('*"\':;!?'), {type: 'backspace', w: 'fill'}]},
                bottom(',', '.'),
            ],
        },
        symbols2: {
            columns: 10,
            rows: [
                fillRow(chars('~`|•√π÷×¶∆')),
                {keys: chars(`£¢${other}¥^°={}\\`)},
                {keys: [{type: 'page', to: 'symbols1', label: '?123', w: 'fill'}, ...chars('%©®™✓[]'), {type: 'backspace', w: 'fill'}]},
                bottom('<', '>'),
            ],
        },
        numpad: {
            columns: 5,
            maxUnitAspect: 2.4,
            rows: [
                fillRow([c('+'), ...chars('123'), c('%')]),
                fillRow([c('-'), ...chars('456'), {type: 'space', icon: true}]),
                fillRow([c('*'), ...chars('789'), {type: 'backspace'}]),
                fillRow([{type: 'page', to: 'letters', label: 'ABC'}, c(','), c('0'), c('.'), {type: 'enter'}]),
            ],
        },
    };
}

const PHONE_SUBS = {2: 'ABC', 3: 'DEF', 4: 'GHI', 5: 'JKL', 6: 'MNO', 7: 'PQRS', 8: 'TUV', 9: 'WXYZ', 0: '+'};
const digit = d => c(d, {sub: PHONE_SUBS[d]});

// Pads for fields that announce numbers, phone numbers, PINs or dates
const PADS = {
    number: {
        columns: 4,
        maxUnitAspect: 2.6,
        rows: [
            fillRow([...chars('123'), c('-')]),
            fillRow([...chars('456'), {type: 'space', icon: true}]),
            fillRow([...chars('789'), {type: 'backspace'}]),
            fillRow([c(','), c('0'), c('.'), {type: 'enter'}]),
        ],
    },
    phone: {
        columns: 4,
        maxUnitAspect: 2.6,
        rows: [
            fillRow([digit('1'), digit('2'), digit('3'), c('-')]),
            fillRow([digit('4'), digit('5'), digit('6'), {type: 'space', icon: true}]),
            fillRow([digit('7'), digit('8'), digit('9'), {type: 'backspace'}]),
            fillRow([{type: 'page', to: 'phone_symbols', label: '*#'}, c('0', {sub: '+', alts: ['+']}), c('+'), {type: 'enter'}]),
        ],
    },
    phone_symbols: {
        columns: 4,
        maxUnitAspect: 2.6,
        rows: [
            fillRow([c('('), c(')'), c('/'), c('-')]),
            fillRow([c('N'), c(','), c('.'), {type: 'space', icon: true}]),
            fillRow([c('*'), c(';'), c('#'), {type: 'backspace'}]),
            fillRow([{type: 'page', to: 'phone', label: '123'}, c('+'), {type: 'enter', w: 2}]),
        ],
    },
    pin: {
        columns: 3,
        maxUnitAspect: 2.6,
        rows: [
            fillRow(chars('123')),
            fillRow(chars('456')),
            fillRow(chars('789')),
            fillRow([{type: 'backspace'}, c('0'), {type: 'enter'}]),
        ],
    },
    datetime: {
        columns: 4,
        maxUnitAspect: 2.6,
        rows: [
            fillRow([...chars('123'), c('-')]),
            fillRow([...chars('456'), {type: 'space', icon: true}]),
            fillRow([...chars('789'), {type: 'backspace'}]),
            fillRow([c('/', {alts: ['.']}), c('0'), c(':'), {type: 'enter'}]),
        ],
    },
};

// Which page a field starts on, from its input purpose (names match Clutter.InputContentPurpose)
export function basePageFor(purpose) {
    switch (purpose) {
    case 'number': return 'number';
    case 'phone': return 'phone';
    case 'digits': return 'pin';
    case 'date': case 'time': case 'datetime': return 'datetime';
    default: return 'letters';
    }
}

// Purpose variants that change the letters page
function lettersVariant(purpose) {
    return purpose === 'email' || purpose === 'url' || purpose === 'password' ? purpose : 'normal';
}

const _pageCache = new Map();
// opts (letters page only): {numberRow: true, hints: false, settingsKey: false}
export function getPage(layoutId, pageName, purpose = 'normal', layoutCount = LAYOUT_IDS.length, opts = {}) {
    const letters = pageName === 'letters';
    const variant = letters ? lettersVariant(purpose) : '';
    const keyOpts = letters ? `${opts.numberRow !== false ? 'n' : ''}${opts.hints ? 'h' : ''}${opts.settingsKey ? 's' : ''}` : '';
    const cacheKey = `${layoutId}/${pageName}/${variant}/${layoutCount}/${keyOpts}`;
    let page = _pageCache.get(cacheKey);
    if (page)
        return page;
    if (letters)
        page = lettersPage(layoutId, variant, layoutCount, opts);
    else if (PADS[pageName])
        page = PADS[pageName];
    else
        page = symbolsPages(layoutId)[pageName];
    if (!page)
        throw new Error(`unknown page ${pageName}`);
    page = {
        name: pageName,
        ...page,
        rows: page.rows.map(r => ({...r, keys: r.keys.map(k => withAlts(layoutId, k))})),
    };
    _pageCache.set(cacheKey, page);
    return page;
}

// ---- geometry --------------------------------------------------------------------------
// Lays a page out in a width x height area. Every key gets a draw box (inset by the gap)
// and a hit box. Hit boxes tile the whole area with no dead zones: gaps belong to the
// nearest key, and the outer keys of a row reach the edges of the area.
// Rows can be lower or higher than the rest: row.h (default 1). rowH is a normal row's height.
export function layoutPage(page, width, height, opts = {}) {
    const rows = page.rows;
    const n = rows.length;
    const weights = rows.map(row => row.h ?? 1);
    const rowH = height / weights.reduce((a, b) => a + b, 0);
    const maxAspect = page.maxUnitAspect ?? opts.maxUnitAspect ?? 2.2;
    // keysWidth: the keys take only this much of the width, centered (docked key width)
    const unit = Math.min((opts.keysWidth ?? width) / page.columns, rowH * maxAspect);
    const pageW = unit * page.columns;
    const x0 = (width - pageW) / 2;
    const gapX = opts.gapX ?? Math.max(2, Math.min(unit * 0.12, rowH * 0.16));
    const gapY = opts.gapY ?? Math.max(2, rowH * 0.17);
    const out = [];

    let y = 0;
    rows.forEach((row, r) => {
        const h = rowH * weights[r];
        let widths;
        if (row.fill) {
            const weights = row.keys.map(k => (typeof k.w === 'number' ? k.w : 1));
            const sum = weights.reduce((a, b) => a + b, 0);
            widths = weights.map(w => pageW * w / sum);
        } else {
            const fixed = row.keys.reduce((a, k) => a + (k.w === 'fill' ? 0 : (k.w ?? 1) * unit), 0);
            const nFill = row.keys.filter(k => k.w === 'fill').length;
            const each = nFill ? Math.max(0, (pageW - fixed) / nFill) : 0;
            widths = row.keys.map(k => (k.w === 'fill' ? each : (k.w ?? 1) * unit));
        }
        const rowW = widths.reduce((a, b) => a + b, 0);
        let x = x0 + (pageW - rowW) / 2;
        row.keys.forEach((key, i) => {
            const w = widths[i];
            const first = i === 0;
            const last = i === row.keys.length - 1;
            out.push({
                key, row: r, index: i,
                x: x + gapX / 2, y: y + gapY / 2, w: Math.max(1, w - gapX), h: Math.max(1, h - gapY),
                hit: {
                    x1: first ? 0 : x, x2: last ? width : x + w,
                    y1: r === 0 ? -Infinity : y, y2: r === n - 1 ? Infinity : y + h,
                },
            });
            x += w;
        });
        y += h;
    });
    return {keys: out, rowH, unit, pageX: x0, pageW, gapX, gapY, letterRow: page.letterRow ?? 0};
}

export function hitTest(geometry, x, y) {
    for (const k of geometry.keys) {
        const h = k.hit;
        if (x >= h.x1 && x < h.x2 && y >= h.y1 && y < h.y2)
            return k;
    }
    // Outside the area horizontally: clamp to the nearest key of the row
    let best = null, bestD = Infinity;
    for (const k of geometry.keys) {
        const h = k.hit;
        if (y < h.y1 || y >= h.y2)
            continue;
        const d = x < h.x1 ? h.x1 - x : x - h.x2;
        if (d < bestD) {
            bestD = d;
            best = k;
        }
    }
    return best;
}

// ---- state -----------------------------------------------------------------------------
export const DOUBLE_TAP_MS = 350;

export class KeyboardState {
    // pageOpts: the letters page options of getPage ({numberRow, hints})
    constructor(layoutIds = LAYOUT_IDS, layoutId = layoutIds[0], pageOpts = {}) {
        this.layoutIds = layoutIds.filter(id => LAYOUTS[id]);
        if (!this.layoutIds.length)
            this.layoutIds = ['en'];
        this.layoutId = this.layoutIds.includes(layoutId) ? layoutId : this.layoutIds[0];
        this.pageOpts = {...pageOpts};
        this.purpose = 'normal';
        this.page = 'letters';
        this.shift = 'off'; // 'off' | 'once' | 'locked'
        this.autoShift = false;   // 'once' without a tap: a sentence starts (setAutoShift)
        this.autoDeclined = false;   // ...and the user tapped it off: not again until the text changes
        this._autoOffAt = -Infinity;
        this._lastShiftTap = -Infinity;
        this._shiftHeld = false;
        this._typedWhileShiftHeld = false;
    }

    get layout() {
        return LAYOUTS[this.layoutId];
    }

    currentPage() {
        return getPage(this.layoutId, this.page, this.purpose, this.layoutIds.length, this.pageOpts);
    }

    setPurpose(purpose) {
        this.purpose = purpose;
        this.page = basePageFor(purpose);
        this.shift = 'off';
        this.autoShift = false;
        this.autoDeclined = false;
    }

    // Back to the page this field starts on (after focus moves to another field)
    reset() {
        this.page = basePageFor(this.purpose);
        this.shift = 'off';
        this.autoShift = false;
        this.autoDeclined = false;
    }

    setPage(page) {
        this.page = page;
        if (page !== 'letters') {
            this.shift = this.shift === 'locked' ? 'locked' : 'off';
            this.autoShift = false;
        }
    }

    // A capital where a sentence starts: shift for one letter without a tap (the letters page
    // only, and never over the user's own shift). True when the shift state changed.
    setAutoShift(on) {
        if (on && this.shift === 'off' && this.page === 'letters' && !this._shiftHeld && !this.autoDeclined) {
            this.shift = 'once';
            this.autoShift = true;
            return true;
        }
        if (!on) {
            this.autoDeclined = false;
            if (this.autoShift && this.shift === 'once') {
                this.shift = 'off';
                this.autoShift = false;
                return true;
            }
        }
        return false;
    }

    nextLayout() {
        const i = this.layoutIds.indexOf(this.layoutId);
        this.layoutId = this.layoutIds[(i + 1) % this.layoutIds.length];
        return this.layoutId;
    }

    shiftDown(now) {
        this._shiftHeld = true;
        this._typedWhileShiftHeld = false;
        if (this.autoShift && this.shift === 'once') {
            // a tap turns the automatic capital off; a second one right after locks capitals
            this.shift = 'off';
            this.autoDeclined = true;
            this._autoOffAt = now;
        } else if (this.shift === 'off') {
            this.shift = now - this._autoOffAt <= DOUBLE_TAP_MS ? 'locked' : 'once';
            this._autoOffAt = -Infinity;
        } else if (this.shift === 'once') {
            this.shift = now - this._lastShiftTap <= DOUBLE_TAP_MS ? 'locked' : 'off';
        } else {
            this.shift = 'off';
        }
        this.autoShift = false;
        this._lastShiftTap = now;
    }

    shiftUp() {
        this._shiftHeld = false;
        // Held as a modifier while typing: let go, like a physical shift key
        if (this._typedWhileShiftHeld && this.shift === 'once')
            this.shift = 'off';
        this._typedWhileShiftHeld = false;
    }

    // Text a char key types right now
    textFor(key) {
        if (key.type !== 'char')
            return '';
        if (this.shift !== 'off' && this.page === 'letters' && !key.noShift)
            return upper(key.text);
        return key.text;
    }

    altsFor(key) {
        const alts = key.alts ?? [];
        if (this.shift !== 'off' && this.page === 'letters' && !key.noShift)
            return alts.map(upper);
        return alts;
    }

    // Called after a character was typed
    afterChar() {
        if (this._shiftHeld) {
            this._typedWhileShiftHeld = true;
            return;
        }
        if (this.shift === 'once')
            this.shift = 'off';
        this.autoShift = false;
        this.autoDeclined = false;
    }
}
