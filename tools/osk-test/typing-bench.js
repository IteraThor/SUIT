// Benchmark and tuner for the typing aids (assets/osk_extension/typing.js). Run with gjs:
//
//   gjs -m tools/osk-test/typing-bench.js DATA_DIR [--lang en|de|all] [--split tune|test]
//        [--n 3000] [--params JSON] [--cost JSON] [--fails 15] [--tune]
//
// DATA_DIR holds en.json / de.json from glide-data.py (Tatoeba sentences the word-pair
// counts never saw). For each test word (and the word before it):
//   typos      a typo of it (a key next to the right one, two letters swapped, one left out,
//              one too many, a double letter, no apostrophe or umlaut) that is no word itself:
//              how often a space corrects it to the word (fixed), to another word (wrong), or
//              leaves it (kept); and how often the word is in the strip (strip)
//   unknown    words the lists do not know (the other language's words, technical terms):
//              how often a space changes them (false); the fewer the better
//   complete   the word in the strip after its first 1, 2, 3 letters
//   predict    the word among the three predictions after the word before it
// --tune searches the AIDS weights on the tune split for: fixed - 3 x wrong - 2 x false
// + 0.3 x (in strip + completed).
import GLib from 'gi://GLib';
import System from 'system';

import * as Model from '../../assets/osk_extension/model.js';
import * as Glide from '../../assets/osk_extension/glide.js';
import * as Typing from '../../assets/osk_extension/typing.js';

const HERE = GLib.path_get_dirname(GLib.filename_from_uri(import.meta.url)[0]);
const DICT = GLib.build_filenamev([HERE, '..', '..', 'assets', 'osk_extension', 'dict']);

function arg(name, def) {
    const a = System.programArgs;
    const i = a.indexOf(name);
    return i >= 0 ? a[i + 1] : def;
}
const flag = name => System.programArgs.includes(name);

function readText(path) {
    const [, bytes] = GLib.file_get_contents(path);
    return new TextDecoder().decode(bytes);
}

// Technical words people type on a kiosk that no word list has: never to be "corrected"
const TECH = ['autodarts', 'nginx', 'kubectl', 'sudo', 'ssh', 'wlan', 'ipconfig', 'ifconfig', 'systemctl',
    'journalctl', 'gnome', 'wayland', 'flatpak', 'dnf', 'apt', 'grep', 'chmod', 'chown', 'mkdir', 'rsync',
    'localhost', 'hostname', 'ethernet', 'bluetooth', 'hdmi', 'usb', 'wifi', 'admin', 'passwd', 'config',
    'kiosk', 'touchscreen', 'firmware', 'reboot', 'dartboard', 'bullseye', 'checkout', 'darts', 'oche'];

class Rng {
    constructor(seed) {
        this.s = seed >>> 0;
    }

    next() {
        this.s = (Math.imul(this.s, 1664525) + 1013904223) >>> 0;
        return this.s / 4294967296;
    }

    pick(a) {
        return a[Math.floor(this.next() * a.length)];
    }
}

function setup(lang) {
    const lex = new Glide.Lexicon(readText(`${DICT}/${lang}.txt`));
    const ctx = new Glide.Context(readText(`${DICT}/${lang}-ctx.txt`));
    const page = Model.getPage(lang, 'letters', 'normal', 1);
    const keys = Glide.keysFromGeometry(Model.layoutPage(page, 1000, 500));
    const index = Typing.buildIndex(lex, ctx, keys, {cost: JSON.parse(arg('--cost', '{}'))});
    const neighbours = new Map();
    for (const k of keys) {
        neighbours.set(k.ch, keys.filter(o => o !== k && Math.hypot(o.x - k.x, o.y - k.y) <= 1.25).map(o => o.ch));
    }
    return {lex, ctx, keys, index, neighbours};
}

const UMLAUT = {'ä': 'a', 'ö': 'o', 'ü': 'u', 'ß': 's', 'Ä': 'A', 'Ö': 'O', 'Ü': 'U'};

// A typo of `word` (letters only), or null
function typo(word, rng, neighbours) {
    const ch = [...word];
    const n = ch.length;
    const lowerAt = i => ch[i].toLowerCase();
    const near = i => neighbours.get(lowerAt(i)) ?? [];
    const kinds = [];
    for (let i = 0; i < n; i++) {
        if (near(i).length)
            kinds.push(['near', i], ['near', i], ['near', i]);
        if (i < n - 1 && ch[i] !== ch[i + 1])
            kinds.push(['swap', i]);
        if (n > 3)
            kinds.push(['drop', i]);
        if (near(i).length)
            kinds.push(['extra', i]);
        if (ch[i] === '\'')
            kinds.push(['apos', i], ['apos', i], ['apos', i]);
        if (UMLAUT[ch[i]])
            kinds.push(['umlaut', i], ['umlaut', i], ['umlaut', i]);
        if (i > 0 && ch[i] === ch[i - 1])
            kinds.push(['single', i]);
        if (i > 0 && /\p{L}/u.test(ch[i]))
            kinds.push(['double', i]);
    }
    if (!kinds.length)
        return null;
    const [kind, i] = rng.pick(kinds);
    const out = [...ch];
    const keepCase = (c, like) => like !== like.toLowerCase() ? c.toUpperCase() : c;
    switch (kind) {
    case 'near': out[i] = keepCase(rng.pick(near(i)), ch[i]); break;
    case 'swap': [out[i], out[i + 1]] = [ch[i + 1], ch[i]]; break;
    case 'drop': out.splice(i, 1); break;
    case 'extra': out.splice(i + (rng.next() < 0.5 ? 0 : 1), 0, rng.pick(near(i))); break;
    case 'apos': out.splice(i, 1); break;
    case 'umlaut': out[i] = UMLAUT[ch[i]]; break;
    case 'single': out.splice(i, 1); break;
    case 'double': out.splice(i, 0, ch[i]); break;
    }
    return {typed: out.join(''), kind};
}

function testWords(dataDir, lang, split) {
    const data = JSON.parse(readText(`${dataDir}/${lang}.json`))[split];
    const out = [];
    for (const sentence of data) {
        sentence.forEach((w, i) => out.push({w, prev: i > 0 ? sentence[i - 1] : ''}));
    }
    return out;
}

// The test cases with their candidates (typing.js candidates()): weighing them (rank()) is
// all that changes with the weights, so tuning does not search again
function prepare(env, words, foreign, n) {
    const {index} = env;
    const rng = new Rng(4711);
    const cases = {typos: [], clean: [], comp: [[], [], [], []], pred: [], foreign: [], ms: 0, msMax: 0, calls: 0};
    const timed = fn => {
        const t = GLib.get_monotonic_time();
        const v = fn();
        const dt = (GLib.get_monotonic_time() - t) / 1000;
        cases.ms += dt;
        cases.msMax = Math.max(cases.msMax, dt);
        cases.calls++;
        return v;
    };
    let used = 0;
    for (const {w, prev} of words) {
        if (used >= n)
            break;
        if ([...w].length < 2 || !index.known(w))
            continue;
        used++;
        const t = typo(w, rng, env.neighbours);
        if (t && !index.known(t.typed)) {
            const c = timed(() => index.candidates(t.typed, {prev}));
            cases.typos.push({w, prev, kind: t.kind, c});
        }
        cases.clean.push({w, c: index.candidates(w, {prev})});
        const chars = [...w];
        for (let k = 1; k <= 3 && k < chars.length - 1; k++)
            cases.comp[k].push({w, c: index.candidates(chars.slice(0, k).join(''), {prev})});
        const p = index.predict(prev);
        cases.pred.push(p.some(x => x === w || Typing.capitalize(x) === w));
    }
    for (const w of foreign)
        cases.foreign.push({w, c: timed(() => index.candidates(w, {prev: null}))});
    return cases;
}

function run(env, cases, params) {
    const {index} = env;
    index.opts = {...Typing.AIDS, ...params};
    const r = {typos: 0, fixed: 0, wrong: 0, kept: 0, strip: 0, unknown: 0, falseFix: 0, clean: 0, cleanFix: 0,
        comp: [0, 0, 0, 0], compN: [0, 0, 0, 0], pred: cases.pred.filter(x => x).length, predN: cases.pred.length,
        ms: cases.ms, msMax: cases.msMax, calls: cases.calls, fails: [], falses: []};
    for (const {w, prev, kind, c} of cases.typos) {
        const s = index.rank(c, {autocorrect: true});
        r.typos++;
        if (s.correction === w)
            r.fixed++;
        else if (s.correction)
            r.wrong++;
        else
            r.kept++;
        if (s.correction === w || s.words.includes(w))
            r.strip++;
        if (s.correction !== w && r.fails.length < 400)
            r.fails.push(`${kind.padEnd(6)} ${prev} ${c.typed} -> ${s.correction ?? '(kept)'}  want ${w}  [${s.words.join(', ')}]`);
    }
    for (const {c} of cases.clean) {
        r.clean++;
        if (index.rank(c, {autocorrect: true}).correction)
            r.cleanFix++;
    }
    for (let k = 1; k <= 3; k++) {
        for (const {w, c} of cases.comp[k]) {
            r.compN[k]++;
            if (index.rank(c, {}).words.includes(w))
                r.comp[k]++;
        }
    }
    for (const {w, c} of cases.foreign) {
        const s = index.rank(c, {autocorrect: true});
        r.unknown++;
        if (s.correction) {
            r.falseFix++;
            if (r.falses.length < 400)
                r.falses.push(`${w} -> ${s.correction}`);
        }
    }
    return r;
}

function report(lang, r) {
    const pct = (a, b) => `${(100 * a / Math.max(1, b)).toFixed(1)}%`;
    print(`${lang}: typos ${r.typos}: fixed ${pct(r.fixed, r.typos)}, wrong ${pct(r.wrong, r.typos)}, ` +
        `kept ${pct(r.kept, r.typos)}, in strip ${pct(r.strip, r.typos)}`);
    print(`    unknown words ${r.unknown}: changed ${pct(r.falseFix, r.unknown)}; ` +
        `right words changed ${pct(r.cleanFix, r.clean)}`);
    print(`    completed after 1/2/3 letters: ${[1, 2, 3].map(k => pct(r.comp[k], r.compN[k])).join(' / ')}; ` +
        `predicted ${pct(r.pred, r.predN)}`);
    print(`    suggest() ${(r.ms / Math.max(1, r.calls)).toFixed(2)} ms average, ${r.msMax.toFixed(1)} ms at most`);
}

function objective(r) {
    const comp = [1, 2, 3].reduce((a, k) => a + r.comp[k] / Math.max(1, r.compN[k]), 0) / 3;
    return r.fixed / r.typos - 3 * r.wrong / r.typos - 2 * r.falseFix / Math.max(1, r.unknown) +
        0.3 * r.strip / r.typos + 0.3 * comp;
}

const dataDir = System.programArgs[0];
if (!dataDir || dataDir.startsWith('--')) {
    print('usage: gjs -m tools/osk-test/typing-bench.js DATA_DIR [--lang en|de|all] [--split tune|test] ' +
        '[--n 3000] [--params JSON] [--fails N] [--tune]');
    System.exit(2);
}
const langs = (arg('--lang', 'all') === 'all' ? ['en', 'de'] : [arg('--lang')]);
const split = arg('--split', flag('--tune') ? 'tune' : 'test');
const n = parseInt(arg('--n', '3000'), 10);
let params = JSON.parse(arg('--params', '{}'));
const envs = {}, data = {};
for (const lang of langs) {
    envs[lang] = setup(lang);
}
for (const lang of langs) {
    const other = lang === 'en' ? 'de' : 'en';
    const words = testWords(dataDir, lang, split);
    const env = envs[lang];
    const seen = new Set();
    const foreign = [];
    for (const {w} of testWords(dataDir, other, split)) {
        const lc = w.toLowerCase();
        if ([...w].length >= 2 && !seen.has(lc) && !env.index.known(w) && !env.index.forms(lc).length) {
            seen.add(lc);
            foreign.push(w);
        }
        if (foreign.length >= 1500)
            break;
    }
    for (const w of TECH) {
        if (!env.index.forms(w).length)
            foreign.push(w);
    }
    data[lang] = {words, foreign};
}

const cases = {};
for (const lang of langs)
    cases[lang] = prepare(envs[lang], data[lang].words, data[lang].foreign, n);

if (flag('--tune')) {
    const space = {
        dist: [2.0, 2.4, 2.8, 3.2, 3.6, 4.0, 4.5],
        floor: [40, 50, 60, 70, 80, 90, 100],
        lenNorm: [0, 0.25, 0.5, 0.75, 1.0, 1.25],
        ctx: [0.3, 0.5, 0.7, 0.9, 1.1, 1.3],
        ctxCap: [1, 1.5, 2, 3, 4, 6],
        complete: [0, 0.5, 1.0, 1.5, 2, 2.5, 3],
    };
    const score = p => langs.reduce((a, lang) => a + objective(run(envs[lang], cases[lang], p)), 0) / langs.length;
    let best = {...Typing.AIDS, ...params}, bestScore = score(best);
    print(`start ${bestScore.toFixed(4)}`);
    for (let round = 0; round < 4; round++) {
        let better = false;
        for (const [key, values] of Object.entries(space)) {
            for (const v of values) {
                if (v === best[key])
                    continue;
                const p = {...best, [key]: v};
                const sc = score(p);
                if (sc > bestScore + 1e-4) {
                    bestScore = sc;
                    best = p;
                    better = true;
                    print(`  ${key}=${v}: ${sc.toFixed(4)}`);
                }
            }
        }
        if (!better)
            break;
    }
    print(`best ${bestScore.toFixed(4)} ${JSON.stringify(Object.fromEntries(Object.keys(space).map(k => [k, best[k]])))}`);
    params = best;
}
const fails = parseInt(arg('--fails', '0'), 10);
for (const lang of langs) {
    const r = run(envs[lang], cases[lang], params);
    report(lang, r);
    if (fails) {
        for (const f of r.fails.slice(0, fails))
            print(`      ${f}`);
        for (const f of r.falses.slice(0, fails))
            print(`      false: ${f}`);
    }
}
