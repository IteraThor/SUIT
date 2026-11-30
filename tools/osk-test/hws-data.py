#!/usr/bin/python3 -I
"""Real swipes for the swipe-typing benchmark, from the How-We-Swipe dataset.

    tools/osk-test/hws-data.py OUT_DIR

How-We-Swipe (Leiva, Kim, Cui, Bi, Oulasvirta, MobileHCI 2021; MIT license,
https://osf.io/sj67f/): 1,338 people swiping English words on phones with a plain QWERTY
keyboard. Downloads swipelogs.zip into OUT_DIR (once) and writes OUT_DIR/hws.json:

    {"keys": [{"ch", "x", "y"}], "swipes": [{"u": user, "w": word, "c": previous word or "",
     "d": "enron" (a real sentence) or "rand" (random words), "e": failed,
     "p": [x0, y0, ...], "t": [ms, ...]}]}

with every position in key units of that keyboard (x in key widths, y in row heights from
its top left corner), like glide.js. Only words entered with one gesture: a word with
several in a row was retried or drawn in pieces. Kept out of the repository: only the
benchmark needs it. People whose typical swipe starts or ends a key or more away from
the word's letters are left out: their recordings are shifted (zoomed page, rotation).
"""
import json
import math
import os
import statistics
import re
import sys
import urllib.request
import zipfile

URL = 'https://osf.io/download/x4yjn/'
STATS_URL = 'https://osf.io/download/vpc5a/'   # stats-words.tsv: which sentences are real
ROWS = ['qwertyuiop', 'asdfghjkl', 'zxcvbnm']
OFFSET = [0.5, 1.0, 2.0]   # key center of the first key of each row (swipetest keyboard_impl)
LETTERS = re.compile(r'^[a-z]+$')


def keys():
    return [{'ch': ch, 'x': OFFSET[r] + c, 'y': r + 0.5} for r, row in enumerate(ROWS) for c, ch in enumerate(row)]


def gestures(text):
    """Splits a user's log into gestures: touchstart .. touchend of one word."""
    cur = None
    for line in text.splitlines()[1:]:
        p = line.split(' ')
        if len(p) != 12:
            continue  # a handful of rows carry spaces in the word field
        _, ts, kw, kh, event, x, y, _, _, _, word, err = p
        try:
            ts, kw, kh, x, y = int(ts), float(kw), float(kh), float(x), float(y)
        except ValueError:
            continue
        if kw <= 0 or kh <= 0:
            continue
        if cur and (event == 'touchstart' or word != cur['w']):
            yield cur
            cur = None
        if cur is None:
            if event == 'touchend':
                continue
            cur = {'w': word, 's': p[0], 'e': int(err == '1'), 'p': [], 't': [], 't0': ts}
        # swipetest key size: canvas width / 10 columns, canvas height / 4 rows
        px, py = round(x / (kw / 10), 3), round(y / (kh / 4), 3)
        if not cur['p'] or (cur['p'][-2], cur['p'][-1]) != (px, py):
            cur['p'] += [px, py]
            cur['t'].append(ts - cur['t0'])
        if event == 'touchend':
            yield cur
            cur = None
    if cur:
        yield cur


def main(argv):
    if not argv:
        print(__doc__)
        return 2
    out = argv[0]
    os.makedirs(out, exist_ok=True)
    src = os.path.join(out, 'swipelogs.zip')
    if not os.path.exists(src):
        urllib.request.urlretrieve(URL, src)
    stats = os.path.join(out, 'stats-words.tsv')
    if not os.path.exists(stats):
        urllib.request.urlretrieve(STATS_URL, stats)
    dataset = {}
    with open(stats, encoding='utf-8') as f:
        head = f.readline().rstrip('\n').split('\t')
        di, si = head.index('dataset'), head.index('sentence')
        for line in f:
            p = line.rstrip('\n').split('\t')
            if len(p) > max(di, si):
                dataset[p[si]] = 'enron' if p[di] == 'enron' else 'rand'
    swipes = []
    with zipfile.ZipFile(src) as z:
        logs = sorted(n for n in z.namelist() if n.endswith('.log'))
        for u, name in enumerate(logs):
            gs = list(gestures(z.read(name).decode('utf-8', 'replace')))
            for i, g in enumerate(gs):
                word = g['w'].lower()
                if len(g['p']) < 4 or not LETTERS.match(word):
                    continue
                if any(0 <= j < len(gs) and gs[j]['w'] == g['w'] and gs[j]['s'] == g['s'] for j in (i - 1, i + 1)):
                    continue
                # the word before it in the sentence, for context
                tokens = g['s'].lower().split('_')
                at = tokens.index(word) if word in tokens else -1
                prev = tokens[at - 1] if at > 0 else ''
                swipes.append({'u': u, 'w': word, 'c': prev, 'd': dataset.get(g['s'], 'rand'),
                               'e': g['e'], 'p': g['p'], 't': g['t']})
    centers = {k['ch']: (k['x'], k['y']) for k in keys()}
    off = {}
    for s in swipes:
        a, b, p = centers[s['w'][0]], centers[s['w'][-1]], s['p']
        off.setdefault(s['u'], []).append(max(math.dist(p[:2], a), math.dist(p[-2:], b)))
    shifted = {u for u, v in off.items() if statistics.median(v) > 1.0}
    swipes = [s for s in swipes if s['u'] not in shifted]
    with open(os.path.join(out, 'hws.json'), 'w', encoding='utf-8') as f:
        json.dump({'keys': keys(), 'swipes': swipes}, f, separators=(',', ':'))
    ok = sum(1 for s in swipes if not s['e'])
    print(f'{len(logs) - len(shifted)} users ({len(shifted)} with shifted recordings left out), '
          f'{len(swipes)} swipes ({ok} accepted by the test app)')
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
