// wakelat: wake-up latency as an interactive program sees it after idling.
//   wakelat timer|pipe SECONDS [LOADTHREADS]
// timer: sleep a random 5-100 ms (absolute deadline), report how late the thread ran.
// pipe:  thread A idles a random 5-100 ms, then writes a timestamp into a pipe; thread B
//        (blocked in read, like a compositor waiting for input) reports how long the wake took.
// LOADTHREADS busy-loop threads run meanwhile (scheduler latency under load).
// Prints JSON: samples, p50, p90, p99, p999, max in microseconds.
#define _GNU_SOURCE
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static inline int64_t now_ns(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000000000LL + t.tv_nsec;
}
static volatile int stop;
static void *burn(void *a) { (void)a; volatile uint64_t x = 0; while (!stop) x++; return NULL; }
static int64_t *lat; static int n, cap;
static void add(int64_t v) { if (n < cap) lat[n++] = v; }
static int cmp(const void *a, const void *b) { int64_t x = *(int64_t *)a, y = *(int64_t *)b; return x < y ? -1 : x > y; }
static int fds[2];
static int64_t deadline_end;
static unsigned seed = 12345;
static int64_t rnd_gap(void) { return (5 + rand_r(&seed) % 96) * 1000000LL; }

static void *reader(void *a) {
    (void)a; int64_t t;
    while (read(fds[0], &t, sizeof t) == sizeof t) { if (t < 0) break; add(now_ns() - t); }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc < 3) { fprintf(stderr, "usage: wakelat timer|pipe SECONDS [LOADTHREADS]\n"); return 2; }
    int pipe_mode = !strcmp(argv[1], "pipe");
    double secs = atof(argv[2]);
    int load = argc > 3 ? atoi(argv[3]) : 0;
    cap = 100000; lat = calloc(cap, sizeof *lat);
    pthread_t lt[64];
    for (int i = 0; i < load && i < 64; i++) pthread_create(&lt[i], NULL, burn, NULL);
    deadline_end = now_ns() + (int64_t)(secs * 1e9);
    if (!pipe_mode) {
        while (now_ns() < deadline_end) {
            int64_t target = now_ns() + rnd_gap();
            struct timespec ts = { target / 1000000000LL, target % 1000000000LL };
            clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &ts, NULL);
            add(now_ns() - target);
        }
    } else {
        pipe(fds);
        pthread_t r; pthread_create(&r, NULL, reader, NULL);
        while (now_ns() < deadline_end) {
            struct timespec ts = { 0, 0 }; int64_t g = rnd_gap();
            ts.tv_sec = g / 1000000000LL; ts.tv_nsec = g % 1000000000LL;
            nanosleep(&ts, NULL);
            int64_t t = now_ns(); write(fds[1], &t, sizeof t);
        }
        int64_t endm = -1; write(fds[1], &endm, sizeof endm);
        pthread_join(r, NULL);
    }
    stop = 1;
    for (int i = 0; i < load && i < 64; i++) pthread_join(lt[i], NULL);
    qsort(lat, n, sizeof *lat, cmp);
#define P(q) (n ? lat[(int)((q) * (n - 1))] / 1000.0 : 0)
    printf("{\"mode\":\"%s\",\"load\":%d,\"samples\":%d,\"p50\":%.1f,\"p90\":%.1f,\"p99\":%.1f,\"p999\":%.1f,\"max\":%.1f}\n",
           argv[1], load, n, P(.5), P(.9), P(.99), P(.999), n ? lat[n - 1] / 1000.0 : 0);
    return 0;
}
