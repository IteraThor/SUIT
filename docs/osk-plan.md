# SUIT Keyboard (on-screen keyboard)

A system-wide, Gboard-style on-screen keyboard for GNOME on Wayland, shipped with SUIT
as a GNOME Shell extension (`osk@suit`). Switched on and set up on SUIT's **SUIT Keyboard**
page (System → Essentials → SUIT Keyboard; off until someone switches it on).

## Status

Built and tested in the nested GNOME Shell on the dev PC (GNOME Shell 51, Fedora 45):
all end-to-end suites pass (core, monitors, lock, chromium, apps, cycles, glide, aids, settings,
tech) and the model, PC layout, decoder and typing-aid unit tests pass. Not yet tried on a real touchscreen; the test device for that is 192.168.2.211.

## Decisions (from the interview)

| Topic | Decision |
|---|---|
| Approach | New extension. Keep GNOME's KeyboardManager (when a keyboard exists, input method, focus); replace the keyboard itself |
| Code location | `assets/osk_extension/`, installed like the other SUIT extensions (`suit_extensions()` in `src/core/upgrade.rs`) |
| GNOME support | Current Fedora only (GNOME Shell 51); bump on each Fedora release |
| Layouts | English QWERTY, German QWERTZ; globe key switches, long-press it for the list |
| Pages | Letters, `?123` and `=\<` symbol pages, `1234` numpad; number, phone and PIN pads open by themselves for such fields |
| Number row | Off by default, like Gboard: the digits sit on the top letter row (small hint, long-press types it). A setting adds the row; password fields always get it |
| Look | Gboard-like, always dark. Material style only, no Google branding or icons |
| Orientation | Landscape and portrait (row height follows the monitor) |
| Trigger | Touch only: opens on a tap into a text field, or with a swipe up from the bottom edge (also with no text field, like GNOME's keyboard); mouse use puts it away. Hidden with the hide key, it stays hidden until the next touch. The lock key in the toolbar keeps it open (taps outside, mouse use and a field losing focus no longer close it) until the hide key; the lock stays on across hides until switched off, the screen locks or the next login |
| Placement | Docked at the bottom, lifting the focused window; a toolbar key morphs it into a fixed-width floating keyboard (one continuous animation) that can be dragged. Key height and width are set for each of the two (docked keys get narrower and stay centered); technician mode keeps the standard size |
| Settings panel | The gear key shows the common settings as compact tiles in the key area (`panel.js`): key height and width of the mode on screen (− / value / +, a tap on the value goes back to 100 %), keep open, the switches, key style, hold delay, languages, and SUIT's full page. Changes save to the same file as SUIT. Not on the lock screen |
| Minimal mode | No row above the keys: the globe key becomes the settings key (the held space bar still switches languages) and the toolbar's keys (hide, float/dock, technician mode, snippets) are tiles at the top of the panel. Technician mode keeps its row |
| Monitor | The monitor that was touched last; an open keyboard follows a tap on another monitor. A setting can fix it to one screen |
| Behaviour | Key preview, long-press accents with slide-to-pick, space-bar drag moves the cursor, double-tap Shift = Caps Lock, hold Backspace repeats then deletes words, swipe left on Backspace selects words to delete |
| Swipe typing | Gboard-style gliding over the letters of a word (English, German), see below |
| Typing aids | Word suggestions, autocorrect and a capital at the start of a sentence while tapping, each with its own switch, see below |
| Technician mode | A toolbar key on the docked keyboard switches to a full PC keyboard (Esc, F-keys, Ctrl, Alt, Super, arrows) that sends real key codes, with one-tap shortcuts, see below |
| Snippets | Texts and commands set in SUIT, typed with one tap from the toolbar, see below |
| System UI | Lock screen and system dialogs: `session-modes: ["user", "unlock-dialog"]` |
| SUIT controls | Essentials: a **SUIT Keyboard** row opens the keyboard page: on/off switch, a field to try it, and the settings in three tabs (below). The keyboard's settings panel links to the same page |
| Out of scope | Sound, vibration, emoji, clipboard history |

## How it works

```
GNOME Shell
 └─ Main.keyboard (KeyboardManager)   kept: decides when a keyboard exists
     └─ Keyboard (St.BoxLayout)        kept as the container; _init and its public
         │                             methods are patched (InjectionManager)
         └─ SuitKeyboard (keyboard.js) the whole keyboard: pages, events, popups,
              ├─ model.js              layouts, pages, pads, accents, shift state (pure JS)
              ├─ emitter.js            text via Main.inputMethod.commit, editing keys
              │                        via a virtual keyboard device
              ├─ GlideController       swipe typing and typing aids: trail, word strip,
              │   (swipe.js)           spaces, undo, corrections (word lists shared by
              │                        GlideShared, extension.js)
              │    ├─ glide.js         the decoder: swipe -> words (pure JS)
              │    └─ typing.js        typing aids: suggestions, typos, predictions,
              │                        capitals (pure JS)
              ├─ pc.js                 technician mode: PC keys, shortcuts (pure JS)
              ├─ panel.js              the settings panel's tiles and what they change (pure JS)
              └─ snippets.js           the snippet panel's pages (pure JS)
```

- **Touch only.** GNOME only makes a keyboard in "touch mode", which a USB touch monitor
  next to a mouse may never reach. The extension reports touch mode to the manager and
  keeps GNOME's last-device check, so the keyboard exists after a touch and goes away
  on mouse use. With GNOME's "always show" setting on (SUIT's Touchscreen Tweaks set it),
  the keyboard itself ignores fields focused by the mouse and closes on mouse use.
- **First tap.** GTK 4.24 sends `show_input_panel` after its last commit for the tap,
  and Mutter 51 applies it only on the next commit: the first tap on a field would show
  nothing. The keyboard therefore also opens when a field takes text focus right after a
  tap on its line, and when a tap lands on the line of the focused field.
- **Field types.** The input purpose picks the first page (number, phone, PIN, email,
  URL, date/time). Mutter has no PIN purpose: a normal field with hidden text is a PIN.
- **Window lift.** The focused window slides up just enough to keep the text cursor
  above the keyboard and slides back when it closes. Maximized windows cannot move:
  their picture is lifted, and taps follow it.
- **Settings.** `~/.config/suit/osk.json`, written by SUIT and watched live (see
  Settings below). Layout and floating position are remembered in
  `~/.local/state/suit/osk-state.json`.
- **Bottom edge swipe.** GNOME's own gesture (`Main.keyboard._bottomDragGesture`) drives
  our keyboard through `gestureProgress/Activate/Cancel`, so it opens without a focused
  field and slides in under the finger. With the setting off the extension keeps the
  gesture disabled (GNOME turns it back on whenever a keyboard hides).
- **Gear key.** Shown when SUIT is installed (`de.iterathor.suit.gtk.desktop`) and the
  session allows settings (not on the lock screen). A running SUIT gets the `open-page`
  action over D-Bus (`org.gtk.Actions` on `/de/iterathor/suit/gtk`) with an activation
  token, so its window comes to the front (without one GNOME only posts "is ready");
  otherwise SUIT starts with `SUIT_OPEN_PAGE=keyboard`.
- **Lock screen with GNOME's keyboard.** With `lock_screen` off the extension removes its
  keyboard patches while the session is locked (session mode `updated`) and puts them
  back on unlock. The touch-mode report stays, or GNOME would show no keyboard at all
  there. GNOME's keyboard leaves a close timer and a keyboard-box handler behind when it
  is destroyed; the extension clears both before swapping keyboards. Windows behind the
  lock screen are never lifted.
- **Hidden stays hidden.** An app that changes the text of the focused field (a chat
  clearing its entry) asks for the panel again; after the hide key that is ignored until
  the next touch.
- **GNOME bug guarded.** GNOME keeps the last touched input device and asks it for its
  type on every sync, even after it was unplugged and disposed. The extension forgets it
  when the seat removes it.
- **Chromium.** Chromium 158 on Wayland speaks text-input-v3 by default: no flags needed.

## Settings

`~/.config/suit/osk.json`. Every key is optional; a missing or invalid value means the
default. `settings.js` (extension) and `src/core/desktop.rs` (SUIT) share names, ranges and
defaults, and a Rust test checks they match.

| Key | Default | SUIT page | What |
|---|---|---|---|
| `number_row` | `false` | Keys | Digits as their own row (password fields always have it) |
| `symbol_hints` | `false` | Keys | Symbols from `?123` on the other letter keys (long-press) |
| `key_style` | `"tiles"` | Keys | `tiles` or `flat` (labels on the background, Space and Enter keep their shape) |
| `technician` | `true` | Keys | The technician mode key on the docked keyboard |
| `layouts` | `["en", "de"]` | Keys | Languages the globe key switches between; one is always on |
| `height` | `100` | Placement | Row height in percent, 60–150 |
| `float_width` | `100` | Placement | Floating keyboard width in percent, 60–150 |
| `lift_window` | `true` | Placement | Slide the focused window up out of the way |
| `monitor` | `""` | Placement | Connector of the screen it always opens on; empty or not connected: the touched one |
| `edge_swipe` | `true` | Placement | Swipe up from the bottom edge opens it |
| `lock_screen` | `true` | Placement | Ours on the lock screen; off: GNOME's keyboard there |
| `glide` | `true` | Typing | Swipe typing |
| `suggestions` | `true` | Typing | Word suggestions above the keys while tapping |
| `autocorrect` | `true` | Typing | A misspelt word is corrected at the space or punctuation after it |
| `auto_caps` | `true` | Typing | Shift on by itself where a sentence starts |
| `preview` | `true` | Typing | Key preview bubble |
| `long_press` | `"medium"` | Typing | `short` 250 ms, `medium` 350 ms, `long` 550 ms |
| `space_cursor` | `true` | Typing | Sliding on the space bar moves the cursor |
| `backspace_words` | `true` | Typing | A held Backspace speeds up to whole words |
| `snippets` | `[]` | Snippets | `[{name, text, enter}]`, up to 50; one line of up to 1000 characters each, `enter`: Enter after it. A settings reset keeps them |

Not offered: a language to start in (the keyboard keeps the last one used), sound and
vibration (none on a touch monitor), themes other than dark.

## Swipe typing

Gliding a finger over the letters of a word types the word, like Gboard. The Gboard app
could not be compared side by side (no Android emulator on the dev PC: VT-x is off), so
its behaviour was matched from its documented and well-known behaviour and from AOSP
LatinIME, the open keyboard it grew from. No code was taken from either.

**In the keyboard** (`swipe.js`):

- A press on a letter that travels more than 0.55 key widths becomes a swipe: the key
  press types nothing, a fading trail follows the finger, and the strip above the keys
  shows the best words so far (the best in the middle), decoded while the finger moves.
- On release the best word is typed, with a space before it where one belongs (not at
  the start of the field, after a space or after an opening bracket or quote). The space
  after it waits ("phantom space"): the next swiped word or tapped letter brings it,
  punctuation does not.
- The strip keeps the next best words: tapping one swaps it in (through the input
  method's delete-surrounding, or Backspace keys where an app has none) and moves it to
  the middle; picked words rank higher from then on.
- Backspace right after a swiped word takes the word back (the space before it stays).
- A short slide (under 1.5 key widths) only types a word that starts on its first key
  and ends on its last ("we" from w to e); otherwise the key under the finger, as without
  swiping. Shift once capitalises the word, Caps Lock types it in capitals.
- Words typed by tapping that the word list does not know are learned after the second
  time; picked and learned words live in `~/.local/state/suit/osk-words.json` (0600,
  3000 per kind and language).
- Off in password, PIN, number, phone, email, URL and terminal fields, on the symbol
  pages and with the **Swipe Typing** switch off (the word lists are then unloaded).
- What is before the cursor: the app's reports of its text (surrounding text), our own
  typing in between, and for apps that change their text without a report (a "send"
  button emptying the field) the cursor moving on its own: then nothing is assumed.
- The word list of a layout loads in the shell's spare time half a second after the
  keyboard first slides in (about 0.5 s of work in 6 ms steps on the dev PC, 1.5 s on a
  Celeron J4105; no single step blocks the shell for more than ~25 ms there) and stays in
  memory (about 30 MB); only one language at a time. A swipe made before it is ready
  waits ("…" in the strip) and is typed once it is; loading takes bigger steps meanwhile
  (not while a finger is on the keys), and a key tapped in the wait finishes the loading
  at once so that the text keeps its order.
- Text goes to the app one input-method round at a time (`emitter.js`): Mutter sends the
  app "done" after a round of commits and deletions, and the app applies only the last
  commit of a round, so two taps released in one frame would lose a letter.

**The decoder** (`glide.js`, no GNOME imports, also runs under plain gjs):

1. Every word is a path through its key centers (key units: x in key widths, y in rows),
   resampled every 0.4 keys; words with the same keys share one path.
2. Stage 1 narrows about 160,000 (EN) / 205,000 (DE) words down to the 30 best paths:
   start and end keys near the swipe's ends, a path length close to the swipe's, every
   letter passed in order (one miss allowed for long words), then a banded dynamic time
   warping alignment, best-first with a bound that stops early.
3. Stage 2 ranks the words of those paths by a learned linear score (`RANK`): alignment
   cost, how sure the swipe is, word frequency, ends, length, shape, offset, letters,
   proper nouns, acronyms, offensive words, short words, the word before (`Context`), and
   the user's picks.
4. `decodeSteps()` decodes in small steps, so live decoding runs between frames.

**Data and licenses** (all in `dict/`, see its README): word lists from AOSP LatinIME
(Apache-2.0), word-pair counts from Tatoeba sentences (CC BY 2.0 FR). How-We-Swipe
(Leiva et al. 2021, MIT; 1,338 people swiping on phones) is used only to train and test,
never shipped.

**Training and benchmark** (`tools/osk-test/`):

```bash
tools/osk-test/glide-data.py DATA            # Tatoeba sentences: tune and test split
tools/osk-test/hws-data.py DATA              # How-We-Swipe gestures
gjs -m tools/osk-test/glide-bench.js DATA --split test             # accuracy and speed
gjs -m tools/osk-test/glide-bench.js DATA --split tune --dump F    # features to train on
tools/osk-test/glide-train.py F --fix rude=-4                      # -> RANK
tools/osk-dict/context.py --exclude DATA                           # word pairs
```

The weights are learned on the tune split (simulated swipes of tune sentences, real
swipes of even-numbered people), tested on the rest. Test split, top 1 (top 3):

| Swipes | English | German |
|---|---|---|
| Simulated, careful | 96.8 % (100 %) | 97.6 % (99.8 %) |
| Simulated, normal | 93.6 % (99.3 %) | 94.4 % (99.3 %) |
| Simulated, sloppy | 86.6 % (95.9 %) | 85.5 % (94.8 %) |
| Real people, sentences | 76.9 % (85.6 %) | |
| Real people, random words | 68.4 % (78.3 %) | |

A swipe takes 2.5 ms on average to decode (10 ms for 95 % of them; gjs on the dev PC);
the longest words take up to about 35 ms in the shell, which is why live decoding runs in
steps between frames.

Real swipes are harder than the numbers for simulated ones suggest: 8 % of the study's
words are not in the word list, and most of its swipes that come out wrong were looked
at: about a fifth begin too far from the first letter, mostly because the recording lost
the start (its web app missed the first touch events, so the gesture begins mid-word,
which cannot happen here), others are scribbles that look
nothing like the word, and most of the rest are words that only the text around them
tells apart (to/too, good/god, has/had, there/the).

## Typing aids

For words typed key by key (swiped words have their own strip, above). Like Gboard; each
aid has its own switch on the Typing tab, and all three work only in text fields of apps:
not in password, PIN, number, phone, email, URL or terminal fields, not in the shell's own
entries (run dialog, search, Wi-Fi names), not in technician mode or the snippet panel.

- **Suggestions.** While a word is typed the strip shows three words, the best in the
  middle: completions of what was typed (frequent words, and words that often follow the
  word before), and for a word the lists do not know what it may have been meant as.
  After a space or punctuation it shows the next word's likeliest words (predictions).
  A tap types the word in place of the part typed; its space comes with the next word.
- **Autocorrect.** A space or punctuation after a misspelt word replaces it with the
  middle word, which the strip shows in bold, with the word as typed in quotes on the left
  (a tap keeps it). Backspace right after a correction brings back what was typed and
  offers the fixes again; that word is not corrected again this session and is learned
  like any typed word. Only words typed by tapping are corrected, only at the end of a
  word, and only where the app reports its text (the word is replaced through it); not in
  name fields or where the app asks for lower case, capitals or title case. (Spell checking
  is no sign: Chromium asks for it in text areas, not in plain inputs.)
  Names typed small get their capitals (london → London, iphone → iPhone); so do words
  the lists have in lower case that people practically never write so (German nouns:
  auto → Auto). Acronyms do not ("eu" is as likely a slip for "du" as meant for EU),
  unless the word before makes them likely.
- **Capitals.** Shift turns on by itself at the start of a text, a sentence and a line
  (not after "Dr." or "z.B."); in name fields at every word. A tap on shift takes the
  capital back, a second tap locks capitals. A swiped or picked word right after a full
  stop starts the new sentence with a capital. Fields that ask for lower or upper case
  get none. Most apps never say (GTK fields send no hints), so normal text fields get
  capitals; an app seen asking for them in some field (Chromium, from `autocapitalize`) is
  believed where it does not.

**How** (`typing.js`, pure JavaScript): the word lists are the swipe decoder's, indexed by
first letter with a letter mask per word. A typo search is a keyboard-aware edit distance
(neighbouring keys, swapped, missing, extra and doubled letters, accents, ß as ss, a left
out apostrophe) against the words with a matching first letter, the second letter, or a
first letter next to it, cut off early. Candidates score by frequency (AOSP, lifted for
conversational words by Tatoeba's counts), the word before and the user's picks, less the
typo's cost; a correction must beat what the typed word would score as a rare word. The
weights are tuned with `typing-bench.js` on Tatoeba sentences with simulated typos. Held-out
sentences:

| | English | German |
|---|---|---|
| Typos corrected (corrected wrongly) | 80.9 % (3.6 %) | 77.1 % (4.8 %) |
| The right word in the strip | 91.1 % | 93.0 % |
| Words the lists do not know changed | 1.7 % | 1.4 % |
| Right words changed | 0.0 % | 0.0 % |
| Completed after 1 / 2 / 3 letters | 49.5 / 63.6 / 78.4 % | 48.4 / 59.0 / 70.6 % |
| Next word predicted | 25.5 % | 21.4 % |

A lookup takes 3–4 ms on average and at most about 20 ms (gjs on the dev PC).

```bash
gjs -m tools/osk-test/typing-bench.js DATA --split test            # the table above
gjs -m tools/osk-test/typing-bench.js DATA --split tune --tune     # search the weights
```

## Technician mode

For servicing a machine that has no physical keyboard. The toolbar key with the terminal
icon (docked keyboard, setting `technician`) switches to a full PC keyboard. The key set
follows vboard ([site](https://archisman-panigrahi.github.io/vboard/),
[source](https://github.com/archisman-panigrahi/vboard)): the idea only, no code from it.

```
Esc  F1 … F12  PrtSc  Del            (lower row; Fn+Del = Ins)
`  1 … 0  -  =  Backspace
Tab  Q … P  [  ]  \
Caps  A … L  ;  '  Enter
Shift  (<)  Z … /  PgUp  ↑  PgDn
Ctrl  Fn  Super  Alt  Space  Alt|AltGr  Menu  ←  ↓  →   (Fn+← = Home, Fn+→ = End)
```

- **Real key codes.** Every key sends its Linux key code through the virtual keyboard
  device (`notify_key`), like a USB keyboard. The system layout turns them into text, so
  shortcuts, key repeat (a key stays down while the finger is on it) and dead keys work
  as on a physical keyboard. Dead keys (`^` then `e` = `ê`) need IBus, which a normal
  GNOME session runs.
- **Legends follow the GNOME input source.** German QWERTZ (`de`, `at` and their usual
  variants) gets German legends, with the AltGr characters in blue at the bottom right;
  every other layout gets the US legends. The space bar names the system layout. Caps
  Lock lights its key and shows capitals (also `ẞ` on the `ß` key).
- **Sticky modifiers** (as in vboard). A tap latches Ctrl, Shift, Alt, AltGr, Super or Fn
  for the next key; a double tap locks it; a finger held on one works like a physical
  modifier. Super tapped twice is Super alone (Activities).
- **Alt+Tab.** A locked modifier stays pressed between keys: Alt locked, Tab, Tab moves
  through GNOME's window switcher and unlocking Alt switches. The switcher closes on any
  touch outside it and covers the screen above the keyboard, so the extension counts the
  keyboard as inside and lifts it above the switcher while it is open (the window list
  moves into the space above the keys).
- **Stays open.** It does not close when the field loses focus (Super, Alt+Tab, a tap on
  the desktop) or when a mouse is used: GNOME would destroy its keyboard on mouse use,
  so the extension reports touch while technician mode is open. The hide key closes it
  and lets go of every key.
- **Shortcuts.** The toolbar shows one-tap chips instead of suggestions, as many as fit,
  the most used first: Ctrl+C, Ctrl+V, Alt+F4, Alt+Tab, Ctrl+Z, Ctrl+A, Ctrl+X, Alt+F2,
  Ctrl+Shift+C/V (terminals), Super+A. They send key symbols, so Ctrl+Z is undo on a
  German layout too, and add the modifiers that are on (Shift latched, then Alt+Tab
  goes back one window).
- **Docked only.** The float key is hidden in technician mode and the technician key
  while floating. No suggestions and no swipe typing there.
- **Ends** when switched off, when the screen locks, and at the next login (the mode lives
  in the extension, never in a file), so a kiosk never keeps it for the next person.
- **Size.** The six rows take the height of 5.4 letter rows (`PC_KEY_ROWS`).

Not covered: a number pad and Num Lock; legends for layouts other than US and German
QWERTZ (the keys still type what the system layout says). Ctrl+Alt+F1…F12 sends the real
keys and would switch the console on a real machine; it was never tried here.

## Snippets

Texts and commands typed often, set on SUIT's Snippets tab: a name (optional), the text
and whether Enter follows it. They are kept in plain text in `osk.json`, so they are no
place for passwords. With at least one snippet the toolbar has a snippet key; it opens a panel of
tiles in place of the keys (two to four columns, pages with ◀ ▶ when they do not fit). A tap
types the snippet and the keys come back; the keyboard key at the bottom left goes back
without typing. Works on the letters and in technician mode.

## Files

| Path | What |
|---|---|
| `assets/osk_extension/extension.js` | Patches GNOME's keyboard, tracks touches and mouse use, settings, edge swipe, lock screen, gear key |
| `assets/osk_extension/settings.js` | Setting names, defaults and checks (no GNOME imports) |
| `assets/osk_extension/keyboard.js` | The keyboard: layout, show/hide, floating morph, gestures, window lift |
| `assets/osk_extension/model.js` | Layouts, pages, pads, accents, shift state and key geometry (no GNOME imports) |
| `assets/osk_extension/emitter.js` | Sends text and keys (also raw key codes for technician mode) |
| `assets/osk_extension/pc.js` | Technician mode: the PC layout, legends per system layout, key codes, sticky modifiers (no GNOME imports) |
| `assets/osk_extension/swipe.js` | Swipe typing in the keyboard: gesture, trail, strip, spaces, undo, picks, learning, word list loading |
| `assets/osk_extension/glide.js` | Swipe decoder: lexicon, word paths, filters, alignment, ranking, word pairs (no GNOME imports) |
| `assets/osk_extension/typing.js` | Typing aids: word index, typo search, ranking, predictions, capitals (no GNOME imports) |
| `assets/osk_extension/snippets.js` | Snippet limits and the snippet panel's pages (no GNOME imports) |
| `assets/osk_extension/dict/` | Word lists and word-pair counts per layout, with their licenses (README) |
| `assets/osk_extension/stylesheet.css`, `icons/` | Dark Gboard-style look, symbolic icons |
| `src/core/desktop.rs` | `OSK_UUID`, install/enable, `osk.json` (same defaults and checks as `settings.js`), screens |
| `src/ui/keyboard_view.rs` | The SUIT Keyboard page: switch, test field, Keys / Placement / Typing / Snippets tabs |
| `src/ui/system_view.rs` | The Essentials row that opens the page, with a one-line summary |
| `tools/osk-dict/` | Builds `dict/` (`build.py`: AOSP word lists, `context.py`: Tatoeba word pairs) |
| `tools/osk-test/` | Test harness, swipe and typing-aid benchmarks (below) |

## Testing

Everything runs on the dev PC without the user and never touches the real desktop
session: a headless nested GNOME Shell with its own HOME, dconf, D-Bus and Wayland socket.

```bash
gjs -m tools/osk-test/unit.js                                   # model, PC layout, decoder and typing-aid unit tests
OSK_TEST_DIR=/some/scratch tools/osk-test/e2e.py --suite all    # end-to-end
OSK_TEST_DIR=/some/scratch tools/osk-test/e2e.py --suite core -k shift,floating
```

- `nested.py` starts the session (`--virtual-monitor` per screen) with the keyboard and
  a test-only helper extension (`helper-extension/`) that turns on `Shell.Eval` and
  screenshots and makes virtual touch, pointer and keyboard devices.
- `probe.py` is a GTK4 window with text, password, number, phone, PIN, email, URL,
  multi-line and bottom fields; it writes what it received to a JSON file.
- `fake-suit.py` stands in for SUIT in the gear key test: SUIT's app id and its
  `open-page` action, logging starts and page requests.
- `e2e.py` suites: **core** (typing, shift/caps, rollover, sliding, preview, accents,
  pages, backspace, space cursor, German, field types, window lift, hide, floating,
  mouse, always-on setting, height), **monitors** (portrait, follows the touched
  monitor), **lock** (lock screen password), **chromium** (web page input), **apps**
  (maximized window, GNOME Settings search), **cycles** (enable/disable and lock/unlock
  cycles), **glide** (swipe typing: words, sentences, trail and live strip, undo, picks,
  spaces around punctuation, shift, password fields, a field the app empties, learning,
  German), **aids** (typing aids: capitals, declining and locking them, suggestions and
  picks, predictions, autocorrect at a space and a comma and its undo, keeping a word as
  typed, a capital after a full stop for swiped words, each setting, none in password
  fields or shell entries, German nouns and umlauts), **settings** (each setting live:
  number row and digit long-press, password number row, symbol hints, flat keys, floating
  width, window lift, long-press delay, preview, space bar, Backspace words, swipe typing,
  languages, edge swipe, gear key starting SUIT on its page and switching a running SUIT,
  which comes to the front, snippets with and without Enter), **tech**
  (technician mode: the key and the page, typing through key codes, latched, locked and
  held modifiers, Ctrl+A, arrows, Fn, Caps Lock, key repeat, Tab and Shift+Tab, Super twice
  and typing in the overview, Alt+Tab through the switcher, German legends with AltGr and
  ẞ, staying open on focus loss and mouse use, the hide key, ending on lock, floating and
  the setting, the shortcut chips (copy, paste, undo, also on the German layout), no
  typing aids). **monitors** also fixes the keyboard to a screen and **lock**
  hands the lock screen to GNOME's keyboard. Every suite ends by checking the shell log
  for JS errors and criticals.
  Screenshots go to `$OSK_TEST_DIR-shots` (or `$OSK_SHOTS`).

Harness notes: a second touch-down in a slot that is still down aborts Mutter (the
helper releases first); virtual pointer buttons take evdev codes (BTN_LEFT 0x110); the
first move of a fresh virtual pointer crosses the hot corner, so hot corners are off;
wait until a new window has been placed before reading its position. The nested session
has no IBus (Fedora starts it as a systemd user service): text and key codes reach the
apps directly, and dead keys do not compose. Started by hand inside it (environment of
`nested._env()` plus the nested D-Bus address and `WAYLAND_DISPLAY=wayland-osk`, a short
`--address unix:path=…` because the scratch path is too long for a socket, and a parent
process that stays, or ibus-daemon quits), the shell connects to it and technician mode's
dead keys compose like on a real session.

## Next

- Try it on the real touchscreen (192.168.2.211): touch mapping, polkit and Wi-Fi
  dialogs in a real logind session, SUIT's install path after a fresh login, and swipe
  typing with a real finger.
- Try the typing aids with real typing on the touchscreen: the weights come from
  simulated typos, real slips may differ (`typing-bench.js --tune` takes other typo
  mixes).
