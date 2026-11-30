// SUIT keyboard: typing aids for words typed key by key (glide.js does swiped words):
// suggestions while a word is typed, autocorrect when a space or punctuation ends it,
// next-word predictions, and a capital letter where a sentence starts. Pure JavaScript (no
// GNOME imports): the unit tests and tools/osk-test/typing-bench.js run this very code.
//
// The word lists are glide.js's: a Lexicon (AOSP's words, most frequent first) and a Context
// (word pairs counted in Tatoeba's sentences). WordIndex adds what typing needs: the words in
// lower case and grouped by their first letter, for prefix and typo searches.
import {upper} from './model.js';

// ---- tuning ----------------------------------------------------------------------------------
// A candidate's score: its frequency and context, less what it takes to get there from what
// was typed. A space corrects a word the lists do not know when the best candidate scores
// more than the typed word would as a word of frequency `floor` (tools/osk-test/typing-bench.js)
export const AIDS = {
    dist: 3.2,        // per edit (COST units)
    freq: 6.0,        // the word's frequency, AOSP's 0..255 as a share of 255
    ctx: 0.7,         // the word-pair context (Context.score: about -1.2 .. 6)
    ctxCap: 2,        // ...counted up to this
    user: 0.5,        // per doubling of how often the user picked the word
    floor: 70,        // an unknown typed word counts as a word this frequent
    lenNorm: 0.75,    // edits weigh (5 / letters typed) ^ this: a slip is likelier in a long word
    complete: 1.5,    // a completion is not typed out yet: it costs this
    boostCap: 50,     // Tatoeba makes a word at most this much more frequent than AOSP says
    aposGain: 40,     // "cant" -> "can't": the one with the apostrophe this much more frequent
    otherFirst: 100,  // a word with another first letter is meant only when it is this frequent
};

// What a typo costs. Keys next to each other are the usual slip of a finger.
export const COST = {
    accent: 0.3,          // u for ü, e for é, s for ß
    near: 0.55,           // a key next to the right one
    far: 1.0,             // any other key
    transpose: 0.6,       // two letters swapped
    eszett: 0.3,          // ss for ß
    extraDouble: 0.4,     // a letter typed twice
    extraNear: 0.65,      // a letter next to the one before or after it, hit as well
    extra: 0.8,           // any other letter too many
    missApostrophe: 0.15, // dont for don't
    missHyphen: 0.5,
    missDouble: 0.4,      // a double letter typed once
    miss: 0.8,            // any other letter left out
    capital: 0.05,        // london for London
    acronym: 0.5,         // usb for USB
};

const NEAR_KEYS = 1.25;   // keys at most this far apart (key pitches) are neighbours
const PREFIX_MAX = 40;    // completions looked at (the most frequent ones)
const MAX_LEN = 48;       // longer words are neither completed nor corrected
// Tatoeba counts as AOSP frequencies: 15 per e-fold, the most frequent word on top, a little lower
const TATOEBA_SCALE = 15;
const TATOEBA_SHIFT = 10;
// A word the lists have in lower case that people hardly ever write so (at most this per cent of
// the time inside a sentence, seen at least this often): typed in lower case, autocorrect gives
// it its capital (abend -> Abend)
const CASE_FIX_LOWER = 2;
const CASE_FIX_SEEN = 20;
const LOWER_PIECE = 200000;   // characters of the word list put in lower case per loading step
// Tatoeba writes most of its sentences about a few people: their names are not that common
const PERSONAS = new Set(['tom', "tom's", 'toms', 'mary', "mary's", 'marys', 'maria', "maria's", 'marias',
    'sami', "sami's", 'samis', 'layla', "layla's", 'laila', 'mennad', 'baya', 'ziri', 'yanni', 'rima', 'skura']);

const FOLD = {'ß': 's', 'æ': 'a', 'œ': 'o', 'ø': 'o', 'ł': 'l', 'đ': 'd', 'ð': 'd', 'þ': 't', 'ı': 'i', '’': '\''};
const APOS = 39, RAPOS = 0x2019, HYPHEN = 45, ESZETT = 0xdf, S = 0x73;

// Opening brackets and quotes may stand right before a word; what else does (@ # / digits)
// makes it no word to correct
const OPENING = '([{"\'„“‘«‹¿¡';
const SENTENCE_END = /[.!?…]$/u;
const CLOSING = /["'”’»›)\]]+$/u;
// Abbreviations a full stop does not end a sentence after (lower case, without the stop)
const ABBREVIATIONS = new Set(['mr', 'mrs', 'ms', 'dr', 'prof', 'st', 'vs', 'jr', 'sr', 'approx',
    'bzw', 'ca', 'nr', 'evtl', 'ggf', 'hr', 'fr', 'str', 'inkl', 'zzgl', 'vgl', 'tel', 'bspw', 'sog']);

export function capitalize(word) {
    const [first = '', ...rest] = word;
    return upper(first) + rest.join('');
}

function allUpper(word) {
    return [...word].map(upper).join('');
}

// A suggestion spelled like the word typed so far: Capitalised or IN CAPITALS where that was
export function caseLike(word, typed) {
    const t = [...typed];
    if (t.length > 1 && t.every(ch => ch === upper(ch)) && typed !== typed.toLowerCase())
        return allUpper(word);
    if (t.length && t[0] !== t[0].toLowerCase())
        return capitalize(word);
    return word;
}

// ---- the text before the cursor --------------------------------------------------------------
// The word right before the cursor: {word, lead}, word '' when a space (or nothing) is there;
// null when what is there is no word (digits, dots, @, /: an address, a number, a path).
// lead: opening brackets and quotes between the word and the space before it.
export function wordBefore(before) {
    const token = before.match(/\S*$/u)[0];
    let i = 0;
    while (i < token.length && OPENING.includes(token[i]))
        i++;
    const word = token.slice(i);
    if (word && !/^\p{L}[\p{L}\p{M}'’-]*$/u.test(word))
        return null;
    return {word, lead: token.slice(0, i)};
}

// Whether the next letter should be a capital. mode 'sentences': at the start of the text, of
// a line, or after . ! ? … and a space (not after "e.g." or "Dr."); 'words': at every word
// start (names); anything else: never. before: the text before the cursor, null if unknown.
export function capsWanted(before, mode) {
    if (before === null || before === undefined || (mode !== 'sentences' && mode !== 'words'))
        return false;
    // an opening bracket or quote typed where a capital belongs keeps it there
    const t = before.replace(/[([{"'„“‘«‹¿¡]+$/u, '');
    if (!/^\s*$/u.test(t) && !/\s$/u.test(t))
        return false;   // in the middle of a word
    if (mode === 'words' || /(^|\n)[^\S\n]*$/u.test(t))
        return true;
    const m = t.match(/(\S+)\s+$/u);
    if (!m)
        return true;
    const token = m[1].replace(CLOSING, '');
    if (!SENTENCE_END.test(token))
        return false;
    if (token.endsWith('.')) {
        const word = token.slice(0, -1).replace(/^[([{"'„“‘«‹¿¡]+/u, '');
        // e.g. z.B. u.a. (a stop inside), initials, "..." and the usual short forms
        if (word.includes('.') || /^\p{L}$/u.test(word) || ABBREVIATIONS.has(word.toLowerCase()))
            return false;
    }
    return true;
}

// ---- the index ---------------------------------------------------------------------------------
export class WordIndex {
    // keys: the layout's letter keys [{ch, x, y}] in key units (glide.js keysFromGeometry): a
    // key next to the right one is the likeliest typo. opts: AIDS overrides, opts.cost: COST ones
    constructor(lexicon, context = null, keys = [], opts = {}) {
        this.lex = lexicon;
        this.ctx = context;
        this.opts = {...AIDS, ...opts};
        this.cost = {...COST, ...opts.cost};
        this.ready = false;
        this._setKeys(keys);
        const n = MAX_LEN + 2;
        this._cc = new Int32Array(n);
        this._cb = new Int32Array(n);
        this._ck = new Int32Array(n);
        this._ins = new Float64Array(n);
        this._tc = new Int32Array(n);
        this._tb = new Int32Array(n);
        this._tk = new Int32Array(n);
        this._td = new Float64Array(n);
        this._rows = [new Float64Array(n + 1), new Float64Array(n + 1), new Float64Array(n + 1)];
        this._buckets = new Map();
        this._firstsOfBase = new Map();
        this._noApos = new Map();
        this._lower = '\n\n';
        this.freq = new Uint8Array(0);
        this._masks = new Uint32Array(0);
        this._ctxForm = null;
        this._ctxWords = null;
        this._spell = new Map();   // word index -> its usual spelling, where that is not the lexicon's
        this._caseFix = new Set(); // word indices whose lower case is a typo for their usual spelling
        this._smallOk = new Set(); // word indices the lexicon capitalises that people often write small
        this._written = new Map(); // those words: lexicon spelling -> usual spelling
    }

    _setKeys(keys) {
        const K = keys.length, K1 = K + 1;
        this._K = K;
        this._keyIndex = new Map(keys.map((k, i) => [k.ch, i]));
        this._near = new Float64Array(K1 * K1).fill(this.cost.far);
        for (let a = 0; a < K; a++) {
            for (let b = 0; b < K; b++) {
                const d = Math.hypot(keys[a].x - keys[b].x, keys[a].y - keys[b].y);
                this._near[a * K1 + b] = a === b ? 0 : d <= NEAR_KEYS ? this.cost.near : this.cost.far;
            }
        }
        this._charMap = new Map();
        this._baseTab = new Int32Array(0x250);
        this._keyTab = new Int32Array(0x250);
        for (let code = 0; code < 0x250; code++) {
            const [b, k] = this._charInfo(code);
            this._baseTab[code] = b;
            this._keyTab[code] = k;
        }
    }

    // The letter without its accent (ü -> u), as a char code
    _baseOf(code) {
        return code < 0x250 ? this._baseTab[code] : this._charInfo(code)[0];
    }

    // The key a lower-case letter is on (or its plain letter: é on e), K when none
    _keyOf(code) {
        return code < 0x250 ? this._keyTab[code] : this._charInfo(code)[1];
    }

    _charInfo(code) {
        let info = this._charMap.get(code);
        if (!info) {
            const ch = String.fromCharCode(code);
            const base = FOLD[ch] ?? ch.normalize('NFD')[0];
            info = [base.charCodeAt(0), this._keyIndex.get(ch) ?? this._keyIndex.get(base) ?? this._K];
            this._charMap.set(code, info);
        }
        return info;
    }

    // The letters of str[from, to) as bits: a..z by their plain letter, others by their code
    _mask(str, from, to) {
        let m = 0;
        for (let p = from; p < to; p++) {
            const b = this._baseOf(str.charCodeAt(p));
            if (b >= 97 && b <= 122)
                m |= 1 << (b - 97);
            else if (b !== APOS && b !== HYPHEN)
                m |= 1 << (26 + b % 6);
        }
        return m;
    }

    _adjacent(k1, k2) {
        return this._near[k1 * (this._K + 1) + k2] <= this.cost.near;
    }

    // Builds the index in steps (the keyboard runs them while the shell is idle)
    *build() {
        const lex = this.lex, n = lex._base, all = lex._all, off = lex._off;
        // in pieces that end at a line break, so that no step takes long
        const pieces = [];
        for (let from = 0; from < all.length;) {
            const nl = all.indexOf('\n', from + LOWER_PIECE);
            const to = nl < 0 ? all.length : nl;
            pieces.push(all.slice(from, to).toLowerCase());
            from = to;
            yield;
        }
        let lower = pieces.join('');
        if (lower.length !== all.length) {
            // a letter whose lower case is longer (İ): its word keeps its spelling
            const parts = new Array(n);
            for (let i = 0; i < n; i++) {
                const w = lex.word(i), l = w.toLowerCase();
                parts[i] = l.length === w.length ? l : w;
                if (i % 20000 === 19999)
                    yield;
            }
            lower = parts.join('\n');
        }
        // word i is _lower[off[i] + 1 .. off[i + 1]), a line break before and after each
        const low = this._lower = `\n${lower}\n`;
        yield;

        // the words by first letter, most frequent first
        const counts = new Map();
        for (let i = 0; i < n; i++) {
            const c = low.charCodeAt(off[i] + 1);
            counts.set(c, (counts.get(c) ?? 0) + 1);
            if (i % 50000 === 49999)
                yield;
        }
        const buckets = new Map(), fill = new Map();
        for (const [c, k] of counts) {
            buckets.set(c, new Int32Array(k));
            fill.set(c, 0);
        }
        for (let i = 0; i < n; i++) {
            const c = low.charCodeAt(off[i] + 1);
            const f = fill.get(c);
            buckets.get(c)[f] = i;
            fill.set(c, f + 1);
            if (i % 20000 === 19999)
                yield;
        }
        this._buckets = buckets;
        // the letters of each word (accents left out), to skip words too different to be meant
        const masks = this._masks = new Uint32Array(n);
        for (let i = 0; i < n; i++) {
            masks[i] = this._mask(low, off[i] + 1, off[i + 1]);
            if (i % 15000 === 14999)
                yield;
        }
        this._firstsOfBase = new Map();
        for (const c of buckets.keys()) {
            const b = this._baseOf(c);
            if (!this._firstsOfBase.has(b))
                this._firstsOfBase.set(b, []);
            this._firstsOfBase.get(b).push(c);
        }
        yield;

        // words with an apostrophe by their spelling without it: "cant" -> can't
        this._noApos = new Map();
        let a = low.indexOf("'"), b = low.indexOf('’');
        for (let k = 1; a >= 0 || b >= 0; k++) {
            const at = b < 0 || (a >= 0 && a < b) ? a : b;
            const start = low.lastIndexOf('\n', at), end = low.indexOf('\n', at);
            const key = low.slice(start + 1, end).replace(/['’]/gu, '');
            if (!this._noApos.has(key))
                this._noApos.set(key, this._wordAt(start));
            if (a >= 0 && a < end)
                a = low.indexOf("'", end);
            if (b >= 0 && b < end)
                b = low.indexOf('’', end);
            if (k % 3000 === 0)
                yield;
        }
        yield;

        // Conversational words: AOSP counts written text (German: mostly Wikipedia), so
        // "danke" or "möchtest" are rarer there than in what people type. Tatoeba's counts
        // lift them, a little.
        this.freq = Uint8Array.from(lex.freq.subarray(0, n));
        const ctx = this.ctx;
        if (ctx && ctx._count.length > 1) {
            const cnt = ctx._count;
            let max = 1;
            for (let id = 1; id < cnt.length; id++)
                max = Math.max(max, cnt[id]);
            const top = n ? lex.freq[0] : 0, lnMax = Math.log(max);
            const form = new Int32Array(cnt.length).fill(-1);
            this._spell = new Map();
            this._caseFix = new Set();
            this._written = new Map();
            this._smallOk = new Set();
            for (let i = 0; i < n; i++) {
                const lc = low.slice(off[i] + 1, off[i + 1]);
                const id = ctx._id.get(lc);
                if (id !== undefined && id > 0) {
                    if (form[id] < 0) {
                        form[id] = i;
                        // how it is mostly written in sentences: AOSP has "abend", people write "Abend"
                        const usual = ctx.forms?.get(id);
                        if (usual && usual.toLowerCase() === lc && lex.word(i) === lc) {
                            this._spell.set(i, usual);
                            if (this._usualCase(id)) {
                                this._caseFix.add(i);
                                this._written.set(lc, usual);
                            }
                        }
                        // the other way round: the lexicon has "Leg" (darts), people write "leg dich hin"
                        else if (!usual && lex.word(i) !== lc && cnt[id] >= CASE_FIX_SEEN)
                            this._smallOk.add(i);
                    }
                    if (cnt[id] > 0 && !PERSONAS.has(lc)) {
                        const f = this.freq[i];
                        const tat = Math.round(top - TATOEBA_SCALE * (lnMax - Math.log(cnt[id])) - TATOEBA_SHIFT);
                        const lifted = Math.min(255, f + this.opts.boostCap, tat);
                        if (lifted > f)
                            this.freq[i] = lifted;
                    }
                }
                if (i % 5000 === 4999)
                    yield;
            }
            this._ctxForm = form;
            this._ctxWords = new Array(cnt.length);
            for (const [w, id] of ctx._id)
                this._ctxWords[id] = w;
        }
        this.ready = true;
    }

    // The word whose line break is at position p of _lower, or -1
    _wordAt(p) {
        const off = this.lex._off;
        let lo = 0, hi = this.lex._base - 1;
        while (lo <= hi) {
            const mid = (lo + hi) >> 1;
            const v = off[mid];
            if (v === p)
                return mid;
            if (v < p)
                lo = mid + 1;
            else
                hi = mid - 1;
        }
        return -1;
    }

    // Word i as it is usually written
    word(i) {
        return this._spell.get(i) ?? this.lex.word(i);
    }

    freqOf(i) {
        return i < this.freq.length ? this.freq[i] : this.lex.freq[i];
    }

    // The words whose lower case is `lc`, most frequent first (the user's own last)
    forms(lc) {
        const out = [];
        if (!lc || lc.includes('\n'))
            return out;
        const needle = `\n${lc}\n`, low = this._lower;
        for (let at = low.indexOf(needle); at >= 0; at = low.indexOf(needle, at + 1))
            out.push(this._wordAt(at));
        const extra = this.lex._extra;
        for (let k = 0; k < extra.length; k++) {
            if (extra[k].toLowerCase() === lc)
                out.push(this.lex._base + k);
        }
        return out;
    }

    // The most frequent words that start with `lp` (lower case), at most max (and the user's own)
    prefix(lp, max = PREFIX_MAX) {
        const out = [];
        if (!lp || lp.includes('\n'))
            return out;
        const needle = `\n${lp}`, low = this._lower;
        for (let at = low.indexOf(needle); at >= 0 && out.length < max; at = low.indexOf(needle, at + 1)) {
            const i = this._wordAt(at);
            if (i >= 0)
                out.push(i);
        }
        const extra = this.lex._extra;
        for (let k = 0; k < extra.length; k++) {
            if (extra[k].toLowerCase().startsWith(lp))
                out.push(this.lex._base + k);
        }
        return out;
    }

    // Whether a word typed like this is right as it is: the lists have it in this spelling,
    // capitalised (a sentence start) or in capitals (shouting, acronyms)
    known(word) {
        const forms = this.forms(word.toLowerCase());
        if (!forms.length)
            return false;
        if ([...word].length > 1 && word === allUpper(word))
            return true;
        return forms.some(i => {
            const w = this._caseFix.has(i) ? this._spell.get(i) : this.lex.word(i);
            return w === word || capitalize(w) === word || (this._smallOk.has(i) && word === word.toLowerCase());
        });
    }

    // How a word of the lexicon (a swiped one) is written: as people practically always write
    // it where the lexicon has it in lower case (abend -> Abend), else as it is
    written(word) {
        return this._written.get(word) ?? word;
    }

    // The dictionary spelling of a word (any letter case of it), or null
    dictForm(word) {
        const forms = this.forms(word.toLowerCase());
        if (!forms.length)
            return null;
        const w = forms.map(i => this.lex.word(i));
        return w.find(f => f === word) ?? w.find(f => capitalize(f) === word) ?? w[0];
    }

    // ---- typos ---------------------------------------------------------------------------------
    // The words a typo of `lc` (lower case) could have been meant as: [{i, dist}], nearest first
    corrections(lc, max = 60) {
        const L = lc.length;
        if (!L || L > MAX_LEN || lc.includes('\n'))
            return [];
        const limit = maxDistance([...lc].length);
        this._setTyped(lc);
        const slack = limit >= 1 ? 2 : 1;
        // first letters to look under: the typed one and its accented forms; then, for the
        // frequent words only, the second one (a missed or swapped first letter) and for
        // longer words the keys next to the first (a slip on the first letter)
        const firsts = new Map();   // first letter -> lowest frequency looked at
        const addBase = (code, minFreq) => {
            for (const c of this._firstsOfBase.get(this._baseOf(code)) ?? []) {
                if (!(firsts.get(c) <= minFreq))
                    firsts.set(c, minFreq);
            }
        };
        addBase(this._tc[0], 0);
        const other = this.opts.otherFirst;
        if (L > 1)
            addBase(this._tc[1], other);
        if (L >= 3) {
            for (const [ch, k] of this._keyIndex) {
                if (this._adjacent(this._tk[0], k))
                    addBase(ch.charCodeAt(0), other);
            }
        }
        const off = this.lex._off, low = this._lower, masks = this._masks, freq = this.lex.freq;
        const typedMask = this._mask(lc, 0, L);
        // a letter of the one and not the other takes an edit, at least a key next to it
        const maxOdd = Math.floor(limit / this.cost.near + 1e-9);
        const found = [];
        let worst = limit;
        for (const [c, minFreq] of firsts) {
            const bucket = this._buckets.get(c);
            if (!bucket)
                continue;
            for (let b = 0; b < bucket.length; b++) {
                const i = bucket[b];
                // most frequent first: the rest is rarer still (Tatoeba's lift aside)
                if (freq[i] + this.opts.boostCap < minFreq)
                    break;
                const m = off[i + 1] - off[i] - 1;
                if (m > MAX_LEN || m - L > slack || L - m > slack)
                    continue;
                if (this.freq[i] < minFreq)
                    continue;
                const mask = masks[i];
                if (popcount(typedMask & ~mask) > maxOdd || popcount(mask & ~typedMask) > maxOdd)
                    continue;
                const d = this._distance(low, off[i] + 1, m, L, worst);
                if (d <= worst) {
                    found.push({i, dist: d});
                    // enough candidates: only nearer ones from now on
                    if (found.length >= max * 4) {
                        found.sort(byDist);
                        found.length = max;
                        worst = found[max - 1].dist;
                    }
                }
            }
        }
        const extra = this.lex._extra;
        for (let k = 0; k < extra.length; k++) {
            const w = extra[k].toLowerCase();
            if (w.length > MAX_LEN || Math.abs(w.length - L) > slack)
                continue;
            const d = this._distance(w, 0, w.length, L, worst);
            if (d <= worst)
                found.push({i: this.lex._base + k, dist: d});
        }
        found.sort(byDist);
        return found.slice(0, max);
    }

    _setTyped(lc) {
        const L = lc.length, C = this.cost;
        const tc = this._tc, tb = this._tb, tk = this._tk, td = this._td;
        for (let a = 0; a < L; a++) {
            const c = lc.charCodeAt(a);
            tc[a] = c;
            tb[a] = this._baseOf(c);
            tk[a] = this._keyOf(c);
        }
        for (let a = 0; a < L; a++) {
            const c = tc[a];
            if (a > 0 && c === tc[a - 1])
                td[a] = C.extraDouble;
            else if ((a > 0 && this._adjacent(tk[a], tk[a - 1])) || (a < L - 1 && this._adjacent(tk[a], tk[a + 1])))
                td[a] = C.extraNear;
            else
                td[a] = C.extra;
        }
    }

    // Weighted Damerau-Levenshtein distance from the typed word (_setTyped) to str[s, s + m),
    // Infinity once it is sure to exceed limit
    _distance(str, s, m, L, limit) {
        const C = this.cost;
        const cc = this._cc, cb = this._cb, ck = this._ck, ins = this._ins;
        const keyTab = this._keyTab;
        for (let j = 0; j < m; j++) {
            const c = str.charCodeAt(s + j);
            cc[j] = c;
            cb[j] = c < 0x80 ? c : this._baseOf(c);
            ck[j] = c < 0x250 ? keyTab[c] : this._keyOf(c);
            ins[j] = c === APOS || c === RAPOS ? C.missApostrophe : c === HYPHEN ? C.missHyphen
                : j > 0 && c === cc[j - 1] ? C.missDouble : C.miss;
        }
        const tc = this._tc, tb = this._tb, tk = this._tk, td = this._td;
        const near = this._near, K1 = this._K + 1;
        let p2 = this._rows[0], p1 = this._rows[1], cur = this._rows[2];
        p1[0] = 0;
        for (let j = 1; j <= m; j++)
            p1[j] = p1[j - 1] + ins[j - 1];
        for (let a = 1; a <= L; a++) {
            const del = td[a - 1], ta = tc[a - 1], tba = tb[a - 1], row = tk[a - 1] * K1;
            const tPrev = a > 1 ? tc[a - 2] : -1;
            cur[0] = p1[0] + del;
            let rowMin = cur[0];
            for (let j = 1; j <= m; j++) {
                const c = cc[j - 1];
                let v = p1[j] + del;
                let w = cur[j - 1] + ins[j - 1];
                if (w < v)
                    v = w;
                w = p1[j - 1] + (ta === c ? 0 : tba === cb[j - 1] ? C.accent : near[row + ck[j - 1]]);
                if (w < v)
                    v = w;
                if (tPrev >= 0) {
                    if (j > 1 && ta === cc[j - 2] && tPrev === c && ta !== c) {
                        w = p2[j - 2] + C.transpose;
                        if (w < v)
                            v = w;
                    }
                    if (c === ESZETT && ta === S && tPrev === S) {
                        w = p2[j - 1] + C.eszett;
                        if (w < v)
                            v = w;
                    }
                }
                cur[j] = v;
                if (v < rowMin)
                    rowMin = v;
            }
            if (rowMin > limit)
                return Infinity;
            const t = p2;
            p2 = p1;
            p1 = cur;
            cur = t;
        }
        return p1[m];
    }

    // ---- scores ----------------------------------------------------------------------------------
    // The context of word i after prev (Context.score), 0 when nothing is known
    _ctxOf(i, prev) {
        const ctx = this.ctx;
        if (!ctx || prev === null || prev === undefined)
            return 0;
        // Tatoeba counted the word as people write it: another spelling (Eu for EU) gets none of it
        const w = this.lex.word(i), id = ctx._id.get(w.toLowerCase());
        if (id !== undefined && ctx.forms.has(id) && this.word(i) !== ctx.forms.get(id) && this._usualCase(id))
            return ctx.known(prev) ? Math.log(1 - ctx.mix) : 0;
        return ctx.score(prev, w);
    }

    // How likely a candidate is here, before any typo: frequency, context (capped: a rare word
    // seen after prev a few times is not that likely), the user's picks
    _score(c, userCounts) {
        const o = this.opts;
        let s = o.freq * c.f / 255 + o.ctx * Math.min(o.ctxCap, c.cx);
        const n = userCounts?.get(this.lex.word(c.i));
        if (n)
            s += o.user * Math.min(4, Math.log2(1 + n));
        return s;
    }

    // Letters typed small that the word has in capitals: a name's capital is often left out
    // (london, iphone), an acronym's capitals hardly ever (typed small, "eu" is likelier a slip
    // for "du" than "EU")
    _caseCost(i, typed) {
        const w = this._caseFix.has(i) ? this._spell.get(i) : this.lex.word(i);
        if (typed !== typed.toLowerCase() || w === w.toLowerCase() || this._smallOk.has(i))
            return 0;
        return [...w].length > 1 && w === allUpper(w) ? this.cost.acronym : this.cost.capital;
    }

    // Whether context word `id` is practically always written in its form (not in lower case)
    _usualCase(id) {
        const ctx = this.ctx;
        return ctx.lower?.get(id) <= CASE_FIX_LOWER && ctx._count[id] >= CASE_FIX_SEEN;
    }

    // What an unknown typed word scores: a word of frequency `floor` without context
    _keepScore(prev) {
        const o = this.opts;
        let s = o.freq * o.floor / 255;
        if (this.ctx?.known(prev))
            s += o.ctx * Math.log(1 - this.ctx.mix);
        return s;
    }

    // What to offer for `typed`, the word typed so far: {correction, words}. correction: what
    // a space would make of it (null: it stays as it is); words: the likeliest words for the
    // strip, best first, spelled like the typed word, never the typed word itself.
    // opts: {prev: the word before ('' at a sentence start, null unknown), userCounts: Map
    // word -> times picked, autocorrect: bool, keep: Set of words never to correct, max}
    suggest(typed, opts = {}) {
        return this.rank(this.candidates(typed, opts), opts);
    }

    // The words `typed` could be meant as, before they are weighed (rank): completions and,
    // for a word the lists do not know, typos. Each {i, f: frequency, cx: context, d: edits}.
    candidates(typed, opts = {}) {
        const {prev = null, keep = null} = opts;
        const lc = typed.toLowerCase();
        if (!lc || typed.length > MAX_LEN)
            return null;
        const known = this.known(typed) || !!keep?.has(typed) || !!keep?.has(lc);
        const cand = i => ({i, f: this.freqOf(i), cx: this._ctxOf(i, prev)});
        // completions: the most frequent words starting so, and those that often follow prev
        const comps = [];
        for (const i of this.prefix(lc)) {
            if (!this.lex.rude[i] && this.lex.word(i).toLowerCase() !== lc)
                comps.push(cand(i));
        }
        for (const i of this._followersStarting(prev, lc))
            comps.push(cand(i));
        // typos: only for words the lists do not know
        const corr = [];
        if (!known) {
            for (const {i, dist} of this.corrections(lc)) {
                if (!this.lex.rude[i])
                    corr.push({...cand(i), d: dist + this._caseCost(i, typed)});
            }
        }
        // a rare word mostly typed for a contraction: cant -> can't, wont -> won't
        let apos = null;
        if (known) {
            const i = this._noApos.get(lc);
            if (i !== undefined && i >= 0)
                apos = {...cand(i), gain: this.freqOf(i) - Math.max(0, ...this.forms(lc).map(f => this.freqOf(f)))};
        }
        return {typed, n: [...lc].length, prev, known, comps, corr, apos};
    }

    // Weighs candidates(): {correction, words} as suggest() describes
    rank(c, opts = {}) {
        if (!c)
            return {correction: null, words: []};
        const {userCounts = null, autocorrect = false, max = 3} = opts;
        const o = this.opts, typed = c.typed;
        const scores = new Map();   // word index -> score
        const add = (i, s) => {
            if (!(scores.get(i) >= s))
                scores.set(i, s);
        };
        for (const x of c.comps)
            add(x.i, this._score(x, userCounts) - o.complete);
        let correction = null;
        if (!c.known) {
            let best = -Infinity;
            const dw = o.dist * Math.pow(5 / Math.max(2, c.n), o.lenNorm);
            for (const x of c.corr) {
                const s = this._score(x, userCounts) - dw * x.d;
                add(x.i, s);
                if (s > best) {
                    best = s;
                    correction = x.i;
                }
            }
            if (!autocorrect || best <= this._keepScore(c.prev))
                correction = null;
        } else if (autocorrect && c.apos && c.apos.gain >= o.aposGain) {
            correction = c.apos.i;
            add(c.apos.i, Infinity);
        }
        const fix = correction === null ? null : caseLike(this.word(correction), typed);
        const words = [], seen = new Set([typed]);
        if (fix)
            seen.add(fix);
        for (const [i] of [...scores].sort((x, y) => y[1] - x[1])) {
            if (words.length >= max)
                break;
            const w = caseLike(this.word(i), typed);
            if (!seen.has(w)) {
                seen.add(w);
                words.push(w);
            }
        }
        return {correction: fix, words};
    }

    // Words that often follow prev and start with lp: word indices
    _followersStarting(prev, lp, max = 8) {
        const r = this.ctx?.range(prev);
        if (!r || !this._ctxForm)
            return [];
        const ctx = this.ctx, n = ctx._count.length, best = [];
        for (let k = r.from; k < r.to; k++) {
            const b = ctx._keys[k] - r.a * n;
            const w = this._ctxWords[b];
            if (!w || w === lp || !w.startsWith(lp) || PERSONAS.has(w))
                continue;
            const i = this._ctxForm[b];
            if (i >= 0 && !this.lex.rude[i])
                best.push([ctx._pairs[k], i]);
        }
        best.sort((x, y) => y[0] - x[0]);
        return best.slice(0, max).map(([, i]) => i);
    }

    // ---- predictions -------------------------------------------------------------------------
    // The words likeliest to come next after `prev` ('' at the start of a sentence):
    // dictionary spellings, best first
    predict(prev, opts = {}) {
        const {userCounts = null, max = 3} = opts;
        const r = this.ctx?.range(prev);
        if (!r || !this._ctxForm)
            return [];
        const ctx = this.ctx, n = ctx._count.length;
        const top = [];   // [count, word index], the most frequent pairs
        const keep = Math.max(12, max * 4);
        for (let k = r.from; k < r.to; k++) {
            const c = ctx._pairs[k];
            if (top.length >= keep && c <= top[top.length - 1][0])
                continue;
            const b = ctx._keys[k] - r.a * n;
            const i = this._ctxForm[b];
            if (i < 0 || this.lex.rude[i] || PERSONAS.has(this._ctxWords[b]))
                continue;
            top.push([c, i]);
            top.sort((x, y) => y[0] - x[0]);
            if (top.length > keep)
                top.length = keep;
        }
        const o = this.opts;
        const scored = top.map(([c, i]) => {
            const u = userCounts?.get(this.lex.word(i));
            return [Math.log(c) + (u ? o.user * Math.min(4, Math.log2(1 + u)) : 0), i];
        }).sort((x, y) => y[0] - x[0]);
        const out = [];
        for (const [, i] of scored) {
            const w = this.word(i);
            if (!out.includes(w))
                out.push(w);
            if (out.length >= max)
                break;
        }
        return out;
    }
}

function popcount(x) {
    x -= (x >>> 1) & 0x55555555;
    x = (x & 0x33333333) + ((x >>> 2) & 0x33333333);
    return Math.imul((x + (x >>> 4)) & 0x0f0f0f0f, 0x01010101) >>> 24;
}

function byDist(a, b) {
    return a.dist - b.dist || a.i - b.i;
}

// How far a word of n letters may be from what was meant (COST units)
export function maxDistance(n) {
    return n <= 1 ? 0 : n === 2 ? 0.6 : n === 3 ? 1.0 : n === 4 ? 1.3 : n <= 6 ? 1.7 : 2.2;
}

// Builds an index right away (tests, the benchmark)
export function buildIndex(lexicon, context, keys, opts) {
    const index = new WordIndex(lexicon, context, keys, opts);
    for (const _ of index.build())
        ;
    return index;
}
