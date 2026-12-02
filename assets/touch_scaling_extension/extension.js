import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// SUIT writes the top bar size to ~/.config/suit/touch.json (by renaming a temp file over it)
const CONFIG_DIR = GLib.build_filenamev([GLib.get_home_dir(), '.config', 'suit']);
const CONFIG_NAME = 'touch.json';
const SIZES = ['medium', 'large', 'xlarge'];

function loadSize() {
    try {
        const [ok, bytes] = GLib.file_get_contents(GLib.build_filenamev([CONFIG_DIR, CONFIG_NAME]));
        const size = ok ? JSON.parse(new TextDecoder().decode(bytes))?.top_bar : null;
        if (SIZES.includes(size))
            return size;
    } catch {
        // missing or half-written: the default
    }
    return 'large';
}

export default class TouchScalingExtension extends Extension {
    enable() {
        this._apply();
        GLib.mkdir_with_parents(CONFIG_DIR, 0o755);
        try {
            this._monitor = Gio.File.new_for_path(CONFIG_DIR).monitor_directory(Gio.FileMonitorFlags.WATCH_MOVES, null);
            this._monitor.connect('changed', (m, file, other) => {
                if (file?.get_basename() === CONFIG_NAME || other?.get_basename() === CONFIG_NAME)
                    this._apply();
            });
        } catch {
            this._monitor = null;
        }
    }

    disable() {
        this._monitor?.cancel();
        this._monitor = null;
        this._setClass(null);
    }

    _apply() {
        this._setClass(`suit-touch-panel-${loadSize()}`);
    }

    _setClass(cls) {
        if (!Main.panel)
            return;
        for (const s of SIZES)
            Main.panel.remove_style_class_name(`suit-touch-panel-${s}`);
        if (cls)
            Main.panel.add_style_class_name(cls);
    }
}
