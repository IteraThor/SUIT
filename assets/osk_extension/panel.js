// SUIT keyboard: the settings panel inside the keyboard (the gear key), so the common settings
// change without opening SUIT. Pure JavaScript (no GNOME imports) so it runs in the unit tests
// under plain gjs. The panel writes the same file SUIT's keyboard page does (settings.js).
import {PERCENT_RANGES} from './settings.js';

export const PERCENT_STEP = 5;

const LONG_PRESS = ['short', 'medium', 'long'];
const LONG_PRESS_NAMES = {short: 'Short', medium: 'Medium', long: 'Long'};
const LANGUAGES = [['en', 'English'], ['de', 'Deutsch']];

// On/off settings, in the panel's order
const FLAGS = [
    ['minimal', 'Minimal mode'],
    ['glide', 'Swipe typing'],
    ['suggestions', 'Suggestions'],
    ['autocorrect', 'Autocorrect'],
    ['auto_caps', 'Auto capitals'],
    ['preview', 'Key preview'],
    ['number_row', 'Number row'],
    ['symbol_hints', 'Symbol hints'],
    ['space_cursor', 'Space cursor'],
    ['backspace_words', 'Delete words'],
    ['lift_window', 'Lift windows'],
    ['edge_swipe', 'Swipe up to open'],
    ['technician', 'Technician key'],
];

// Every item of the panel, in order. `state` is what is not in the file: {locked, floating,
// minimal (the toolbar's keys come here), tech (technician mode is on), snippets (there are some)}.
// Each item: {id, kind, title, value?, on, off?, key?, icon?}
export function settingsItems(cfg, state = {}) {
    const items = [];
    // Minimal mode: the toolbar's keys, first
    if (state.minimal) {
        items.push({id: 'hide', kind: 'action', title: 'Hide', icon: 'osk-hide', on: false});
        items.push({id: 'float', kind: 'action', title: state.floating ? 'Dock' : 'Float',
            icon: state.floating ? 'osk-dock' : 'osk-float', on: false});
        if (cfg.technician && !state.floating)
            items.push({id: 'tech', kind: 'action', title: 'Technician', icon: 'osk-tech', on: false});
        if (state.snippets)
            items.push({id: 'snippets', kind: 'action', title: 'Snippets', icon: 'osk-snippets', on: false});
    }
    items.push({id: 'lock', kind: 'lock', title: 'Keep open', icon: 'osk-lock', on: !!state.locked});
    // The key size of the mode on screen now
    const percent = (key, title) => {
        const [lo, hi] = PERCENT_RANGES[key];
        items.push({id: key, kind: 'percent', key, title, value: `${cfg[key]} %`, on: cfg[key] !== 100,
            min: cfg[key] <= lo, max: cfg[key] >= hi});
    };
    percent(state.floating ? 'float_height' : 'height', 'Key height');
    percent(state.floating ? 'float_width' : 'dock_width', 'Key width');
    for (const [key, title] of FLAGS) {
        items.push({id: key, kind: 'flag', key, title, on: !!cfg[key]});
        if (key === 'symbol_hints') {
            const flat = cfg.key_style === 'flat';
            items.push({id: 'key_style', kind: 'style', key: 'key_style', title: 'Keys',
                value: flat ? 'Flat' : 'Tiles', on: flat});
            items.push({id: 'long_press', kind: 'cycle', key: 'long_press', title: 'Hold',
                value: LONG_PRESS_NAMES[cfg.long_press] ?? cfg.long_press, on: cfg.long_press !== 'medium'});
        }
    }
    for (const [id, name] of LANGUAGES) {
        const on = cfg.layouts.includes(id);
        // One language always stays on
        items.push({id: `lang-${id}`, kind: 'lang', lang: id, title: name, on, off: on && cfg.layouts.length === 1});
    }
    return items;
}

// What a tap on an item does: {key, value} to save, {lock: bool}, {action: id}, or null.
// `act` is 'tap' for the tile itself, 'dec' / 'inc' for a size's − and +.
export function applySetting(cfg, item, act = 'tap', state = {}) {
    switch (item.kind) {
    case 'percent': {
        const [lo, hi] = PERCENT_RANGES[item.key];
        const v = cfg[item.key];
        let next = 100; // the value itself: back to 100 %
        if (act === 'dec')
            next = Math.max(lo, Math.ceil(v / PERCENT_STEP) * PERCENT_STEP - PERCENT_STEP);
        else if (act === 'inc')
            next = Math.min(hi, Math.floor(v / PERCENT_STEP) * PERCENT_STEP + PERCENT_STEP);
        return next === v ? null : {key: item.key, value: next};
    }
    case 'action':
        return {action: item.id};
    case 'lock':
        return {lock: !state.locked};
    case 'flag':
        return {key: item.key, value: !cfg[item.key]};
    case 'style':
        return {key: 'key_style', value: cfg.key_style === 'flat' ? 'tiles' : 'flat'};
    case 'cycle': {
        const i = LONG_PRESS.indexOf(cfg.long_press);
        return {key: 'long_press', value: LONG_PRESS[(i + 1) % LONG_PRESS.length]};
    }
    case 'lang': {
        const on = cfg.layouts.includes(item.lang);
        if (on && cfg.layouts.length === 1)
            return null;
        const want = on ? cfg.layouts.filter(l => l !== item.lang) : [...cfg.layouts, item.lang];
        return {key: 'layouts', value: LANGUAGES.map(([id]) => id).filter(id => want.includes(id))};
    }
    }
    return null;
}

// Tile columns for a panel this wide (px): compact tiles, as many as read well
export function settingsColumns(width) {
    return Math.max(2, Math.min(6, Math.floor(width / 155)));
}

// Tile rows for a key area of this many key rows: shorter than keys, so more fit
export function settingsRows(keyRows) {
    return Math.max(2, Math.round(keyRows * 1.5) - 1);
}

// The keys of one item in a cell `span` columns wide. A size is three keys: −, the value
// (a tap: back to 100 %) and +.
function itemKeys(item, span) {
    if (item.kind === 'percent') {
        const side = 0.25 * (span > 1 ? 0.7 : 1);
        return [
            {type: 'setting', act: 'dec', item, label: '−', w: side * span, off: item.min},
            {type: 'setting', act: 'tap', item, w: (1 - 2 * side) * span},
            {type: 'setting', act: 'inc', item, label: '+', w: side * span, off: item.max},
        ];
    }
    return [{type: 'setting', act: 'tap', item, w: span, off: !!item.off}];
}

// The panel's pages: `cols` x `rows` cells each (a size takes two cells when there are four
// columns or more), then a row with the way back to the keys, ◀ n / m ▶ with more than one
// page, and SUIT's full keyboard page (`suit`).
export function settingsPages(items, cols, rows, {suit = false} = {}) {
    // Rows of cells first: an item that does not fit the rest of a row starts the next one
    const allRows = [];
    let row = [], used = 0;
    for (const item of items) {
        const span = item.kind === 'percent' && cols >= 4 ? 2 : 1;
        if (used + span > cols) {
            allRows.push({keys: row, used});
            row = [];
            used = 0;
        }
        row.push(...itemKeys(item, span));
        used += span;
    }
    if (row.length)
        allRows.push({keys: row, used});
    const count = Math.max(1, Math.ceil(allRows.length / rows));
    const pages = [];
    for (let p = 0; p < count; p++) {
        const pageRows = [];
        for (let r = 0; r < rows; r++) {
            const cells = allRows[p * rows + r] ?? {keys: [], used: 0};
            const keys = [...cells.keys];
            for (let c = cells.used; c < cols; c++)
                keys.push({type: 'blank'});
            pageRows.push({keys, fill: true});
        }
        const nav = [{type: 'setting', act: 'back', icon: 'osk-keyboard', w: 1.5}];
        if (count > 1) {
            nav.push({type: 'setting', act: 'page', dir: -1, label: '◀', w: 1, off: p === 0});
            nav.push({type: 'blank', label: `${p + 1} / ${count}`, w: 'fill'});
            nav.push({type: 'setting', act: 'page', dir: 1, label: '▶', w: 1, off: p === count - 1});
        } else {
            nav.push({type: 'blank', w: 'fill'});
        }
        if (suit)
            nav.push({type: 'setting', act: 'suit', label: 'More in SUIT', w: 2.5});
        pageRows.push({keys: nav});
        pages.push({name: 'settings', page: p, count, columns: 10, maxUnitAspect: 100, rows: pageRows});
    }
    return pages;
}

// A signature of what the panel shows: pages are rebuilt when it changes
export function itemsSignature(items) {
    return items.map(i => `${i.id}=${i.title}:${i.value ?? ''}${i.on ? '+' : ''}${i.off ? '!' : ''}`).join('|');
}
