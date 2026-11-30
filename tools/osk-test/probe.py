#!/usr/bin/python3 -I
"""GTK4 test target for the SUIT keyboard tests: one entry per input purpose.

Writes the text of every field to $OSK_PROBE_OUT (JSON) on each change, so tests can
compare what was typed with what was tapped. Field rows are at fixed heights; the
'bottom' field sits at the very bottom of the window to exercise the window slide-up.
Pointer buttons and scrolling in the window are logged too ('pointer', the touchpad tests).
"""
import json
import os
import sys

import gi

gi.require_version('Gtk', '4.0')
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

OUT = os.environ.get('OSK_PROBE_OUT', '/dev/null')
FIELDS = [
    ('text', Gtk.InputPurpose.FREE_FORM),
    ('password', Gtk.InputPurpose.PASSWORD),
    ('number', Gtk.InputPurpose.NUMBER),
    ('phone', Gtk.InputPurpose.PHONE),
    ('pin', Gtk.InputPurpose.PIN),
    ('email', Gtk.InputPurpose.EMAIL),
    ('url', Gtk.InputPurpose.URL),
]


class Probe(Gtk.Application):
    def __init__(self):
        super().__init__(application_id='suit.osk.Probe')
        self.entries = {}
        # [kind, button or [dx, dy], x, y, ctrl, shift, alt] per event: kind press, release, scroll, stop
        self.pointer = []

    def dump(self, *_):
        state = {name: e.get_text() for name, e in self.entries.items()}
        buf = self.view.get_buffer()
        state['multi'] = buf.get_text(buf.get_start_iter(), buf.get_end_iter(), False)
        focus = self.win.get_focus()
        state['pointer'] = self.pointer[-60:]
        state['focus'] = next((n for n, e in self.entries.items() if focus and focus.is_ancestor(e) or focus is e), None)
        with open(OUT + '.tmp', 'w') as f:
            json.dump(state, f)
        os.replace(OUT + '.tmp', OUT)

    def do_activate(self):
        self.win = Gtk.ApplicationWindow(application=self, title='osk-probe')
        self.win.set_default_size(900, 700)
        outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6, margin_top=8,
                        margin_bottom=0, margin_start=12, margin_end=12)
        for name, purpose in FIELDS:
            row = Gtk.Box(spacing=8)
            row.append(Gtk.Label(label=name, width_chars=9, xalign=0))
            e = Gtk.Entry(hexpand=True, input_purpose=purpose)
            if purpose == Gtk.InputPurpose.PASSWORD:
                e.set_visibility(False)
            e.set_size_request(-1, 40)
            e.connect('changed', self.dump)
            row.append(e)
            outer.append(row)
            self.entries[name] = e
        self.view = Gtk.TextView(vexpand=True, wrap_mode=Gtk.WrapMode.WORD)
        self.view.get_buffer().connect('changed', self.dump)
        outer.append(self.view)
        bottom = Gtk.Entry(input_purpose=Gtk.InputPurpose.FREE_FORM, placeholder_text='bottom field')
        bottom.set_size_request(-1, 40)
        bottom.connect('changed', self.dump)
        self.entries['bottom'] = bottom
        outer.append(bottom)
        self.win.set_child(outer)
        self.win.connect('notify::focus-widget', self.dump)
        legacy = Gtk.EventControllerLegacy(propagation_phase=Gtk.PropagationPhase.CAPTURE)
        legacy.connect('event', self.on_event)
        self.win.add_controller(legacy)
        # (scrolling does not pass a legacy controller)
        scroll = Gtk.EventControllerScroll(flags=Gtk.EventControllerScrollFlags.BOTH_AXES,
                                           propagation_phase=Gtk.PropagationPhase.CAPTURE)
        scroll.connect('scroll', self.on_scroll)
        scroll.connect('scroll-end', lambda c: self.log_pointer('stop', None, c))
        self.win.add_controller(scroll)
        if '--maximize' in sys.argv:
            self.win.maximize()
        self.win.present()
        GLib.idle_add(self.dump)
        GLib.timeout_add(100, self.poll_commands)

    def on_event(self, ctrl, *_):
        # (PyGObject hands the signal's event over as None)
        event = ctrl.get_current_event()
        if event is None:
            return False
        kind = {Gdk.EventType.BUTTON_PRESS: 'press',
                Gdk.EventType.BUTTON_RELEASE: 'release'}.get(event.get_event_type())
        if kind:
            self.log_pointer(kind, event.get_button(), ctrl)
        return False

    def on_scroll(self, ctrl, dx, dy):
        self.log_pointer('scroll', [round(dx, 3), round(dy, 3), ctrl.get_unit() == Gdk.ScrollUnit.SURFACE], ctrl)
        return False

    def log_pointer(self, kind, what, ctrl):
        event = ctrl.get_current_event()
        x = y = -1
        mods = [False, False, False]
        if event is not None:
            ok, ex, ey = event.get_position()
            if ok and ex == ex and ey == ey:  # (scroll events have none: NaN)
                x, y = ex, ey
            m = event.get_modifier_state()
            mods = [bool(m & Gdk.ModifierType.CONTROL_MASK), bool(m & Gdk.ModifierType.SHIFT_MASK),
                    bool(m & Gdk.ModifierType.ALT_MASK)]
        self.pointer.append([kind, what, round(x), round(y)] + mods)
        self.dump()

    # Tests clear the fields by writing {"clear": true} to $OSK_PROBE_OUT.cmd
    def poll_commands(self):
        path = OUT + '.cmd'
        if os.path.exists(path):
            try:
                with open(path) as f:
                    cmd = json.load(f)
            except (OSError, ValueError):
                cmd = {}
            os.remove(path)
            if cmd.get('clear'):
                for e in self.entries.values():
                    e.set_text('')
                self.view.get_buffer().set_text('')
                self.pointer = []
            self.dump()
        return True


if __name__ == '__main__':
    sys.exit(Probe().run([a for a in sys.argv if not a.startswith('--')][:1]))
