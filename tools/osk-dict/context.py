#!/usr/bin/python3 -I
"""Builds the SUIT keyboard's word-pair counts (swipe typing context) from Tatoeba.

    tools/osk-dict/context.py [CACHE_DIR] [--min 3] [--exclude BENCH_DATA_DIR]

Tatoeba sentences (CC-BY 2.0 FR, https://tatoeba.org) in English and German, downloaded
into CACHE_DIR (default ~/.cache/suit-osk-dict) unless there already. Counts, for the
words of assets/osk_extension/dict/{en,de}.txt (lower case), how often each word follows
another one or starts a sentence (<s>), and writes assets/osk_extension/dict/{en,de}-ctx.txt:

    #<TAB>tokens<TAB>sentences
    word<TAB>count[<TAB>Form<TAB>lower]     every word that appears in a pair; Form: how it is
                                            mostly written inside a sentence when that is not
                                            in lower case (German nouns: abend -> Abend), lower:
                                            how often (per cent, rounded up) it is written in
                                            lower case there (autocorrect fixes the case only
                                            of words that hardly ever are)
    >word<TAB>next count<TAB>next count...  the words after it, pairs seen at least --min times

--exclude leaves out the sentences the swipe benchmark tests on (en.json / de.json from
tools/osk-test/glide-data.py), so the benchmark measures the model on text it never saw.
"""
import bz2
import collections
import json
import os
import re
import sys
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
DICT = os.path.join(HERE, '..', '..', 'assets', 'osk_extension', 'dict')
URL = 'https://downloads.tatoeba.org/exports/per_language/{0}/{0}_sentences.tsv.bz2'
SOURCES = {'en': 'eng', 'de': 'deu'}
# the same tokens as tools/osk-test/glide-data.py
TOKEN = re.compile(r"[^\W\d_]+(?:['’][^\W\d_]+)*")
# between two words: the second one may start a sentence or a quote (its case says nothing)
STARTS = re.compile(r'[.!?…:"„“”«»‹›]')


def opt(argv, name, default):
    if name in argv:
        i = argv.index(name)
        value = argv[i + 1]
        del argv[i:i + 2]
        return value
    return default


def fetch(cache, code):
    path = os.path.join(cache, f'{code}_sentences.tsv.bz2')
    if not os.path.exists(path):
        os.makedirs(cache, exist_ok=True)
        urllib.request.urlretrieve(URL.format(code), path)
    return path


def build(lang, src, minimum, exclude):
    vocab = set()
    with open(os.path.join(DICT, f'{lang}.txt'), encoding='utf-8') as f:
        for line in f:
            vocab.add(line.split('\t', 1)[0].lower())
    uni, pairs = collections.Counter(), collections.Counter()
    forms = collections.defaultdict(collections.Counter)   # word -> spellings inside a sentence
    sentences = 0
    with bz2.open(src, 'rt', encoding='utf-8') as f:
        for line in f:
            parts = line.rstrip('\n').split('\t', 2)
            if len(parts) < 3:
                continue
            found = list(TOKEN.finditer(parts[2]))
            tokens = [m[0].replace('’', "'") for m in found]
            if tuple(tokens) in exclude:
                continue
            sentences += 1
            prev = '<s>'
            for i, t in enumerate(tokens):
                spelled, t = t, t.lower()
                if i > 0 and t in vocab and not STARTS.search(parts[2], found[i - 1].end(), found[i].start()):
                    forms[t][spelled] += 1
                if t not in vocab:
                    prev = None   # an unknown word breaks the chain
                    continue
                uni[t] += 1
                if prev:
                    pairs[prev, t] += 1
                prev = t
    after = collections.defaultdict(list)
    for (a, b), c in pairs.items():
        if c >= minimum:
            after[a].append((c, b))
    used = set(after) | {b for nexts in after.values() for _, b in nexts}
    used.discard('<s>')
    out = os.path.join(DICT, f'{lang}-ctx.txt')
    with open(out, 'w', encoding='utf-8') as f:
        f.write(f'#\t{sum(uni.values())}\t{sentences}\n')
        for w in sorted(used, key=lambda w: (-uni[w], w)):
            f.write(f'{w}\t{uni[w]}{form_column(w, forms[w])}\n')
        for a in sorted(after, key=lambda w: (-uni[w] if w != '<s>' else -10**12, w)):
            nexts = sorted(after[a], key=lambda cb: (-cb[0], cb[1]))
            f.write(f'>{a}\t' + '\t'.join(f'{b} {c}' for c, b in nexts) + '\n')
    n = sum(len(v) for v in after.values())
    print(f'{lang}: {sentences} sentences, {len(used)} words, {n} pairs -> '
          f'{os.path.relpath(out)} ({os.path.getsize(out) // 1024} KiB)')


def form_column(word, spellings):
    """'<TAB>Form<TAB>lower' when the word is mostly (60 %, 3 times) written so inside
    sentences, not small; lower: the per cent written in lower case, rounded up."""
    total = sum(spellings.values())
    if not total:
        return ''
    form, n = spellings.most_common(1)[0]
    if form == word or n < 3 or n < 0.6 * total:
        return ''
    lower = -(-100 * spellings.get(word, 0) // total)
    return f'\t{form}\t{lower}'


def main(argv):
    argv = list(argv)
    minimum = int(opt(argv, '--min', '3'))
    bench = opt(argv, '--exclude', None)
    cache = argv[0] if argv else os.path.join(os.path.expanduser('~'), '.cache', 'suit-osk-dict')
    for lang, code in SOURCES.items():
        exclude = set()
        if bench:
            with open(os.path.join(bench, f'{lang}.json'), encoding='utf-8') as f:
                data = json.load(f)
            exclude = {tuple(s) for split in data.values() for s in split}
        build(lang, fetch(cache, code), minimum, exclude)
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
