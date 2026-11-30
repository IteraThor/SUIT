#!/usr/bin/python3 -I
"""Stand-in for SUIT in the gear key tests: a GTK4 app with SUIT's application id and its
`open-page` action. Appends one line per event to the file given as the only argument:
`started <SUIT_OPEN_PAGE>` at start, `open-page <name>` for each action call.
"""
import os
import sys

import gi

gi.require_version('Gtk', '4.0')
from gi.repository import Gio, GLib, Gtk  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else '/dev/null'


def note(line):
    with open(OUT, 'a') as f:
        f.write(line + '\n')


class FakeSuit(Gtk.Application):
    def __init__(self):
        super().__init__(application_id='de.iterathor.suit.gtk')
        self.win = None
        action = Gio.SimpleAction.new('open-page', GLib.VariantType.new('s'))
        action.connect('activate', self.on_open_page)
        self.add_action(action)

    def do_activate(self):
        if not self.win:
            note(f'started {os.environ.get("SUIT_OPEN_PAGE", "")}')
            self.win = Gtk.ApplicationWindow(application=self, title='fake-suit')
            self.win.set_default_size(500, 300)
            self.win.set_child(Gtk.Label(label='SUIT stand-in'))
        self.win.present()

    def on_open_page(self, action, param):
        note(f'open-page {param.get_string()}')
        self.activate()


if __name__ == '__main__':
    sys.exit(FakeSuit().run([sys.argv[0]]))
