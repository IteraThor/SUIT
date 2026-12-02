#!/usr/bin/python3 -I
"""zram compressors on real desktop memory: copies the anonymous memory of the biggest processes (Chromium,
gnome-shell, ...) into a scratch zram device once per compressor and reports ratio and read-back speed.
Run as root. Leaves no device behind."""
import json, os, re, subprocess, sys, time

LIMIT = 384 << 20
OUT = sys.argv[1] if len(sys.argv) > 1 else '/tmp/zramratio.json'


def anon_sample():
    procs = []
    for p in os.listdir('/proc'):
        if p.isdigit():
            try:
                rss = int(open(f'/proc/{p}/statm').read().split()[1])
                comm = open(f'/proc/{p}/comm').read().strip()
                procs.append((rss, int(p), comm))
            except OSError:
                pass
    buf, used = bytearray(), []
    for rss, pid, comm in sorted(procs, reverse=True)[:12]:
        try:
            maps = open(f'/proc/{pid}/maps').read().splitlines()
            mem = open(f'/proc/{pid}/mem', 'rb', buffering=0)
        except OSError:
            continue
        got = 0
        for line in maps:
            m = re.match(r'([0-9a-f]+)-([0-9a-f]+) rw.p 00000000 00:00 0\s*(\S*)$', line)
            if not m or m.group(3) not in ('', '[heap]'):
                continue
            a, b = int(m.group(1), 16), int(m.group(2), 16)
            for off in range(a, b, 1 << 20):
                try:
                    mem.seek(off)
                    chunk = mem.read(min(1 << 20, b - off))
                except OSError:
                    break
                if chunk.count(0) == len(chunk):   # untouched pages are never swapped as data
                    continue
                buf += chunk
                got += len(chunk)
                if len(buf) >= LIMIT:
                    break
            if len(buf) >= LIMIT:
                break
        used.append((comm, got >> 20))
        if len(buf) >= LIMIT:
            break
    return bytes(buf[:LIMIT - LIMIT % 4096]), used


def w(path, val):
    with open(path, 'w') as f:
        f.write(str(val))


data, used = anon_sample()
res = {'sample_mb': len(data) >> 20, 'from': used, 'algos': {}}
dev = int(open('/sys/class/zram-control/hot_add').read())
z = f'/sys/block/zram{dev}'
try:
    for alg in ('lzo-rle', 'lz4', 'zstd'):
        w(f'{z}/reset', 1)
        w(f'{z}/comp_algorithm', alg)
        w(f'{z}/disksize', len(data) + (64 << 20))
        t = time.monotonic()
        with open(f'/dev/zram{dev}', 'wb', buffering=0) as f:
            for i in range(0, len(data), 1 << 20):
                f.write(data[i:i + (1 << 20)])
            os.fsync(f.fileno())
        wt = time.monotonic() - t
        orig, compr = map(int, open(f'{z}/mm_stat').read().split()[:2])
        subprocess.run(['sync'])
        w('/proc/sys/vm/drop_caches', 1)
        t = time.monotonic()
        with open(f'/dev/zram{dev}', 'rb', buffering=0) as f:
            while f.read(1 << 20):
                pass
        rt = time.monotonic() - t
        res['algos'][alg] = {'ratio': round(orig / compr, 2), 'compressed_mb': compr >> 20,
                             'write_mbs': round(len(data) / wt / 1e6), 'read_mbs': round(len(data) / rt / 1e6)}
finally:
    w(f'{z}/reset', 1)
    w('/sys/class/zram-control/hot_remove', dev)
json.dump(res, open(OUT, 'w'), indent=1)
print(json.dumps(res))
