// Swipe-typing benchmark and tuner for assets/osk_extension/glide.js. Run with gjs:
//
//   gjs -m tools/osk-test/glide-bench.js DATA_DIR [--lang en|de|all] [--split tune|test]
//        [--n 1500] [--levels careful,normal,sloppy] [--params JSON] [--fails 15] [--tune]
//        [--real] [--sim] [--ctx-mix 0.7] [--no-context] [--dump FILE] [--rank JSON]
//
// DATA_DIR holds en.json / de.json from glide-data.py and hws.json from hws-data.py.
// Simulated: each test word is swiped by a simulated finger (glidesim.js) on the real
// letter layout. Real (--real, English): the How-We-Swipe gestures, people of the split
// only (tune: even user numbers, test: odd). Reported are the share of words decoded
// right (top 1) and offered among the first three (top 3), and the decode time. --tune
// searches the decoder weights on the tune split: real and simulated swipes, or only one
// of them with --real / --sim.
import GLib from 'gi://GLib';
import System from 'system';

import * as Model from '../../assets/osk_extension/model.js';
import * as Glide from '../../assets/osk_extension/glide.js';
import {LEVELS, Rng, swipe} from './glidesim.js';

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

const lexicons = {}, contexts = {};
function lexicon(lang) {
    lexicons[lang] ??= new Glide.Lexicon(readText(`${DICT}/${lang}.txt`));
    return lexicons[lang];
}

// A decoder with the language's word-pair context unless --no-context
function decoder(lang, keys, params) {
    const dec = new Glide.Decoder(lexicon(lang), keys, params);
    if (!flag('--no-context')) {
        contexts[lang] ??= new Glide.Context(readText(`${DICT}/${lang}-ctx.txt`));
        if (arg('--ctx-mix'))
            contexts[lang].mix = parseFloat(arg('--ctx-mix'));
        dec.context = contexts[lang];
    }
    return dec;
}

function layoutKeys(lang) {
    const page = Model.getPage(lang, 'letters', 'normal', 2);
    return Glide.keysFromGeometry(Model.layoutPage(page, 1280, 320));
}

// The words of the split that the dictionary knows and that make a swipe (2+ keys)
function testWords(dataDir, lang, split, n) {
    const data = JSON.parse(readText(`${dataDir}/${lang}.json`))[split];
    const lex = lexicon(lang);
    const known = new Set(lex.words.map(w => w.toLowerCase()));
    const out = [];
    let oov = 0, total = 0;
    for (const sentence of data) {
        sentence.forEach((w, i) => {
            if ([...w].length < 2)
                return;
            total++;
            if (!known.has(w.toLowerCase())) {
                oov++;
                return;
            }
            if (out.length < n)
                out.push({w, prev: i > 0 ? sentence[i - 1] : ''});
        });
    }
    return {words: out, oov: oov / Math.max(1, total)};
}

// Real swipes of the split's people, in a fixed random order; `failed` are the ones the
// study's app rejected (often a different word or a slip), reported apart
function realSet(dataDir, split, n) {
    const data = JSON.parse(readText(`${dataDir}/hws.json`));
    const lex = lexicon('en');
    const known = new Set(lex.words.map(w => w.toLowerCase()));
    const rng = new Rng(99);
    const mine = data.swipes.filter(s => s.u % 2 === (split === 'tune' ? 0 : 1));
    for (let i = mine.length - 1; i > 0; i--) {
        const j = Math.floor(rng.next() * (i + 1));
        [mine[i], mine[j]] = [mine[j], mine[i]];
    }
    const cases = [];
    let oov = 0, ok = 0, bad = 0;
    for (const s of mine) {
        if (new Set(s.w).size < 2)
            continue; // "I", "a": one key, a tap
        if (!known.has(s.w)) {
            oov++;
            continue;
        }
        if (s.e ? bad >= n / 4 : ok >= n)
            continue;
        s.e ? bad++ : ok++;
        const level = s.e ? 'failed' : s.d === 'enron' ? 'real' : 'random';
        cases.push({word: s.w, level, pts: s.p, prev: s.d === 'enron' ? s.c : null});
    }
    return {lang: 'en', keys: data.keys, cases, oov: oov / Math.max(1, mine.length)};
}

// Gestures are made once per word and level, so every parameter set sees the same ones
function makeCases(dec, words, levels, seed = 1) {
    const cases = [];
    for (const level of levels) {
        const rng = new Rng(seed + level.length);
        for (const {w, prev} of words) {
            const pts = swipe(dec, w, LEVELS[level], rng);
            if (pts)
                cases.push({word: w.toLowerCase(), level, pts, prev});
        }
    }
    return cases;
}

function evaluate(dec, cases, fails = 0) {
    const by = {};
    const times = [];
    const failed = [];
    const stats = {};
    const stages = {};
    for (const c of cases) {
        const t0 = GLib.get_monotonic_time();
        const res = dec.decode(c.pts, {max: 3, prev: c.prev});
        times.push((GLib.get_monotonic_time() - t0) / 1000);
        for (const [k, v] of Object.entries(dec.stats ?? {}))
            stats[k] = (stats[k] ?? 0) + v / cases.length;
        const s = by[c.level] ??= {n: 0, top1: 0, top3: 0};
        s.n++;
        const rank = res.findIndex(r => r.word.toLowerCase() === c.word);
        if (rank === 0)
            s.top1++;
        if (rank >= 0 && rank < 3)
            s.top3++;
        if (rank !== 0 && fails && (c.level === 'normal' || c.level === 'real' || c.level === 'random')) {
            const why = dec.explain(c.pts, c.word);
            stages[why.stage] = (stages[why.stage] ?? 0) + 1;
            if (failed.length < 2 * fails && (!arg('--stage') || arg('--stage') === why.stage)) {
                failed.push(`${c.word} -> ${res.map(r => `${r.word}(${r.score.toFixed(1)})`).join(' ')}`);
                failed.push(`      ${why.text}`);
            }
        }
    }
    times.sort((a, b) => a - b);
    return {by, failed, stats, stages, avgMs: times.reduce((a, b) => a + b, 0) / times.length, p95Ms: times[Math.floor(times.length * 0.95)]};
}

// Weighted mean top-1: normal simulated swipes count double, real ones four times, the
// real swipes the study rejected not at all
const WEIGHT = {careful: 1, normal: 2, sloppy: 1, real: 4, random: 2, failed: 0};
function objective(r) {
    let sum = 0, wsum = 0;
    for (const [level, s] of Object.entries(r.by)) {
        const w = WEIGHT[level] ?? 1;
        sum += w * s.top1 / s.n;
        wsum += w;
    }
    return sum / wsum;
}

function report(lang, r, oov) {
    const parts = Object.entries(r.by).map(([l, s]) =>
        `${l}: top1 ${(100 * s.top1 / s.n).toFixed(1)}% top3 ${(100 * s.top3 / s.n).toFixed(1)}%`);
    print(`${lang}: ${parts.join(' | ')} | ${r.avgMs.toFixed(1)} ms avg, ${r.p95Ms.toFixed(1)} ms p95 | not in dictionary ${(100 * oov).toFixed(1)}%`);
    print(`   per swipe: ${Object.entries(r.stats).map(([k, v]) => `${k} ${v.toFixed(0)}`).join(', ')}`);
    if (Object.keys(r.stages).length)
        print(`   misses dropped by: ${Object.entries(r.stages).map(([k, v]) => `${k} ${v}`).join(', ')}`);
    for (const f of r.failed)
        print(`   ${f}`);
}

// Coordinate search: each parameter scaled up and down while the objective improves
const TUNABLE = ['geo', 'freq', 'letterWeight', 'endWeight', 'shortWord', 'passRadius', 'startRadius', 'endRadius', 'lengthSlack', 'lengthShare', 'step'];

function simSet(dataDir, lang, split, n, levels, params) {
    const {words, oov} = testWords(dataDir, lang, split, n);
    const keys = layoutKeys(lang);
    const probe = new Glide.Decoder(lexicon(lang), keys, params);
    return {lang, keys, cases: makeCases(probe, words, levels), oov};
}

function tune(sets, params) {
    const score = p => {
        let s = 0;
        for (const set of sets)
            s += objective(evaluate(decoder(set.lang, set.keys, p), set.cases));
        return s / sets.length;
    };
    let best = {...Glide.DEFAULTS, ...params};
    let bestScore = score(best);
    print(`start ${(100 * bestScore).toFixed(2)}`);
    for (let round = 0; round < 3; round++) {
        let improved = false;
        for (const name of TUNABLE) {
            for (const f of round === 0 ? [1.3, 0.77] : [1.12, 0.89]) {
                for (;;) {
                    const p = {...best, [name]: +(best[name] * f).toFixed(4)};
                    const s = score(p);
                    if (s <= bestScore + 1e-4)
                        break;
                    best = p;
                    bestScore = s;
                    improved = true;
                    print(`  ${name}=${p[name]} -> ${(100 * s).toFixed(2)}`);
                }
            }
        }
        if (!improved)
            break;
    }
    print(JSON.stringify(best));
}

// Stage 2 training data (glide-train.py): per swipe one JSON line with the features of
// every candidate and which of them are the word meant (its exact spelling if offered,
// else any spelling of it)
function dump(sets, params, path) {
    const lines = [];
    for (const set of sets) {
        const dec = decoder(set.lang, set.keys, params);
        for (const c of set.cases) {
            if (c.level === 'failed')
                continue;
            const cands = dec.features(c.pts, {prev: c.prev});
            let y = cands.flatMap((x, i) => x.word === c.word ? [i] : []);
            if (!y.length)
                y = cands.flatMap((x, i) => x.word.toLowerCase() === c.word ? [i] : []);
            lines.push(JSON.stringify({s: `${set.name} ${c.level}`, y, f: cands.map(x => x.f.map(v => +v.toFixed(4)))}));
        }
    }
    GLib.file_set_contents(path, lines.join('\n') + '\n');
    print(`${lines.length} swipes, features ${Glide.FEATURES.join(' ')}`);
}

function main() {
    const dataDir = System.programArgs[0];
    if (!dataDir || dataDir.startsWith('--')) {
        print('usage: gjs -m glide-bench.js DATA_DIR [--lang en|de|all] [--split tune|test] [--n N] [--levels ...] [--params JSON] [--fails N] [--tune] [--real] [--sim]');
        return 2;
    }
    const lang = arg('--lang', 'all');
    const langs = lang === 'all' ? ['en', 'de'] : [lang];
    const n = parseInt(arg('--n', '1500'));
    const levels = arg('--levels', 'careful,normal,sloppy').split(',');
    const params = JSON.parse(arg('--params', '{}'));
    if (arg('--rank'))
        params.rank = JSON.parse(arg('--rank'));
    const split = flag('--tune') ? 'tune' : arg('--split', 'test');
    const sets = [];
    if (!flag('--real')) {
        for (const l of langs)
            sets.push({name: l, ...simSet(dataDir, l, split, n, levels, params)});
    }
    if (!flag('--sim') && langs.includes('en'))
        sets.push({name: 'en real', ...realSet(dataDir, split, n)});
    if (flag('--tune')) {
        tune(sets, params);
        return 0;
    }
    if (arg('--dump')) {
        dump(sets, params, arg('--dump'));
        return 0;
    }
    for (const set of sets) {
        const t0 = GLib.get_monotonic_time();
        const dec = decoder(set.lang, set.keys, params);
        const buildMs = (GLib.get_monotonic_time() - t0) / 1000;
        const r = evaluate(dec, set.cases, parseInt(arg('--fails', '0')));
        report(set.name, r, set.oov);
        print(`   index built in ${buildMs.toFixed(0)} ms, ${dec.nGroups} word paths`);
    }
    return 0;
}

System.exit(main());
