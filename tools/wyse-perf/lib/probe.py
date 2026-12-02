#!/usr/bin/python3 -I
"""GTK4 latency target. probe.py tap|text OUTFILE
tap:  fullscreen colour field that flips colour on every touch/press.
text: fullscreen window with one big entry at the top (for the on-screen keyboard).
Writes JSON lines: {"kind": "tap"|"text", "seq", "recv" (ns, when GTK handed us the event),
"present" (ns, when the frame showing the change reached the screen)}; times are CLOCK_MONOTONIC."""
import json, sys, time
import gi
gi.require_version('Gtk', '4.0')
gi.require_version('Gdk', '4.0')
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

MODE, OUT = sys.argv[1], open(sys.argv[2], 'w', buffering=1)
CSS = b"""
.a { background: #2040d0; } .b { background: #d03020; }
entry { font-size: 40px; min-height: 90px; }
"""


class App(Gtk.Application):
    def __init__(self):
        super().__init__(application_id=f'suit.wyseperf.Probe{MODE}')
        self.seq, self.pending = 0, []

    def do_activate(self):
        prov = Gtk.CssProvider()
        prov.load_from_data(CSS, len(CSS))
        Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), prov, 800)
        Gtk.Settings.get_default().set_property('gtk-cursor-blink', False)  # no frames of our own while idle
        self.win = win = Gtk.ApplicationWindow(application=self, title=f'wyseperf-{MODE}')
        if MODE == 'tap':
            self.box = Gtk.Box(hexpand=True, vexpand=True, css_classes=['a'])
            win.set_child(self.box)
            leg = Gtk.EventControllerLegacy()
            leg.connect('event', self.on_event)
            win.add_controller(leg)
        else:
            box = Gtk.Box(spacing=50, margin_top=60, margin_start=50, margin_end=300, valign=Gtk.Align.START)
            hide = Gtk.Button(label='hide', width_request=200)  # taking focus off the entry hides the keyboard
            hide.connect('clicked', lambda b: b.grab_focus())
            box.append(hide)
            self.entry = Gtk.Entry(placeholder_text='type here', hexpand=True)
            self.entry.connect('changed', self.on_changed)
            box.append(self.entry)
            win.set_child(box)
        win.fullscreen()
        win.present()
        win.get_frame_clock().connect('after-paint', self.after_paint)
        GLib.timeout_add(3, self.poll)

    def add(self, kind, extra=None):
        self.seq += 1
        p = {'kind': kind, 'seq': self.seq, 'recv': time.monotonic_ns(), 'counter': None}
        if extra:
            p.update(extra)
        self.pending.append(p)

    def on_event(self, ctl, *_):
        ev = ctl.get_current_event()
        if ev is not None and ev.get_event_type() in (Gdk.EventType.TOUCH_BEGIN, Gdk.EventType.BUTTON_PRESS):
            self.add('tap')
            self.box.set_css_classes(['b' if self.seq % 2 else 'a'])
        return False

    def on_changed(self, entry):
        self.add('text', {'len': len(entry.get_text())})

    def after_paint(self, fc):
        c = fc.get_frame_counter()
        for p in self.pending:
            if p['counter'] is None:
                p['counter'] = c

    def poll(self):
        fc = self.win.get_frame_clock()
        if fc is None:
            return True
        now = time.monotonic_ns()
        for p in list(self.pending):
            if p['counter'] is None:
                continue
            tm = fc.get_timings(p['counter'])
            if tm is None or now - p['recv'] > 2e9:
                p['present'] = None
            elif tm.get_complete():
                pt = tm.get_presentation_time()
                p['present'] = pt * 1000 if pt else None
            else:
                continue
            self.pending.remove(p)
            p.pop('counter')
            OUT.write(json.dumps(p) + '\n')
        return True


App().run([])
