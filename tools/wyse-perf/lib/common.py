"""Shared helpers for the Wyse 5070 benchmark: root helpers, flips, CPU/GPU sampling, Chromium + CDP."""
import base64, json, os, random, socket, struct, subprocess, sys, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
UID = os.getuid()
# sudo drops the environment: screen size (inject.py) and display pipe (flips.py) for screens other than the Wyse's
SUDO_ENV = ['env'] + [f'{k}={os.environ[k]}' for k in ('SCREEN_W', 'SCREEN_H', 'FLIPS_CRTC') if k in os.environ]
ENV = dict(os.environ, WAYLAND_DISPLAY='wayland-0', XDG_RUNTIME_DIR=f'/run/user/{UID}',
           DBUS_SESSION_BUS_ADDRESS=f'unix:path=/run/user/{UID}/bus', XDG_SESSION_TYPE='wayland')
os.environ.update(ENV)
HZ = os.sysconf('SC_CLK_TCK')
REFRESH_NS = 16_680_000  # 59.95 Hz


def pct(xs, q):
    xs = sorted(xs)
    if not xs:
        return None
    return xs[min(len(xs) - 1, int(round(q * (len(xs) - 1))))]


def summary(xs, unit_div=1.0, nd=1):
    xs = [x / unit_div for x in xs if x is not None]
    if not xs:
        return {'n': 0}
    return {'n': len(xs), 'mean': round(sum(xs) / len(xs), nd), 'p50': round(pct(xs, .5), nd),
            'p90': round(pct(xs, .9), nd), 'p99': round(pct(xs, .99), nd), 'max': round(max(xs), nd)}


class Injector:
    def __init__(self):
        self.p = subprocess.Popen(['sudo', '-n', *SUDO_ENV, 'python3', '-I', f'{HERE}/inject.py'], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, text=True, bufsize=1)
        assert self.p.stdout.readline().strip() == 'ready'
        time.sleep(0.5)

    def cmd(self, *a):
        self.p.stdin.write(' '.join(str(x) for x in a) + '\n')
        self.p.stdin.flush()
        r = self.p.stdout.readline().split()
        return [int(x) for x in r[1:]]

    def tap(self, x, y, hold=50):
        return self.cmd('tap', x, y, hold)[0]

    def drag(self, x1, y1, x2, y2, ms, release=True, hz=120):
        n = max(2, int(ms * hz / 1000))
        t0 = self.cmd('down', x1, y1)[0]
        for k in range(1, n + 1):
            time.sleep(ms / 1000 / n)
            self.cmd('move', x1 + (x2 - x1) * k / n, y1 + (y2 - y1) * k / n)
        if release:
            return t0, self.cmd('up')[0]
        return t0, None

    def key(self, code):
        return self.cmd('key', code)[0]

    def close(self):
        try:
            self.p.stdin.write('quit\n')
            self.p.stdin.flush()
            self.p.wait(5)
        except Exception:
            self.p.kill()


class Flips:
    """Every display page flip (CLOCK_MONOTONIC ns, vblank frame number)."""

    def __init__(self, path='/tmp/wyseperf-flips.txt'):
        self.path = path
        self.p = subprocess.Popen(['sudo', '-n', *SUDO_ENV, 'python3', '-I', f'{HERE}/flips.py', path], stdout=subprocess.PIPE, text=True)
        assert self.p.stdout.readline().strip() == 'ready'
        time.sleep(0.2)

    def read(self, t0=0, t1=1 << 62):
        out = []
        with open(self.path) as f:
            for line in f:
                try:
                    s, fr = line.split()
                    t = int(round(float(s) * 1e9))
                except ValueError:
                    continue
                if t0 <= t <= t1:
                    out.append((t, int(fr)))
        return out

    def first_after(self, t, within=0.5e9):
        for ft, fr in self.read(t, t + int(within)):
            return ft
        return None

    def close(self):
        subprocess.run(['sudo', '-n', 'pkill', '-TERM', '-f', 'wyse-perf/lib/flips.py'], check=False)
        self.p.wait(5)


def frame_stats(flips):
    """Frame pacing of a stretch where the screen should change every refresh."""
    if len(flips) < 2:
        return {'frames': len(flips)}
    gaps = [b[1] - a[1] for a, b in zip(flips, flips[1:])]
    dt = [(b[0] - a[0]) / 1e6 for a, b in zip(flips, flips[1:])]
    missed = sum(g - 1 for g in gaps if g > 1)
    span = flips[-1][1] - flips[0][1]
    return {'frames': len(flips), 'vblanks': span, 'missed': missed,
            'smooth_pct': round(100 * (len(flips) - 1) / span, 1) if span else None,
            'worst_ms': round(max(dt), 1), 'fps': round((len(flips) - 1) / ((flips[-1][0] - flips[0][0]) / 1e9), 1)}


# ---------- CPU / GPU / memory sampling ----------
def proc_cpu():
    res = {}
    for p in os.listdir('/proc'):
        if p.isdigit():
            try:
                raw = open(f'/proc/{p}/stat').read()
                name = raw[raw.index('(') + 1:raw.rindex(')')]
                f = raw.rsplit(')', 1)[1].split()
                res[int(p)] = (name, int(f[11]) + int(f[12]))
            except (OSError, ValueError):
                pass
    return res


def sys_cpu():
    f = open('/proc/stat').readline().split()[1:]
    v = list(map(int, f))
    idle = v[3] + v[4]
    return sum(v), idle


def gpu_busy_ns():
    """Sum of i915 engine busy time over all DRM clients we can see, deduplicated by client id."""
    seen = {}
    for p in os.listdir('/proc'):
        if not p.isdigit():
            continue
        try:
            fds = os.listdir(f'/proc/{p}/fdinfo')
        except OSError:
            continue
        for fd in fds:
            try:
                txt = open(f'/proc/{p}/fdinfo/{fd}').read()
            except OSError:
                continue
            if 'drm-client-id' not in txt or 'drm-engine-render' not in txt:
                continue
            cid, eng = None, {}
            for line in txt.splitlines():
                k, _, v = line.partition(':')
                if k == 'drm-client-id':
                    cid = v.strip()
                elif k.startswith('drm-engine-') and k != 'drm-engine-capacity' and not k.startswith('drm-engine-capacity'):
                    try:
                        eng[k[11:]] = int(v.split()[0])
                    except (ValueError, IndexError):
                        pass
            if cid:
                seen[cid] = eng
    tot = {}
    for eng in seen.values():
        for k, v in eng.items():
            tot[k] = tot.get(k, 0) + v
    return tot


GROUPS = {'chromium': ('chromium-browse', 'chrome', 'chromium'), 'gnome-shell': ('gnome-shell',),
          'Xwayland': ('Xwayland',), 'kworker': ('kworker',)}


class Sampler:
    """CPU (total + per group), GPU engines, swap activity between start() and stop()."""

    def start(self):
        self.t = time.monotonic()
        self.cpu = sys_cpu()
        self.procs = proc_cpu()
        self.gpu = gpu_busy_ns()
        self.vm = vmstat()
        return self

    def stop(self):
        dt = time.monotonic() - self.t
        tot, idle = sys_cpu()
        busy_pct = 100 * (1 - (idle - self.cpu[1]) / max(1, tot - self.cpu[0]))
        now = proc_cpu()
        groups, top = {}, {}
        for pid, (name, ticks) in now.items():
            d = (ticks - self.procs.get(pid, (name, 0))[1]) * 1000 / HZ
            if d <= 0:
                continue
            g = next((k for k, pats in GROUPS.items() if any(name.startswith(x) for x in pats)), None)
            if g:
                groups[g] = groups.get(g, 0) + d
            top[name] = top.get(name, 0) + d
        gpu = gpu_busy_ns()
        g = {k: round((gpu.get(k, 0) - self.gpu.get(k, 0)) / 1e6 / dt / 10, 1) for k in gpu}  # % busy
        vm = vmstat()
        return {'secs': round(dt, 1), 'cpu_pct': round(busy_pct, 1),
                'cpu_ms_per_s': {k: round(v / dt) for k, v in sorted(groups.items())},
                'top': {k: round(v / dt) for k, v in sorted(top.items(), key=lambda kv: -kv[1])[:6]},
                'gpu_pct': g, 'swap_in_pages': vm['pswpin'] - self.vm['pswpin'],
                'swap_out_pages': vm['pswpout'] - self.vm['pswpout'], 'majflt': vm['pgmajfault'] - self.vm['pgmajfault'],
                'mem_avail_mb': meminfo()['MemAvailable'] // 1024}


def vmstat():
    d = {}
    for line in open('/proc/vmstat'):
        k, v = line.split()
        d[k] = int(v)
    return d


def meminfo():
    d = {}
    for line in open('/proc/meminfo'):
        k, v = line.split(':')
        d[k] = int(v.split()[0])
    return d


def shell_pid():
    out = subprocess.run(['pgrep', '-x', 'gnome-shell'], capture_output=True, text=True).stdout.split()
    return int(out[0]) if out else None


def proc_ticks(pid):
    try:
        f = open(f'/proc/{pid}/stat').read().rsplit(')', 1)[1].split()
        return (int(f[11]) + int(f[12])) * 1000 / HZ
    except OSError:
        return 0


def proc_gpu_ms(pid):
    best = 0
    try:
        for fd in os.listdir(f'/proc/{pid}/fdinfo'):
            try:
                txt = open(f'/proc/{pid}/fdinfo/{fd}').read()
            except OSError:
                continue
            if 'drm-engine-render' not in txt:
                continue
            tot = 0
            for line in txt.splitlines():
                if line.startswith('drm-engine-') and not line.startswith('drm-engine-capacity'):
                    try:
                        tot += int(line.split(':')[1].split()[0])
                    except (ValueError, IndexError):
                        pass
            best = max(best, tot)
    except OSError:
        pass
    return best / 1e6


# ---------- Chromium ----------
BENCH_PROFILE = os.path.expanduser('~/wyse-perf/profile')
KIOSK = ['--kiosk', '--noerrdialogs', '--disable-session-crashed-bubble', '--disable-infobars', '--no-first-run',
         '--check-for-update-interval=31536000', '--ozone-platform=wayland', '--password-store=basic']


def chromium_extra_flags():
    f = os.environ.get('WYSE_CHROME_FLAGS', '')
    return f.split() if f else []


class Chromium:
    def __init__(self, url, port=9333, profile=BENCH_PROFILE, kiosk=True, extra=()):
        self.port = port
        # a Chromium still running on this profile would swallow the launch
        subprocess.run(['pkill', '-f', f'user-data-dir={profile}( |$)'], check=False)
        time.sleep(0.5)
        for name in ('SingletonLock', 'SingletonSocket', 'SingletonCookie'):
            try:
                os.unlink(os.path.join(profile, name))
            except OSError:
                pass
        args = ['chromium-browser', f'--user-data-dir={profile}', f'--remote-debugging-port={port}',
                '--remote-allow-origins=*'] + (KIOSK if kiosk else ['--no-first-run']) + chromium_extra_flags() + list(extra) + [url]
        self.t_exec = time.monotonic()
        self.log = open(f'/tmp/wyseperf-chromium-{port}.log', 'w')  # last launch per port, for when it does not come up
        self.p = subprocess.Popen(args, stdout=self.log, stderr=subprocess.STDOUT, env=ENV, start_new_session=True)
        self.cdp = None
        end = time.time() + 60
        while time.time() < end:
            try:
                targets = json.load(urllib.request.urlopen(f'http://127.0.0.1:{port}/json/list', timeout=1))
                pages = [t for t in targets if t['type'] == 'page']
                if pages:
                    self.cdp = CDP(pages[0]['webSocketDebuggerUrl'])
                    break
            except Exception:
                pass
            time.sleep(0.05)
        assert self.cdp, 'chromium did not come up'

    def eval(self, expr, timeout=30, await_promise=False):
        r = self.cdp.call('Runtime.evaluate', {'expression': expr, 'returnByValue': True, 'awaitPromise': await_promise},
                          timeout=timeout)
        if 'exceptionDetails' in r:
            raise RuntimeError(json.dumps(r['exceptionDetails'])[:400])
        return r.get('result', {}).get('value')

    def wait_for(self, expr, timeout=60, interval=0.25):
        end = time.time() + timeout
        while time.time() < end:
            try:
                v = self.eval(expr)
                if v:
                    return v
            except Exception:
                pass
            time.sleep(interval)
        return None

    def close(self):
        try:
            self.cdp.close()
        except Exception:
            pass
        try:
            os.killpg(self.p.pid, 15)
            self.p.wait(10)
        except Exception:
            try:
                os.killpg(self.p.pid, 9)
            except Exception:
                pass
        time.sleep(1)


class CDP:
    """Minimal Chrome DevTools Protocol client (stdlib WebSocket)."""

    def __init__(self, ws_url):
        assert ws_url.startswith('ws://')
        hostport, path = ws_url[5:].split('/', 1)
        host, port = hostport.split(':')
        self.s = socket.create_connection((host, int(port)), timeout=60)
        key = base64.b64encode(os.urandom(16)).decode()
        self.s.sendall((f'GET /{path} HTTP/1.1\r\nHost: {hostport}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n'
                        f'Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n').encode())
        buf = b''
        while b'\r\n\r\n' not in buf:
            buf += self.s.recv(4096)
        head, self.buf = buf.split(b'\r\n\r\n', 1)
        assert b' 101 ' in head.split(b'\r\n')[0], head
        self.id = 0
        self.events = []

    def _send(self, data):
        data = data.encode()
        hdr = bytearray([0x81])
        n = len(data)
        if n < 126:
            hdr.append(0x80 | n)
        elif n < 65536:
            hdr.append(0x80 | 126)
            hdr += struct.pack('>H', n)
        else:
            hdr.append(0x80 | 127)
            hdr += struct.pack('>Q', n)
        mask = os.urandom(4)
        hdr += mask
        self.s.sendall(bytes(hdr) + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

    def _need(self, n):
        while len(self.buf) < n:
            chunk = self.s.recv(65536)
            if not chunk:
                raise ConnectionError('closed')
            self.buf += chunk

    def _recv(self):
        msg = b''
        while True:
            self._need(2)
            b0, b1 = self.buf[0], self.buf[1]
            n = b1 & 0x7f
            off = 2
            if n == 126:
                self._need(4)
                n = struct.unpack('>H', self.buf[2:4])[0]
                off = 4
            elif n == 127:
                self._need(10)
                n = struct.unpack('>Q', self.buf[2:10])[0]
                off = 10
            self._need(off + n)
            payload, self.buf = self.buf[off:off + n], self.buf[off + n:]
            op = b0 & 0x0f
            if op in (0, 1, 2):
                msg += payload
                if b0 & 0x80:
                    return json.loads(msg)
            elif op == 8:
                raise ConnectionError('ws closed')

    def call(self, method, params=None, timeout=30):
        self.id += 1
        mid = self.id
        self._send(json.dumps({'id': mid, 'method': method, 'params': params or {}}))
        self.s.settimeout(timeout)
        while True:
            m = self._recv()
            if m.get('id') == mid:
                if 'error' in m:
                    raise RuntimeError(f'{method}: {m["error"]}')
                return m.get('result', {})
            if 'method' in m:
                self.events.append(m)

    def drain(self, secs=0.0):
        end = time.time() + secs
        self.s.settimeout(0.05)
        while True:
            try:
                m = self._recv()
                if 'method' in m:
                    self.events.append(m)
            except (socket.timeout, BlockingIOError):
                if time.time() >= end:
                    break
        self.s.settimeout(30)

    def close(self):
        self.s.close()


def drop_caches():
    subprocess.run(['sudo', '-n', 'sh', '-c', 'sync; echo 3 > /proc/sys/vm/drop_caches'], check=True)


LOADN = int(os.environ.get('LOAD', 0) or 0)
_load = None


def start_load():
    """LOAD=N: N threads of 7-Zip compression in the background (a busy page, the board client...)."""
    global _load
    if LOADN and _load is None:
        _load = subprocess.Popen(['7z', 'b', '1000', f'-mmt{LOADN}', '-md22'], stdout=subprocess.DEVNULL,
                                 stderr=subprocess.DEVNULL, start_new_session=True)
        time.sleep(2)


def stop_load():
    global _load
    if _load:
        os.killpg(_load.pid, 9)
        _load.wait()
        _load = None


def save(name, data):
    stop_load()
    if LOADN:
        name += f'_load{LOADN}'
    out = os.environ.get('WYSE_OUT', os.path.join(ROOT, 'results', 'scratch'))
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, name + '.json'), 'w') as f:
        json.dump(data, f, indent=1)
    print(json.dumps(data, indent=None)[:3000], flush=True)
