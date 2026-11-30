//! Screen & Touch Manager hub: Kiosk Mode, Display Rotation with Touch Fix, In-Page Controls and Wireless Screen (tablet as a screen).
use super::helpers::{esc, page_shell};
use super::{Page, Win};
use crate::core::i18n::tr;
use adw::prelude::*;
use std::rc::Rc;

pub struct ScreenTouchView {
    nav: adw::NavigationPage,
}

impl Page for ScreenTouchView {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }
}

impl ScreenTouchView {
    pub fn new(win: Win) -> Rc<dyn Page> {
        let (scrolled, main) = page_shell();
        let nav = adw::NavigationPage::builder().title(tr("Screen & Touch Manager")).tag("screen_touch").child(&scrolled).build();
        let g = adw::PreferencesGroup::new();
        main.append(&g);
        type Open = fn(&Win);
        let items: [(&str, &str, &str, Open); 4] = [
            ("Kiosk Mode", "Fullscreen browser, kiosk screens and scenes.", "view-fullscreen-symbolic", |w| w.open_kiosk_page()),
            ("Display Rotation with Touch Fix", "Rotate displays; the touchscreen stays aligned in every orientation.", "screen-touch-symbolic", |w| w.open_rotation_page()),
            ("In-Page Controls", "Power, restart, board config and light buttons in the Autodarts page.", "application-x-addon-symbolic", |w| w.open_inpage_controls_page()),
            ("Wireless Screen", "Use an Android or iOS tablet as a wireless screen.", "network-wireless-symbolic", |w| w.open_wireless_screen_page()),
        ];
        for (t, s, icon, open) in items {
            let r = adw::ActionRow::new();
            r.set_title(&esc(&tr(t)));
            r.set_subtitle(&esc(&tr(s)));
            let i = gtk::Image::from_icon_name(icon);
            i.set_pixel_size(24);
            i.set_margin_end(10);
            i.set_valign(gtk::Align::Center);
            r.add_prefix(&i);
            r.set_activatable(true);
            let w = win.clone();
            r.connect_activated(move |_| open(&w));
            if t == "Wireless Screen" {
                let exp = gtk::Label::new(Some(&tr("EXPERIMENTAL")));
                exp.add_css_class("status-pill-experimental");
                exp.set_valign(gtk::Align::Center);
                r.add_suffix(&exp);
            }
            let c = gtk::Image::from_icon_name("go-next-symbolic");
            c.set_opacity(0.5);
            c.set_valign(gtk::Align::Center);
            r.add_suffix(&c);
            g.add(&r);
        }
        Rc::new(ScreenTouchView { nav })
    }
}
