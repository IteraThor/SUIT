//! Settings: SUIT's own preferences. For now a frame with placeholders, filled in one setting at a time.
use super::helpers::{action_row, group, page_shell};
use super::{Page, Win};
use crate::core::i18n::tr;
use adw::prelude::*;
use std::rc::Rc;

pub struct SettingsView {
    nav: adw::NavigationPage,
}

impl Page for SettingsView {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }
}

/// A setting that is not there yet: shown, greyed out, marked "Coming soon".
fn placeholder(title: &str, subtitle: &str) -> adw::ActionRow {
    let r = action_row(&tr(title), &tr(subtitle));
    let soon = gtk::Label::new(Some(&tr("Coming soon")));
    soon.add_css_class("caption");
    soon.add_css_class("dim-label");
    soon.set_valign(gtk::Align::Center);
    r.add_suffix(&soon);
    r.set_sensitive(false);
    r
}

impl SettingsView {
    pub fn new(_win: Win) -> Rc<dyn Page> {
        let (scrolled, main) = page_shell();
        let nav = adw::NavigationPage::builder().title(tr("Settings")).tag("settings").child(&scrolled).build();
        let sections: [(&str, &[(&str, &str)]); 3] = [
            ("General", &[("Language", "The language SUIT speaks."), ("Start SUIT on login", "Open SUIT when the PC starts.")]),
            ("Updates", &[("Check for updates on start", "Look for a new SUIT version each time SUIT opens."), ("Update channel", "Stable releases or the newest test builds.")]),
            ("Look", &[("Text size", "Bigger text and buttons for the touchscreen."), ("Dark or light style", "Follow GNOME or choose one.")]),
        ];
        for (title, rows) in sections {
            let g = group(&tr(title), "");
            for (t, s) in rows {
                g.add(&placeholder(t, s));
            }
            main.append(&g);
        }
        let about = group(&tr("About"), "");
        let version = action_row(&tr("Version"), "");
        let v = gtk::Label::new(Some(env!("CARGO_PKG_VERSION")));
        v.add_css_class("dim-label");
        v.set_selectable(true);
        version.add_suffix(&v);
        about.add(&version);
        main.append(&about);
        Rc::new(SettingsView { nav })
    }
}
