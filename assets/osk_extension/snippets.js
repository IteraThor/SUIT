// SUIT keyboard: saved texts and commands ("snippets"), set on SUIT's keyboard page and typed
// with one tap from the toolbar's snippet panel. Pure JavaScript (no GNOME imports) so it runs
// in the unit tests under plain gjs. SUIT keeps the same limits (src/core/desktop.rs).

export const MAX_SNIPPETS = 50;
export const MAX_NAME = 40;     // characters
export const MAX_TEXT = 1000;   // characters

// Control characters (line breaks too): a snippet is one line; Enter after it is its own option
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/gu;

const chars = (s, n) => [...s].slice(0, n).join('');

// The snippets from whatever the settings file held: {name, text, enter} each, text not
// blank. Anything else is left out.
export function normalizeSnippets(raw) {
    if (!Array.isArray(raw))
        return [];
    const out = [];
    for (const item of raw) {
        if (out.length >= MAX_SNIPPETS)
            break;
        if (!item || typeof item !== 'object' || typeof item.text !== 'string')
            continue;
        const text = chars(item.text.replace(CONTROL, ''), MAX_TEXT);
        if (!text.trim())
            continue;
        const name = typeof item.name === 'string' ? chars(item.name.replace(CONTROL, '').trim(), MAX_NAME) : '';
        out.push({name, text, enter: item.enter === true});
    }
    return out;
}

// The panel's pages: `cols` x `rows` tiles each (the last page's gaps stay empty), then a
// row with the way back to the keys and, with more than one page, ◀ n / m ▶.
export function snippetPages(snippets, cols, rows) {
    const per = Math.max(1, cols * rows);
    const count = Math.max(1, Math.ceil(snippets.length / per));
    const pages = [];
    for (let p = 0; p < count; p++) {
        const tiles = snippets.slice(p * per, (p + 1) * per).map((s, i) => ({
            type: 'snippet', index: p * per + i, snippet: s,
            title: s.name || s.text, detail: s.name ? s.text : '',
        }));
        const pageRows = [];
        for (let r = 0; r < rows; r++) {
            const keys = [];
            for (let c = 0; c < cols; c++)
                keys.push(tiles[r * cols + c] ?? {type: 'blank'});
            pageRows.push({keys, fill: true});
        }
        const nav = [{type: 'snipback', icon: 'osk-keyboard', w: 1.5}];
        if (count > 1) {
            nav.push({type: 'snipnav', dir: -1, label: '◀', w: 1, off: p === 0});
            nav.push({type: 'blank', label: `${p + 1} / ${count}`, w: 'fill'});
            nav.push({type: 'snipnav', dir: 1, label: '▶', w: 1, off: p === count - 1});
        } else {
            nav.push({type: 'blank', w: 'fill'});
        }
        pageRows.push({keys: nav});
        // Tiles use the whole width: a unit is a tenth of it whatever the height
        pages.push({name: 'snippets', page: p, count, columns: 10, maxUnitAspect: 100, rows: pageRows});
    }
    return pages;
}

// Tile columns for a key area this wide (px)
export function snippetColumns(width) {
    return Math.max(2, Math.min(4, Math.floor(width / 300)));
}
