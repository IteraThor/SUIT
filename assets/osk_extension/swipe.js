// SUIT keyboard: swipe typing ("glide", like Gboard). A finger that starts on a letter and
// travels on draws a fading trail; while it moves, the strip above the keys shows the best
// words so far (the best in the middle); on release the best word is typed with a space
// before it where one belongs, and the strip keeps the next best ones: tapping one swaps it
// in. Backspace right after a swiped word takes the word back.
//
// The decoder (glide.js) needs a word list per layout (dict/<layout>.txt, -ctx.txt): it
// loads in small steps while the shell is idle. A swipe that comes before it is ready waits
// ("…" in the strip) and is typed once it is; loading hurries meanwhile, and a key typed in
// the wait finishes it at once, so the text keeps its order.
//
// The same strip serves the typing aids for tapped words (typing.js): suggestions for the word
// being typed (a tap swaps it in), the next word's predictions after a space, autocorrect when
// a space or punctuation ends a misspelt word (Backspace right after undoes it), and a capital
// where a sentence starts. Each can be turned off; none works in passwords, terminals, the
// shell's own entries or technician mode.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import * as Glide from './glide.js';
import * as Model from './model.js';
import * as Typing from './typing.js';

const START_UNITS = 0.55;      // finger travel, in key pitches, that turns a key press into a swipe
const SHORT_UNITS = 1.5;       // a swipe this short only types words from its first to its last key
const LOAD_DELAY_MS = 500;     // the word list loads once the keyboard has slid in
const TRAIL_MS = 280;          // how long the trail stays behind the moving finger
const TRAIL_FADE_MS = 200;     // ...and after it lifts
const TRAIL_RGB = [0.659, 0.780, 0.980];   // #a8c7fa, the accent of the theme
const PREVIEW_EVERY_MS = 90;   // live decoding while the finger moves
const STEP_BUDGET_MS = 6;      // loading work per idle callback
const HURRY_BUDGET_MS = 40;    // ...while a swipe waits for it
const ECHO_US = 500000;        // an app that never tells its text moves the cursor within this after our typing
const FRESH_REPORT_US = 300000;   // the app told its text this recently: that is the new field's
const CURSOR_CHECK_MS = 150;   // a cursor move of the app's own waits this long for its new text
const KEEP_BEFORE = 300;       // characters before the cursor kept for the next word's context
const LEARN_AFTER = 2;         // an unknown word typed this often becomes a word of the lists
const LEARNED_FREQ = 120;      // ...this frequent
const MAX_WORDS = 3000;        // per kind and language in the user's word file
const WORDS_PATH = GLib.build_filenamev([GLib.get_user_state_dir(), 'suit', 'osk-words.json']);
const OPENERS = '([{"\'„“‘«‹¿¡/@#';
const ENDS_WORD = /^[ .,!?;:)\]}"”»…]$/u;   // what a word is corrected at
const SENTENCE_END = '.!?…';

const isLetter = ch => ch.length === 1 && ch.toLowerCase() !== ch.toUpperCase();

// ---- shared state (one per extension enable, kept in the extension's context) ---------------
// Word lists, loaded one layout at a time, and the user's own words. A layout's list serves
// the typing aids (typing.js index) and, built on top when swiping is on, the swipe decoder.
export class GlideShared {
    constructor(dir) {
        this._dir = dir;
        this._entries = new Map();   // layout id -> {state, lexicon, context, keys, index, decoder}
        this._gen = 0;               // unload() makes loads still running stop
        this._jobs = new Set();      // loading work running in idle time: {steps, gen, id, done}
        this._hurry = false;         // a swipe waits: bigger steps until the loading is done
        this.paused = false;         // tests: loading waits for finishNow()
        this._onReady = new Set();   // callbacks: a layout's word list has loaded
        this.capsApps = new Set();   // apps (WM class) seen asking for capitals in some field
        this.words = new UserWords();
    }

    // Calls fn(layoutId) whenever a word list has loaded; returns what stops it
    onReady(fn) {
        this._onReady.add(fn);
        return () => this._onReady.delete(fn);
    }

    _entry(layoutId) {
        const e = this._entries.get(layoutId);
        if (!e)
            this._load(layoutId);
        return e?.state === 'ready' ? e : null;
    }

    // The ready swipe decoder for a layout, or null (and loading or building starts)
    decoder(layoutId) {
        this._entry(layoutId);
        const e = this._entries.get(layoutId);
        if (e.state !== 'ready') {
            e.wantDecoder = true;
            return null;
        }
        if (!e.decoder && !e.building)
            this._buildDecoder(layoutId, e);
        return e.decoder;
    }

    // The ready word index (typing aids) for a layout, or null (and loading starts)
    index(layoutId) {
        return this._entry(layoutId)?.index ?? null;
    }

    // Whether the layout's swipe decoder is on its way (a swipe now can wait for it)
    pending(layoutId) {
        const e = this._entries.get(layoutId);
        return e?.state === 'loading' || (e?.state === 'ready' && e.building);
    }

    // A swipe waits: loading takes bigger steps until it is done, or until a finger is on
    // the keys again (on: false; big steps would leave its swipe with too few points)
    hurry(on = true) {
        this._hurry = on && this._jobs.size > 0;
    }

    // A key typed while a swipe waits: the loading that is under way finishes now (the shell
    // stands still that long). False when it could not (the files are still being read).
    finishNow() {
        if (!this._jobs.size)
            return false;
        // the decoder's build is a job of its own when swiping was turned on later
        while (this._jobs.size) {
            for (const job of [...this._jobs]) {
                if (!job.run(Infinity))
                    GLib.source_remove(job.id);
            }
        }
        return true;
    }

    _load(layoutId) {
        const entry = {state: 'loading', decoder: null, index: null, building: false};
        this._entries.set(layoutId, entry);
        const file = name => Gio.File.new_for_path(GLib.build_filenamev([this._dir, 'dict', name]));
        const read = async name => {
            const [bytes] = await file(name).load_contents_async(null);
            return new TextDecoder().decode(bytes);
        };
        const gen = this._gen;
        const self = this;
        const run = async () => {
            if (!file(`${layoutId}.txt`).query_exists(null)) {
                entry.state = 'none';
                return;
            }
            const lexText = await read(`${layoutId}.txt`);
            const ctxText = file(`${layoutId}-ctx.txt`).query_exists(null) ? await read(`${layoutId}-ctx.txt`) : null;
            const lexicon = new Glide.Lexicon();
            const page = Model.getPage(layoutId, 'letters', 'normal', 1);
            const keys = Glide.keysFromGeometry(Model.layoutPage(page, 1000, 500));
            const context = ctxText !== null ? new Glide.Context() : null;
            const index = new Typing.WordIndex(lexicon, context, keys);
            // one job, so that finishNow() can run all of it at once
            await this._idleSteps((function* () {
                yield* lexicon.parse(lexText);
                if (context)
                    yield* context.parse(ctxText);
                yield* index.build();
                self._ready(layoutId, entry, {lexicon, context, keys, index, gen});
                if (entry.building)
                    yield* self._decoderSteps(layoutId, entry);
            })(), gen);
        };
        run().catch(e => {
            entry.state = 'failed';
            if (!this._destroyed && gen === this._gen)
                console.warn(`[SUIT Keyboard] cannot load the ${layoutId} word list: ${e.message}`);
        });
    }

    _ready(layoutId, entry, parts) {
        // the words the user taught it (the decoder, built next, takes them from the lexicon)
        for (const word of this.words.learned(layoutId)) {
            if (!parts.index.known(word))
                parts.lexicon.add(word, LEARNED_FREQ);
        }
        Object.assign(entry, parts);
        entry.state = 'ready';
        entry.building = !!entry.wantDecoder;   // before the callbacks, which may ask for it
        // one word list at a time: a layout no longer in use gives its memory back
        for (const [id, e] of this._entries) {
            if (id !== layoutId && e.state === 'ready')
                this._entries.delete(id);
        }
        this._notify(layoutId);
    }

    _notify(layoutId) {
        for (const fn of [...this._onReady])
            fn(layoutId);
    }

    _buildDecoder(layoutId, entry) {
        entry.building = true;
        const gen = this._gen;
        this._idleSteps(this._decoderSteps(layoutId, entry), gen).catch(e => {
            entry.building = false;
            if (!this._destroyed && gen === this._gen)
                console.warn(`[SUIT Keyboard] cannot build the ${layoutId} swipe decoder: ${e.message}`);
        });
    }

    *_decoderSteps(layoutId, entry) {
        const token = entry.buildToken = {};
        const decoder = new Glide.Decoder(entry.lexicon, entry.keys, {deferred: true, templateCache: 4000});
        yield* decoder.build();
        entry.building = false;
        if (this._entries.get(layoutId) !== entry || entry.buildToken !== token)
            return;
        decoder.context = entry.context;
        entry.decoder = decoder;
        this._notify(layoutId);
    }

    // A word the user typed often enough: the typing aids know it, swiping too
    learn(layoutId, word) {
        const e = this._entries.get(layoutId);
        if (e?.state !== 'ready' || e.index.known(word))
            return;
        if (e.decoder)
            e.decoder.addWord(word, LEARNED_FREQ);
        if (!e.index.known(word))   // not swipeable (one key): the lexicon alone
            e.lexicon.add(word, LEARNED_FREQ);
    }

    // Runs a building generator while the shell is idle, a few ms at a time
    _idleSteps(steps, gen) {
        return new Promise((resolve, reject) => {
            const job = {};
            const done = (fn, arg) => {
                this._jobs.delete(job);
                if (!this._jobs.size)
                    this._hurry = false;
                fn(arg);
                return false;
            };
            // true while there is more to do
            job.run = budgetMs => {
                if (this._destroyed || gen !== this._gen)
                    return done(reject, new Error('stopped'));
                const until = GLib.get_monotonic_time() + budgetMs * 1000;
                try {
                    do {
                        if (steps.next().done)
                            return done(resolve);
                    } while (GLib.get_monotonic_time() < until);
                } catch (e) {
                    return done(reject, e);
                }
                return true;
            };
            job.id = GLib.idle_add(GLib.PRIORITY_LOW, () => this.paused ||
                job.run(this._hurry ? HURRY_BUDGET_MS : STEP_BUDGET_MS) ? GLib.SOURCE_CONTINUE : GLib.SOURCE_REMOVE);
            this._jobs.add(job);
        });
    }

    // Swipe typing and the typing aids turned off: the word lists give their memory back (and
    // loading stops)
    unload() {
        this._gen++;
        this._entries.clear();
    }

    // Swipe typing alone turned off: the decoders go, the word lists stay for the typing aids
    dropDecoders() {
        for (const e of this._entries.values()) {
            e.decoder = null;
            e.buildToken = null;
        }
    }

    destroy() {
        this._destroyed = true;
        for (const job of this._jobs)
            GLib.source_remove(job.id);
        this._jobs.clear();
        this._entries.clear();
        this.words.flush();
    }
}

// The user's own words, in ~/.local/state/suit/osk-words.json:
// {"picked": {layout: {word: count}}, "typed": {layout: {word: count}}}
// picked: chosen from the strip (ranks them higher); typed: unknown words typed by tapping
// (swipeable once typed LEARN_AFTER times). Never filled from password fields.
class UserWords {
    constructor() {
        this._data = {picked: {}, typed: {}};
        try {
            const [ok, bytes] = GLib.file_get_contents(WORDS_PATH);
            if (ok) {
                const d = JSON.parse(new TextDecoder().decode(bytes));
                this._data.picked = d.picked ?? {};
                this._data.typed = d.typed ?? {};
            }
        } catch {}
        this._maps = new Map();
        this._kept = new Map();
    }

    // word -> count of the words picked from the strip (the decoder's userCounts)
    picked(layoutId) {
        let m = this._maps.get(layoutId);
        if (!m) {
            m = new Map(Object.entries(this._data.picked[layoutId] ?? {}));
            this._maps.set(layoutId, m);
        }
        return m;
    }

    pick(layoutId, word) {
        const m = this.picked(layoutId);
        m.set(word, (m.get(word) ?? 0) + 1);
        if (m.size > MAX_WORDS) {
            const kept = Object.entries(trim(Object.fromEntries(m)));
            m.clear();
            for (const [w, n] of kept)
                m.set(w, n);
        }
        this._data.picked[layoutId] = Object.fromEntries(m);
        this._save();
    }

    // An unknown word was typed: true once it should become swipeable
    typed(layoutId, word) {
        const t = this._data.typed[layoutId] ??= {};
        // own counts only: "constructor" is a word too
        t[word] = (Object.hasOwn(t, word) && typeof t[word] === 'number' ? t[word] : 0) + 1;
        this._data.typed[layoutId] = trim(t);
        this._save();
        return t[word] === LEARN_AFTER;
    }

    learned(layoutId) {
        return Object.entries(this._data.typed[layoutId] ?? {}).filter(([, n]) => n >= LEARN_AFTER).map(([w]) => w);
    }

    // Words the user kept as typed (an autocorrection undone, the typed word picked): never
    // corrected again in this session
    kept(layoutId) {
        let set = this._kept.get(layoutId);
        if (!set) {
            set = new Set();
            this._kept.set(layoutId, set);
        }
        return set;
    }

    _save() {
        if (this._saveId)
            return;
        this._saveId = GLib.timeout_add_seconds(GLib.PRIORITY_LOW, 2, () => {
            this._saveId = 0;
            this._write();
            return GLib.SOURCE_REMOVE;
        });
    }

    flush() {
        if (!this._saveId)
            return;
        GLib.source_remove(this._saveId);
        this._saveId = 0;
        this._write();
    }

    _write() {
        try {
            GLib.mkdir_with_parents(GLib.path_get_dirname(WORDS_PATH), 0o700);
            // the words people type are theirs alone
            GLib.file_set_contents_full(WORDS_PATH, JSON.stringify(this._data),
                GLib.FileSetContentsFlags.CONSISTENT, 0o600);
        } catch (e) {
            console.warn(`[SUIT Keyboard] cannot save ${WORDS_PATH}: ${e.message}`);
        }
    }
}

function trim(counts) {
    const entries = Object.entries(counts);
    if (entries.length <= MAX_WORDS)
        return counts;
    entries.sort((a, b) => b[1] - a[1]);
    return Object.fromEntries(entries.slice(0, MAX_WORDS));
}

// ---- the trail ----------------------------------------------------------------------------
class Trail {
    constructor(parent) {
        this.area = new St.DrawingArea({reactive: false, visible: false});
        parent.add_child(this.area);
        this.area.connect('repaint', a => this._paint(a));
        this._points = [];   // [x, y, time] in the area's coordinates
        this._lifted = 0;
        this._timeline = new Clutter.Timeline({actor: this.area, duration: 1000, repeat_count: -1});
        this._timeline.connect('new-frame', () => {
            if (this._prune())
                this.area.queue_repaint();
            else
                this._stop();
        });
    }

    setSize(w, h, width) {
        this.area.set_size(Math.max(1, Math.round(w)), Math.max(1, Math.round(h)));
        this._width = width;
    }

    begin(points) {
        this._lifted = 0;
        this._points = points.map(p => [...p]);
        this.area.show();
        this.area.queue_repaint();
        if (!this._timeline.is_playing())
            this._timeline.start();
    }

    add(x, y, t) {
        this._points.push([x, y, t]);
        this.area.queue_repaint();
    }

    lift() {
        this._lifted = GLib.get_monotonic_time();
    }

    clear() {
        this._points = [];
        this._stop();
    }

    _stop() {
        this._timeline.stop();
        this.area.hide();
    }

    // Drops what has faded; false when nothing is left
    _prune() {
        const now = GLib.get_monotonic_time();
        if (this._lifted && now - this._lifted > TRAIL_FADE_MS * 1000)
            this._points = [];
        const keep = TRAIL_MS * 1000;
        let i = 0;
        while (i < this._points.length - 1 && now - this._points[i][2] > keep)
            i++;
        if (i > 0)
            this._points.splice(0, i);
        return this._points.length > 0;
    }

    _paint(area) {
        const cr = area.get_context();
        const pts = this._points;
        const now = GLib.get_monotonic_time();
        const fade = this._lifted ? Math.max(0, 1 - (now - this._lifted) / (TRAIL_FADE_MS * 1000)) : 1;
        cr.setLineCap(1);   // round
        cr.setLineJoin(1);
        // SOURCE: where segments overlap the newer one wins instead of the two adding up
        // into dark dots at every joint
        cr.setOperator(1);
        for (let i = 1; i < pts.length; i++) {
            const life = Math.max(0, 1 - (now - pts[i][2]) / (TRAIL_MS * 1000));
            if (life <= 0)
                continue;
            cr.setSourceRGBA(...TRAIL_RGB, 0.9 * life * fade);
            cr.setLineWidth(this._width * (0.3 + 0.7 * life));
            cr.moveTo(pts[i - 1][0], pts[i - 1][1]);
            cr.lineTo(pts[i][0], pts[i][1]);
            cr.stroke();
        }
        cr.$dispose();
    }

    destroy() {
        this._timeline.stop();
        this._timeline = null;
    }
}

// ---- the controller (one per keyboard) ------------------------------------------------------
export class GlideController {
    constructor(kb) {
        this._kb = kb;
        this._shared = kb._ctx.glide;
        this._last = null;        // the swiped word right before the cursor: {word, leading, alts, layout}
        this._phantom = false;    // a swiped word was typed without its space after it
        this._tapWord = '';       // letters tapped since the last word break (learning)
        // The text before the cursor as best known: what the app last reported, plus what
        // we typed since. null: unknown. Partial: only our own typing, not from the start.
        this._before = null;
        this._partial = false;
        this._actedAt = 0;        // our last change of the text
        this._reportAt = 0;       // the app's last report of its text
        this._cursorRel = null;   // the cursor relative to its window
        this._preview = 0;        // idle source of the live decoding
        this._aid = null;         // what the strip offers for tapped words: {kind, partial, prev, items}
        this._aidKey = null;
        this._corrected = null;   // the autocorrection right before the cursor: {from, to, sep}
        this._reverted = null;    // the word an undo of it brought back (the strip offers fixes)
        this._held = [];          // swipes waiting for the word list, oldest first

        this._trail = new Trail(kb._overlay);
        this._buildStrip();
        this._surroundingId = Main.inputMethod.connect('surrounding-text-set', () => this._onSurrounding());
        // the strip's words once the word list has loaded
        this._stopReady = this._shared.onReady(id => {
            if (id !== kb._state.layoutId)
                return;
            this._scheduleAids();
            if (this._held.length && this._decoder())
                this._flushHeld();
        });
    }

    _buildStrip() {
        const kb = this._kb;
        this._strip = new St.BoxLayout({style_class: 'suit-osk-glide-strip', x_expand: true, visible: false});
        this._slots = [0, 1, 2].map(i => {
            const button = new St.Button({style_class: 'suit-osk-glide-word', x_expand: true, can_focus: false,
                label: ''});
            if (i === 1)
                button.add_style_class_name('primary');
            button.connect('clicked', () => this._pick(i));
            return button;
        });
        const divider = () => new St.Widget({style_class: 'suit-osk-glide-divider', y_expand: false,
            y_align: Clutter.ActorAlign.CENTER});
        this._strip.add_child(this._slots[0]);
        this._strip.add_child(divider());
        this._strip.add_child(this._slots[1]);
        this._strip.add_child(divider());
        this._strip.add_child(this._slots[2]);
        kb._toolbar.insert_child_above(this._strip, kb._suggestions);
    }

    // ---- when it applies -------------------------------------------------------------------
    get _enabled() {
        const kb = this._kb;
        return kb._ctx.config.glide !== false && this._fieldAllows && kb._state.page === 'letters';
    }

    // Text fields only: no passwords, PINs, addresses, numbers or terminals
    get _fieldAllows() {
        const im = Main.inputMethod;
        const P = Clutter.InputContentPurpose, H = Clutter.InputContentHintFlags;
        if (im.currentFocus && ![P.NORMAL, P.ALPHA, P.NAME].includes(im.content_purpose))
            return false;
        return (im.content_hints & (H.HIDDEN_TEXT | H.SENSITIVE_DATA)) === 0;
    }

    _decoder() {
        return this._shared.decoder(this._kb._state.layoutId);
    }

    // Starts loading the word list of the current layout (when the keyboard shows)
    prepare() {
        if (!this._wordsOn)
            return;
        this._kb._timeout('glide-load', LOAD_DELAY_MS, () => {
            if (this._kb._ctx.config.glide !== false)
                this._shared.decoder(this._kb._state.layoutId);
            else
                this._shared.index(this._kb._state.layoutId);
        });
    }

    // The settings changed: word lists for what is on now, and the strip anew
    configChanged() {
        this._aidKey = null;
        this.prepare();
        this._scheduleAids();
    }

    // ---- typing aids: when they apply ---------------------------------------------------------
    get _wordsOn() {
        const c = this._kb._ctx.config;
        return c.glide !== false || c.suggestions !== false || c.autocorrect !== false;
    }

    // Text fields of apps (not the shell's own entries: commands, searches, network names), on
    // the keys (not technician mode or the snippets)
    get _aidsField() {
        const kb = this._kb;
        return this._fieldAllows && !(global.stage.key_focus instanceof Clutter.Text) &&
            !kb._onPcPage() && !kb._snippetsOpen;
    }

    get _suggestOn() {
        return this._kb._ctx.config.suggestions !== false && this._aidsField;
    }

    // Corrections need the app's text (to replace a word) and a field meant for words: not names
    // or what the app wants in lower case, capitals or title case (user names, codes). (Spell
    // checking is no sign: Chromium asks for it in text areas but not in plain inputs.)
    get _correctOn() {
        const im = Main.inputMethod, H = Clutter.InputContentHintFlags;
        if (this._kb._ctx.config.autocorrect === false || !this._aidsField ||
            im.content_purpose === Clutter.InputContentPurpose.NAME ||
            (im.content_hints & (H.LOWERCASE | H.UPPERCASE | H.TITLECASE)))
            return false;
        return this._surroundingBefore() !== null;
    }

    // Capitals: 'sentences', 'words' (names) or 'off'. Most apps never say (GTK fields send no
    // hints): sentences in normal text fields. An app that asked for them in some field (Chromium:
    // autocapitalize) is believed where it does not.
    _capsMode() {
        const im = Main.inputMethod, H = Clutter.InputContentHintFlags, P = Clutter.InputContentPurpose;
        if (this._kb._ctx.config.auto_caps === false || !this._aidsField)
            return 'off';
        const hints = im.content_hints;
        if (hints & (H.LOWERCASE | H.UPPERCASE))
            return 'off';
        if (im.content_purpose === P.NAME || (hints & H.TITLECASE))
            return 'words';
        if (im.content_purpose !== P.NORMAL)
            return 'off';
        const app = global.display.focus_window?.get_wm_class() ?? '';
        if (hints & H.AUTO_CAPITALIZATION) {
            this._shared.capsApps.add(app);
            return 'sentences';
        }
        return app && this._shared.capsApps.has(app) ? 'off' : 'sentences';
    }

    _index() {
        return this._shared.index(this._kb._state.layoutId);
    }

    // ---- the gesture -----------------------------------------------------------------------
    // A key press: note where it started (only presses on letters can become swipes)
    down(tr, x, y) {
        const s = tr.key?.spec;
        this._shared.hurry(false);
        if (s?.type === 'char' && isLetter(s.text) && this._enabled &&
            (this._decoder() || this._shared.pending(this._kb._state.layoutId)))
            tr.path = [[x, y, GLib.get_monotonic_time()]];
    }

    // A move of a key press: true when it is (now) a swipe and handled here
    move(tr, x, y) {
        if (tr.mode === 'glide') {
            const t = GLib.get_monotonic_time();
            tr.path.push([x, y, t]);
            if (this._trailOn)
                this._trail.add(x, y, t);
            this._schedulePreview(tr);
            return true;
        }
        if (!tr.path || tr.mode !== 'key' || tr.done)
            return false;
        tr.path.push([x, y, GLib.get_monotonic_time()]);
        const g = this._geometry();
        if (!g || Math.hypot(x - tr.x0, y - tr.y0) < START_UNITS * g.unit)
            return false;
        // A swipe: the key press it started as types nothing
        const kb = this._kb;
        kb._clearTimeout(`long-${tr.id}`);
        if (tr.key)
            kb._setPressed(tr.key, false);
        kb._hidePreview(true);
        tr.key = null;
        tr.mode = 'glide';
        if (!this._decoder())   // the word list is still loading: the word comes when it is
            this._fillStrip(['…'], false);
        if (this._trailOn) {
            this._trail.setSize(kb._areaW, kb._areaH, Math.max(4, g.rowH * 0.16));
            this._trail.begin(tr.path);
        }
        this._schedulePreview(tr);
        return true;
    }

    get _trailOn() {
        return this._kb._ctx.config.glideTrail !== false;
    }

    // The finger lifted: type the best word (or, while the word list loads, once it is ready)
    end(tr) {
        this._stopPreview();
        this._trail.lift();
        const end = tr.path[tr.path.length - 1];
        const swipe = {
            units: this._toKeyUnits(tr.path),
            short: this._pathUnits(tr.path) < SHORT_UNITS,
            first: this._letterAt(tr.path[0]),
            last: this._letterAt(end),
            key: this._kb._keyAt(end[0], end[1])?.spec ?? null,
            layout: this._kb._state.layoutId,
        };
        if (this._held.length || (!this._decoder() && this._shared.pending(swipe.layout))) {
            this._held.push(swipe);
            this._shared.hurry();
            this._fillStrip(['…'], false);
            return;
        }
        this._typeSwipe(swipe);
    }

    _typeSwipe(swipe) {
        let words = this._decodeUnits(swipe.units, 3);
        // A short slide is a swipe only for a word from the key it started on to the key
        // it ended on ("we" from w to e); a finger that slid on to correct its tap types
        // the key it ended on
        if (words.length && swipe.short)
            words = words.filter(w => w[0].toLowerCase() === swipe.first && w[w.length - 1].toLowerCase() === swipe.last);
        if (words.length) {
            this._typeSwiped(words, swipe.layout);
            return;
        }
        // No word fits: the key under the finger, as without swiping
        this._restoreStrip();
        if (swipe.key?.type === 'char')
            this._kb._typeChar(swipe.key);
    }

    // Types the swipes that waited for the word list, once it is ready. now: something else
    // is typed next, so the loading finishes at once and the text keeps its order.
    _flushHeld(now = false) {
        if (!this._held.length)
            return;
        if (!this._decoder() && this._shared.pending(this._held[0].layout)) {
            if (!now || !this._shared.finishNow())
                return;
            // finishing called the ready callback, which typed them
            if (!this._held.length)
                return;
        }
        const held = this._held;
        this._held = [];
        for (const swipe of held) {
            if (swipe.layout === this._kb._state.layoutId)
                this._typeSwipe(swipe);
        }
    }

    cancel() {
        this._stopPreview();
        this._trail.clear();
        this._restoreStrip();
    }

    _decodeUnits(units, max) {
        const decoder = this._decoder();
        if (!decoder)
            return [];
        return decoder.decode(units, this._decodeOpts(max)).map(r => this._written(r.word));
    }

    // A decoded word as people write it (abend -> Abend)
    _written(word) {
        return this._index()?.written(word) ?? word;
    }

    _decodeOpts(max) {
        return {max, prev: this._prevWord(), userCounts: this._shared.words.picked(this._kb._state.layoutId)};
    }

    _letterAt([x, y]) {
        const s = this._kb._keyAt(x, y)?.spec;
        return s?.type === 'char' ? s.text.toLowerCase() : null;
    }

    _pathUnits(path) {
        const p = this._toKeyUnits(path);
        let len = 0;
        for (let i = 2; i < p.length; i += 2)
            len += Math.hypot(p[i] - p[i - 2], p[i + 1] - p[i - 1]);
        return len;
    }

    _geometry() {
        return this._kb._pages.get(this._kb._currentPage)?.geometry ?? null;
    }

    _toKeyUnits(path) {
        const g = this._geometry();
        const out = new Array(path.length * 2);
        path.forEach(([x, y], i) => {
            out[2 * i] = (x - g.pageX) / g.unit;
            out[2 * i + 1] = y / g.rowH - g.letterRow; // as keysFromGeometry
        });
        return out;
    }

    // The words so far, in the strip while the finger moves. Decoding a long swipe takes
    // longer than a frame: it runs in small steps between frames, one at a time.
    _schedulePreview(tr) {
        if (this._kb._ctx.config.glidePreview === false || tr.previewQueued || this._preview)
            return;
        tr.previewQueued = true;
        this._kb._timeout('glide-preview', PREVIEW_EVERY_MS, () => {
            tr.previewQueued = false;
            const decoder = this._decoder();
            if (!decoder || !this._gliding(tr))
                return;
            const steps = decoder.decodeSteps(this._toKeyUnits(tr.path), this._decodeOpts(3));
            this._preview = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
                const end = GLib.get_monotonic_time() + STEP_BUDGET_MS * 1000;
                let r;
                do
                    r = steps.next();
                while (!r.done && GLib.get_monotonic_time() < end);
                if (!r.done)
                    return GLib.SOURCE_CONTINUE;
                this._preview = 0;
                if (this._gliding(tr) && r.value.length)
                    this._fillStrip(r.value.map(w => this._cased(this._written(w.word))), false);
                return GLib.SOURCE_REMOVE;
            });
        });
    }

    _gliding(tr) {
        return tr.mode === 'glide' && !tr.done && !tr.finished && this._kb._trackers.get(tr.id) === tr;
    }

    _stopPreview() {
        this._kb._clearTimeout('glide-preview');
        if (this._preview)
            GLib.source_remove(this._preview);
        this._preview = 0;
    }

    // ---- typing ----------------------------------------------------------------------------
    _cased(word) {
        const shift = this._kb._state.shift;
        if (shift === 'locked')
            return [...word].map(Model.upper).join('');
        if (shift === 'once') {
            const [first, ...rest] = word;
            return Model.upper(first) + rest.join('');
        }
        return word;
    }

    _typeSwiped(words, layout) {
        const kb = this._kb;
        const capital = this._capitalAfterSpace();
        // all cased now: typing the word turns a one-time shift off
        const alts = words.map(w => capital ? Typing.capitalize(w) : this._cased(w));
        const word = alts[0];
        const leading = this._needsSpace() ? ' ' : '';
        kb._emitter.commit(leading + word);
        this._noteTyped(leading + word);
        this._tapWord = '';
        kb._state.afterChar();
        kb._refreshKeys();
        this._last = {word, leading, alts, layout};
        this._phantom = true;
        this._reverted = null;
        this._aid = null;
        this._aidKey = null;
        this._corrected = null;
        this._showStrip();
        this._autoCaps(true);
    }

    // A tap types `text` (keyboard.js _typeText): the swiped or picked word's space goes in
    // first where a word follows, and a word that a space or punctuation ends is corrected
    // when it was misspelt (autocorrect)
    type(text) {
        this._flushHeld(true);
        text = this._beforeText(text);
        const fix = this._fixFor(text);
        this._corrected = null;
        if (fix) {
            this._deleteBack([...fix.from].length, fix.to + text);
            this._corrected = {from: fix.from, to: fix.to, sep: text};
            this._tapWord = '';   // a typo: nothing to learn
        } else {
            this._kb._emitter.commit(text);
            this._noteTyped(text);
        }
        this._afterText(text);
    }

    // The text changed by a tap (typing, Backspace) or the page did: the capital where a
    // sentence starts now, the strip in a moment. True when the shift state changed.
    textChanged() {
        this._scheduleAids();
        return this._autoCaps(false);
    }

    _beforeText(text) {
        const first = text[0] ?? '';
        let out = text;
        if (this._phantom && (isLetter(first) || /\d/.test(first)))
            out = ` ${text}`;
        this._phantom = false;
        this._last = null;
        this._aid = null;
        return out;
    }

    _afterText(text) {
        const t = text.trimStart();
        if (t.length === 1 && isLetter(t)) {
            if (t !== text)
                this._tapWord = '';
            this._tapWord += t;
            return;
        }
        this._learnTapWord();
    }

    // A word break that is not text (Enter): a new line, or a sent message and an empty field
    wordBreak() {
        this._flushHeld(true);
        this._learnTapWord();
        this._phantom = false;
        this._last = null;
        this._aid = null;
        this._corrected = null;
        this._hideStrip();
        this._noteTyped('\n');
    }

    // An unknown word typed by tapping: typed often enough, the lists learn it
    _learnTapWord() {
        const word = this._tapWord;
        this._tapWord = '';
        if ([...word].length < 2 || !this._fieldAllows || !this._wordsOn)
            return;
        const layout = this._kb._state.layoutId;
        const index = this._shared.index(layout);
        if (!index || index.known(word))
            return;
        if (this._shared.words.typed(layout, word))
            this._shared.learn(layout, word);
    }

    // A word the user wants as typed: never corrected again this session, and learnt like a
    // typed word
    _keepWord(word) {
        const layout = this._kb._state.layoutId;
        this._shared.words.kept(layout).add(word);
        if ([...word].length >= 2 && this._fieldAllows && this._shared.words.typed(layout, word))
            this._shared.learn(layout, word);
    }

    // Backspace: right after an autocorrection it brings the typed word back; right after a
    // swiped word it takes the word back. True when handled.
    backspace() {
        this._flushHeld(true);
        if (this._revert())
            return true;
        const last = this._last;
        this._phantom = false;
        this._last = null;
        this._aid = null;
        this._corrected = null;
        if (this._tapWord)
            this._tapWord = this._tapWord.slice(0, -1);
        if (!last) {
            this._noteDeleted(1);
            return false;
        }
        // Only the word goes, the space before it stays (like Gboard): letters tapped next
        // start a new word
        this._deleteBack([...last.word].length);
        return true;
    }

    // Undoes the autocorrection right before the cursor: the word as typed, and with a space
    // after it the space only where the next word needs it (as after a swipe)
    _revert() {
        const c = this._corrected;
        this._corrected = null;
        if (!c || this._before === null || !this._before.endsWith(c.to + c.sep) || this._reportAt < this._actedAt)
            return false;
        const space = c.sep === ' ';
        this._deleteBack([...(c.to + c.sep)].length, c.from + (space ? '' : c.sep));
        this._phantom = space;
        this._reverted = c.from;
        this._last = null;
        this._aid = null;
        this._tapWord = '';
        this._keepWord(c.from);
        return true;
    }

    // The autocorrection for the word before the cursor when `sep` ends it: {from, to} or null.
    // Only for a word just typed key by key, at the end of a word, with the app's text known
    // and up to date (a word is replaced through it).
    _fixFor(sep) {
        if (!ENDS_WORD.test(sep) || this._before === null || this._reportAt < this._actedAt ||
            this._inWord() || !this._correctOn)
            return null;
        const w = Typing.wordBefore(this._before);
        if (!w?.word || w.word !== this._tapWord)
            return null;
        const index = this._index();
        if (!index)
            return null;
        const prev = this._prevWord(this._before.slice(0, this._before.length - w.word.length - w.lead.length));
        const aid = this._aid;
        let to;
        if (aid?.kind === 'typing' && aid.partial === w.word && aid.prev === prev && aid.fixable) {
            to = aid.correction;   // what the strip showed
        } else {
            const layout = this._kb._state.layoutId;
            to = index.suggest(w.word, {prev, autocorrect: true, max: 0,
                userCounts: this._shared.words.picked(layout), keep: this._shared.words.kept(layout)}).correction;
        }
        return to && to !== w.word ? {from: w.word, to} : null;
    }

    // A letter or digit right after the cursor: the cursor is inside a word
    _inWord() {
        const im = Main.inputMethod;
        const text = im._surroundingText;
        if (typeof text !== 'string' || !im.currentFocus)
            return false;
        const chars = [...text];
        const next = chars[im._surroundingTextCursor ?? chars.length];
        return next !== undefined && /[\p{L}\p{N}]/u.test(next);
    }

    _pick(i) {
        if (!this._last) {
            this._pickAid([1, 0, 2][i]);
            return;
        }
        const last = this._last;
        const word = last?.alts[[1, 0, 2][i]];
        if (!last || !word)
            return;
        if (word !== last.word) {
            this._deleteBack([...last.word].length, word);
            this._shared.words.pick(last.layout, word.toLowerCase() === word ? word : this._dictForm(word, last));
        }
        last.word = word;
        // the chosen word moves to the middle, like Gboard
        last.alts = [word, ...last.alts.filter(w => w !== word)];
        this._showStrip();
    }

    // The dictionary spelling of a word that shift capitalised (what the decoder knows)
    _dictForm(word, last) {
        return this._shared.index(last.layout)?.dictForm(word) ?? word;
    }

    // ---- typing aids: the strip ----------------------------------------------------------------
    _scheduleAids() {
        this._kb._timeout('typing-aids', 0, () => this._updateAids());
    }

    // What the strip should offer now: {kind: 'typing' | 'predict', partial, prev}, or null
    _aidState() {
        const kb = this._kb;
        const before = this._before;
        if (!this._suggestOn || before === null || this._inWord() || kb._suggestions.get_n_children() > 0)
            return null;
        const predict = () => ({kind: 'predict', partial: '', prev: this._prevWord(),
            capital: this._capitalAfterSpace()});
        const w = Typing.wordBefore(before);
        const typing = () => ({kind: 'typing', partial: w.word,
            prev: this._prevWord(before.slice(0, before.length - w.word.length - w.lead.length))});
        if (this._phantom) {
            // right after an undone autocorrection: the fixes for the word as typed
            if (this._reverted && w?.word === this._reverted)
                return {...typing(), reverted: true};
            return predict();
        }
        if (w === null)   // right after punctuation the next word's, after a number or address none
            return /[.,!?;:…)]$/u.test(before) ? predict() : null;
        if (!w.word)
            return predict();
        return typing();
    }

    _updateAids() {
        this._autoCaps(true);
        if (this._last)
            return;   // a swiped word's alternatives are up
        const st = this._aidState();
        const index = st ? this._index() : null;
        if (!index) {
            this._aid = null;
            this._aidKey = null;
            this._hideStrip();
            return;
        }
        const kb = this._kb, layout = kb._state.layoutId;
        st.fixable = st.kind === 'typing' && st.partial === this._tapWord && this._correctOn;
        const key = [layout, st.kind, st.partial, st.prev, st.fixable, !!st.reverted, !!st.capital,
            kb._state.shift].join('\u0001');
        if (this._aid && key === this._aidKey)
            return;
        const userCounts = this._shared.words.picked(layout);
        let items;
        if (st.kind === 'predict') {
            items = index.predict(st.prev, {userCounts, max: 3})
                .map(w => ({text: st.capital ? Typing.capitalize(w) : this._cased(w)}));
        } else if (st.reverted) {
            // the word stays as typed (left), what it may have been meant as in the middle
            const r = index.suggest(st.partial, {prev: st.prev, userCounts, max: 2});
            items = r.words.length
                ? [{text: r.words[0]}, {text: st.partial, literal: true}, ...r.words.slice(1).map(text => ({text}))]
                : [];
        } else {
            const r = index.suggest(st.partial, {prev: st.prev, userCounts, autocorrect: st.fixable,
                keep: this._shared.words.kept(layout), max: 3});
            st.correction = r.correction;
            // a correction in the middle (a space types it), the word as typed left of it
            items = r.correction
                ? [{text: r.correction}, {text: st.partial, literal: true}, ...r.words.slice(0, 1).map(text => ({text}))]
                : r.words.map(text => ({text}));
        }
        this._aidKey = key;
        if (!items.length) {
            this._aid = null;
            this._hideStrip();
            return;
        }
        this._aid = {...st, items};
        this._fillStrip(items.map(it => it.literal ? `“${it.text}”` : it.text), true);
    }

    // A tap on the strip's word k (0: the middle one)
    _pickAid(k) {
        const aid = this._aid, item = aid?.items[k];
        if (!item)
            return;
        const kb = this._kb, layout = kb._state.layoutId;
        this._corrected = null;
        this._aid = null;
        this._aidKey = null;
        if (item.literal) {
            // the word as typed: it stays, and is not corrected again
            this._keepWord(aid.partial);
        } else {
            if (aid.partial) {
                this._deleteBack([...aid.partial].length, item.text);
            } else {
                const text = (this._needsSpace() ? ' ' : '') + item.text;
                kb._emitter.commit(text);
                this._noteTyped(text);
            }
            const dict = this._index()?.dictForm(item.text);
            this._shared.words.pick(layout, item.text.toLowerCase() === item.text ? item.text : dict ?? item.text);
        }
        // the space comes with the next word (like after a swipe)
        this._tapWord = '';
        this._phantom = true;
        this._reverted = null;
        kb._state.afterChar();
        this._autoCaps(false);
        kb._refreshKeys();
        this._updateAids();
    }

    // A word that comes with a space before it (swiped, picked) starts a sentence there: right
    // after "it." shift is not on yet (a tapped letter needs no capital), the word needs one
    _capitalAfterSpace() {
        const state = this._kb._state, mode = this._capsMode();
        return state.shift === 'off' && !state.autoDeclined && mode !== 'off' && this._before !== null &&
            this._needsSpace() && Typing.capsWanted(`${this._before} `, mode);
    }

    // Shift for a capital where a sentence starts (the user's own shift aside). True when the
    // shift state changed.
    _autoCaps(refresh) {
        const kb = this._kb;
        const mode = this._capsMode();
        const before = this._before;
        const on = mode !== 'off' && before !== null && Typing.capsWanted(before + (this._phantom ? ' ' : ''), mode);
        const changed = kb._state.setAutoShift(on);
        if (changed && refresh)
            kb._refreshKeys();
        return changed;
    }

    // Deletes n characters before the cursor, then types `then`
    _deleteBack(n, then = '') {
        const kb = this._kb;
        const im = Main.inputMethod;
        this._noteDeleted(n);
        if (then)
            this._noteTyped(then);
        if (im.currentFocus && im._surroundingText !== null && im._surroundingText !== undefined) {
            kb._emitter.replace(n, then);
            return;
        }
        // No input method: key events, and the new word once they went through
        for (let i = 0; i < n; i++)
            kb._emitter.backspace();
        if (then)
            kb._timeout('glide-retype', 60, () => kb._emitter.commit(then));
    }

    _showStrip() {
        if (this._last)
            this._fillStrip(this._last.alts, true);
    }

    // The best word in the middle, the next two left and right of it (like Gboard)
    _fillStrip(words, reactive) {
        const order = [words[1], words[0], words[2]];
        this._slots.forEach((b, i) => {
            b.label = order[i] ?? '';
            b.reactive = reactive && !!order[i];
        });
        this._strip.show();
        this._kb._syncToolbar();
        this.relayout();
    }

    // The strip shows instead of GNOME's suggestions
    get stripShown() {
        return this._strip.visible;
    }

    // After a swipe that typed nothing: back to what the strip showed before it
    _restoreStrip() {
        if (this._last)
            this._showStrip();
        else if (this._aid)
            this._fillStrip(this._aid.items.map(it => it.literal ? `“${it.text}”` : it.text), true);
        else
            this._hideStrip();
    }

    _hideStrip() {
        if (!this._strip.visible)
            return;
        this._strip.hide();
        this._kb._syncToolbar();
    }

    relayout() {
        const toolH = this._kb._keyArea.y;
        const font = Math.round(Math.max(13, toolH * 0.38));
        for (const b of this._slots)
            b.set_style(`font-size: ${font}px;`);
    }

    // ---- what is before the cursor -----------------------------------------------------------
    // The app reports its text after each change we make; until it does, our own record of
    // what we typed fills in. Some apps change the text without a word (a "send" button
    // empties the field): only the cursor moves then, see cursorMoved().
    _noteTyped(text) {
        if (this._before === null) {
            this._before = '';
            this._partial = true;
        }
        this._before += text;
        if (this._before.length > 2 * KEEP_BEFORE) {
            this._before = [...this._before].slice(-KEEP_BEFORE).join('');
            this._partial = true;
        }
        this._actedAt = GLib.get_monotonic_time();
    }

    _noteDeleted(n) {
        this._actedAt = GLib.get_monotonic_time();
        if (this._before === null)
            return;
        this._before = [...this._before].slice(0, -n).join('');
        if (!this._before && this._partial)
            this._before = null;
    }

    _onSurrounding() {
        const before = this._surroundingBefore();
        if (before === null)
            return;   // the app does not tell: our own record stays
        const now = GLib.get_monotonic_time();
        this._reportAt = now;
        this._before = before;
        this._partial = false;
        // A tap in the text moved the cursor away from the swiped word: its strip goes. (Right
        // after our own typing a report can be one step behind, e.g. between a delete and
        // the new word of a pick.)
        if (this._last && now - this._actedAt > ECHO_US && !before.endsWith(this._last.word)) {
            this._last = null;
            this._phantom = false;
            this._hideStrip();
        }
        // ...and a tap that moved the cursor ends an undo of an autocorrection
        if (this._corrected && now - this._actedAt > ECHO_US && !before.endsWith(this._corrected.to + this._corrected.sep))
            this._corrected = null;
        this._scheduleAids();
    }

    _surroundingBefore() {
        const im = Main.inputMethod;
        const text = im._surroundingText;
        if (typeof text !== 'string' || !im.currentFocus)
            return null;
        const cursor = im._surroundingTextCursor ?? text.length;
        return [...text].slice(0, cursor).join('');
    }

    // The cursor of the focused field moved (keyboard.js). The text may have changed under
    // us (the app emptied the field): unless the app reports the new text right away,
    // nothing before the cursor is known any more.
    cursorMoved(rect) {
        const win = global.display.focus_window?.get_frame_rect();
        const rel = win ? [rect.x - win.x, rect.y - win.y] : [rect.x, rect.y];
        const prev = this._cursorRel;
        this._cursorRel = rel;
        // the same place in a window that moved (the keyboard slid it up) is no change
        if (!prev || (Math.abs(rel[0] - prev[0]) < 1 && Math.abs(rel[1] - prev[1]) < 1))
            return;
        // An app that tells its text tells it with every cursor move of its own; one that
        // never does moves the cursor after our typing, and only that is no surprise
        const now = GLib.get_monotonic_time();
        if (this._surroundingBefore() === null && now - this._actedAt < ECHO_US)
            return;
        this._kb._timeout('glide-cursor', CURSOR_CHECK_MS, () => {
            if (this._reportAt < now - 50000)
                this._forget();
        });
    }

    _needsSpace() {
        const before = this._before;
        if (before === null)
            return this._phantom;
        if (!before)
            return false;   // the start of the field, or unknown
        const last = before.at(-1);
        return !/\s/u.test(last) && !OPENERS.includes(last);
    }

    // The word before the cursor (or `before`) for the context model: '' at the start of a
    // sentence (or a line), null when unknown
    _prevWord(before = this._before) {
        if (before === null)
            return null;
        const t = before.replace(/[^\S\n]+$/u, '');
        if (!t)
            return this._partial ? null : '';
        if (SENTENCE_END.includes(t.at(-1)) || t.at(-1) === '\n')
            return '';
        const m = t.match(/([\p{L}][\p{L}'’-]*)[^\p{L}]*$/u);
        if (!m)
            return this._partial ? null : '';
        // a sentence ends somewhere between that word and the cursor
        return /[.!?…\n]/u.test(t.slice(m.index + m[1].length)) ? '' : m[1];
    }

    // The page or layout changed, the keyboard hid, the focus moved...: no swiped word
    // before the cursor any more. textChanged: another field, or the cursor moved or text
    // went in a way only the app can tell: what we knew of the text goes too, unless the
    // app has just told (the new field's text comes before the keyboard hears of it)
    reset(textChanged = false) {
        // swipes still waiting: typed where they were meant for, not in another field
        if (textChanged)
            this._held = [];
        else
            this._flushHeld(true);
        this._last = null;
        this._phantom = false;
        this._tapWord = '';
        this._aid = null;
        this._aidKey = null;
        this._corrected = null;
        this._hideStrip();
        this._scheduleAids();
        if (textChanged) {
            this._cursorRel = null;
            if (GLib.get_monotonic_time() - this._reportAt > FRESH_REPORT_US) {
                this._before = null;
                this._partial = false;
            }
        }
    }

    _forget() {
        this.reset();
        this._before = null;
        this._partial = false;
    }

    destroy() {
        this._held = [];
        this._stopPreview();
        Main.inputMethod.disconnect(this._surroundingId);
        this._stopReady();
        this._trail.destroy();
    }
}
