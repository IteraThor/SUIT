//! In-Page Controls: the SUIT Chromium extension (power, restart, exit and board config in the Autodarts header)
//! and its dartboard light button.
use super::camera_widgets::{opts, segmented};
use super::helpers::{group, page_shell, run_async};
use super::{Page, Win};
use crate::core::i18n::{tr, trf};
use crate::core::light::{self, LightConfig};
use crate::core::{debloat, kiosk};
use adw::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct InPageControlsView {
    nav: adw::NavigationPage,
    win: Win,
    loading: Cell<bool>,
    light_type: RefCell<String>,
    row_chromium: adw::ActionRow,
    row_ext: adw::ActionRow,
    btn_ext: gtk::Button,
    grp_light: adw::PreferencesGroup,
    row_light_enable: adw::SwitchRow,
    row_light_device: adw::ActionRow,
    light_seg: RefCell<Option<adw::ToggleGroup>>,
    row_light_ip: adw::EntryRow,
    row_light_test: adw::ActionRow,
    btn_on: gtk::Button,
    btn_off: gtk::Button,
}

impl Page for InPageControlsView {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }

    fn refresh(self: Rc<Self>) {
        if kiosk::is_permanent_extension_installed() {
            self.row_ext.set_subtitle(&tr("Active in Chromium."));
            self.btn_ext.set_label(&tr("Remove"));
            self.btn_ext.remove_css_class("suggested-action");
            self.btn_ext.add_css_class("secondary-btn");
        } else {
            self.row_ext.set_subtitle(&tr("Adds power, restart and board config to the Autodarts header."));
            self.btn_ext.set_label(&tr("Install"));
            self.btn_ext.remove_css_class("secondary-btn");
            self.btn_ext.add_css_class("suggested-action");
        }
        let chrom = debloat::is_app_installed("chromium");
        self.row_chromium.set_visible(!chrom);
        self.row_ext.set_sensitive(chrom);
        self.grp_light.set_sensitive(chrom);
        let c = light::read_config();
        self.loading.set(true);
        self.row_light_enable.set_active(c.light_enabled);
        let t = if c.light_device_type == "smart_plug" { "tasmota".to_string() } else { c.light_device_type.clone() };
        if let Some(s) = self.light_seg.borrow().as_ref() {
            s.set_active_name(Some(&t));
        }
        *self.light_type.borrow_mut() = t;
        self.row_light_ip.set_text(&c.light_ip);
        self.update_light_sensitivity(c.light_enabled);
        self.loading.set(false);
    }
}

impl InPageControlsView {
    pub fn new(win: Win) -> Rc<dyn Page> {
        let (scrolled, main) = page_shell();
        let nav = adw::NavigationPage::builder().title(tr("In-Page Controls")).tag("inpage_controls").child(&scrolled).build();
        let ge = group("", "");
        main.append(&ge);
        let row_chromium = super::helpers::action_row(&tr("Chromium Required"), &tr("The in-page controls run in Chromium."));
        let btn_chrom = gtk::Button::with_label(&tr("Install"));
        btn_chrom.set_valign(gtk::Align::Center);
        btn_chrom.add_css_class("suggested-action");
        btn_chrom.add_css_class("compact-btn");
        row_chromium.add_suffix(&btn_chrom);
        row_chromium.set_visible(false);
        ge.add(&row_chromium);
        let row_ext = super::helpers::action_row(&tr("Chromium Extension"), &tr("Checking..."));
        let btn_ext = gtk::Button::with_label(&tr("Install"));
        btn_ext.set_valign(gtk::Align::Center);
        btn_ext.add_css_class("compact-btn");
        row_ext.add_suffix(&btn_ext);
        ge.add(&row_ext);
        let gl = group(&tr("Dartboard Light"), "");
        main.append(&gl);
        let row_light_enable = super::helpers::switch_row("Light Button", "");
        gl.add(&row_light_enable);
        let row_light_device = super::helpers::action_row(&tr("Device"), "");
        gl.add(&row_light_device);
        let row_light_ip = adw::EntryRow::new();
        row_light_ip.set_title(&tr("IP Address"));
        gl.add(&row_light_ip);
        let row_light_test = super::helpers::action_row(&tr("Test"), "");
        let bt = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        bt.set_valign(gtk::Align::Center);
        let btn_on = gtk::Button::with_label(&tr("On"));
        let btn_off = gtk::Button::with_label(&tr("Off"));
        for b in [&btn_on, &btn_off] {
            b.add_css_class("secondary-btn");
            b.add_css_class("compact-btn");
            b.set_size_request(64, -1);
            bt.append(b);
        }
        row_light_test.add_suffix(&bt);
        gl.add(&row_light_test);
        let me = Rc::new(InPageControlsView {
            nav,
            win,
            loading: Cell::new(false),
            light_type: RefCell::new("wled".into()),
            row_chromium,
            row_ext,
            btn_ext,
            grp_light: gl,
            row_light_enable,
            row_light_device,
            light_seg: RefCell::new(None),
            row_light_ip,
            row_light_test,
            btn_on,
            btn_off,
        });
        let m = Rc::downgrade(&me);
        let seg = segmented(
            &opts(&[("wled", "WLED"), ("tasmota", "Tasmota"), ("shelly", "Shelly")]),
            "wled",
            Rc::new(move |t: String| {
                if let Some(m) = m.upgrade() {
                    *m.light_type.borrow_mut() = t;
                    m.save_light();
                }
            }),
        );
        me.row_light_device.add_suffix(&seg);
        *me.light_seg.borrow_mut() = Some(seg);
        let m = me.clone();
        btn_chrom.connect_clicked(move |b| {
            b.set_sensitive(false);
            b.set_label(&tr("Installing..."));
            m.win.show_toast("Installing Chromium in background...");
            let (m2, b2) = (m.clone(), b.clone());
            run_async(debloat::install_chromium, move |(_, msg)| {
                m2.win.show_toast(&msg);
                b2.set_label(&tr("Install"));
                b2.set_sensitive(true);
                m2.clone().refresh();
            });
        });
        let m = me.clone();
        me.btn_ext.connect_clicked(move |b| {
            b.set_sensitive(false);
            let inst = kiosk::is_permanent_extension_installed();
            let (m2, b2) = (m.clone(), b.clone());
            run_async(
                move || if inst { kiosk::uninstall_permanent_extension() } else { kiosk::install_permanent_extension() },
                move |(_, msg)| {
                    b2.set_sensitive(true);
                    m2.clone().refresh();
                    m2.win.show_toast(&msg);
                },
            );
        });
        let m = me.clone();
        me.row_light_enable.connect_active_notify(move |r| {
            let en = r.is_active();
            m.update_light_sensitivity(en);
            m.save_light();
            if !m.loading.get() {
                m.win.show_toast(if en { "Dartboard light button enabled." } else { "Dartboard light button disabled." });
            }
        });
        let m = me.clone();
        me.row_light_ip.connect_text_notify(move |_| m.save_light());
        for (b, on) in [(me.btn_on.clone(), true), (me.btn_off.clone(), false)] {
            let m = me.clone();
            b.connect_clicked(move |_| m.test_light(on));
        }
        let m = me.clone();
        me.nav.connect_map(move |_| m.clone().refresh());
        me
    }

    fn update_light_sensitivity(&self, en: bool) {
        self.row_light_device.set_sensitive(en);
        self.row_light_ip.set_sensitive(en);
        self.row_light_test.set_sensitive(en);
    }

    fn save_light(&self) {
        if self.loading.get() {
            return;
        }
        light::save_config(self.row_light_enable.is_active(), &self.light_type.borrow(), self.row_light_ip.text().trim(), 80);
        kiosk::sync_extension_files();
    }

    fn test_light(self: &Rc<Self>, on: bool) {
        let ip = self.row_light_ip.text().trim().to_string();
        if ip.is_empty() {
            self.win.show_toast("Please enter a device IP address first.");
            return;
        }
        self.btn_on.set_sensitive(false);
        self.btn_off.set_sensitive(false);
        self.row_light_test.set_subtitle(&tr("Sending..."));
        let cfg = LightConfig { light_enabled: true, light_device_type: self.light_type.borrow().clone(), light_ip: ip, light_port: 80 };
        let m = self.clone();
        run_async(move || light::set_power(on, Some(&cfg), 1.2), move |(ok, is_on, msg)| {
            m.btn_on.set_sensitive(true);
            m.btn_off.set_sensitive(true);
            if ok {
                m.row_light_test.set_subtitle(&tr(if is_on { "Connected. Light is on." } else { "Connected. Light is off." }));
            } else {
                let e = trf("Error: {msg}", &[("msg", &tr(&msg))]);
                m.row_light_test.set_subtitle(&super::helpers::esc(&e));
                m.win.show_toast(&e);
            }
        });
    }
}
