#!/usr/bin/python3 -I
"""Nested, headless GNOME Shell for testing the SUIT on-screen keyboard (osk@suit).

Never touches the real desktop session: own HOME, dconf, D-Bus and Wayland socket.

    nested.py start [--monitor 1280x800 ...] [--osk/--no-osk]
    nested.py eval 'JS'            # runs in the shell, prints the JSON result
    nested.py shot out.png         # full-stage screenshot
    nested.py run CMD ...          # starts an app inside the nested session
    nested.py log                  # tail of the shell log
    nested.py stop

Also importable: `Session()` gives the same operations to test scripts.
"""
import json
import os
import shutil
import signal
import subprocess
import sys
import time

import gi

gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib  # noqa: E402

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.environ.get('OSK_TEST_DIR') or os.path.join(os.path.expanduser('~'), '.cache', 'suit-osk-test')
# The Wayland socket path must stay under 108 bytes, so the runtime dir is short
RUNTIME = f'/run/user/{os.getuid()}/suit-osk'
DISPLAY = 'wayland-osk'
OSK_UUID = 'osk@suit'
HELPER_UUID = 'osk-test-helper@suit'


def _env():
    home = os.path.join(WORK, 'home')
    env = dict(os.environ)
    for k in ('WAYLAND_DISPLAY', 'DISPLAY', 'DBUS_SESSION_BUS_ADDRESS', 'GNOME_SETUP_DISPLAY',
              'XDG_SESSION_TYPE', 'XDG_CURRENT_DESKTOP', 'SESSION_MANAGER'):
        env.pop(k, None)
    env.update(HOME=home, XDG_CONFIG_HOME=f'{home}/.config', XDG_DATA_HOME=f'{home}/.local/share',
               XDG_CACHE_HOME=f'{home}/.cache', XDG_STATE_HOME=f'{home}/.local/state',
               XDG_RUNTIME_DIR=RUNTIME, GSETTINGS_BACKEND='dconf', NO_AT_BRIDGE='1')
    return env


def app_env():
    """Environment for a client app inside the nested session."""
    env = _env()
    env.update(WAYLAND_DISPLAY=DISPLAY, XDG_SESSION_TYPE='wayland', GDK_BACKEND='wayland',
               XDG_CURRENT_DESKTOP='GNOME', DBUS_SESSION_BUS_ADDRESS=_bus_address() or '')
    return env


def _bus_address():
    try:
        with open(os.path.join(WORK, 'bus')) as f:
            return f.read().strip() or None
    except OSError:
        return None


class EvalError(RuntimeError):
    pass


class Session:
    def __init__(self):
        self._conn = None

    # ---- lifecycle ----------------------------------------------------------------
    def start(self, monitors=('1280x800',), osk=True, settings=(), fresh=True):
        self.stop(quiet=True)
        home = os.path.join(WORK, 'home')
        if fresh and os.path.isdir(WORK):
            shutil.rmtree(WORK)
        ext_dir = os.path.join(home, '.local/share/gnome-shell/extensions')
        os.makedirs(ext_dir, exist_ok=True)
        os.makedirs(os.path.join(home, '.config'), exist_ok=True)
        # there from the start, so the shell watches it for apps a test installs
        os.makedirs(os.path.join(home, '.local/share/applications'), exist_ok=True)
        os.makedirs(RUNTIME, mode=0o700, exist_ok=True)
        for uuid, src in ((OSK_UUID, os.path.join(REPO, 'assets', 'osk_extension')),
                          (HELPER_UUID, os.path.join(HERE, 'helper-extension'))):
            dst = os.path.join(ext_dir, uuid)
            if os.path.lexists(dst):
                os.remove(dst) if os.path.islink(dst) else shutil.rmtree(dst)
            os.symlink(src, dst)
        enabled = [HELPER_UUID] + ([OSK_UUID] if osk else [])
        gs = [
            ('org.gnome.shell', 'enabled-extensions', json.dumps(enabled)),
            ('org.gnome.shell', 'disable-user-extensions', 'false'),
            ('org.gnome.shell', 'welcome-dialog-last-shown-version', "'999'"),
            ('org.gnome.desktop.input-sources', 'sources', "[('xkb', 'us'), ('xkb', 'de')]"),
            ('org.gnome.desktop.interface', 'enable-animations', 'true'),
            # a fresh virtual pointer passes the top-left corner on its first move
            ('org.gnome.desktop.interface', 'enable-hot-corners', 'false'),
            ('org.gnome.desktop.session', 'idle-delay', 'uint32 0'),
            ('org.gnome.desktop.screensaver', 'lock-enabled', 'true'),
        ] + list(settings)
        gs_cmds = '; '.join(f'gsettings set {s} {k} {_sh(v)}' for s, k, v in gs)
        mon_args = ' '.join(f'--virtual-monitor {m}' for m in monitors)
        inner = (f'echo "$DBUS_SESSION_BUS_ADDRESS" > {_sh(WORK)}/bus; {gs_cmds}; '
                 f'exec gnome-shell --headless --wayland --no-x11 --wayland-display={DISPLAY} {mon_args}')
        log = open(os.path.join(WORK, 'shell.log'), 'w')
        p = subprocess.Popen(['dbus-run-session', '--', 'bash', '-c', inner], env=_env(),
                             stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                             start_new_session=True)
        with open(os.path.join(WORK, 'pid'), 'w') as f:
            f.write(str(p.pid))
        deadline = time.time() + 40
        while time.time() < deadline:
            if p.poll() is not None:
                raise RuntimeError('nested shell exited, see ' + os.path.join(WORK, 'shell.log'))
            try:
                if self.eval('!!globalThis.oskTest && Main.layoutManager._startingUp === false', timeout=2):
                    # No "unsafe mode" banner and no overview in the screenshots
                    time.sleep(0.5)
                    self.eval('Main.messageTray.getSources().forEach(s => s.destroy()); Main.overview.hide(); 1')
                    time.sleep(0.4)
                    return self
            except Exception:
                self._conn = None
            time.sleep(0.4)
        raise RuntimeError('nested shell did not come up')

    def stop(self, quiet=False):
        self._conn = None
        try:
            with open(os.path.join(WORK, 'pid')) as f:
                pid = int(f.read())
            os.killpg(pid, signal.SIGTERM)
            for _ in range(50):
                try:
                    os.killpg(pid, 0)
                except ProcessLookupError:
                    break
                time.sleep(0.1)
            else:
                os.killpg(pid, signal.SIGKILL)
        except (OSError, ValueError):
            if not quiet:
                print('not running')
        try:
            os.remove(os.path.join(WORK, 'pid'))
        except OSError:
            pass

    # ---- D-Bus --------------------------------------------------------------------
    def _bus(self):
        if self._conn is None:
            addr = _bus_address()
            if not addr:
                raise RuntimeError('no nested bus')
            self._conn = Gio.DBusConnection.new_for_address_sync(
                addr, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT |
                Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
        return self._conn

    def call(self, name, path, iface, method, args, sig, timeout=20):
        v = self._bus().call_sync(name, path, iface, method, GLib.Variant(sig, args) if sig else None,
                                  None, Gio.DBusCallFlags.NONE, int(timeout * 1000), None)
        return v.unpack()

    def eval(self, js, timeout=20):
        ok, res = self.call('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell', 'Eval', (js,), '(s)', timeout)
        if not ok:
            raise EvalError(res)
        return json.loads(res) if res else None

    def screenshot(self, path):
        path = os.path.abspath(path)
        ok, used = self.call('org.gnome.Shell.Screenshot', '/org/gnome/Shell/Screenshot',
                             'org.gnome.Shell.Screenshot', 'Screenshot', (False, False, path), '(bbs)')
        if not ok:
            raise RuntimeError('screenshot failed')
        return used

    def screenshot_area(self, path, x, y, w, h):
        path = os.path.abspath(path)
        ok, used = self.call('org.gnome.Shell.Screenshot', '/org/gnome/Shell/Screenshot',
                             'org.gnome.Shell.Screenshot', 'ScreenshotArea',
                             (int(x), int(y), int(w), int(h), False, path), '(iiiibs)')
        if not ok:
            raise RuntimeError('screenshot failed')
        return used

    # ---- input --------------------------------------------------------------------
    def wait_gesture(self, js):
        ms = self.eval(js)
        time.sleep((ms or 0) / 1000 + 0.15)

    def tap(self, x, y, hold=60):
        self.wait_gesture(f'oskTest.tap({x}, {y}, {hold})')

    def long_press(self, x, y, hold=700):
        self.wait_gesture(f'oskTest.tap({x}, {y}, {hold})')

    def drag(self, x1, y1, x2, y2, ms=300, n=15, hold=0):
        self.wait_gesture(f'oskTest.drag({x1}, {y1}, {x2}, {y2}, {ms}, {n}, {hold})')

    def gesture(self, steps):
        self.wait_gesture(f'oskTest.gesture({json.dumps(steps)})')

    def click(self, x, y):
        self.wait_gesture(f'oskTest.click({x}, {y})')

    # ---- apps ---------------------------------------------------------------------
    def run(self, argv, log_name=None, extra_env=None):
        env = app_env()
        env.update(extra_env or {})
        out = open(os.path.join(WORK, log_name or (os.path.basename(argv[0]) + '.log')), 'w')
        return subprocess.Popen(argv, env=env, stdout=out, stderr=subprocess.STDOUT,
                                stdin=subprocess.DEVNULL, start_new_session=True)

    def log_tail(self, n=60):
        try:
            with open(os.path.join(WORK, 'shell.log'), errors='replace') as f:
                return ''.join(f.readlines()[-n:])
        except OSError:
            return ''


def _sh(s):
    return "'" + str(s).replace("'", "'\\''") + "'"


def main(argv):
    if not argv:
        print(__doc__)
        return 2
    s = Session()
    cmd, rest = argv[0], argv[1:]
    if cmd == 'start':
        mons = [rest[i + 1] for i, a in enumerate(rest) if a == '--monitor'] or ['1280x800']
        s.start(monitors=mons, osk='--no-osk' not in rest)
        print('started', WORK)
    elif cmd == 'stop':
        s.stop()
    elif cmd == 'eval':
        print(json.dumps(s.eval(rest[0]), indent=1))
    elif cmd == 'shot':
        print(s.screenshot(rest[0]))
    elif cmd == 'run':
        p = s.run(rest)
        print(p.pid)
    elif cmd == 'log':
        print(s.log_tail(int(rest[0]) if rest else 60))
    elif cmd == 'tap':
        s.tap(*map(float, rest[:2]))
    else:
        print(__doc__)
        return 2
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
