// Simulated swipes for testing the glide decoder: a finger that aims at each key of a word,
// misses by a share of the key size, cuts corners, wobbles a little and sometimes overshoots
// the last key. All in key units (see glide.js).

// How carefully the simulated person swipes
export const LEVELS = {
    // sigma: aim scatter; bias: whole swipe shifted; cut: corners cut by up to this share of
    // the way to the neighbours' midpoint, but at most cutMax key units
    careful: {sigma: 0.16, bias: 0.06, cut: 0.3, cutMax: 0.25, jitter: 0.015, overshoot: 0.1},
    normal: {sigma: 0.24, bias: 0.1, cut: 0.45, cutMax: 0.4, jitter: 0.025, overshoot: 0.25},
    sloppy: {sigma: 0.32, bias: 0.14, cut: 0.6, cutMax: 0.55, jitter: 0.035, overshoot: 0.4},
};

// Small seeded generator (mulberry32) so runs are repeatable
export class Rng {
    constructor(seed) {
        this.s = seed >>> 0;
    }

    next() {
        let t = this.s = (this.s + 0x6D2B79F5) >>> 0;
        t = Math.imul(t ^ (t >>> 15), t | 1);
        t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    }

    gauss() {
        const u = Math.max(1e-12, this.next()), v = this.next();
        return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * v);
    }
}

// The keys a word's swipe visits, in key units (repeated keys once): null if it has none
export function wordTargets(decoder, word) {
    const pts = [];
    let last = -1;
    for (const ch of word) {
        const k = decoder._mapChar(ch);
        if (k === -2)
            return null;
        if (k < 0 || k === last)
            continue;
        pts.push([decoder.kx[k], decoder.ky[k]]);
        last = k;
    }
    return pts.length >= 2 ? pts : null;
}

// Swipe points [x0, y0, ...] for a word, about 12 per key unit like touch events
export function swipe(decoder, word, p, rng) {
    const keys = wordTargets(decoder, word);
    if (!keys)
        return null;
    const bx = rng.gauss() * p.bias, by = rng.gauss() * p.bias;
    let t = keys.map(([x, y]) => [x + bx + rng.gauss() * p.sigma, y + by + rng.gauss() * p.sigma * 0.85]);
    // corners get cut: inner targets move toward the line between their neighbours
    t = t.map((pt, i) => {
        if (i === 0 || i === t.length - 1)
            return pt;
        const mx = (t[i - 1][0] + t[i + 1][0]) / 2, my = (t[i - 1][1] + t[i + 1][1]) / 2;
        const d = Math.hypot(mx - pt[0], my - pt[1]);
        if (d < 1e-6)
            return pt;
        const move = Math.min(rng.next() * p.cut * d, p.cutMax);
        return [pt[0] + (mx - pt[0]) / d * move, pt[1] + (my - pt[1]) / d * move];
    });
    if (rng.next() < p.overshoot) {
        const [ax, ay] = t[t.length - 2], [ex, ey] = t[t.length - 1];
        const d = Math.hypot(ex - ax, ey - ay) || 1, o = 0.15 + rng.next() * 0.3;
        t.push([ex + (ex - ax) / d * o, ey + (ey - ay) / d * o]);
    }
    // centripetal Catmull-Rom through the targets
    const out = [];
    const P = [t[0], ...t, t[t.length - 1]];
    for (let i = 1; i < P.length - 2; i++) {
        const [p0, p1, p2, p3] = [P[i - 1], P[i], P[i + 1], P[i + 2]];
        const len = Math.hypot(p2[0] - p1[0], p2[1] - p1[1]);
        const n = Math.max(2, Math.ceil(len * 12));
        for (let j = 0; j < n; j++)
            out.push(catmull(p0, p1, p2, p3, j / n));
    }
    out.push(t[t.length - 1]);
    const flat = [];
    for (const [x, y] of out)
        flat.push(x + rng.gauss() * p.jitter, y + rng.gauss() * p.jitter);
    return flat;
}

function catmull(p0, p1, p2, p3, s) {
    const a = 0.5;
    const t01 = Math.max(1e-4, Math.hypot(p1[0] - p0[0], p1[1] - p0[1]) ** a);
    const t12 = Math.max(1e-4, Math.hypot(p2[0] - p1[0], p2[1] - p1[1]) ** a);
    const t23 = Math.max(1e-4, Math.hypot(p3[0] - p2[0], p3[1] - p2[1]) ** a);
    const res = [];
    for (let d = 0; d < 2; d++) {
        const m1 = (p2[d] - p1[d] + t12 * ((p1[d] - p0[d]) / t01 - (p2[d] - p0[d]) / (t01 + t12)));
        const m2 = (p2[d] - p1[d] + t12 * ((p3[d] - p2[d]) / t23 - (p3[d] - p1[d]) / (t12 + t23)));
        const a3 = 2 * (p1[d] - p2[d]) + m1 + m2;
        const b3 = -3 * (p1[d] - p2[d]) - m1 - m1 - m2;
        res.push(a3 * s ** 3 + b3 * s ** 2 + m1 * s + p1[d]);
    }
    return res;
}
