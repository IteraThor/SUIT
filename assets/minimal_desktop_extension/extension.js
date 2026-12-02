import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import St from 'gi://St';
import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import { Dash } from 'resource:///org/gnome/shell/ui/dash.js';
import Clutter from 'gi://Clutter';
import { QuickSettingsItem, QuickToggle, SystemIndicator } from 'resource:///org/gnome/shell/ui/quickSettings.js';

const LOG_PREFIX = '[SUIT Minimal Desktop]';

// overviewControls.js keeps its dash to this share of the screen height
const DASH_MAX_HEIGHT_RATIO = 0.16;

// GNOME builds the quick settings indicators asynchronously after the panel exists
const QS_RETRY_MS = 250;
const QS_MAX_RETRIES = 40;

// Quick settings buttons that open a web page; `icon` is a file in the extension folder
// (`brand` picks the icon badge colours in stylesheet.css). AutoGlow runs on this PC: localhost, not
// autoglow.local, which does not resolve here.
const LINKS = [
    { title: 'Autoglow 2', subtitle: 'Open web interface', url: 'http://localhost:8080/', icon: 'autoglow-symbolic.svg', brand: 'autoglow' },
    { title: 'Autodarts', subtitle: 'play.autodarts.com', url: 'https://play.autodarts.com/', icon: 'autodarts-symbolic.svg', brand: 'autodarts' },
];
// Same order as SUIT's own "open in browser": Chromium-based first, else the default browser
const BROWSER_APP_IDS = ['chromium-browser.desktop', 'chromium.desktop', 'google-chrome.desktop', 'brave-browser.desktop'];

/* Calls `callback(quickSettings)` once GNOME has built its quick settings indicators.
   Returns a function that cancels the wait. */
function whenQuickSettingsReady(callback) {
    let retries = 0;
    let retryId = 0;
    const check = () => {
        retryId = 0;
        const qs = Main.panel.statusArea.quickSettings;
        if (qs?._doNotDisturb || retries++ >= QS_MAX_RETRIES) {
            callback(qs);
            return;
        }
        retryId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, QS_RETRY_MS, () => {
            check();
            return GLib.SOURCE_REMOVE;
        });
    };
    check();
    return () => {
        if (retryId)
            GLib.source_remove(retryId);
        retryId = 0;
    };
}

// Each finder returns the actor (or list of actors) to hide; `qs` is the quick settings button
const HIDDEN_ITEMS = {
    'accessibility icon': () => Main.panel.statusArea.a11y?.container,
    // Only exists on machines with Bluetooth, so "not found" elsewhere is expected
    'bluetooth icon': qs => qs._bluetooth?._indicator,
    'bluetooth toggle': qs => qs._bluetooth?.quickSettingsItems,
    'microphone icon': qs => qs._volumeInput?._indicator,
    'microphone slider': qs => qs._volumeInput?.quickSettingsItems,
    'power mode icon': qs => qs._powerProfiles?._indicator,
    'power mode toggle': qs => qs._powerProfiles?.quickSettingsItems,
    'night light icon': qs => qs._nightLight?._indicator,
    'night light toggle': qs => qs._nightLight?.quickSettingsItems,
    'dark style toggle': qs => qs._darkMode?.quickSettingsItems,
    'do not disturb icon': qs => qs._doNotDisturb?._indicator,
    'do not disturb toggle': qs => qs._doNotDisturb?.quickSettingsItems,
    'lock button': qs => qs._system?._systemItem?.child.get_children()
        .find(c => c.constructor.name === 'LockItem'),
    // Suspend is the first entry GNOME adds to the Power Off menu (labels are translated)
    'suspend entry': qs => qs._system?._systemItem?.child.get_children()
        .find(c => c.constructor.name === 'ShutdownItem')?._items?.[0],
};

/* Keeps one shell actor hidden although the shell keeps syncing its visibility,
   and remembers what the shell wanted so disabling restores exactly that. */
class VisibilityGuard {
    constructor(actor) {
        this._actor = actor;
        this._wanted = actor.visible;
        this._hiding = false;
        actor.connectObject(
            'notify::visible', () => this._onVisibleChanged(),
            'destroy', () => (this._actor = null),
            this);
        this._hide();
    }

    _onVisibleChanged() {
        if (this._hiding)
            return;
        this._wanted = this._actor.visible;
        this._hide();
    }

    _hide() {
        if (!this._actor.visible)
            return;
        this._hiding = true;
        this._actor.visible = false;
        this._hiding = false;
    }

    destroy() {
        if (!this._actor)
            return;
        this._actor.disconnectObject(this);
        this._actor.visible = this._wanted;
        this._actor = null;
    }
}

class HiddenShellItems {
    constructor() {
        this._guards = [];
        this._cancelWait = whenQuickSettingsReady(qs => this._hideAll(qs));
    }

    _hideAll(qs) {
        for (const [name, find] of Object.entries(HIDDEN_ITEMS)) {
            try {
                const found = qs ? find(qs) : null;
                const actors = (Array.isArray(found) ? found : [found]).filter(Boolean);
                if (!actors.length)
                    console.warn(`${LOG_PREFIX} ${name} not found, left as is`);
                for (const actor of actors)
                    this._guards.push(new VisibilityGuard(actor));
            } catch (e) {
                console.warn(`${LOG_PREFIX} could not hide ${name}: ${e.message}`);
            }
        }
    }

    destroy() {
        this._cancelWait();
        for (const guard of this._guards)
            guard.destroy();
        this._guards = [];
    }
}

/* GNOME's own dash (same widget, theme and icon sizing as in the overview) on the desktop
   itself, just above the wallpaper, so any window covers it and it shows whenever the desktop
   is free. The window group is hidden in the overview, which has its own dash. */
class DesktopDock {
    constructor() {
        this._dash = new Dash();

        // hidden apps (like SUIT's kiosk pages on other screens) stay out of the dock
        const appSystem = this._dash._appSystem;
        this._dash._appSystem = {
            get_running: () => appSystem.get_running()
                .filter(app => app.get_app_info()?.should_show() ?? true),
        };

        // In the overview this button flips to the app grid; here it opens it
        this._dash.showAppsButton.connect('notify::checked', button => {
            if (!button.checked)
                return;
            button.checked = false;
            Main.overview.showApps();
        });

        Main.layoutManager._backgroundGroup.add_child(this._dash);
        this._dash.connect('notify::width', () => this._reposition());
        this._dash.connect('notify::height', () => this._reposition());
        Main.layoutManager.connectObject('monitors-changed', () => this._reposition(), this);
        global.display.connectObject('workareas-changed', () => this._reposition(), this);

        this._reposition();
    }

    // Same limits the overview gives its dash: full width, at most 16% of the height
    _reposition() {
        const monitor = Main.layoutManager.primaryMonitor;
        if (!monitor)
            return;
        const workArea = Main.layoutManager.getWorkAreaForMonitor(monitor.index);
        this._dash.setMaxSize(workArea.width, Math.round(workArea.height * DASH_MAX_HEIGHT_RATIO));
        this._dash.set_position(
            Math.floor(workArea.x + (workArea.width - this._dash.width) / 2),
            Math.floor(workArea.y + workArea.height - this._dash.height));
    }

    destroy() {
        Main.layoutManager.disconnectObject(this);
        global.display.disconnectObject(this);
        this._dash.destroy();
    }
}

const LinkToggle = GObject.registerClass(
class LinkToggle extends QuickToggle {
    _init(link, gicon) {
        // A launcher card, not an on/off tile: rounded, a coloured app badge and an arrow that says
        // "opens something", so it never looks like a toggle or a scene
        super._init({ title: link.title, subtitle: link.subtitle, gicon, checked: false, toggle_mode: false });
        this.add_style_class_name('suit-link-tile');
        this.add_style_class_name(`suit-link-${link.brand}`);
        this._icon.add_style_class_name('suit-link-badge');
        this._box.add_child(new St.Icon({ icon_name: 'go-next-symbolic', style_class: 'suit-link-arrow', y_align: Clutter.ActorAlign.CENTER }));
        this.url = link.url;
    }
});

function openInBrowser(url, title) {
    const context = global.create_app_launch_context(0, -1);
    try {
        const browser = BROWSER_APP_IDS.map(id => Gio.DesktopAppInfo.new(id)).find(Boolean);
        if (browser)
            browser.launch_uris([url], context);
        else
            Gio.AppInfo.launch_default_for_uri(url, context);
    } catch (e) {
        Main.notifyError(`Could not open ${title}`, e.message);
    }
}

/* Quick settings buttons next to Wi-Fi that open web pages (Autoglow 2, Autodarts) */
class LinkShortcuts {
    constructor(extension) {
        this._indicator = null;
        this._path = extension.path;
        this._cancelWait = whenQuickSettingsReady(qs => this._add(qs));
    }

    _add(qs) {
        if (!qs)
            return;
        this._indicator = new SystemIndicator();
        for (const link of LINKS) {
            const gicon = Gio.icon_new_for_string(`${this._path}/${link.icon}`);
            const toggle = new LinkToggle(link, gicon);
            toggle.connect('clicked', () => {
                qs.menu.close();
                openInBrowser(link.url, link.title);
            });
            this._indicator.quickSettingsItems.push(toggle);
        }
        qs.addExternalIndicator(this._indicator);
    }

    destroy() {
        this._cancelWait();
        if (!this._indicator)
            return;
        this._indicator.quickSettingsItems.forEach(item => item.destroy());
        this._indicator.destroy();
        this._indicator = null;
    }
}

/* Replaces the wide Wi-Fi tile with a round icon button in the top row (next to
   screenshot and settings). A click opens the network list, like the tile's arrow.
   The tile is parked in a hidden holder instead of being hidden itself, so GNOME keeps
   full control of its visibility and the button simply mirrors it. */
class CompactWifiButton {
    constructor() {
        this._button = null;
        this._cancelWait = whenQuickSettingsReady(qs => this._add(qs));
    }

    _add(qs) {
        const toggle = qs?._network?._wirelessToggle;
        const systemItem = qs?._system?._systemItem;
        const grid = toggle?.get_parent();
        const constraint = toggle?.menu?.actor.get_constraints()
            .find(c => c instanceof Clutter.BindConstraint && c.coordinate === Clutter.BindCoordinate.Y);
        if (!toggle || !systemItem || !grid || !constraint) {
            console.warn(`${LOG_PREFIX} Wi-Fi tile or top row not found, Wi-Fi left as is`);
            return;
        }
        this._toggle = toggle;
        this._systemItem = systemItem;
        this._grid = grid;
        this._constraint = constraint;
        this._oldSource = constraint.source;
        this._colSpan = grid.layout_manager.get_child_meta(grid, toggle).columnSpan;

        // The grid lays out visible children only, so a hidden holder takes the tile out
        this._holder = new Clutter.Actor({ visible: false });
        grid.insert_child_above(this._holder, toggle);
        grid.remove_child(toggle);
        this._holder.add_child(toggle);

        this._button = new QuickSettingsItem({
            style_class: 'icon-button suit-wifi-button',
            can_focus: true,
            accessible_name: 'Wi-Fi',
            child: new St.Icon(),
        });
        toggle.bind_property('visible', this._button, 'visible', GObject.BindingFlags.SYNC_CREATE);
        toggle.bind_property('icon-name', this._button.child, 'icon-name', GObject.BindingFlags.SYNC_CREATE);
        toggle.bind_property('checked', this._button, 'checked', GObject.BindingFlags.SYNC_CREATE);
        this._button.connect('clicked', () => this._openList());

        const row = systemItem.child;
        const settings = row.get_children().find(c => c.constructor.name === 'SettingsItem');
        if (settings)
            row.insert_child_above(this._button, settings);
        else
            row.insert_child_at_index(this._button, 0);

        // The list hangs below its source item; the tile is parked, so hang it below the top row
        toggle.menu.connectObject('open-state-changed', (menu, open) => open && this._anchor(), this);
    }

    _anchor() {
        this._constraint.source = this._systemItem;
        this._constraint.offset = this._systemItem.height;
    }

    _openList() {
        this._anchor();
        this._toggle.menu.open();
    }

    destroy() {
        this._cancelWait();
        if (!this._button)
            return;
        this._toggle.menu.disconnectObject(this);
        this._toggle.menu.close();
        this._button.destroy();
        this._button = null;

        this._holder.remove_child(this._toggle);
        this._grid.insert_child_above(this._toggle, this._holder);
        this._grid.layout_manager.child_set_property(this._grid, this._toggle, 'column-span', this._colSpan);
        this._holder.destroy();
        this._constraint.source = this._oldSource;
        this._constraint.offset = this._oldSource.height;
    }
}

// Independent tweaks: one that breaks on a GNOME update must not take the others down
const TWEAKS = {
    'hidden shell items': HiddenShellItems,
    'desktop dock': DesktopDock,
    'link shortcuts': LinkShortcuts,
    'compact wifi button': CompactWifiButton,
};

export default class MinimalDesktopExtension extends Extension {
    enable() {
        this._tweaks = [];
        for (const [name, Tweak] of Object.entries(TWEAKS)) {
            try {
                this._tweaks.push(new Tweak(this));
            } catch (e) {
                console.error(`${LOG_PREFIX} ${name} failed to start: ${e.message}`);
            }
        }
    }

    disable() {
        for (const tweak of this._tweaks) {
            try {
                tweak.destroy();
            } catch (e) {
                console.error(`${LOG_PREFIX} cleanup failed: ${e.message}`);
            }
        }
        this._tweaks = null;
    }
}
