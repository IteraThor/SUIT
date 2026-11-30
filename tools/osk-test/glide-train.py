#!/usr/bin/python3 -I
"""Learns the swipe decoder's stage 2 weights (glide.js RANK) from glide-bench.js --dump.

    tools/osk-test/glide-train.py DUMP [--l2 0.01] [--fix name=value,...] [--drop name,...]

DUMP has one JSON line per swipe: {"s": set, "y": [indices of the word meant], "f":
[[feature, ...] per candidate]}. Fits a conditional logit model: the probability of a
candidate is the softmax of its weighted features among the swipe's candidates, and the
weights maximise the probability of the word meant (Newton's method, small L2 penalty).
Swipes whose word is not among the candidates teach nothing and are skipped. Prints the
weights as JSON for --rank and the top 1 rate per set before and after.
"""
import json
import sys

import numpy as np

FEATURES = ['loc', 'locN', 'freq', 'start', 'end', 'len', 'shape', 'offset', 'loc2',
            'letters', 'proper', 'acronym', 'rude', 'short', 'context', 'freqNC']
START = {'loc': -2.6, 'freq': 14.0, 'rude': -4.0, 'short': -0.6}


def opt(argv, name, default):
    return argv[argv.index(name) + 1] if name in argv else default


def load(path):
    sets, ys, fs = [], [], []
    with open(path, encoding='utf-8') as f:
        for line in f:
            d = json.loads(line)
            if not d['y']:
                continue
            sets.append(d['s'])
            ys.append(d['y'])
            fs.append(np.array(d['f'], dtype=np.float64))
    k = max(len(f) for f in fs)
    n, dim = len(fs), fs[0].shape[1]
    X = np.zeros((n, k, dim))
    mask = np.zeros((n, k), dtype=bool)
    Y = np.zeros((n, k), dtype=bool)
    for i, (f, y) in enumerate(zip(fs, ys)):
        X[i, :len(f)] = f
        mask[i, :len(f)] = True
        Y[i, y] = True
    return np.array(sets), X, mask, Y


def probs(X, mask, w):
    z = X @ w
    z = np.where(mask, z, -np.inf)
    z -= z.max(axis=1, keepdims=True)
    p = np.exp(z)
    return p / p.sum(axis=1, keepdims=True)


def loss(X, mask, Y, w, l2):
    p = probs(X, mask, w)
    good = np.where(Y, p, 0).sum(axis=1)
    return -np.log(np.maximum(good, 1e-300)).mean() + l2 * (w @ w)


def top1(sets, X, mask, Y, w):
    z = np.where(mask, X @ w, -np.inf)
    hit = Y[np.arange(len(z)), z.argmax(axis=1)]
    return {s: float(hit[sets == s].mean()) for s in sorted(set(sets))}


def fit(X, mask, Y, w, free, l2, iters=40):
    n = len(X)
    for it in range(iters):
        p = probs(X, mask, w)
        q = np.where(Y, p, 0)
        q /= q.sum(axis=1, keepdims=True)
        ef = np.einsum('nk,nkd->nd', p, X)            # expected features under the model
        eq = np.einsum('nk,nkd->nd', q, X)            # ...under the word-meant part
        grad = (ef - eq).mean(axis=0) + 2 * l2 * w
        # Hessian of the plain conditional logit (exact when one candidate is meant)
        cov = np.einsum('nk,nkd,nke->de', p, X, X) / n - np.einsum('nd,ne->de', ef, ef) / n
        H = cov + 2 * l2 * np.eye(len(w))
        g, Hf = grad[free], H[np.ix_(free, free)]
        step = np.linalg.solve(Hf + 1e-6 * np.eye(len(g)), g)
        old = loss(X, mask, Y, w, l2)
        t = 1.0
        while t > 1e-4:
            cand = w.copy()
            cand[free] -= t * step
            if loss(X, mask, Y, cand, l2) <= old:
                w = cand
                break
            t /= 2
        if np.abs(t * step).max() < 1e-5:
            break
    return w


def main(argv):
    if not argv:
        print(__doc__)
        return 2
    sets, X, mask, Y = load(argv[0])
    l2 = float(opt(argv, '--l2', '0.001'))
    fixed = dict(kv.split('=') for kv in opt(argv, '--fix', '').split(',') if kv)
    drop = set(x for x in opt(argv, '--drop', '').split(',') if x)
    w = np.array([float(fixed.get(f, START.get(f, 0.0))) if f not in drop else 0.0 for f in FEATURES])
    free = np.array([f not in fixed and f not in drop for f in FEATURES])
    print('swipes', len(X), 'candidates up to', X.shape[1])
    print('before', json.dumps({k: round(v, 4) for k, v in top1(sets, X, mask, Y, w).items()}))
    w = fit(X, mask, Y, w, free, l2)
    print('after ', json.dumps({k: round(v, 4) for k, v in top1(sets, X, mask, Y, w).items()}))
    print(json.dumps({f: round(float(v), 4) for f, v in zip(FEATURES, w) if v != 0}))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
