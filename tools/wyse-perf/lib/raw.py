#!/usr/bin/python3 -I
"""Raw performance: CPU (7-Zip single/multi, sustained with turbostat), memory, wake-up latency, eMMC."""
import os, re, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import *  # noqa

QUICK = os.environ.get('QUICK')
res = {}


def sevenzip(threads, passes):
    out = subprocess.run(['7z', 'b', str(passes), f'-mmt{threads}', '-md22'], capture_output=True, text=True).stdout
    tot = [l for l in out.splitlines() if l.startswith('Tot:')]
    return int(tot[-1].split()[-1]) if tot else None


def wakelat(mode, secs, load=0):
    out = subprocess.run([f'{ROOT}/c/wakelat', mode, str(secs), str(load)], capture_output=True, text=True).stdout
    return json.loads(out)


res['7z_1t_mips'] = sevenzip(1, 3)
res['7z_4t_mips'] = sevenzip(4, 3)
res['mem'] = json.loads(subprocess.run([f'{ROOT}/c/membench'], capture_output=True, text=True).stdout)
res['wake_timer_us'] = wakelat('timer', 12)
res['wake_pipe_us'] = wakelat('pipe', 12)
res['wake_pipe_load4_us'] = wakelat('pipe', 12, 4)
# eMMC: 256 MB sequential read (cold), 4k random read latency (O_DIRECT), 4k write+fsync latency
f = os.path.expanduser('~/wyse-perf/io.bin')
if not os.path.exists(f) or os.path.getsize(f) < 256 << 20:
    with open(f, 'wb') as fh:
        for _ in range(256):
            fh.write(os.urandom(1 << 20))
        fh.flush()
        os.fsync(fh.fileno())
drop_caches()
t = time.monotonic()
with open(f, 'rb', buffering=0) as fh:
    while fh.read(4 << 20):
        pass
res['emmc_seq_read_mbs'] = round(256 / (time.monotonic() - t), 1)
import mmap, random
buf = mmap.mmap(-1, 4096)
fd = os.open(f, os.O_RDONLY | os.O_DIRECT)
lat = []
random.seed(4)
for _ in range(400):
    off = random.randrange(0, 256 << 20 >> 12) << 12
    t = time.monotonic_ns()
    os.preadv(fd, [buf], off)
    lat.append((time.monotonic_ns() - t) / 1e3)
os.close(fd)
res['emmc_rand4k_read_us'] = summary(lat)
lat = []
wf = os.path.expanduser('~/wyse-perf/fsync.bin')
with open(wf, 'wb', buffering=0) as fh:
    for i in range(60):
        fh.write(os.urandom(4096))
        t = time.monotonic_ns()
        os.fsync(fh.fileno())
        lat.append((time.monotonic_ns() - t) / 1e6)
os.unlink(wf)
res['emmc_fsync_ms'] = summary(lat)
if not QUICK:
    # sustained all-core load for ~60 s, turbostat every 5 s
    ts = subprocess.Popen(['sudo', '-n', 'turbostat', '--quiet', '--Summary', '--show', 'Bzy_MHz,PkgWatt,CoreTmp,PkgTmp,GFXMHz',
                           '--interval', '5'], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    t = time.monotonic()
    res['7z_4t_sustained_mips'] = sevenzip(4, 25)
    res['sustained_secs'] = round(time.monotonic() - t)
    subprocess.run(['sudo', '-n', 'pkill', '-INT', '-x', 'turbostat'])
    rows = [l.split() for l in ts.stdout.read().splitlines() if l.strip() and l.split()[0][0].isdigit()]
    hdr = ['Bzy_MHz', 'PkgTmp', 'CoreTmp', 'GFXMHz', 'PkgWatt']
    res['turbostat'] = [dict(zip(['Bzy_MHz', 'CoreTmp', 'PkgTmp', 'GFXMHz', 'PkgWatt'], r)) for r in rows]
save('raw', res)
