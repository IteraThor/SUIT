// SUIT keyboard: swipe (glide) typing decoder. Pure JS, no GNOME imports, so the
// benchmark in tools/osk-test runs the very same code with gjs.
//
// Everything works in key units: x in key pitches from the left edge of the letter area,
// y in row pitches. People miss keys by a share of the key size in each direction, so
// the same thresholds fit every keyboard size and orientation.
//
// For a swipe:
//   1. candidates: words whose first and last letters lie near where it started and ended
//   2. cheap filters: ideal path length, and the swipe passes near every letter in order
//   3. the rest are scored by aligning the swipe with the word's ideal path through the
//      key centers (dynamic time warping, letters weigh more), plus the word's frequency

// ---- tuning -------------------------------------------------------------------------------
export const DEFAULTS = {
    step: 0.4,           // resampling distance of swipe and word paths, key units
    yScale: 1,           // row pitch in key units of the distance measure
    cap: 99,             // a point farther than this from the word path costs no more
    band: 0.18,          // alignment only matches points this share of the path apart
    bandMin: 4,
    startRadius: 1.15,   // first letter at most this far from the touch-down point
    endRadius: 1.6,      // last letter at most this far from where the finger lifted
    passRadius: 1.3,     // every letter at most this far from the path, in order
    passMissEvery: 99,   // ...except one letter in this many inner letters
    lengthSlack: 1.6,    // allowed path length difference: slack + share * ideal length
    lengthShare: 0.42,
    letterWeight: 3.0,   // a letter (path corner) counts this many path points
    endWeight: 4.0,      // first and last letter
    geo: 2.6,            // weight of the alignment cost (per swipe point)
    freq: 0.055,         // weight of the word frequency (AOSP 0..255 log scale)
    rude: 4.0,           // penalty for possibly offensive words
    user: 1.2,           // bonus per doubling of how often the user picked the word
    shortWord: 0.6,      // penalty for two-letter words (a swipe is rarely meant for them)
    keep: 30,            // word paths stage 1 passes on
    precisionFloor: 0.05, // stage 2: alignment costs relative to the best one plus this
    templateCache: 30000, // word paths kept ready
};

// Stage 2: the final score of a candidate is the sum of these features times their
// weight in RANK (learned from real swipes: tools/osk-test/glide-train.py)
export const FEATURES = ['loc', 'locN', 'freq', 'start', 'end', 'len', 'shape', 'offset', 'loc2',
    'letters', 'proper', 'acronym', 'rude', 'short', 'context', 'freqNC'];
const F = Object.fromEntries(FEATURES.map((name, i) => [name, i]));
// (How-We-Swipe gestures of 655 people plus simulated English and German swipes; freqNC:
// the frequency again where the word before is not known)
export const RANK = {
    loc: -0.0339, locN: -1.2607, freq: 6.0555, start: -1.7403, end: -0.7246, len: -0.068,
    shape: -0.6085, offset: 0.4741, loc2: -1.3033, letters: -0.0066, proper: -1.09,
    acronym: -1.2368, rude: -4.0, short: 0.2367, context: 1.4071, freqNC: 0.9187,
};
const PROP = 20;   // points of the length-proportional comparison

const SKIP = -1;   // characters without a key that do not stop a word: ' - ’
const NONE = -2;   // characters without a key: the word cannot be swiped on this layout
// The share of a word's chance after another word that the pair counts decide (Context)
const CONTEXT_MIX = 0.7;
const WORK_STEP = 6000;   // word pairs (or lines) of a -ctx.txt read per loading step
const FOLD = {'ß': 's', 'æ': 'a', 'œ': 'o', 'ø': 'o', 'ł': 'l', 'đ': 'd', 'ð': 'd', 'þ': 't', 'ı': 'i'};

// ---- word list ---------------------------------------------------------------------------------
// Runs a building generator (Lexicon.parse, Context.parse, Decoder.build) to its end
export function drain(steps) {
    for (const _ of steps)
        ;
}

// The words of a language, most frequent first, kept compact: one string holds them all
export class Lexicon {
    // text: "word<TAB>freq[<TAB>o]" lines (assets/osk_extension/dict/*.txt); without text
    // the lexicon fills when parse() runs
    constructor(text = null) {
        this._all = '';
        this._off = new Int32Array(1);
        this._base = 0;
        this._extra = [];          // words added later (the user's own)
        this.freq = new Uint8Array(0);
        this.rude = new Uint8Array(0);
        if (text !== null)
            drain(this.parse(text));
    }

    *parse(text) {
        const words = [], freq = [], rude = [];
        let pos = 0;
        while (pos < text.length) {
            let end = text.indexOf('\n', pos);
            if (end < 0)
                end = text.length;
            const t1 = text.indexOf('\t', pos);
            if (t1 > pos && t1 < end) {
                const t2 = text.indexOf('\t', t1 + 1);
                const hasFlag = t2 > 0 && t2 < end;
                words.push(text.slice(pos, t1));
                freq.push(parseInt(text.slice(t1 + 1, hasFlag ? t2 : end), 10) || 0);
                rude.push(hasFlag ? 1 : 0);
                if (words.length % 8000 === 0)
                    yield;
            }
            pos = end + 1;
        }
        this._all = words.join('\n');
        yield;
        this._off = new Int32Array(words.length + 1);
        let at = 0;
        for (let i = 0; i < words.length; i++) {
            this._off[i] = at;
            at += words[i].length + 1;
            if (i % 50000 === 49999)
                yield;
        }
        this._off[words.length] = at;
        this._base = words.length;
        this.freq = new Uint8Array(words.length + EXTRA_WORDS);
        this.freq.set(freq);
        this.rude = new Uint8Array(words.length + EXTRA_WORDS);
        this.rude.set(rude);
        this._wordsCache = null;
    }

    get size() {
        return this._base + this._extra.length;
    }

    word(i) {
        return i < this._base ? this._all.slice(this._off[i], this._off[i + 1] - 1) : this._extra[i - this._base];
    }

    // A word of the user's own: its index, or -1 when there is no room left
    add(word, freq) {
        if (this._extra.length >= EXTRA_WORDS)
            return -1;
        const i = this.size;
        this._extra.push(word);
        this.freq[i] = freq;
        this.rude[i] = 0;
        this._wordsCache = null;
        return i;
    }

    // All words as an array (benchmark and tests; the keyboard never needs it)
    get words() {
        this._wordsCache ??= Array.from({length: this.size}, (_, i) => this.word(i));
        return this._wordsCache;
    }
}

const EXTRA_WORDS = 4096;    // room for words of the user's own

function isSorted(a) {
    for (let i = 1; i < a.length; i++) {
        if (a[i] < a[i - 1])
            return false;
    }
    return true;
}
const EXTRA_GROUPS = 4096;

// ---- context ---------------------------------------------------------------------------------
// How much more (or less) likely a word is right after another than anywhere: word-pair
// counts from dict/*-ctx.txt (tools/osk-dict/context.py), kept as sorted number arrays
export class Context {
    constructor(text = null) {
        this._id = new Map();      // word -> id; id 0 is the start of a sentence
        this.forms = new Map();    // id -> how the word is mostly written, when not in lower case
        this.lower = new Map();    // id -> how often (per cent) it is written in lower case all the same
        this._count = new Uint32Array(1);
        this._keys = new Uint32Array(0);   // a * words + b, sorted
        this._pairs = new Uint32Array(0);
        this.tokens = 1;
        this.sentences = 1;
        this.mix = CONTEXT_MIX;
        if (text !== null)
            drain(this.parse(text));
    }

    *parse(text) {
        // pass 1: the words and their counts (lines before the first '>')
        const counts = [0];
        this._id.set('<s>', 0);
        // (steps of about WORK_STEP pairs or lines: the shell keeps going between them)
        let pos = 0, pairsAt = text.length, nPairs = 0, work = 0;
        while (pos < text.length) {
            let end = text.indexOf('\n', pos);
            if (end < 0)
                end = text.length;
            if (++work > WORK_STEP) {
                work = 0;
                yield;
            }
            if (text[pos] === '>') {
                if (pairsAt === text.length)
                    pairsAt = pos;
                for (let t = text.indexOf('\t', pos); t >= 0 && t < end; t = text.indexOf('\t', t + 1))
                    nPairs++;
                work += (end - pos) >> 4;
            } else if (end > pos) {
                const t = text.indexOf('\t', pos);
                if (text[pos] === '#' && t === pos + 1) {
                    const t2 = text.indexOf('\t', t + 1);
                    this.tokens = parseInt(text.slice(t + 1, t2), 10) || 1;
                    this.sentences = parseInt(text.slice(t2 + 1, end), 10) || 1;
                } else if (t > pos && t < end) {
                    // word<TAB>count[<TAB>Form<TAB>lower]: Form, how it is mostly written in a
                    // sentence; lower, the per cent written in lower case there all the same
                    const t2 = text.indexOf('\t', t + 1);
                    if (t2 > t && t2 < end) {
                        let t3 = text.indexOf('\t', t2 + 1);
                        if (t3 < 0 || t3 > end)
                            t3 = end;
                        this.forms.set(counts.length, text.slice(t2 + 1, t3));
                        if (t3 < end)
                            this.lower.set(counts.length, parseInt(text.slice(t3 + 1, end), 10));
                    }
                    this._id.set(text.slice(pos, t), counts.length);
                    counts.push(parseInt(text.slice(t + 1, t2 > t && t2 < end ? t2 : end), 10) || 0);
                }
            }
            pos = end + 1;
        }
        counts[0] = this.sentences;
        this._count = Uint32Array.from(counts);
        yield;
        // pass 2: ">a<TAB>b count<TAB>b count..." lines, a in the order of the words
        const n = counts.length;
        const keys = new Uint32Array(nPairs), pairs = new Uint32Array(nPairs);
        let used = 0, yieldAt = WORK_STEP;
        pos = pairsAt;
        while (pos < text.length) {
            let end = text.indexOf('\n', pos);
            if (end < 0)
                end = text.length;
            let t = text.indexOf('\t', pos);
            const a = t > pos && t < end ? this._id.get(text.slice(pos + 1, t)) : undefined;
            const first = used;
            while (a !== undefined && t >= 0 && t < end) {
                let next = text.indexOf('\t', t + 1);
                if (next < 0 || next > end)
                    next = end;
                const sp = text.lastIndexOf(' ', next);
                const b = sp > t ? this._id.get(text.slice(t + 1, sp)) : undefined;
                if (b !== undefined) {
                    keys[used] = a * n + b;
                    pairs[used] = parseInt(text.slice(sp + 1, next), 10) || 0;
                    used++;
                }
                t = next < end ? next : -1;
            }
            // sorted by key within the line (the lines already are)
            if (used - first > 1) {
                const order = Array.from({length: used - first}, (_, i) => first + i)
                    .sort((x, y) => keys[x] - keys[y]);
                const k = order.map(i => keys[i]), c = order.map(i => pairs[i]);
                keys.set(k, first);
                pairs.set(c, first);
            }
            pos = end + 1;
            if (used >= yieldAt) {
                yieldAt = used + WORK_STEP;
                yield;
            }
        }
        this._keys = keys.subarray(0, used);
        this._pairs = pairs.subarray(0, used);
        if (!isSorted(this._keys)) {
            const order = Array.from(this._keys.keys()).sort((x, y) => this._keys[x] - this._keys[y]);
            this._keys = Uint32Array.from(order, i => keys[i]);
            this._pairs = Uint32Array.from(order, i => pairs[i]);
        }
    }

    _pair(a, b) {
        const key = a * this._count.length + b;
        let lo = 0, hi = this._keys.length - 1;
        while (lo <= hi) {
            const mid = (lo + hi) >> 1;
            const k = this._keys[mid];
            if (k === key)
                return this._pairs[mid];
            if (k < key)
                lo = mid + 1;
            else
                hi = mid - 1;
        }
        return 0;
    }

    // The pairs that start with `prev` ('' for the start of a sentence): {a, from, to}, the
    // next word of pair k (from <= k < to) is _keys[k] - a * (number of words); null when
    // nothing is known about what follows `prev`
    range(prev) {
        if (prev === null || prev === undefined)
            return null;
        const a = prev === '' ? 0 : this._id.get(prev.toLowerCase());
        if (a === undefined || !this._count[a])
            return null;
        const n = this._count.length;
        const from = this._lowerBound(a * n), to = this._lowerBound((a + 1) * n);
        return from < to ? {a, from, to} : null;
    }

    _lowerBound(key) {
        let lo = 0, hi = this._keys.length;
        while (lo < hi) {
            const mid = (lo + hi) >> 1;
            if (this._keys[mid] < key)
                lo = mid + 1;
            else
                hi = mid;
        }
        return lo;
    }

    // How much likelier `word` is after `prev` than anywhere: log of P(word | prev) / P(word)
    // with P(word | prev) mixed with P(word) (Jelinek-Mercer), so a pair never seen costs
    // every word the same, however common the word (a plain ratio would favour rare words,
    // which have too few counts to be missed). prev '' is the start of a sentence; null
    // or undefined: not known (0 for every word).
    // Whether score() knows anything about what follows `prev`
    known(prev) {
        if (prev === null || prev === undefined)
            return false;
        const a = prev === '' ? 0 : this._id.get(prev.toLowerCase());
        return a !== undefined && this._count[a] > 0;
    }

    score(prev, word) {
        if (prev === null || prev === undefined)
            return 0;
        const a = prev === '' ? 0 : this._id.get(prev.toLowerCase());
        if (a === undefined)
            return 0;
        const ca = this._count[a];
        if (!ca)
            return 0;
        const b = this._id.get(word.toLowerCase());
        const ratio = b === undefined || !this._count[b] ? 0 : this._pair(a, b) * this.tokens / (ca * this._count[b]);
        return Math.min(6, Math.log(this.mix * ratio + 1 - this.mix));
    }
}

// ---- decoder -------------------------------------------------------------------------------------
export class Decoder {
    // keys: [{ch, x, y}] letter keys in key units. opts.deferred: build() runs later, in
    // steps (the keyboard does that while the shell is idle)
    constructor(lexicon, keys, opts = {}) {
        this.lex = lexicon;
        this.opts = {...DEFAULTS, ...opts};
        this.keys = keys;
        this.nKeys = keys.length;
        this.kx = Float64Array.from(keys.map(k => k.x));
        this.ky = Float64Array.from(keys.map(k => k.y * this.opts.yScale));
        this._keyOf = new Map(keys.map((k, i) => [k.ch, i]));
        this._charCache = new Map();
        this._templates = new Map();
        const rank = {...RANK, ...opts.rank};
        this._rank = Float64Array.from(FEATURES.map(name => rank[name] ?? 0));
        this.context = null;   // a Context (word pairs) when there is one
        this.ready = false;
        this.nGroups = 0;
        if (!opts.deferred)
            drain(this.build());
    }

    _mapChar(ch) {
        let k = this._charCache.get(ch);
        if (k !== undefined)
            return k;
        const lc = ch.toLowerCase();
        k = this._keyOf.get(lc);
        if (k === undefined) {
            if (lc === '\'' || lc === '-' || lc === '’') {
                k = SKIP;
            } else {
                const folded = FOLD[lc] ?? lc.normalize('NFD')[0];
                k = this._keyOf.get(folded) ?? NONE;
            }
        }
        this._charCache.set(ch, k);
        return k;
    }

    // The keys a word's swipe visits (repeated keys once), or null if it cannot be swiped
    _seqOf(word) {
        const seq = [];
        for (const ch of word) {
            const k = this._mapChar(ch);
            if (k === NONE)
                return null;
            if (k !== SKIP && seq[seq.length - 1] !== k)
                seq.push(k);
        }
        return seq.length >= 2 ? seq : null; // one-key words are taps, not swipes
    }

    // Groups words by their key sequence (repeated keys collapsed: "hello" -> h e l o);
    // words of a group share one path ("its"/"it's", "were"/"we're", "haus"/"Haus").
    // Typed arrays only: no small objects per word, so building leaves no garbage.
    *build() {
        const lex = this.lex, size = lex.size, K = this.nKeys;
        const cap = size + EXTRA_GROUPS;
        this.gStart = new Int32Array(cap);
        this.gLen = new Uint8Array(cap);
        this.gPath = new Float32Array(cap);
        this.gN = new Uint16Array(cap);      // points of the group's resampled path
        this.gBestFreq = new Uint8Array(cap);
        this.pool = new Uint8Array(lex._all.length + EXTRA_GROUPS * 8);
        this._poolUsed = 0;
        this._extraMembers = new Map();
        this._baseGroups = 0;
        this.buckets = Array.from({length: K * K}, () => []);
        // open addressing: key sequence hash -> group + 1
        const slots = 1 << Math.ceil(Math.log2(size * 2 + 16));
        const table = new Int32Array(slots);
        const groupOfWord = new Int32Array(size).fill(-1);
        const seq = new Uint8Array(256);
        let n = 0;
        yield;
        for (let w = 0; w < size; w++) {
            const len = this._seqInto(lex.word(w), seq);
            if (len >= 2) {
                let h = 2166136261;
                for (let i = 0; i < len; i++)
                    h = Math.imul(h ^ seq[i], 16777619);
                let slot = (h >>> 0) & (slots - 1);
                let g = -1;
                for (;;) {
                    const e = table[slot] - 1;
                    if (e < 0)
                        break;
                    if (this.gLen[e] === len && this._sameSeq(e, seq, len)) {
                        g = e;
                        break;
                    }
                    slot = (slot + 1) & (slots - 1);
                }
                if (g < 0) {
                    g = n++;
                    table[slot] = g + 1;
                    this._storeSeq(g, seq.subarray(0, len));
                }
                groupOfWord[w] = g;
            }
            if (w % 5000 === 4999)
                yield;
        }
        // members: gMem[gMemStart[g] .. gMemStart[g + 1]] in word order (most frequent
        // first); words added later go to _extraMembers
        this.gMemStart = new Int32Array(n + 1);
        for (let w = 0; w < size; w++) {
            if (groupOfWord[w] >= 0)
                this.gMemStart[groupOfWord[w] + 1]++;
            if (w % 50000 === 49999)
                yield;
        }
        yield;
        for (let g = 0; g < n; g++)
            this.gMemStart[g + 1] += this.gMemStart[g];
        this.gMem = new Int32Array(this.gMemStart[n]);
        const fill = this.gMemStart.slice(0, n);
        yield;
        for (let w = 0; w < size; w++) {
            const g = groupOfWord[w];
            if (g >= 0)
                this.gMem[fill[g]++] = w;
            if (w % 50000 === 49999)
                yield;
        }
        this._baseGroups = n;
        yield;
        for (let g = 0; g < n; g++) {
            this._finishGroup(g);
            if (g % 5000 === 4999)
                yield;
        }
        this.nGroups = n;
        this.ready = true;
    }

    // The key sequence of a word into `out`: its length (0 if it cannot be swiped)
    _seqInto(word, out) {
        let len = 0;
        for (const ch of word) {
            const k = this._mapChar(ch);
            if (k === NONE)
                return 0;
            if (k === SKIP || (len > 0 && out[len - 1] === k))
                continue;
            if (len >= out.length)
                return 0;
            out[len++] = k;
        }
        return len;
    }

    _sameSeq(g, seq, len) {
        const start = this.gStart[g];
        for (let i = 0; i < len; i++) {
            if (this.pool[start + i] !== seq[i])
                return false;
        }
        return true;
    }

    _storeSeq(g, s) {
        const off = this._poolUsed;
        this.pool.set(s, off);
        this.gStart[g] = off;
        this.gLen[g] = s.length;
        this._poolUsed += s.length;
    }

    // Path length, point count, best frequency and bucket of a stored group
    _finishGroup(g) {
        const start = this.gStart[g], n = this.gLen[g];
        let len = 0, points = 1;
        for (let i = 1; i < n; i++) {
            const a = this.pool[start + i - 1], b = this.pool[start + i];
            const d = Math.hypot(this.kx[b] - this.kx[a], this.ky[b] - this.ky[a]);
            len += d;
            points += Math.max(1, Math.round(d / this.opts.step));
        }
        this.gPath[g] = len;
        this.gN[g] = points;
        let best = 0;
        this._forMembers(g, w => {
            best = Math.max(best, this.lex.freq[w]);
        });
        this.gBestFreq[g] = best;
        this.buckets[this.pool[start] * this.nKeys + this.pool[start + n - 1]].push(g);
    }

    _forMembers(g, fn) {
        if (g < this._baseGroups) {
            for (let i = this.gMemStart[g]; i < this.gMemStart[g + 1]; i++)
                fn(this.gMem[i]);
        }
        const extra = this._extraMembers.get(g);
        if (extra) {
            for (const w of extra)
                fn(w);
        }
    }

    _members(g) {
        const out = [];
        this._forMembers(g, w => out.push(w));
        return out;
    }

    _findGroup(seq) {
        const n = seq.length;
        for (const g of this.buckets[seq[0] * this.nKeys + seq[n - 1]]) {
            if (this.gLen[g] !== n)
                continue;
            const start = this.gStart[g];
            let i = 1;
            while (i < n - 1 && this.pool[start + i] === seq[i])
                i++;
            if (i >= n - 1)
                return g;
        }
        return -1;
    }

    // The index of a word in the lexicon: exactly that spelling, else any letter case of
    // it (exact: false), else -1. Only words that can be swiped.
    lookup(word, exact = false) {
        const seq = this.ready ? this._seqOf(word) : null;
        const g = seq ? this._findGroup(seq) : -1;
        if (g < 0)
            return -1;
        let found = -1, folded = -1;
        const lc = word.toLowerCase();
        this._forMembers(g, w => {
            const text = this.lex.word(w);
            if (text === word && found < 0)
                found = w;
            else if (folded < 0 && text.toLowerCase() === lc)
                folded = w;
        });
        return found >= 0 || exact ? found : folded;
    }

    // Makes a word of the user's own swipeable; its index, or -1
    addWord(word, freq = 120) {
        if (!this.ready)
            return -1;
        const known = this.lookup(word, true);
        if (known >= 0)
            return known;
        const seq = this._seqOf(word);
        if (!seq)
            return -1;
        let g = this._findGroup(seq);
        if (g < 0 && (this.nGroups >= this.gLen.length || this._poolUsed + seq.length > this.pool.length))
            return -1;
        const w = this.lex.add(word, freq);
        if (w < 0)
            return -1;
        if (g >= 0) {
            if (!this._extraMembers.has(g))
                this._extraMembers.set(g, []);
            this._extraMembers.get(g).push(w);
            this.gBestFreq[g] = Math.max(this.gBestFreq[g], freq);
        } else {
            g = this.nGroups++;
            this._extraMembers.set(g, [w]);
            this._storeSeq(g, Uint8Array.from(seq));
            this._finishGroup(g);
        }
        return w;
    }

    // The word path of a group: key centers joined by straight lines, resampled; letters
    // stay as points of their own and weigh more
    _template(g) {
        let t = this._templates.get(g);
        if (t)
            return t;
        const {step, letterWeight, endWeight} = this.opts;
        const xs = [], ys = [], ws = [];
        const start = this.gStart[g], n = this.gLen[g];
        for (let i = 0; i < n; i++) {
            const k = this.pool[start + i];
            const x = this.kx[k], y = this.ky[k];
            if (i > 0) {
                const pk = this.pool[start + i - 1];
                const px = this.kx[pk], py = this.ky[pk];
                const d = Math.hypot(x - px, y - py);
                const parts = Math.max(1, Math.round(d / step));
                for (let j = 1; j < parts; j++) {
                    xs.push(px + (x - px) * j / parts);
                    ys.push(py + (y - py) * j / parts);
                    ws.push(1);
                }
            }
            xs.push(x);
            ys.push(y);
            ws.push(i === 0 || i === n - 1 ? endWeight : letterWeight);
        }
        t = {x: Float64Array.from(xs), y: Float64Array.from(ys), w: Float64Array.from(ws), n: xs.length};
        if (this._templates.size > this.opts.templateCache)
            this._templates.clear();
        this._templates.set(g, t);
        return t;
    }

    // points: [x0, y0, x1, y1, ...] in key units, as the finger moved
    // opts: {max, userCounts: Map(word -> count), prev: the word before, or null}
    // -> [{word, score, cost}] best first
    decode(points, opts = {}) {
        const steps = this.decodeSteps(points, opts);
        let r;
        do
            r = steps.next();
        while (!r.done);
        return r.value;
    }

    // decode() in small steps: a generator that returns the words, for callers that must
    // not block (the keyboard decodes while the finger moves between frames)
    *decodeSteps(points, {max = 5, userCounts = null, prev = null} = {}) {
        if (!this.ready)
            return [];
        const c = this._prepare(points);
        if (!c)
            return [];
        const words = [];
        for (const {r, w, f} of yield* this._candidates(c, userCounts, prev)) {
            let score = 0;
            for (let i = 0; i < f.length; i++)
                score += this._rank[i] * f[i];
            const word = this.lex.word(w);
            const count = userCounts?.get(word);
            if (count)
                score += this.opts.user * Math.log2(1 + count);
            words.push({word, score, cost: r.cost});
        }
        words.sort((a, b) => b.score - a.score);
        // one entry per spelling, case-insensitive duplicates keep the better one
        const seen = new Set(), out = [];
        for (const w of words) {
            const key = w.word.toLowerCase();
            if (seen.has(key))
                continue;
            seen.add(key);
            out.push(w);
            if (out.length >= max)
                break;
        }
        return out;
    }

    // Stage 2 features of every candidate word, for training the weights
    // (tools/osk-test): [{word, f: [...FEATURES]}]
    features(points, {prev = null} = {}) {
        const c = this._prepare(points);
        if (!c)
            return [];
        const steps = this._candidates(c, null, prev);
        let r;
        do
            r = steps.next();
        while (!r.done);
        return r.value.map(({w, f}) => ({word: this.lex.word(w), f: [...f]}));
    }

    // Every word of the stage 1 results with its stage 2 features (a generator, see decodeSteps)
    *_candidates(c, userCounts, prev) {
        const results = yield* this._stage1(c, userCounts);
        // how well the best fitting word path fits: the swipe's own precision
        let best = Infinity;
        for (const r of results)
            best = Math.min(best, r.cost);
        c.precision = 1 / (best + this.opts.precisionFloor);
        const out = [];
        for (const r of results) {
            this._forMembers(r.g, w => out.push({r, w, f: this._features(c, r, w, prev)}));
        }
        return out;
    }

    _prepare(points) {
        const o = this.opts;
        const G = resample(scaleY(points, o.yScale), o.step);
        const M = G.length / 2;
        if (M < 2)
            return null;
        const gx = new Float64Array(M), gy = new Float64Array(M);
        let pathLen = 0;
        for (let i = 0; i < M; i++) {
            gx[i] = G[2 * i];
            gy[i] = G[2 * i + 1];
            if (i > 0)
                pathLen += Math.hypot(gx[i] - gx[i - 1], gy[i] - gy[i - 1]);
        }
        return {gx, gy, M, pathLen, prop: null};
    }

    // Stage 1: the `keep` word paths that fit the swipe best, [{g, cost, score}] best first
    // (a generator that pauses now and then, see decodeSteps; the busy loops are plain
    // methods, which the JavaScript engine optimizes better)
    *_stage1(c, userCounts) {
        const o = this.opts;
        const {gx, gy, M} = c;
        const K = this.nKeys;
        const near = (x, y, radius) => {
            const out = [];
            for (let k = 0; k < K; k++) {
                if (Math.hypot(x - this.kx[k], y - this.ky[k]) <= radius)
                    out.push(k);
            }
            return out;
        };
        const firsts = near(gx[0], gy[0], o.startRadius);
        const lasts = near(gx[M - 1], gy[M - 1], o.endRadius);
        const s = this._filterSetup(c);
        this.stats = {bucket: 0, length: 0, pass: 0, aligned: 0, M};
        const cands = [];
        for (const f of firsts) {
            for (const l of lasts) {
                this._filter(c, s, f, l, userCounts, cands);
                yield;
            }
        }

        // alignment, most promising first: once a word's best case cannot reach the list,
        // no later one can
        cands.sort((a, b) => b.best - a.best);
        const results = [];
        for (let at = 0; at < cands.length;) {
            at = this._alignSome(c, cands, at, 64, results);
            yield;
        }
        return results;
    }

    // What the filters need of a swipe
    _filterSetup(c) {
        const o = this.opts;
        const {gx, gy, M} = c;
        // next[k * (M + 1) + i]: first swipe point >= i near key k (M when none)
        const K = this.nKeys, r2 = o.passRadius * o.passRadius;
        const next = new Int32Array(K * (M + 1));
        for (let k = 0; k < K; k++) {
            const base = k * (M + 1);
            next[base + M] = M;
            for (let i = M - 1; i >= 0; i--) {
                const dx = gx[i] - this.kx[k], dy = gy[i] - this.ky[k];
                next[base + i] = dx * dx + dy * dy <= r2 ? i : next[base + i + 1];
            }
        }
        // closest any swipe point comes to each key: a word path's letters cost at least that
        const cap = o.cap * o.cap;
        const minD = new Float64Array(K).fill(cap);
        for (let k = 0; k < K; k++) {
            const kx = this.kx[k], ky = this.ky[k];
            for (let i = 0; i < M; i++) {
                const dx = gx[i] - kx, dy = gy[i] - ky, d = dx * dx + dy * dy;
                if (d < minD[k])
                    minD[k] = d;
            }
        }
        return {next, minD, cap, geoScale: o.geo * M};
    }

    // The word paths from key f to key l that pass the filters, with an optimistic score,
    // onto cands
    _filter(c, s, f, l, userCounts, cands) {
        const o = this.opts, st = this.stats;
        const {gx, gy, M, pathLen} = c;
        const {next, minD, cap, geoScale} = s;
        const d0 = Math.min(cap, (gx[0] - this.kx[f]) ** 2 + (gy[0] - this.ky[f]) ** 2);
        const d1 = Math.min(cap, (gx[M - 1] - this.kx[l]) ** 2 + (gy[M - 1] - this.ky[l]) ** 2);
        const bucket = this.buckets[f * this.nKeys + l];
        st.bucket += bucket.length;
        for (let b = 0; b < bucket.length; b++) {
            const g = bucket[b];
            const ideal = this.gPath[g];
            if (Math.abs(ideal - pathLen) > o.lengthSlack + o.lengthShare * ideal)
                continue;
            st.length++;
            // every letter near the swipe, in order
            const start = this.gStart[g], n = this.gLen[g];
            let pos = 0, misses = this._missesAllowed(n), lb = (d0 + d1) * o.endWeight;
            for (let i = 1; i < n - 1; i++) {
                const k = this.pool[start + i];
                const at = next[k * (M + 1) + pos];
                if (at < M)
                    pos = at;
                else if (--misses < 0)
                    break;
                lb += minD[k] * o.letterWeight;
            }
            if (misses < 0)
                continue;
            st.pass++;
            const prior = this._prior(g, n, userCounts);
            cands.push({g, prior, best: prior - geoScale * lb / (M + this.gN[g])});
        }
    }

    // Aligns up to `count` candidates from `at` on into results (the best `keep`, best
    // first). Returns where to go on, cands.length when done.
    _alignSome(c, cands, at, count, results) {
        const {gx, gy, M} = c;
        const keep = this.opts.keep, geoScale = this.opts.geo * M;
        for (const end = Math.min(cands.length, at + count); at < end; at++) {
            const cand = cands[at];
            const worst = results.length >= keep ? results[keep - 1].score : -Infinity;
            if (cand.best <= worst)
                return cands.length;
            const limit = (cand.prior - worst) / geoScale;
            const cost = this._align(gx, gy, M, this._template(cand.g), limit);
            if (cost === Infinity)
                continue;
            this.stats.aligned++;
            const score = -geoScale * cost + cand.prior;
            if (score <= worst)
                continue;
            let i = results.length;
            while (i > 0 && results[i - 1].score < score)
                i--;
            results.splice(i, 0, {g: cand.g, score, cost});
            if (results.length > keep)
                results.length = keep;
        }
        return at;
    }

    // Stage 2: what the final score weighs (FEATURES), for word w of stage 1 result r
    _features(c, r, w, prev) {
        const g = r.g;
        const f = new Float64Array(FEATURES.length);
        const start = this.gStart[g], n = this.gLen[g];
        const k0 = this.pool[start], k1 = this.pool[start + n - 1];
        const word = this.lex.word(w);
        f[F.loc] = c.M * r.cost;
        f[F.locN] = c.M * r.cost * c.precision / 10;
        f[F.freq] = this.lex.freq[w] / 255;
        f[F.start] = Math.min(4, (c.gx[0] - this.kx[k0]) ** 2 + (c.gy[0] - this.ky[k0]) ** 2);
        f[F.end] = Math.min(4, (c.gx[c.M - 1] - this.kx[k1]) ** 2 + (c.gy[c.M - 1] - this.ky[k1]) ** 2);
        f[F.len] = Math.abs(Math.log(Math.max(c.pathLen, 0.3) / Math.max(this.gPath[g], 0.3)));
        // the swipe and the word path compared point by point at the same share of their
        // length: how far apart on average, and how different once moved onto each other
        c.prop ??= proportional(c.gx, c.gy, c.M);
        const t = this._template(g);
        t.prop ??= proportional(t.x, t.y, t.n);
        const P = c.prop, T = t.prop;
        let mx = 0, my = 0;
        for (let i = 0; i < PROP; i++) {
            mx += P.x[i] - T.x[i];
            my += P.y[i] - T.y[i];
        }
        mx /= PROP;
        my /= PROP;
        let loc2 = 0, shape = 0;
        for (let i = 0; i < PROP; i++) {
            const dx = P.x[i] - T.x[i] - mx, dy = P.y[i] - T.y[i] - my;
            loc2 += dx * dx + dy * dy;
            const sx = (P.x[i] - P.cx) / P.size - (T.x[i] - T.cx) / T.size;
            const sy = (P.y[i] - P.cy) / P.size - (T.y[i] - T.cy) / T.size;
            shape += Math.hypot(sx, sy);
        }
        f[F.offset] = Math.hypot(mx, my);
        f[F.loc2] = loc2 / PROP;
        f[F.shape] = shape / PROP;
        f[F.letters] = n / 10;
        let upper = 0;
        for (const ch of word) {
            if (ch !== ch.toLowerCase())
                upper++;
        }
        f[F.acronym] = upper >= 2 ? 1 : 0;
        f[F.proper] = upper === 1 && word[0] !== word[0].toLowerCase() ? 1 : 0;
        f[F.rude] = this.lex.rude[w];
        f[F.short] = n <= 2 ? 1 : 0;
        // without a known word before it, how common a word is weighs on its own
        const known = this.context?.known(prev) ?? false;
        f[F.context] = known ? this.context.score(prev, word) : 0;
        f[F.freqNC] = known ? 0 : f[F.freq];
        return f;
    }

    // Why a word did or did not come out for a swipe (benchmark diagnostics):
    // {stage: first filter that drops it or 'score', text}
    explain(points, word) {
        const o = this.opts;
        const G = resample(scaleY(points, o.yScale), o.step);
        const M = G.length / 2;
        const gx = new Float64Array(M), gy = new Float64Array(M);
        let pathLen = 0;
        for (let i = 0; i < M; i++) {
            gx[i] = G[2 * i];
            gy[i] = G[2 * i + 1];
            if (i > 0)
                pathLen += Math.hypot(gx[i] - gx[i - 1], gy[i] - gy[i - 1]);
        }
        const w = this.lookup(word);
        const seq0 = w >= 0 ? this._seqOf(word) : null;
        const g = seq0 ? this._findGroup(seq0) : -1;
        if (g < 0)
            return {stage: 'none', text: `${word}: no path`};
        const start = this.gStart[g], n = this.gLen[g];
        const seq = [...this.pool.slice(start, start + n)];
        const dist = (k, i) => Math.hypot(gx[i] - this.kx[k], gy[i] - this.ky[k]);
        const d0 = dist(seq[0], 0), d1 = dist(seq[n - 1], M - 1);
        const maxDiff = o.lengthSlack + o.lengthShare * this.gPath[g];
        const out = [`${word}: keys ${seq.map(k => this.keys[k].ch).join('')}`,
            `start ${d0.toFixed(2)}/${o.startRadius}`, `end ${d1.toFixed(2)}/${o.endRadius}`,
            `len ${pathLen.toFixed(2)} vs ${this.gPath[g].toFixed(2)} (max diff ${maxDiff.toFixed(2)})`];
        // ordered: how far each letter is from the swipe after the previous letter's point
        let pos = 0, misses = 0;
        const pass = [];
        for (let i = 1; i < n - 1; i++) {
            let m = Infinity, at = pos;
            for (let j = pos; j < M; j++) {
                const d = dist(seq[i], j);
                if (d < m) {
                    m = d;
                    at = j;
                }
                if (d <= o.passRadius)
                    break;
            }
            if (m > o.passRadius)
                misses++;
            else
                pos = at;
            pass.push(`${this.keys[seq[i]].ch}:${m.toFixed(2)}`);
        }
        out.push(`pass ${pass.join(' ')}`);
        const cost = this._align(gx, gy, M, this._template(g), Infinity);
        out.push(`cost ${cost.toFixed(3)} geo ${(-o.geo * M * cost).toFixed(1)} prior ${this._wordPrior(w, n, null).toFixed(1)}`);
        const stage = d0 > o.startRadius ? 'start' : d1 > o.endRadius ? 'end'
            : Math.abs(this.gPath[g] - pathLen) > maxDiff ? 'length'
                : misses > this._missesAllowed(n) ? 'pass' : 'score';
        return {stage, text: out.join(' | ')};
    }

    // Letters a long word's swipe may pass far from (a slip, a corner cut short)
    _missesAllowed(n) {
        return Math.floor((n - 2) / this.opts.passMissEvery);
    }

    _prior(g, n, userCounts) {
        let best = -Infinity;
        this._forMembers(g, w => {
            best = Math.max(best, this._wordPrior(w, n, userCounts));
        });
        return best;
    }

    _wordPrior(w, n, userCounts) {
        const o = this.opts;
        let p = o.freq * this.lex.freq[w];
        if (this.lex.rude[w])
            p -= o.rude;
        if (n <= 2)
            p -= o.shortWord;
        const c = userCounts?.get(this.lex.word(w));
        if (c)
            p += o.user * Math.log2(1 + c);
        return p;
    }

    // Average weighted squared distance along the best monotonic alignment of the swipe
    // (gx, gy) with the word path t. Infinity once it cannot stay below `limit`.
    _align(gx, gy, M, t, limit) {
        const N = t.n, tx = t.x, ty = t.y, tw = t.w, cap = this.opts.cap * this.opts.cap;
        // two rows of the cost table, reused between calls; column 0 is a wall (Infinity)
        // that spares the inner loop the edge cases: cell j of the word path is index j + 1
        if (!this._rowA || this._rowA.length < N + 1) {
            this._rowA = new Float64Array(N + 64);
            this._rowB = new Float64Array(N + 64);
        }
        let prev = this._rowA, cur = this._rowB;
        prev.fill(Infinity, 0, N + 1);
        cur.fill(Infinity, 0, N + 1);
        prev[0] = 0;   // the start: before the first swipe point and the first letter
        const norm = M + N;
        const stop = limit * norm;
        // only cells near the diagonal (Sakoe-Chiba band)
        const W = Math.max(this.opts.bandMin, Math.ceil(this.opts.band * Math.max(M, N)));
        const slope = M > 1 ? (N - 1) / (M - 1) : 0;
        for (let i = 0; i < M; i++) {
            const c = Math.round(i * slope);
            const lo = Math.max(0, c - W), hi = Math.min(N - 1, c + W);
            const x = gx[i], y = gy[i];
            cur[lo] = Infinity;   // left of the band (or the wall)
            let left = Infinity, rowMin = Infinity;
            for (let j = lo; j <= hi; j++) {
                const dx = x - tx[j], dy = y - ty[j];
                let d = dx * dx + dy * dy;
                if (d > cap)
                    d = cap;
                // the cheapest way here: from above, diagonally or from the left
                const up = prev[j + 1], diag = prev[j];
                let best = up < diag ? up : diag;
                if (left < best)
                    best = left;
                left = best + d * tw[j];
                cur[j + 1] = left;
                if (left < rowMin)
                    rowMin = left;
            }
            if (rowMin > stop)
                return Infinity;
            const swap = prev;
            prev = cur;
            cur = swap;
            prev[0] = Infinity;
        }
        return prev[N] / norm;
    }
}

// PROP points evenly spread along the polyline (xs, ys), with its center and size
function proportional(xs, ys, n) {
    const cum = new Float64Array(n);
    for (let i = 1; i < n; i++)
        cum[i] = cum[i - 1] + Math.hypot(xs[i] - xs[i - 1], ys[i] - ys[i - 1]);
    const total = cum[n - 1];
    const x = new Float64Array(PROP), y = new Float64Array(PROP);
    let j = 0;
    for (let i = 0; i < PROP; i++) {
        const at = total * i / (PROP - 1);
        while (j < n - 2 && cum[j + 1] < at)
            j++;
        const seg = cum[j + 1] - cum[j];
        const u = n < 2 || seg <= 0 ? 0 : Math.min(1, (at - cum[j]) / seg);
        x[i] = n < 2 ? xs[0] : xs[j] + (xs[j + 1] - xs[j]) * u;
        y[i] = n < 2 ? ys[0] : ys[j] + (ys[j + 1] - ys[j]) * u;
    }
    let cx = 0, cy = 0, x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
    for (let i = 0; i < PROP; i++) {
        cx += x[i];
        cy += y[i];
        x0 = Math.min(x0, x[i]);
        x1 = Math.max(x1, x[i]);
        y0 = Math.min(y0, y[i]);
        y1 = Math.max(y1, y[i]);
    }
    return {x, y, cx: cx / PROP, cy: cy / PROP, size: Math.max(1, x1 - x0, y1 - y0)};
}

function scaleY(points, f) {
    if (f === 1)
        return points;
    const out = points.slice();
    for (let i = 1; i < out.length; i += 2)
        out[i] *= f;
    return out;
}

// Points every `step` along the polyline [x0, y0, x1, y1, ...], first and last included
export function resample(points, step) {
    const n = points.length / 2;
    if (n === 0)
        return [];
    const out = [points[0], points[1]];
    let carry = 0;
    for (let i = 1; i < n; i++) {
        const x0 = points[2 * i - 2], y0 = points[2 * i - 1];
        const x1 = points[2 * i], y1 = points[2 * i + 1];
        const d = Math.hypot(x1 - x0, y1 - y0);
        if (d === 0)
            continue;
        let t = step - carry;
        while (t <= d) {
            out.push(x0 + (x1 - x0) * t / d, y0 + (y1 - y0) * t / d);
            t += step;
        }
        carry = d - (t - step);
    }
    const lx = points[2 * n - 2], ly = points[2 * n - 1];
    const px = out[out.length - 2], py = out[out.length - 1];
    if (Math.hypot(lx - px, ly - py) > step * 0.3)
        out.push(lx, ly);
    return out;
}

// The letter keys of a laid-out page (model.js layoutPage) in key units
export function keysFromGeometry(geometry) {
    const keys = [];
    for (const k of geometry.keys) {
        const t = k.key.type === 'char' ? k.key.text : null;
        if (!t || t.length !== 1 || t.toLowerCase() === t.toUpperCase())
            continue;
        keys.push({
            ch: t.toLowerCase(),
            x: (k.x + k.w / 2 - geometry.pageX) / geometry.unit,
            // rows counted from the first letter row: the same with or without a number row
            y: (k.y + k.h / 2) / geometry.rowH - (geometry.letterRow ?? 0),
        });
    }
    return keys;
}
