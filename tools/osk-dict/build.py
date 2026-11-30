#!/usr/bin/python3 -I
"""Builds the SUIT keyboard's swipe-typing word lists from the AOSP LatinIME dictionaries.

    tools/osk-dict/build.py [CACHE_DIR]

Downloads de_wordlist.combined.gz and en_US_wordlist.combined.gz (Apache License 2.0) from
android.googlesource.com into CACHE_DIR (default ~/.cache/suit-osk-dict) unless they are
there already, and writes assets/osk_extension/dict/{en,de}.txt:

    word<TAB>frequency[<TAB>o]

one word per line, most frequent first. Frequency is AOSP's 0-255 log scale; `o` marks
words AOSP calls possibly offensive (the keyboard only offers them for a clear swipe).
The darts words in DOMAIN are added on top.
"""
import base64
import gzip
import os
import re
import sys
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, '..', '..', 'assets', 'osk_extension', 'dict')
BASE = 'https://android.googlesource.com/platform/packages/inputmethods/LatinIME/+/refs/heads/main/dictionaries/'
SOURCES = {'en': 'en_US_wordlist.combined.gz', 'de': 'de_wordlist.combined.gz'}

# Letters (any script), inner apostrophes and hyphens: no digits, dots or other symbols
WORD = re.compile(r"^[^\W\d_]+(?:['’-][^\W\d_]+)*$")

# Darts words, so a SUIT board types them as readily as everyday words: spelling as given
# (it replaces the list's other spellings of the word), frequency at least this
DOMAIN = {
    'en': {'darts': 135, 'dart': 125, 'Autodarts': 125, 'checkout': 120, 'checkouts': 100,
           'bullseye': 110, 'dartboard': 110, 'dartboards': 95, 'treble': 110, 'trebles': 100,
           'oche': 100},
    'de': {'Darts': 140, 'Dart': 125, 'Autodarts': 125, 'Dartscheibe': 115, 'Dartpfeil': 110,
           'Dartpfeile': 110, 'Checkout': 120, 'Bullseye': 110, 'Bull': 115, 'Leg': 120, 'Legs': 115,
           'Triple': 115, 'Double': 115, 'Doppel': 115, 'Board': 110, 'Finish': 110, 'Average': 110},
}


def fetch(cache, name):
    path = os.path.join(cache, name)
    if not os.path.exists(path):
        os.makedirs(cache, exist_ok=True)
        with urllib.request.urlopen(BASE + name + '?format=TEXT', timeout=60) as r:
            data = base64.b64decode(r.read())
        with open(path, 'wb') as f:
            f.write(data)
    return path


def parse(path):
    """[(word, freq, attrs)] in file order; a shortcut line belongs to the word above it."""
    entries = []
    with gzip.open(path, 'rt', encoding='utf-8') as f:
        for line in f:
            if line.startswith(' word='):
                attrs = dict(kv.split('=', 1) for kv in line.strip().split(',') if '=' in kv)
                entries.append([attrs['word'], int(attrs.get('f', '0')), attrs, []])
            elif line.startswith('  shortcut=') and entries:
                attrs = dict(kv.split('=', 1) for kv in line.strip().split(',') if '=' in kv)
                entries[-1][3].append(attrs.get('shortcut', ''))
    return entries


def build(lang, path):
    words = {}
    for word, freq, attrs, shortcuts in parse(path):
        if attrs.get('not_a_word') == 'true' or 'offensive' in attrs.get('flags', '') or freq <= 0:
            continue
        if not WORD.match(word):
            continue
        rude = attrs.get('possibly_offensive') == 'true'
        old = words.get(word)
        if not old or old[0] < freq:
            words[word] = (freq, rude)
        # "ill" -> "I'll", "lets" -> "let's": the swipe for the one is the swipe for the other
        for s in shortcuts:
            if WORD.match(s) and s not in words:
                words[s] = (freq, rude)
    for word, freq in DOMAIN.get(lang, {}).items():
        same = [w for w in words if w.lower() == word.lower()]
        freq = max([freq] + [words.pop(w)[0] for w in same])
        words[word] = (freq, False)
    rows = sorted(words.items(), key=lambda kv: (-kv[1][0], kv[0]))
    os.makedirs(OUT, exist_ok=True)
    out = os.path.join(OUT, f'{lang}.txt')
    with open(out, 'w', encoding='utf-8') as f:
        for word, (freq, rude) in rows:
            f.write(f'{word}\t{freq}' + ('\to' if rude else '') + '\n')
    print(f'{lang}: {len(rows)} words -> {os.path.relpath(out)} ({os.path.getsize(out) // 1024} KiB)')


def main(argv):
    cache = argv[0] if argv else os.path.join(os.path.expanduser('~'), '.cache', 'suit-osk-dict')
    for lang, name in SOURCES.items():
        build(lang, fetch(cache, name))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
