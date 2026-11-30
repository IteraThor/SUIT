//! Main menu: banner (Settings button, and an Update Available button when SUIT has one), the module rows, and the quiet
//! update check at start. Language, the update itself and Community live in Settings.
use super::helpers::{esc, icon_button, page_shell, run_async};
use super::{Page, Win};
use crate::core::i18n::tr;
use crate::core::{autoglow, settings, update, util};
use adw::prelude::*;
use gtk::glib;
use std::rc::Rc;

pub struct MenuPage {
    nav: adw::NavigationPage,
    win: Win,
    btn_update: gtk::Button,
    badge_new: gtk::Label,
    badge_update: gtk::Label,
}

impl Page for MenuPage {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }

    fn set_flag(&self, name: &str, on: bool) {
        if name == "autoglow_update" {
            // Show UPDATE instead of NEW on the AutoGlow 2 row
            self.badge_update.set_visible(on);
            self.badge_new.set_visible(!on);
        }
        if name == "suit_update" {
            self.btn_update.set_visible(on);
        }
    }
}

impl MenuPage {
    pub fn new(win: Win) -> Rc<MenuPage> {
        let (scrolled, main) = page_shell();
        let nav = adw::NavigationPage::builder().title(tr("SUIT for Fedora")).tag("main_menu").child(&scrolled).build();

        // Header banner card with logo
        let banner = gtk::Box::new(gtk::Orientation::Vertical, 2);
        banner.add_css_class("card");
        banner.set_margin_bottom(2);
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        inner.set_margin_top(6);
        inner.set_margin_bottom(6);
        inner.set_margin_start(12);
        inner.set_margin_end(12);
        let logo = util::project_dir().join("assets/icons/suit-icon.png");
        if logo.exists() {
            let img = gtk::Image::from_file(&logo);
            img.set_pixel_size(52);
            img.set_valign(gtk::Align::Center);
            inner.append(&img);
        }
        let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
        text.set_valign(gtk::Align::Center);
        text.set_hexpand(true);
        let t = gtk::Label::new(Some(&tr("SUIT for Fedora")));
        t.set_xalign(0.0);
        t.add_css_class("title-3");
        text.append(&t);
        let st = gtk::Label::new(Some(&tr("Setup Utilities by IteraThor for Autodarts")));
        st.set_xalign(0.0);
        st.add_css_class("dim-label");
        text.append(&st);
        inner.append(&text);
        // Shown only when a SUIT update exists; the update itself runs from Settings
        let btn_update = icon_button("software-update-available-symbolic", "Update Available", "update-available-btn compact-btn", 34, false);
        btn_update.set_valign(gtk::Align::Center);
        btn_update.set_visible(win.suit_update.get());
        let w = win.clone();
        btn_update.connect_clicked(move |_| w.open_settings_page());
        inner.append(&btn_update);
        let btn_settings = gtk::Button::from_icon_name("emblem-system-symbolic");
        btn_settings.add_css_class("secondary-btn");
        btn_settings.add_css_class("banner-icon-btn");
        btn_settings.set_valign(gtk::Align::Center);
        btn_settings.set_tooltip_text(Some(&tr("Settings")));
        let w = win.clone();
        btn_settings.connect_clicked(move |_| w.open_settings_page());
        inner.append(&btn_settings);
        banner.append(&inner);
        main.append(&banner);

        let group = adw::PreferencesGroup::new();
        main.append(&group);
        let badge_new = gtk::Label::new(Some(&tr("NEW")));
        badge_new.add_css_class("status-pill-new");
        badge_new.set_valign(gtk::Align::Center);
        let badge_update = gtk::Label::new(Some(&tr("UPDATE")));
        badge_update.add_css_class("status-pill-update");
        badge_update.set_valign(gtk::Align::Center);
        badge_update.set_tooltip_text(Some(&tr("A new AutoGlow 2 version is available")));
        badge_update.set_visible(false);

        type Open = fn(&Win);
        let items: [(&str, &str, &str, &str, Open); 5] = [
            ("system", "preferences-system-symbolic", "System Utilities & Tweaks", "Performance, power, and touch tweaks.", |w| w.open_system_page()),
            ("autodarts", "darts-symbolic", "Autodarts Setup", "Board pairing, service, and camera telemetry.", |w| w.open_autodarts_page()),
            ("camera_tools", "camera-photo-symbolic", "Camera Tools", "Focus calibration, camera controls, and the camera optimizer.", |w| w.open_camera_tools_page()),
            ("touch", "screen-touch-symbolic", "Screen & Touch Manager", "Kiosk mode, wireless screen and display rotation with touch fix.", |w| w.open_screen_touch_page()),
            ("autoglow", "display-brightness-symbolic", "AutoGlow 2 Manager", "WLED dartboard automation and lighting effects.", |w| w.open_autoglow_page()),
        ];
        for (key, icon, title, sub, open) in items {
            let row = adw::ActionRow::new();
            row.set_title(&esc(&tr(title)));
            row.set_subtitle(&esc(&tr(sub)));
            let img = gtk::Image::from_icon_name(icon);
            img.set_pixel_size(24);
            img.set_margin_end(10);
            img.set_valign(gtk::Align::Center);
            row.add_prefix(&img);
            row.set_activatable(true);
            let w = win.clone();
            row.connect_activated(move |_| {
                log::debug!("Navigating to {} view", key);
                open(&w)
            });
            if key == "autoglow" {
                row.add_suffix(&badge_new);
                row.add_suffix(&badge_update);
            }
            let chev = gtk::Image::from_icon_name("go-next-symbolic");
            chev.set_opacity(0.5);
            chev.set_valign(gtk::Align::Center);
            row.add_suffix(&chev);
            group.add(&row);
        }

        let me = Rc::new(MenuPage { nav, win, btn_update, badge_new, badge_update });
        let m = me.clone();
        glib::idle_add_local_once(move || m.check_updates_on_start());
        me
    }

    /// Quiet background check at launch (unless turned off in Settings); only shows the Update button.
    fn check_updates_on_start(self: &Rc<Self>) {
        if !settings::get_bool(super::settings_view::CHECK_ON_START, true) {
            log::info!("Update check on start is turned off in Settings");
            return;
        }
        let w = self.win.clone();
        run_async(|| update::check_update(None), move |i| {
            if i.has_update {
                w.set_suit_update(true);
            }
        });
        let w = self.win.clone();
        run_async(
            // Only SUIT's own git install can update; nothing to ask GitHub otherwise
            || autoglow::get_install_dir().map(|_| autoglow::check_update().has_update).unwrap_or(false),
            move |a| w.set_autoglow_update(a),
        );
    }
}
