// Unit tests for assets/osk_extension/model.js, settings.js, panel.js, pc.js, snippets.js, glide.js and typing.js.
// Run: gjs -m tools/osk-test/unit.js
import GLib from 'gi://GLib';
import * as M from '../../assets/osk_extension/model.js';
import * as S from '../../assets/osk_extension/settings.js';
import * as Glide from '../../assets/osk_extension/glide.js';
import * as Pc from '../../assets/osk_extension/pc.js';
import * as Panel from '../../assets/osk_extension/panel.js';
import * as Snip from '../../assets/osk_extension/snippets.js';
import * as Typing from '../../assets/osk_extension/typing.js';

let failed = 0, passed = 0;
function check(name, cond, detail = '') {
    if (cond) {
        passed++;
    } else {
        failed++;
        print(`FAIL ${name} ${detail}`);
    }
}
const eq = (name, a, b) => check(name, JSON.stringify(a) === JSON.stringify(b), `got ${JSON.stringify(a)} want ${JSON.stringify(b)}`);

// ---- pages exist and are well formed ----
const purposes = ['normal', 'email', 'url', 'number', 'phone', 'digits', 'date', 'password'];
const pageNames = ['letters', 'symbols1', 'symbols2', 'numpad', 'number', 'phone', 'phone_symbols', 'pin', 'datetime'];
for (const id of M.LAYOUT_IDS) {
    for (const pn of pageNames) {
        for (const purpose of purposes) {
            const page = M.getPage(id, pn, purpose);
            check(`${id}/${pn}/${purpose} has rows`, page.rows.length >= 3);
            for (const [w, h] of [[1260, 260], [780, 360], [480, 280], [1900, 400]]) {
                const g = M.layoutPage(page, w, h);
                // Every key inside the area, positive size, no overlaps within a row
                for (const k of g.keys) {
                    check(`${id}/${pn} key in area`, k.x >= -0.01 && k.x + k.w <= w + 0.01 && k.y >= -0.01 && k.y + k.h <= h + 0.01,
                        `${k.key.text ?? k.key.type} ${k.x},${k.y} ${k.w}x${k.h} in ${w}x${h}`);
                    check(`${id}/${pn} key size`, k.w > 4 && k.h > 4);
                }
                // Hit boxes tile each row with no gaps: probing a grid always finds a key
                for (let y = 1; y < h; y += h / 23) {
                    for (let x = 0; x < w; x += w / 37) {
                        const k = M.hitTest(g, x, y);
                        check(`${id}/${pn} hit ${x | 0},${y | 0}`, !!k);
                    }
                }
                // A tap on the middle of a key's drawn box hits that key
                for (const k of g.keys) {
                    const hit = M.hitTest(g, k.x + k.w / 2, k.y + k.h / 2);
                    check(`${id}/${pn} centre hits own key`, hit === k, `${k.key.text ?? k.key.type}`);
                }
            }
        }
    }
}

// ---- letters page content ----
const en = M.getPage('en', 'letters');
eq('en number row', en.rows[0].keys.map(k => k.text).join(''), '1234567890');
eq('en row1', en.rows[1].keys.map(k => k.text).join(''), 'qwertyuiop');
const de = M.getPage('de', 'letters');
eq('de row1', de.rows[1].keys.map(k => k.text).join(''), 'qwertzuiopü');
eq('de row2', de.rows[2].keys.map(k => k.text).join(''), 'asdfghjklöä');
eq('de row3 letters', de.rows[3].keys.filter(k => k.type === 'char').map(k => k.text).join(''), 'yxcvbnm');
check('en e accents', en.rows[1].keys[2].alts.includes('é'));
check('de a accents exclude ä (own key)', !de.rows[2].keys[0].alts.includes('ä'));
check('email page has @', M.getPage('en', 'letters', 'email').rows[4].keys.some(k => k.text === '@'));
check('url page has .com', M.getPage('en', 'letters', 'url').rows[4].keys.some(k => k.text === '.com'));
check('de url page has .de', M.getPage('de', 'letters', 'url').rows[4].keys.some(k => k.text === '.de'));
check('one layout: no globe', !M.getPage('en', 'letters', 'normal', 1).rows[4].keys.some(k => k.type === 'globe'));
check('two layouts: globe', M.getPage('en', 'letters', 'normal', 2).rows[4].keys.some(k => k.type === 'globe'));
check('de symbols currency €', M.getPage('de', 'symbols1').rows[1].keys.some(k => k.text === '€'));
check('en symbols currency $', M.getPage('en', 'symbols1').rows[1].keys.some(k => k.text === '$'));

// ---- purposes ----
eq('purpose number', M.basePageFor('number'), 'number');
eq('purpose phone', M.basePageFor('phone'), 'phone');
eq('purpose digits', M.basePageFor('digits'), 'pin');
eq('purpose date', M.basePageFor('date'), 'datetime');
eq('purpose email', M.basePageFor('email'), 'letters');

// ---- geometry details ----
{
    const g = M.layoutPage(en, 1000, 250);
    const row2 = g.keys.filter(k => k.row === 2);
    // home row (9 keys) is centred: equal margins left and right
    const left = row2[0].x, right = 1000 - (row2.at(-1).x + row2.at(-1).w);
    check('home row centred', Math.abs(left - right) < 0.5, `${left} vs ${right}`);
    check('home row edge key hit reaches edge', M.hitTest(g, 1, row2[0].y + 5) === row2[0]);
    // very wide area: page width capped by the unit aspect
    const wide = M.layoutPage(en, 4000, 250);
    check('wide page capped', wide.pageW < 4000 && wide.pageX > 0);
    check('wide: tap far left still hits a key', !!M.hitTest(wide, 2, 100));
}

// ---- shift state machine ----
{
    const st = new M.KeyboardState(['en', 'de'], 'en');
    const q = {type: 'char', text: 'q'};
    const ss = {type: 'char', text: 'ß'};
    eq('lower by default', st.textFor(q), 'q');
    st.shiftDown(0); st.shiftUp();
    eq('shift once', st.shift, 'once');
    eq('upper once', st.textFor(q), 'Q');
    st.afterChar();
    eq('back to off after a char', st.shift, 'off');
    st.shiftDown(1000); st.shiftUp(); st.shiftDown(1200); st.shiftUp();
    eq('double tap locks', st.shift, 'locked');
    st.afterChar(); st.afterChar();
    eq('caps stays', st.shift, 'locked');
    st.shiftDown(5000); st.shiftUp();
    eq('tap unlocks', st.shift, 'off');
    st.shiftDown(9000); st.shiftUp(); st.shiftDown(9900); st.shiftUp();
    eq('slow second tap cancels', st.shift, 'off');
    // chord: hold shift, type two letters, release
    st.shiftDown(20000);
    eq('chord upper', st.textFor(q), 'Q');
    st.afterChar();
    eq('chord keeps shift while held', st.shift, 'once');
    st.afterChar();
    st.shiftUp();
    eq('chord releases', st.shift, 'off');
    st.shiftDown(30000); st.shiftUp();
    eq('sharp s upper', st.textFor(ss), 'ẞ');
    eq('accents upper', st.altsFor({type: 'char', text: 'e', alts: ['é', 'è']}), ['É', 'È']);
    st.setPage('symbols1');
    eq('symbols not shifted', st.textFor({type: 'char', text: '@'}), '@');
    eq('page leaves shift', st.shift, 'off');
    eq('next layout', st.nextLayout(), 'de');
    eq('wraps', st.nextLayout(), 'en');
    st.setPurpose('number');
    eq('number purpose page', st.page, 'number');
    st.setPage('letters');
    st.reset();
    eq('reset goes to purpose page', st.page, 'number');
    const bad = new M.KeyboardState(['xx'], 'yy');
    eq('unknown layouts fall back', bad.layoutId, 'en');
}

// ---- automatic capitals in the shift state machine ----
{
    const st = new M.KeyboardState(['en'], 'en');
    const q = {type: 'char', text: 'q'};
    eq('auto shift on', [st.setAutoShift(true), st.shift, st.autoShift], [true, 'once', true]);
    eq('auto shift types a capital', st.textFor(q), 'Q');
    eq('auto shift on again: no change', st.setAutoShift(true), false);
    st.afterChar();
    eq('auto shift used up', [st.shift, st.autoShift], ['off', false]);
    st.setAutoShift(true);
    eq('auto shift off', [st.setAutoShift(false), st.shift], [true, 'off']);
    st.shiftDown(0); st.shiftUp();
    eq('user shift is not auto', [st.shift, st.autoShift], ['once', false]);
    eq('auto off leaves the user shift', [st.setAutoShift(false), st.shift], [false, 'once']);
    st.afterChar();
    st.setAutoShift(true);
    st.shiftDown(1000); st.shiftUp();
    eq('a tap turns the auto capital off', [st.shift, st.autoDeclined], ['off', true]);
    eq('declined: not again for this text', [st.setAutoShift(true), st.shift], [false, 'off']);
    st.shiftDown(1200); st.shiftUp();
    eq('a second tap right after locks', st.shift, 'locked');
    st.shiftDown(5000); st.shiftUp();
    st.setAutoShift(false);
    eq('the text changed: auto again', [st.setAutoShift(true), st.shift], [true, 'once']);
    st.shiftDown(9000); st.shiftUp();
    st.shiftDown(9900); st.shiftUp();
    eq('a slow second tap: shift once', st.shift, 'once');
    st.afterChar();
    st.setPage('symbols1');
    eq('no auto shift on the symbols', [st.setAutoShift(true), st.shift], [false, 'off']);
    st.setPage('letters');
    st.shiftDown(10000);
    eq('no auto shift while shift is held', st.setAutoShift(true), false);
    st.shiftUp();
    st.setAutoShift(true);
    st.setPage('symbols1');
    eq('leaving the letters drops the auto capital', [st.shift, st.autoShift], ['off', false]);
}

// ---- settings (settings.js) ----
{
    eq('defaults from nothing', S.normalize(null), {...S.DEFAULTS, layouts: ['en', 'de']});
    eq('defaults from garbage', S.normalize([1, 2]), S.normalize({}));
    const n = S.normalize({height: 999, float_width: 10, number_row: 'yes', key_style: 'round', long_press: 'long',
        layouts: ['de', 'xx'], monitor: 'DP-3', glide: false, unknown: 1});
    eq('height clamped', n.height, 150);
    eq('float width clamped', n.float_width, 60);
    eq('bad bool is the default', n.number_row, false);
    eq('bad choice is the default', n.key_style, 'tiles');
    eq('good choice kept', n.long_press, 'long');
    eq('unknown layouts dropped', n.layouts, ['de']);
    eq('no layouts left: both', S.normalize({layouts: ['xx']}).layouts, ['en', 'de']);
    eq('monitor kept', n.monitor, 'DP-3');
    eq('glide off kept', n.glide, false);
    check('unknown keys dropped', !('unknown' in n));
    eq('every long-press delay has a time', Object.keys(S.LONG_PRESS_MS).sort(), ['long', 'medium', 'short']);
    eq('typing aids on by default', [S.DEFAULTS.suggestions, S.DEFAULTS.autocorrect, S.DEFAULTS.auto_caps], [true, true, true]);
    eq('typing aid off kept', S.normalize({autocorrect: false, auto_caps: 1}).autocorrect, false);
    eq('typing aid bad value', S.normalize({auto_caps: 1}).auto_caps, true);
    eq('no snippets by default', S.normalize({}).snippets, []);
    eq('snippets normalized', S.normalize({snippets: [{text: 'ls'}, 3]}).snippets, [{name: '', text: 'ls', enter: false}]);
}

// ---- settings panel (panel.js) ----
{
    const cfg = S.normalize({});
    const items = Panel.settingsItems(cfg, {locked: false});
    const by = id => items.find(i => i.id === id);
    check('panel: every item has a title', items.every(i => i.title));
    check('panel: sizes and choices show their value', items.filter(i => ['percent', 'style', 'cycle'].includes(i.kind)).every(i => i.value));
    eq('panel: ids unique', new Set(items.map(i => i.id)).size, items.length);
    check('panel: every flag is a real setting', items.filter(i => i.key).every(i => i.key in S.DEFAULTS));
    eq('panel: keep open, then the docked sizes', items.slice(0, 3).map(i => i.id), ['lock', 'height', 'dock_width']);
    eq('panel: floating sizes when floating', Panel.settingsItems(cfg, {floating: true}).slice(1, 3).map(i => i.id),
        ['float_height', 'float_width']);
    check('panel: no toolbar keys without minimal mode', !items.some(i => i.kind === 'action'));
    eq('panel: minimal mode has the toolbar keys', Panel.settingsItems({...cfg, snippets: [{text: 'x'}]},
        {minimal: true, snippets: true}).filter(i => i.kind === 'action').map(i => i.id), ['hide', 'float', 'tech', 'snippets']);
    eq('panel: floating minimal: dock, no technician', Panel.settingsItems(cfg, {minimal: true, floating: true})
        .filter(i => i.kind === 'action').map(i => [i.id, i.title]), [['hide', 'Hide'], ['float', 'Dock']]);
    eq('panel: action', Panel.applySetting(cfg, {id: 'hide', kind: 'action'}), {action: 'hide'});
    const dw = Panel.settingsItems({...cfg, dock_width: 95}).find(i => i.id === 'dock_width');
    eq('docked width stops at 100', Panel.applySetting({...cfg, dock_width: 100}, dw, 'inc'), null);
    eq('docked width +', Panel.applySetting({...cfg, dock_width: 95}, dw, 'inc'), {key: 'dock_width', value: 100});
    check('docked width at 100 is the max', Panel.settingsItems(cfg).find(i => i.id === 'dock_width').max);
    eq('docked width clamped', S.normalize({dock_width: 130}).dock_width, 100);
    eq('floating height clamped', S.normalize({float_height: 20}).float_height, 60);
    eq('minimal off by default', S.DEFAULTS.minimal, false);
    const minimalPage = M.getPage('en', 'letters', 'normal', 2, {settingsKey: true});
    check('minimal: settings key instead of the globe', minimalPage.rows.at(-1).keys.some(k => k.type === 'settings') &&
        !minimalPage.rows.at(-1).keys.some(k => k.type === 'globe'));
    check('minimal: settings key with one language too',
        M.getPage('en', 'letters', 'normal', 1, {settingsKey: true}).rows.at(-1).keys.some(k => k.type === 'settings'));
    check('not minimal: globe', M.getPage('en', 'letters', 'normal', 2, {}).rows.at(-1).keys.some(k => k.type === 'globe'));
    const narrow = M.layoutPage(M.getPage('en', 'letters'), 1200, 240, {keysWidth: 600});
    check('key width: keys centered in the narrower width', narrow.pageW <= 600 && Math.abs(narrow.pageX - (1200 - narrow.pageW) / 2) < 1);
    const h = by('height');
    eq('size reset from 135', Panel.applySetting({...cfg, height: 135}, h, 'tap'), {key: 'height', value: 100});
    eq('size at 100: reset does nothing', Panel.applySetting(cfg, h, 'tap'), null);
    eq('size +', Panel.applySetting(cfg, h, 'inc'), {key: 'height', value: 105});
    eq('size − from 103 snaps to 100', Panel.applySetting({...cfg, height: 103}, h, 'dec'), {key: 'height', value: 100});
    eq('size + from 103 snaps to 105', Panel.applySetting({...cfg, height: 103}, h, 'inc'), {key: 'height', value: 105});
    eq('size − stops at 60', Panel.applySetting({...cfg, height: 60}, h, 'dec'), null);
    eq('size + stops at 150', Panel.applySetting({...cfg, height: 150}, h, 'inc'), null);
    check('size not at 100 is highlighted', Panel.settingsItems({...cfg, height: 90}).find(i => i.id === 'height').on);
    eq('flag toggles', Panel.applySetting(cfg, by('glide')), {key: 'glide', value: false});
    eq('key style toggles', Panel.applySetting(cfg, by('key_style')), {key: 'key_style', value: 'flat'});
    eq('long press cycles', Panel.applySetting(cfg, by('long_press')), {key: 'long_press', value: 'long'});
    eq('long press wraps', Panel.applySetting({...cfg, long_press: 'long'}, by('long_press')), {key: 'long_press', value: 'short'});
    eq('lock toggles', Panel.applySetting(cfg, by('lock'), 'tap', {locked: true}), {lock: false});
    eq('language off', Panel.applySetting(cfg, by('lang-en')), {key: 'layouts', value: ['de']});
    const one = {...cfg, layouts: ['de']};
    const deOnly = Panel.settingsItems(one).find(i => i.id === 'lang-de');
    check('last language is off-limits', deOnly.off);
    eq('last language stays', Panel.applySetting(one, deOnly), null);
    eq('language on keeps order', Panel.applySetting(one, Panel.settingsItems(one).find(i => i.id === 'lang-en')),
        {key: 'layouts', value: ['en', 'de']});
    for (const [cols, rows] of [[2, 3], [3, 3], [4, 4], [3, 1]]) {
        const pages = Panel.settingsPages(items, cols, rows, {suit: true});
        const shown = pages.flatMap(p => p.rows.slice(0, -1).flatMap(r => r.keys))
            .filter(k => k.type === 'setting' && k.act === 'tap').map(k => k.item.id);
        eq(`panel ${cols}x${rows}: every item once`, shown, items.map(i => i.id));
        check(`panel ${cols}x${rows}: nav row`, pages.every(p => p.rows.at(-1).keys[0].act === 'back' &&
            p.rows.at(-1).keys.at(-1).act === 'suit'));
        for (const p of pages) {
            const g = M.layoutPage(p, 900, 300);
            check(`panel ${cols}x${rows} lays out`, g.keys.every(k => k.w > 0 && k.h > 0));
        }
    }
    check('no SUIT key without SUIT', !Panel.settingsPages(items, 3, 3).some(p => p.rows.at(-1).keys.some(k => k.act === 'suit')));
    check('signature follows values', Panel.itemsSignature(items) !==
        Panel.itemsSignature(Panel.settingsItems({...cfg, glide: false})));
}

// ---- snippets (snippets.js) ----
{
    const n = Snip.normalizeSnippets;
    eq('snippets from garbage', n('x'), []);
    // the same cases as the Rust test keyboard_snippets_normalize
    eq('snippets cleaned', n([{text: 'ls -la', enter: true}, {name: 'x'}, {text: '  '}, 5,
        {name: ' Wi-Fi\n', text: 'nmcli\tdev\r\n', enter: 'yes'}]),
    [{name: '', text: 'ls -la', enter: true}, {name: 'Wi-Fi', text: 'nmclidev', enter: false}]);
    const long = 'é'.repeat(2000);
    const one = n([{name: long, text: long}])[0];
    eq('snippet name cut', [...one.name].length, Snip.MAX_NAME);
    eq('snippet text cut', [...one.text].length, Snip.MAX_TEXT);
    eq('snippet emoji cut by characters', [...n([{text: '😀'.repeat(1200)}])[0].text].length, Snip.MAX_TEXT);
    eq('snippets capped', n(Array.from({length: 60}, (_, i) => ({text: `t${i}`}))).length, Snip.MAX_SNIPPETS);

    const list = n(Array.from({length: 20}, (_, i) => ({name: i % 2 ? '' : `N${i}`, text: `text ${i}`, enter: i === 0})));
    const pages = Snip.snippetPages(list, 4, 4);
    eq('snippet pages', pages.length, 2);
    eq('snippet page rows', pages.map(p => p.rows.length), [5, 5]);
    eq('snippet page 1 tiles', pages[0].rows.slice(0, 4).flatMap(r => r.keys).map(k => k.index), [...Array(16).keys()]);
    eq('snippet page 2 tiles then gaps', pages[1].rows.slice(0, 4).flatMap(r => r.keys).map(k => k.type),
        [...Array(4).fill('snippet'), ...Array(12).fill('blank')]);
    eq('snippet tile with a name', [pages[0].rows[0].keys[0].title, pages[0].rows[0].keys[0].detail], ['N0', 'text 0']);
    eq('snippet tile without one', [pages[0].rows[0].keys[1].title, pages[0].rows[0].keys[1].detail], ['text 1', '']);
    eq('snippet tile keeps its snippet', pages[0].rows[0].keys[0].snippet, list[0]);
    const nav = pages[0].rows[4].keys;
    eq('snippet nav row', nav.map(k => k.type), ['snipback', 'snipnav', 'blank', 'snipnav']);
    eq('snippet nav first page', [nav[1].off, nav[2].label, nav[3].off], [true, '1 / 2', false]);
    eq('snippet nav last page', [pages[1].rows[4].keys[1].off, pages[1].rows[4].keys[3].off], [false, true]);
    eq('snippet one page: no arrows', Snip.snippetPages(list.slice(0, 3), 4, 4)[0].rows[4].keys.map(k => k.type), ['snipback', 'blank']);
    eq('snippet columns', [600, 1000, 1900, 4000].map(Snip.snippetColumns), [2, 3, 4, 4]);
    const g = M.layoutPage(pages[0], 1900, 400);
    const row0 = g.keys.filter(k => k.row === 0);
    check('snippet tiles use the whole width', row0[0].x < 10 && row0[3].x + row0[3].w > 1890, `${row0[0].x} ${row0[3].x + row0[3].w}`);
    check('snippet tiles equal', Math.abs(row0[0].w - row0[3].w) < 0.01);
}

// ---- number row and hints ----
{
    const full = M.getPage('en', 'letters', 'normal', 2);
    const four = M.getPage('en', 'letters', 'normal', 2, {numberRow: false});
    eq('number row: 5 rows', full.rows.length, 5);
    eq('no number row: 4 rows', four.rows.length, 4);
    eq('letter row index', [full.letterRow, four.letterRow], [1, 0]);
    const q = four.rows[0].keys[0], e = four.rows[0].keys[2];
    eq('q hints 1', [q.text, q.hint, q.alts[0]], ['q', '1', '1']);
    eq('e: digit first, then accents', [e.alts[0], e.alts[1]], ['3', 'è']);
    check('no symbol hints by default', four.rows[1].keys.every(k => !k.hint));
    check('number row page: no hints', full.rows[1].keys.every(k => !k.hint));
    const sym = M.getPage('en', 'letters', 'normal', 2, {numberRow: false, hints: true});
    eq('symbol hints row 2', sym.rows[1].keys.map(k => k.hint).join(''), '@#$_&-+()');
    eq('symbol hints row 3', sym.rows[2].keys.filter(k => k.type === 'char').map(k => k.hint).join(''), '*"\':;!?');
    const de = M.getPage('de', 'letters', 'normal', 2, {numberRow: false, hints: true});
    eq('de: ü has no digit', de.rows[0].keys[10].hint, undefined);
    eq('de: euro hint on d', de.rows[1].keys[2].hint, '€');
    check('pages cached per options', M.getPage('en', 'letters', 'normal', 2, {numberRow: false}) === four && four !== full);
    const st = new M.KeyboardState(['en', 'de'], 'en', {numberRow: false});
    eq('state uses its page options', st.currentPage().rows.length, 4);
    const pw = M.getPage('en', 'letters', 'password', 2, {numberRow: false});
    eq('password fields keep the number row', [pw.rows.length, pw.letterRow], [5, 1]);
    check('password: no digit hints', pw.rows[1].keys.every(k => !k.hint));
    eq('password: normal bottom row', pw.rows[4].keys.map(k => k.text ?? k.type).join(' '), four.rows[3].keys.map(k => k.text ?? k.type).join(' '));
    check('hasNumberRow', M.hasNumberRow('password', {numberRow: false}) && !M.hasNumberRow('normal', {numberRow: false}) && M.hasNumberRow('email', {}));
    st.setPurpose('password');
    eq('state: password page', st.currentPage().rows.length, 5);
    st.setPurpose('normal');
    st.shift = 'once';
    eq('shifted alts keep the digit', st.altsFor(q), ['1']);
    // swipe typing sees the same letter positions with and without the number row
    const k5 = Glide.keysFromGeometry(M.layoutPage(full, 1000, 500));
    const k4 = Glide.keysFromGeometry(M.layoutPage(four, 1000, 400));
    const pos = ks => ks.map(k => `${k.ch}:${k.x.toFixed(3)},${k.y.toFixed(3)}`).join(' ');
    eq('letters at the same key units', pos(k4), pos(k5));
}

// ---- swipe typing (glide.js) ----
{
    const lex = new Glide.Lexicon('the\t222\nhello\t150\nhelp\t160\nhell\t140\nworld\t170\nword\t165\nStraße\t120\ndamn\t100\to\n');
    eq('lexicon size', lex.size, 8);
    eq('lexicon words', [lex.word(0), lex.word(1), lex.word(6)], ['the', 'hello', 'Straße']);
    eq('lexicon freq', [lex.freq[0], lex.freq[7]], [222, 100]);
    eq('lexicon rude flag', [lex.rude[0], lex.rude[7]], [0, 1]);
    const added = lex.add('glimbo', 90);
    eq('lexicon add', [added, lex.word(added), lex.size], [8, 'glimbo', 9]);

    const keys = Glide.keysFromGeometry(M.layoutPage(M.getPage('en', 'letters', 'normal', 1), 1000, 500));
    eq('letter keys', keys.map(k => k.ch).sort().join(''), 'abcdefghijklmnopqrstuvwxyz');
    const at = Object.fromEntries(keys.map(k => [k.ch, k]));
    check('key units', Math.abs(at.w.x - at.q.x - 1) < 0.01 && Math.abs(at.a.y - at.q.y - 1) < 0.01,
        `q ${at.q.x},${at.q.y} w ${at.w.x} a ${at.a.y}`);
    // a finger along the key centers of a word
    const path = word => {
        const pts = [];
        const cs = [...word].map(ch => at[{ß: 's'}[ch] ?? ch]);
        cs.forEach((a, i) => {
            const b = cs[i + 1] ?? a;
            for (let t = 0; t < (cs[i + 1] ? 1 : 0.01); t += 0.1)
                pts.push(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        });
        return pts;
    };
    const dec = new Glide.Decoder(new Glide.Lexicon('the\t222\nhello\t150\nhelp\t160\nhell\t140\nworld\t170\nword\t165\nStraße\t120\ndamn\t100\to\n'), keys);
    check('decoder ready', dec.ready);
    const top = (pts, o = {}) => dec.decode(pts, {max: 3, ...o}).map(r => r.word);
    eq('decode hello', top(path('hello'))[0], 'hello');
    eq('decode world', top(path('world'))[0], 'world');
    eq('decode word', top(path('word'))[0], 'word');
    eq('decode the', top(path('the'))[0], 'the');
    eq('decode ß word', top(path('straße'))[0], 'Straße');
    eq('too short: nothing', top([at.h.x, at.h.y]), []);
    check('alternatives', top(path('hello')).length >= 2, JSON.stringify(top(path('hello'))));
    // of two spellings on the same keys, the one picked often wins over the likelier one
    const same = new Glide.Decoder(new Glide.Lexicon("were\t200\nwe're\t170\n"), keys);
    const sameTop = o => same.decode(path('were'), {max: 2, ...o}).map(r => r.word);
    eq('likelier spelling first', sameTop()[0], 'were');
    eq('picked spelling first', sameTop({userCounts: new Map([["we're", 5]])})[0], "we're");
    // the step-by-step decoder gives the same words
    const steps = dec.decodeSteps(path('world'), {max: 3});
    let r, n = 0;
    do {
        r = steps.next();
        n++;
    } while (!r.done);
    eq('decodeSteps = decode', r.value.map(x => x.word), top(path('world')));
    check('decodeSteps yields', n > 1, `${n} steps`);
    // lookups: exact spelling, or any case
    eq('lookup', dec.lex.word(dec.lookup('hello')), 'hello');
    eq('lookup any case', dec.lex.word(dec.lookup('STRASSE'.replace('SS', 'ß'))), 'Straße');
    eq('lookup exact case', dec.lookup('straße', true), -1);
    eq('lookup unknown', dec.lookup('glimbo'), -1);
    // words of the user's own become swipeable
    eq('unknown before', top(path('glimbo'))[0] === 'glimbo', false);
    const w = dec.addWord('glimbo');
    check('addWord', w >= 0 && dec.lex.word(w) === 'glimbo');
    eq('addWord again', dec.addWord('glimbo'), w);
    eq('learned word decodes', top(path('glimbo'))[0], 'glimbo');
    eq('no letters, no word', dec.addWord('1234'), -1);
    // a deferred decoder decodes nothing until it is built
    const later = new Glide.Decoder(new Glide.Lexicon('hello\t150\n'), keys, {deferred: true});
    eq('deferred not ready', [later.ready, later.decode(path('hello'))], [false, []]);
    Glide.drain(later.build());
    eq('deferred built', later.decode(path('hello'))[0]?.word, 'hello');

    // word pairs
    const ctx = new Glide.Context('#\t1000\t100\nthe\t60\nworld\t10\nword\t10\n><s>\tthe 30\n>the\tworld 8\n');
    check('pair seen', ctx.score('the', 'world') > 1, `${ctx.score('the', 'world')}`);
    check('pair not seen', ctx.score('the', 'word') < 0, `${ctx.score('the', 'word')}`);
    check('sentence start', ctx.score('', 'the') > 0, `${ctx.score('', 'the')}`);
    eq('unknown previous word', ctx.score('zzz', 'the'), 0);
    eq('no previous word', ctx.score(null, 'the'), 0);
    check('any case', ctx.score('The', 'World') === ctx.score('the', 'world'));
    // a pair never seen costs a common word as much as a rare one
    eq('unseen pairs cost the same', ctx.score('the', 'word'), ctx.score('the', 'zzz'));
    check('knows what follows', ctx.known('the') && ctx.known('') && !ctx.known('zzz') && !ctx.known(null));
    dec.context = ctx;
    eq('context picks', top(path('world'), {prev: 'the'})[0], 'world');

    // resampling: evenly spaced points, ends kept
    const rs = Glide.resample([0, 0, 1, 0, 1, 1], 0.25);
    eq('resample ends', [rs[0], rs[1], rs[rs.length - 2], rs[rs.length - 1]], [0, 0, 1, 1]);
    eq('resample count', rs.length / 2, 9);

    // the real word lists load and decode
    const DICT = GLib.build_filenamev([GLib.path_get_dirname(GLib.filename_from_uri(import.meta.url)[0]), '..', '..', 'assets', 'osk_extension', 'dict']);
    const read = f => new TextDecoder().decode(GLib.file_get_contents(GLib.build_filenamev([DICT, f]))[1]);
    for (const [lang, words] of [['en', ['hello', 'keyboard', 'because', 'something']], ['de', ['schön', 'straße', 'heute', 'müde']]]) {
        const lk = Glide.keysFromGeometry(M.layoutPage(M.getPage(lang, 'letters', 'normal', 1), 1000, 500));
        const la = Object.fromEntries(lk.map(k => [k.ch, k]));
        const lp = word => {
            const cs = [...word].map(ch => la[{ß: 's'}[ch] ?? ch]);
            const pts = [];
            cs.forEach((a, i) => {
                const b = cs[i + 1] ?? a;
                for (let t = 0; t < (cs[i + 1] ? 1 : 0.01); t += 0.1)
                    pts.push(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            });
            return pts;
        };
        const d = new Glide.Decoder(new Glide.Lexicon(read(`${lang}.txt`)), lk);
        d.context = new Glide.Context(read(`${lang}-ctx.txt`));
        check(`${lang} dictionary size`, d.lex.size > 100000, `${d.lex.size}`);
        for (const word of words)
            eq(`${lang} decodes ${word}`, d.decode(lp(word), {max: 1})[0]?.word.toLowerCase(), word);
    }
}

// ---- technician mode (pc.js) ----
{
    for (const km of Pc.KEYMAPS) {
        const page = Pc.pcPage(km);
        eq(`pc ${km} rows`, page.rows.length, 6);
        const keys = page.rows.flatMap(r => r.keys);
        // Every row is 15 units wide (the space bar fills its row)
        page.rows.forEach((row, i) => {
            const fixed = row.keys.reduce((a, k) => a + (k.w === 'fill' ? 0 : k.w ?? 1), 0);
            const fills = row.keys.filter(k => k.w === 'fill').length;
            check(`pc ${km} row ${i} width`, fills ? fixed <= 15 - 3 : Math.abs(fixed - 15) < 1e-9, `${fixed} + ${fills} fill`);
        });
        // Real key codes, each once; only Fn has none
        const codes = keys.map(k => k.code).filter(c => c !== null);
        eq(`pc ${km} codes unique`, codes.length, new Set(codes).size);
        check(`pc ${km} codes valid`, codes.every(c => Number.isInteger(c) && c > 0 && c < 256));
        eq(`pc ${km} only Fn without a code`, keys.filter(k => k.code === null).map(k => k.mod), ['fn']);
        for (const k of keys)
            check(`pc ${km} ${k.name} shows something`, !!(k.legend || k.icon || k.label !== undefined));
        // The function key row is lower; keys stay in the area and tile it
        for (const [w, h] of [[1900, 420], [1260, 360], [740, 300]]) {
            const g = M.layoutPage(page, w, h);
            const esc = g.keys.find(k => k.key.name === 'ESC');
            const a = g.keys.find(k => k.key.name === 'A');
            check(`pc ${km} F row lower ${w}`, Math.abs((esc.h + g.gapY) / (a.h + g.gapY) - 0.8) < 0.01);
            check(`pc ${km} in area ${w}`, g.keys.every(k => k.x >= -0.01 && k.x + k.w <= w + 0.01 && k.y >= -0.01 && k.y + k.h <= h + 0.01));
            let holes = 0;
            for (let y = 1; y < h; y += h / 29) {
                for (let x = 0; x < w; x += w / 41) {
                    if (!M.hitTest(g, x, y))
                        holes++;
                }
            }
            eq(`pc ${km} hit boxes tile ${w}`, holes, 0);
            const up = g.keys.find(k => k.key.name === 'UP');
            const down = g.keys.find(k => k.key.name === 'DOWN');
            check(`pc ${km} up above down`, Math.abs(up.x - down.x) < 1 && up.y < down.y);
        }
    }
    eq('pc keymap us', Pc.keymapFor('us'), 'us');
    eq('pc keymap de', Pc.keymapFor('de'), 'de');
    eq('pc keymap de variant', Pc.keymapFor('de+nodeadkeys'), 'de');
    eq('pc keymap at', Pc.keymapFor('at'), 'de');
    eq('pc keymap neo', Pc.keymapFor('de+neo'), 'us');
    eq('pc keymap other', Pc.keymapFor('fr'), 'us');
    eq('pc keymap none', Pc.keymapFor(undefined), 'us');
    eq('pc unknown keymap page', Pc.pcPage('xx').keymap, 'us');

    const us = Object.fromEntries(Pc.pcPage('us').rows.flatMap(r => r.keys).map(k => [k.name, k]));
    const de = Object.fromEntries(Pc.pcPage('de').rows.flatMap(r => r.keys).map(k => [k.name, k]));
    const off = {shift: false, caps: false, altgr: false, fn: false};
    eq('pc 1', Pc.labelsFor(us['1'], off), {label: '1', hint: '!', alt: null});
    eq('pc 1 shift', Pc.labelsFor(us['1'], {...off, shift: true}), {label: '!', hint: null, alt: null});
    eq('pc 1 caps', Pc.labelsFor(us['1'], {...off, caps: true}).label, '1');
    eq('pc a', Pc.labelsFor(us.A, off), {label: 'a', hint: null, alt: null});
    eq('pc a caps', Pc.labelsFor(us.A, {...off, caps: true}).label, 'A');
    eq('pc a caps shift', Pc.labelsFor(us.A, {...off, caps: true, shift: true}).label, 'a');
    eq('pc de z', Pc.labelsFor(de.Y, off).label, 'z');
    eq('pc de ü caps', Pc.labelsFor(de.LEFTBRACE, {...off, caps: true}).label, 'Ü');
    eq('pc de ß', Pc.labelsFor(de.MINUS, off), {label: 'ß', hint: '?', alt: '\\'});
    eq('pc de ß caps', Pc.labelsFor(de.MINUS, {...off, caps: true}).label, 'ẞ');
    eq('pc de ß caps shift', Pc.labelsFor(de.MINUS, {...off, caps: true, shift: true}).label, '?');
    eq('pc de q', Pc.labelsFor(de.Q, off), {label: 'q', hint: null, alt: '@'});
    eq('pc de q altgr', Pc.labelsFor(de.Q, {...off, altgr: true}), {label: '@', hint: null, alt: null});
    eq('pc de w altgr', Pc.labelsFor(de.W, {...off, altgr: true}).label, 'w');
    eq('pc left', Pc.labelsFor(us.LEFT, off), {label: '←', hint: 'Home', alt: null});
    eq('pc left fn', Pc.labelsFor(us.LEFT, {...off, fn: true}), {label: 'Home', hint: null, alt: null});
    eq('pc left code', Pc.codeFor(us.LEFT, off), Pc.KEY.LEFT);
    eq('pc left fn code', Pc.codeFor(us.LEFT, {...off, fn: true}), Pc.KEY.HOME);
    eq('pc del fn code', Pc.codeFor(us.DELETE, {...off, fn: true}), Pc.KEY.INSERT);
    eq('pc a fn code', Pc.codeFor(us.A, {...off, fn: true}), Pc.KEY.A);
    eq('pc mod codes order', Pc.modCodes(['shift', 'ctrl', 'fn']), [Pc.KEY.LEFTCTRL, Pc.KEY.LEFTSHIFT]);
    eq('pc mod codes altgr', Pc.modCodes(['altgr', 'alt2']), [Pc.KEY.RIGHTALT]);

    // Sticky modifiers
    const m = new Pc.PcMods();
    m.down('ctrl');
    eq('mods held', m.active(), ['ctrl']);
    eq('mods tap', m.up('ctrl', 1000), null);
    eq('mods latched', m.state, {ctrl: 'latched'});
    m.keyPressed();
    eq('mods spent', m.active(), []);
    m.down('shift'); m.up('shift', 2000); m.down('shift'); m.up('shift', 2200);
    eq('mods double tap locks', m.state, {shift: 'locked'});
    m.keyPressed();
    eq('mods locked stays', m.state, {shift: 'locked'});
    m.down('shift'); m.up('shift', 5000);
    eq('mods tap unlocks', m.state, {});
    m.down('alt'); m.up('alt', 6000); m.down('alt'); m.up('alt', 7000);
    eq('mods slow second tap lets go', m.state, {});
    m.down('alt'); m.keyPressed(); m.keyPressed();
    eq('mods held while typing', m.active(), ['alt']);
    eq('mods held and used: no latch', m.up('alt', 8000), null);
    eq('mods held and used: off', m.active(), []);
    m.down('super'); m.up('super', 9000);
    eq('super latched', m.state, {super: 'latched'});
    m.down('super');
    eq('super twice: alone', m.up('super', 9100), 'alone');
    eq('super alone: off', m.active(), []);
    m.down('ctrl'); m.drop('ctrl');
    eq('mods dropped', [m.active(), m.state], [[], {}]);
    m.down('fn'); m.up('fn', 10000); m.down('shift');
    eq('mods label state', m.labelState(true), {shift: true, caps: true, altgr: false, fn: true});
    m.clear();
    eq('mods clear', m.active(), []);
}

// ---- technician mode: shortcuts (pc.js) ----
{
    const S2 = Pc.SHORTCUTS;
    eq('shortcut priorities unique', [...new Set(S2.map(s => s.prio))].length, S2.length);
    check('shortcut keys known', S2.every(s => ['a', 'c', 'v', 'x', 'z', 'Tab', 'F2', 'F4'].includes(s.key)));
    check('shortcut mods known', S2.every(s => s.mods.every(m => ['ctrl', 'shift', 'alt', 'super'].includes(m))));
    check('shortcut labels say their keys', S2.every(s => s.label.toLowerCase().endsWith(s.key.toLowerCase())));
    const w = S2.map(() => 80);
    eq('shortcuts all fit', Pc.fitShortcuts(w, 10000, 8).every(Boolean), true);
    const three = Pc.fitShortcuts(w, 3 * 80 + 2 * 8, 8);
    eq('shortcuts: the first three', S2.filter((s, i) => three[i]).map(s => s.prio).sort(), [1, 2, 3]);
    eq('shortcuts: none fit', Pc.fitShortcuts(w, 50, 8).some(Boolean), false);
    const wide = S2.map(s => (s.prio === 2 ? 200 : 80));
    const gap = Pc.fitShortcuts(wide, 80 + 8 + 80, 8);
    eq('shortcuts: a narrow one takes the gap of a wide one', S2.filter((s, i) => gap[i]).map(s => s.prio).sort(), [1, 3]);

}

// ---- typing aids (typing.js) ----
{
    const caps = (t, mode = 'sentences') => Typing.capsWanted(t, mode);
    eq('caps: empty field', caps(''), true);
    eq('caps: unknown text', caps(null), false);
    eq('caps: after a full stop and space', caps('Hello. '), true);
    eq('caps: right after the stop', caps('Hello.'), false);
    eq('caps: mid sentence', caps('Hello '), false);
    eq('caps: in a word', caps('Hel'), false);
    eq('caps: question, exclamation', [caps('Why? '), caps('Hey! '), caps('Hm… ')], [true, true, true]);
    eq('caps: new line', [caps('Hello\n'), caps('Hello,\n  ')], [true, true]);
    eq('caps: opening quote after the stop', caps('Fine. "'), true);
    eq('caps: closing quote before the space', caps('He said "no." '), true);
    eq('caps: e.g. and z.B.', [caps('like e.g. '), caps('wie z.B. ')], [false, false]);
    eq('caps: abbreviations', [caps('Dr. '), caps('Mr. '), caps('bzw. ')], [false, false, false]);
    eq('caps: initials', caps('J. '), false);
    eq('caps: a numbered list', caps('1. '), true);
    eq('caps: an ellipsis of stops', caps('well... '), false);
    eq('caps: an address', caps('see example.com '), false);
    eq('caps: words mode', [caps('john ', 'words'), caps('john', 'words'), caps('', 'words')], [true, false, true]);
    eq('caps: off', caps('', 'off'), false);

    eq('word before: a word', Typing.wordBefore('I saw teh'), {word: 'teh', lead: ''});
    eq('word before: after a space', Typing.wordBefore('I saw '), {word: '', lead: ''});
    eq('word before: empty', Typing.wordBefore(''), {word: '', lead: ''});
    eq('word before: bracket and quote', Typing.wordBefore('see ("teh'), {word: 'teh', lead: '("'});
    eq('word before: inner apostrophe', Typing.wordBefore("I don't"), {word: "don't", lead: ''});
    eq('word before: digits are no word', Typing.wordBefore('wifi5g'), null);
    eq('word before: addresses are no word', [Typing.wordBefore('a@b'), Typing.wordBefore('x.com')], [null, null]);
    eq('word before: hashtags and paths', [Typing.wordBefore('#teh'), Typing.wordBefore('/usr/teh')], [null, null]);
    eq('word before: after punctuation', Typing.wordBefore('Hello,'), null);

    eq('case like: small', Typing.caseLike('hello', 'he'), 'hello');
    eq('case like: capital', Typing.caseLike('hello', 'He'), 'Hello');
    eq('case like: capitals', Typing.caseLike('hello', 'HE'), 'HELLO');
    eq('case like: one capital letter', Typing.caseLike('hello', 'H'), 'Hello');
    eq('case like: a noun stays', Typing.caseLike('Haus', 'ha'), 'Haus');
    eq('case like: ß in capitals', Typing.caseLike('straße', 'STR'), 'STRAẞE');
    eq('max distance grows with the word', [1, 2, 3, 4, 5, 7, 12].map(Typing.maxDistance), [0, 0.6, 1, 1.3, 1.7, 2.2, 2.2]);

    // a small word list: the frequent words first
    const words = 'the\t222\nthey\t190\nthere\t185\nI\t196\nI\'m\t180\ndon\'t\t185\nreceive\t137\nhello\t150\n' +
        'help\t160\nhell\t140\nworld\t170\nword\t165\nLondon\t150\nUSA\t150\nus\t180\ncant\t70\ncan\'t\t160\n' +
        'damn\t100\to\nreceived\t130\nrelieve\t90\ntheory\t120\n';
    const lex = new Glide.Lexicon(words);
    const ctx = new Glide.Context('#\t1000\t100\nthe\t60\nworld\t20\nword\t5\nhello\t10\n>hello\tworld 8\n>the\tworld 15\n><s>\thello 9\tthe 30\n');
    const keys = Glide.keysFromGeometry(M.layoutPage(M.getPage('en', 'letters', 'normal', 1), 1000, 500));
    const ix = Typing.buildIndex(lex, ctx, keys);
    check('index ready', ix.ready);
    eq('forms', ix.forms('i').map(i => lex.word(i)), ['I']);
    eq('forms: none', ix.forms('xyz'), []);
    eq('prefix: most frequent first', ix.prefix('the').map(i => lex.word(i)), ['the', 'they', 'there', 'theory']);
    eq('prefix: at most', ix.prefix('he', 2).map(i => lex.word(i)), ['hello', 'help']);
    eq('known: as listed', [ix.known('the'), ix.known('London'), ix.known("don't")], [true, true, true]);
    eq('known: capitalised at a sentence start', ix.known('The'), true);
    eq('known: in capitals', ix.known('HELLO'), true);
    eq('known: a name typed small is not', ix.known('london'), false);
    eq('known: unknown', [ix.known('teh'), ix.known('xyzzy')], [false, false]);
    eq('dict form', [ix.dictForm('london'), ix.dictForm('THE'), ix.dictForm('nope')], ['London', 'the', null]);

    const fix = (w, prev = null) => ix.suggest(w, {prev, autocorrect: true}).correction;
    eq('fix: swapped letters', fix('teh'), 'the');
    eq('fix: capital kept', fix('Teh'), 'The');
    eq('fix: a key next to it', fix('hwllo'), 'hello');
    eq('fix: two letters swapped', fix('recieve'), 'receive');
    eq('fix: missed apostrophe', fix('dont'), "don't");
    eq('fix: i', fix('i'), 'I');
    eq('fix: im', fix('im'), "I'm");
    eq('fix: a name typed small', fix('london'), 'London');
    eq('fix: a rare word with an apostrophe twin', fix('cant'), "can't");
    eq('fix: a known word stays', [fix('the'), fix('help'), fix('hell')], [null, null, null]);
    eq('fix: far from any word', [fix('xyzzy'), fix('qqq')], [null, null]);
    eq('fix: never to an offensive word', fix('dmn'), null);
    eq('fix: kept words stay', ix.suggest('teh', {autocorrect: true, keep: new Set(['teh'])}).correction, null);
    eq('fix: only when asked', ix.suggest('teh', {}).correction, null);
    eq('fix: acronyms not from small letters alone', fix('usa'), null);
    const sug = ix.suggest('hel', {});
    check('suggest: completions', sug.words.includes('hello') && sug.words.includes('help'), JSON.stringify(sug));
    check('suggest: never the typed word', !ix.suggest('help', {}).words.includes('help'));
    eq('suggest: capitalised like the typed word', ix.suggest('Wor', {}).words.slice(0, 2), ['World', 'Word']);
    check('suggest: offensive words not offered', !ix.suggest('da', {}).words.includes('damn'));
    eq('suggest: context first', ix.suggest('wor', {prev: 'the'}).words[0], 'world');
    eq('suggest: at most', ix.suggest('the', {max: 2}).words.length, 2);
    eq('suggest: typo in the strip', ix.suggest('teh', {}).words[0], 'the');

    eq('predict: after a word', ix.predict('hello'), ['world']);
    eq('predict: a sentence start', ix.predict(''), ['the', 'hello']);
    eq('predict: unknown word before', ix.predict('xyzzy'), []);
    eq('predict: unknown context', ix.predict(null), []);
    eq('predict: the user picks count', ix.predict('', {userCounts: new Map([['hello', 30]])})[0], 'hello');

    // Tatoeba's counts lift conversational words: "hello" (count 10 of 60) is likelier than AOSP says
    check('conversational words lifted', ix.freqOf(lex.size - 14) >= 0 && ix.freq[7] >= 150);

    // letter case: the usual spelling from Tatoeba (word, count, Form, per cent in lower case)
    {
        const c = new Glide.Context('#\t1000\t100\nhund\t40\tHund\t0\nleben\t50\tLeben\t29\ntasse\t9\tTasse\t0\nauto\t30\n');
        const id = w => c._id.get(w);
        eq('context: usual spellings', [c.forms.get(id('hund')), c.forms.get(id('leben')), c.forms.get(id('auto'))], ['Hund', 'Leben', undefined]);
        eq('context: per cent in lower case', [c.lower.get(id('hund')), c.lower.get(id('leben')), c.lower.get(id('auto'))], [0, 29, undefined]);
        eq('context: counts with a form', c._count[id('leben')], 50);
        const l = new Glide.Lexicon('hund\t150\nleben\t160\ntasse\t120\niPhone\t110\nhand\t140\n');
        const ci = Typing.buildIndex(l, c, keys);
        const cfix = w => ci.suggest(w, {prev: null, autocorrect: true}).correction;
        eq('case: shown as usually written', ci.word(0), 'Hund');
        eq('case: a noun typed small is fixed', [ci.known('hund'), cfix('hund')], [false, 'Hund']);
        eq('case: capitalised it is known', [ci.known('Hund'), ci.known('HUND')], [true, true]);
        eq('case: often small it stays', [ci.known('leben'), cfix('leben')], [true, null]);
        eq('case: rarely seen it stays', [ci.known('tasse'), cfix('tasse')], [true, null]);
        eq('case: a brand typed small', cfix('iphone'), 'iPhone');
        eq('case: swiped words written as usual', [ci.written('hund'), ci.written('leben'), ci.written('hand')], ['Hund', 'leben', 'hand']);
    }

    // the real word lists
    const DICT = GLib.build_filenamev([GLib.path_get_dirname(GLib.filename_from_uri(import.meta.url)[0]), '..', '..', 'assets', 'osk_extension', 'dict']);
    const read = f => new TextDecoder().decode(GLib.file_get_contents(GLib.build_filenamev([DICT, f]))[1]);
    for (const [lang, cases, preds, firsts] of [
        // [typed, the correction (null: none), the word before]
        ['en', [['teh', 'the', 'I saw'], ['recieve', 'receive', 'I'], ['becuase', 'because', 'it'], ['dont', "don't", 'I'],
            ['wierd', 'weird', 'so'], ['i', 'I', ''], ['helo', 'hello', ''], ['recive', 'receive', 'I'],
            ['autodarts', 'Autodarts', 'the'], ['suitbox', null, 'the'], ['kubectl', null, ''],
            ['chekout', 'checkout', 'the'], ['darts', null, 'play'], ['hello', null, ''], ['thx', null, ''],
            ['iphone', 'iPhone', 'my'], ['eu', 'EU', 'the'], ['united', null, 'the']],
        [['thank', 'you']], [['dartbaord', 'dartboard'], ['darboard', 'dartboard'], ['chekout', 'checkout']]],
        ['de', [['nciht', 'nicht', 'ich'], ['shcon', 'schon', 'ist'], ['fur', 'für', 'danke'], ['uber', 'über', 'ich'],
            ['haus', 'Haus', 'das'], ['strasse', 'Straße', 'die'], ['dnake', 'danke', ''], ['mochte', null, 'ich'],
            ['autodarts', 'Autodarts', 'das'], ['suitbox', null, 'das'], ['ich', null, ''],
            ['darts', 'Darts', 'wir'], ['leg', null, 'ich'], ['lecker', null, 'ist'], ['iss', null, ''], ['sitze', null, 'ich'], ['checkout', 'Checkout', 'den'], ['triple', 'Triple', 'ein'], ['hund', 'Hund', 'einen'], ['auto', 'Auto', 'das'],
            ['leben', null, 'wir'], ['sorgen', null, 'uns'], ['eu', null, 'dass'], ['nein', null, 'ich']],
        [['vielen', 'Dank'], ['guten', 'Tag'], ['guten', 'Abend']], [['dartscheibr', 'Dartscheibe'], ['autdarts', 'Autodarts']]],
    ]) {
        const lexR = new Glide.Lexicon(read(`${lang}.txt`));
        const ctxR = new Glide.Context(read(`${lang}-ctx.txt`));
        const keysR = Glide.keysFromGeometry(M.layoutPage(M.getPage(lang, 'letters', 'normal', 1), 1000, 500));
        const real = Typing.buildIndex(lexR, ctxR, keysR);
        for (const [typed, want, prev] of cases)
            eq(`${lang} autocorrect ${typed}`, real.suggest(typed, {prev: prev.split(' ').at(-1), autocorrect: true}).correction, want);
        for (const [prev, want] of preds)
            check(`${lang} predicts ${want} after ${prev}`, real.predict(prev).includes(want), JSON.stringify(real.predict(prev)));
        for (const [typed, want] of firsts)
            eq(`${lang} strip for ${typed}`, real.suggest(typed, {prev: '', autocorrect: true}).words[0], want);
        check(`${lang} no Tatoeba names predicted`, !real.predict('').some(w => ['Tom', 'Mary', 'Maria'].includes(w)),
            JSON.stringify(real.predict('')));
        const t0 = GLib.get_monotonic_time();
        for (const w of ['definately', 'accommodation', 'Entschuldigugn', 'seperately'])
            real.suggest(w, {prev: 'the', autocorrect: true});
        const ms = (GLib.get_monotonic_time() - t0) / 4000;
        check(`${lang} suggest is quick`, ms < 40, `${ms.toFixed(1)} ms`);
    }
}

print(`${passed} passed, ${failed} failed`);
if (failed)
    imports.system.exit(1);
