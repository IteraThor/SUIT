// SUIT keyboard: the settings in ~/.config/suit/osk.json (written by SUIT's keyboard page).
// Pure JavaScript (no GNOME imports) so it runs in the unit tests under plain gjs.
//
// Every setting has a default; a missing, unknown or invalid value means the default.
// SUIT keeps the same names, ranges and defaults (src/core/desktop.rs, OSK_*).
import {normalizeSnippets} from './snippets.js';

export const LONG_PRESS_MS = {short: 250, medium: 350, long: 550};

export const DEFAULTS = Object.freeze({
    // Keys
    number_row: false,       // digits as their own row; off: on the top letter row (long-press)
    symbol_hints: false,     // symbols on the other letter keys too (long-press)
    key_style: 'tiles',      // 'tiles' | 'flat'
    technician: true,        // toolbar key for technician mode (a full PC keyboard, docked)
    layouts: ['en', 'de'],   // languages the globe key switches between
    // Size and placement
    height: 100,             // docked: percent of the standard key height, 60-150
    dock_width: 100,         // docked: percent of the keys' standard width, 60-100 (centered)
    float_height: 100,       // floating: percent of the standard key height, 60-150
    float_width: 100,        // floating: percent of the standard width, 60-150
    minimal: false,          // no top row: a settings key instead of the globe, the toolbar's keys
                             // in the settings panel (technician mode keeps its row)
    lift_window: true,       // slide the focused window up out of the keyboard's way
    monitor: '',             // connector of the screen it always opens on; '' = the touched one
    edge_swipe: true,        // a swipe up from the bottom edge opens it
    lock_screen: true,       // ours on the lock screen too; off: GNOME's keyboard there
    // Typing
    glide: true,             // swipe typing
    suggestions: true,       // word suggestions above the keys while tapping
    autocorrect: true,       // a misspelt word is corrected at the space (Backspace undoes it)
    auto_caps: true,         // a capital letter at the start of a sentence
    preview: true,           // key preview bubble
    long_press: 'medium',    // 'short' | 'medium' | 'long' (LONG_PRESS_MS)
    space_cursor: true,      // sliding on the space bar moves the cursor
    backspace_words: true,   // a held Backspace speeds up to whole words
    // Snippets
    snippets: [],            // [{name, text, enter}] (snippets.js)
});

// The sizes' ranges in percent (technician mode always uses 100)
export const PERCENT_RANGES = Object.freeze({
    height: [60, 150], dock_width: [60, 100], float_height: [60, 150], float_width: [60, 150],
});

const LAYOUT_IDS = ['en', 'de'];
const bool = (v, d) => (typeof v === 'boolean' ? v : d);
const percent = (v, d, [lo, hi]) => (typeof v === 'number' && Number.isFinite(v)
    ? Math.round(Math.min(hi, Math.max(lo, v))) : d);
const choice = (v, options, d) => (options.includes(v) ? v : d);

// The full settings from whatever the file held (null, garbage or a partial object)
export function normalize(raw) {
    const r = raw && typeof raw === 'object' && !Array.isArray(raw) ? raw : {};
    const d = DEFAULTS;
    let layouts = Array.isArray(r.layouts) ? LAYOUT_IDS.filter(id => r.layouts.includes(id)) : [];
    if (!layouts.length)
        layouts = [...d.layouts];
    return {
        number_row: bool(r.number_row, d.number_row),
        symbol_hints: bool(r.symbol_hints, d.symbol_hints),
        key_style: choice(r.key_style, ['tiles', 'flat'], d.key_style),
        technician: bool(r.technician, d.technician),
        layouts,
        height: percent(r.height, d.height, PERCENT_RANGES.height),
        dock_width: percent(r.dock_width, d.dock_width, PERCENT_RANGES.dock_width),
        float_height: percent(r.float_height, d.float_height, PERCENT_RANGES.float_height),
        float_width: percent(r.float_width, d.float_width, PERCENT_RANGES.float_width),
        minimal: bool(r.minimal, d.minimal),
        lift_window: bool(r.lift_window, d.lift_window),
        monitor: typeof r.monitor === 'string' && r.monitor.length < 64 ? r.monitor : d.monitor,
        edge_swipe: bool(r.edge_swipe, d.edge_swipe),
        lock_screen: bool(r.lock_screen, d.lock_screen),
        glide: bool(r.glide, d.glide),
        suggestions: bool(r.suggestions, d.suggestions),
        autocorrect: bool(r.autocorrect, d.autocorrect),
        auto_caps: bool(r.auto_caps, d.auto_caps),
        preview: bool(r.preview, d.preview),
        long_press: choice(r.long_press, Object.keys(LONG_PRESS_MS), d.long_press),
        space_cursor: bool(r.space_cursor, d.space_cursor),
        backspace_words: bool(r.backspace_words, d.backspace_words),
        snippets: normalizeSnippets(r.snippets),
    };
}
