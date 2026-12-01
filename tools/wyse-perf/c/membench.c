// membench: memory copy bandwidth (GB/s) and random access latency (ns) - JSON out.
#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
int main(void) {
    size_t sz = 64 << 20;
    char *a = aligned_alloc(4096, sz), *b = aligned_alloc(4096, sz);
    memset(a, 1, sz); memset(b, 2, sz);
    double best = 1e9;
    for (int r = 0; r < 8; r++) { double t = now(); memcpy(b, a, sz); __asm__ volatile("" : : "r"(b), "r"(a) : "memory"); t = now() - t; if (t < best) best = t; }
    double copy = 2.0 * sz / best / 1e9;  // read + write
    best = 1e9;
    for (int r = 0; r < 8; r++) { double t = now(); memset(a, r, sz); __asm__ volatile("" : : "r"(a) : "memory"); t = now() - t; if (t < best) best = t; }
    double fill = sz / best / 1e9;
    // pointer chase over 128 MiB, random cyclic permutation of cache lines
    size_t lines = (128 << 20) / 64;
    uint64_t *buf = aligned_alloc(4096, lines * 64);
    size_t *perm = malloc(lines * sizeof *perm);
    for (size_t i = 0; i < lines; i++) perm[i] = i;
    unsigned s = 7;
    for (size_t i = lines - 1; i > 0; i--) { size_t j = rand_r(&s) % (i + 1); size_t t = perm[i]; perm[i] = perm[j]; perm[j] = t; }
    for (size_t i = 0; i < lines; i++) buf[perm[i] * 8] = perm[(i + 1) % lines] * 8;
    size_t p = 0, steps = 20000000;
    double t = now();
    for (size_t i = 0; i < steps; i++) p = buf[p];
    t = now() - t;
    printf("{\"copy_gbs\":%.2f,\"fill_gbs\":%.2f,\"latency_ns\":%.1f,\"sink\":%zu}\n", copy, fill, t / steps * 1e9, p & 1);
    return 0;
}
