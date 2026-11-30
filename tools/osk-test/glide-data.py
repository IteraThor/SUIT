#!/usr/bin/python3 -I
"""Test sentences for the swipe-typing benchmark, from Tatoeba (CC-BY 2.0 FR, tatoeba.org).

    tools/osk-test/glide-data.py OUT_DIR [--sentences 3000]

Downloads the English and German sentence exports into OUT_DIR (once) and writes
OUT_DIR/{en,de}.json: {"tune": [[word, ...], ...], "test": [[word, ...], ...]}, sentences
picked with a fixed seed, split in two halves that never share a sentence. Kept out of
the repository: the benchmark only needs it locally.
"""
import bz2
import json
import os
import random
import re
import sys
import urllib.request

SOURCES = {'en': 'eng', 'de': 'deu'}
URL = 'https://downloads.tatoeba.org/exports/per_language/{0}/{0}_sentences.tsv.bz2'
TOKEN = re.compile(r"[^\W\d_]+(?:['’][^\W\d_]+)*")


def main(argv):
    if not argv:
        print(__doc__)
        return 2
    out = argv[0]
    n = int(argv[argv.index('--sentences') + 1]) if '--sentences' in argv else 3000
    os.makedirs(out, exist_ok=True)
    for lang, code in SOURCES.items():
        src = os.path.join(out, f'{code}_sentences.tsv.bz2')
        if not os.path.exists(src):
            urllib.request.urlretrieve(URL.format(code), src)
        with bz2.open(src, 'rt', encoding='utf-8') as f:
            sentences = [line.rstrip('\n').split('\t', 2)[2] for line in f if line.count('\t') >= 2]
        rng = random.Random(4711)
        picked = rng.sample(sentences, 2 * n)
        tok = [[t.replace('’', "'") for t in TOKEN.findall(s)] for s in picked]
        data = {'tune': tok[:n], 'test': tok[n:]}
        with open(os.path.join(out, f'{lang}.json'), 'w', encoding='utf-8') as f:
            json.dump(data, f, ensure_ascii=False)
        print(lang, len(sentences), 'sentences,', sum(map(len, tok)), 'words picked')
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
