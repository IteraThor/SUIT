// GNOME Shell opens the Activities overview after login. Its startup animation only shows it when the session
// mode has an overview, so this hides the overview from the session mode until startup is over. GNOME 51 loads
// extensions while that animation may already be running: then the overview is closed once startup is done.
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

export default class NoOverviewExtension extends Extension {
    enable() {
        if (!Main.layoutManager._startingUp)
            return;
        if (!Main.overview._shown) {
            this._hadOverview = Main.sessionMode.hasOverview;
            Main.sessionMode.hasOverview = false;
        }
        Main.layoutManager.connectObject('startup-complete', () => {
            this._restore();
            Main.overview.hide();
        }, this);
    }

    disable() {
        this._restore();
    }

    _restore() {
        Main.layoutManager.disconnectObject(this);
        if (this._hadOverview !== undefined)
            Main.sessionMode.hasOverview = this._hadOverview;
        delete this._hadOverview;
    }
}
