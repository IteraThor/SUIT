//! In-Page Controls: the SUIT Chromium extension (power, restart, exit and board config in the Autodarts header)
//! and its dartboard light button. Laid out like Kiosk Mode: a picture of the Autodarts header with the menu the
//! extension adds, then the extension and the light.
use super::helpers::{label, light_button, more_menu, page_shell, panel, run_async, tag, tile, Tile};
use super::{Page, Win};
use crate::core::i18n::{tr, trf};
use crate::core::light::{self, LightConfig};
use crate::core::{debloat, kiosk};
use adw::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const DEVICES: [(&str, &str, &str); 3] =
    [("wled", "WLED", "display-brightness-symbolic"), ("tasmota", "Tasmota", "system-shutdown-symbolic"), ("shelly", "Shelly", "network-wireless-symbolic")];

/// A row of the extension's menu in the picture.
fn menu_row(icon: &str, text: &str) -> gtk::Box {
    let r = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    r.add_css_class("ip-menu-row");
    let i = gtk::Image::from_icon_name(icon);
    i.set_pixel_size(14);
    r.append(&i);
    let l = gtk::Label::new(Some(&tr(text)));
    l.set_xalign(0.0);
    r.append(&l);
    r
}

/// A grey bar standing for header text in the picture.
fn bar(w: i32, h: i32, opacity: f64) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    b.add_css_class("ip-bar");
    b.set_size_request(w, h);
    b.set_valign(gtk::Align::Center);
    b.set_opacity(opacity);
    b
}

/// A square tile with an icon over its name.
fn icon_tile(icon: &str, text: &str) -> (gtk::Button, gtk::Label) {
    let b = gtk::Button::new();
    b.add_css_class("ks-tile");
    b.add_css_class("compact");
    b.set_hexpand(true);
    let bx = gtk::Box::new(gtk::Orientation::Vertical, 8);
    bx.set_valign(gtk::Align::Center);
    let i = gtk::Image::from_icon_name(icon);
    i.set_pixel_size(28);
    bx.append(&i);
    let l = label(text, "heading");
    bx.append(&l);
    b.set_child(Some(&bx));
    (b, l)
}

pub struct InPageControlsView {
    nav: adw::NavigationPage,
    win: Win,
    loading: Cell<bool>,
    chromium: Cell<bool>,
    light_type: RefCell<String>,
    lamp_on: Cell<bool>,
    pic_light_row: gtk::Box,
    ext: Tile,
    ext_btn: gtk::Button,
    ext_tag: gtk::Label,
    ext_more: gtk::MenuButton,
    light_panel: gtk::Box,
    light_switch: gtk::Switch,
    light_body: gtk::Box,
    devices: Vec<(&'static str, gtk::Button)>,
    test: gtk::Button,
    test_label: gtk::Label,
    ip: gtk::Entry,
    status: gtk::Label,
}

impl Page for InPageControlsView {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }

    fn refresh(self: Rc<Self>) {
        let chrom = debloat::is_app_installed("chromium");
        let inst = kiosk::is_permanent_extension_installed();
        self.chromium.set(chrom);
        if !chrom {
            self.ext.set_sub(&tr("The in-page controls run in Chromium."));
            super::helpers::set_button_label(&self.ext_btn, &tr("Install Chromium"));
        } else if inst {
            self.ext.set_sub(&tr("Active in Chromium."));
        } else {
            self.ext.set_sub(&tr("Adds power, restart and board config to the Autodarts header."));
            super::helpers::set_button_label(&self.ext_btn, &tr("Install"));
        }
        self.ext_btn.set_visible(!chrom || !inst);
        self.ext_tag.set_visible(chrom && inst);
        self.ext_more.set_visible(chrom && inst);
        self.light_panel.set_sensitive(chrom);
        let c = light::read_config();
        self.loading.set(true);
        self.light_switch.set_active(c.light_enabled);
        let t = if c.light_device_type == "smart_plug" { "tasmota".to_string() } else { c.light_device_type.clone() };
        *self.light_type.borrow_mut() = t;
        self.show_device();
        self.ip.set_text(&c.light_ip);
        self.show_light_enabled(c.light_enabled);
        self.loading.set(false);
    }
}

impl InPageControlsView {
    pub fn new(win: Win) -> Rc<dyn Page> {
        let (scrolled, main) = page_shell();
        let nav = adw::NavigationPage::builder().title(tr("In-Page Controls")).tag("inpage_controls").child(&scrolled).build();

        // the stage: the Autodarts header with the extension's power button and its menu
        let stage = gtk::Box::new(gtk::Orientation::Vertical, 10);
        stage.add_css_class("ks-stage");
        stage.add_css_class("hero");
        stage.set_margin_top(4);
        let cap = label(&tr("In the Autodarts page"), "ip-caption");
        cap.set_xalign(0.0);
        cap.set_margin_start(18);
        stage.append(&cap);
        let pic = gtk::Overlay::new();
        pic.set_halign(gtk::Align::Center);
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.add_css_class("ip-frame");
        frame.set_overflow(gtk::Overflow::Hidden);
        frame.set_size_request(440, -1);
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        header.add_css_class("ip-header");
        header.append(&bar(72, 12, 1.0));
        for _ in 0..3 {
            header.append(&bar(38, 9, 0.6));
        }
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        header.append(&spacer);
        let pic_power = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pic_power.add_css_class("ip-power");
        pic_power.set_valign(gtk::Align::Center);
        let pi = gtk::Image::from_icon_name("system-shutdown-symbolic");
        pi.set_pixel_size(16);
        pi.set_vexpand(true);
        pic_power.append(&pi);
        pic_power.set_vexpand(false);
        header.append(&pic_power);
        frame.append(&header);
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.add_css_class("ip-page");
        page.set_size_request(-1, 176);
        let b = super::page_art::board(96);
        b.set_vexpand(true);
        b.set_margin_end(140);
        page.append(&b);
        // the board fills the page; don't let that make the whole stage grow
        page.set_vexpand(false);
        frame.append(&page);
        pic.set_child(Some(&frame));
        let pic_menu = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pic_menu.add_css_class("ip-menu");
        pic_menu.set_halign(gtk::Align::End);
        pic_menu.set_valign(gtk::Align::Start);
        pic_menu.set_margin_top(50);
        pic_menu.set_margin_end(8);
        pic_menu.append(&menu_row("emblem-system-symbolic", "Board Configuration"));
        let pic_light_row = menu_row("display-brightness-symbolic", "Dartboard Light");
        pic_menu.append(&pic_light_row);
        pic_menu.append(&menu_row("application-exit-symbolic", "Exit Kiosk"));
        pic_menu.append(&menu_row("system-reboot-symbolic", "Restart"));
        pic_menu.append(&menu_row("system-shutdown-symbolic", "Power Off"));
        pic.add_overlay(&pic_menu);
        stage.append(&pic);
        main.append(&stage);

        // the extension
        let ext = tile("application-x-addon-symbolic", &tr("Chromium Extension"));
        ext.set_sub(&tr("Checking..."));
        let ext_btn = light_button("folder-download-symbolic", "Install");
        ext_btn.set_visible(false);
        ext.end.append(&ext_btn);
        let ext_tag = tag(&tr("Installed"), "ok");
        ext_tag.set_visible(false);
        ext.end.append(&ext_tag);
        let remove_cell: Rc<RefCell<Option<Rc<InPageControlsView>>>> = Rc::new(RefCell::new(None));
        let rc = remove_cell.clone();
        let (ext_more, items) = more_menu(vec![(
            tr("Remove"),
            Box::new(move || {
                if let Some(m) = rc.borrow().as_ref() {
                    m.on_extension();
                }
            }),
        )]);
        items[0].add_css_class("destructive");
        ext_more.set_visible(false);
        ext.end.append(&ext_more);
        main.append(&ext.root);

        // the light
        let light_panel = panel(14);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let ht = gtk::Box::new(gtk::Orientation::Vertical, 1);
        ht.set_hexpand(true);
        let t = label(&tr("Dartboard Light"), "heading");
        t.set_xalign(0.0);
        ht.append(&t);
        let st = label(&tr("A light switch in the menu above."), "caption dim-label");
        st.set_xalign(0.0);
        st.set_wrap(true);
        ht.append(&st);
        head.append(&ht);
        let light_switch = gtk::Switch::new();
        light_switch.set_valign(gtk::Align::Center);
        head.append(&light_switch);
        light_panel.append(&head);
        let light_body = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let devs = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        devs.set_homogeneous(true);
        devs.set_hexpand(true);
        let mut devices = vec![];
        for (id, name, icon) in DEVICES {
            let (b, _) = icon_tile(icon, name);
            devs.append(&b);
            devices.push((id, b));
        }
        row.append(&devs);
        let (test, test_label) = icon_tile("display-brightness-symbolic", &tr("Test"));
        test.set_hexpand(false);
        test.set_size_request(120, -1);
        test.set_tooltip_text(Some(&tr("Switch the light on or off")));
        row.append(&test);
        light_body.append(&row);
        let field = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        field.add_css_class("ks-field");
        field.append(&label(&tr("IP Address"), "dim-label"));
        let ip = gtk::Entry::new();
        ip.set_hexpand(true);
        ip.set_placeholder_text(Some("192.168.0.50"));
        ip.set_input_purpose(gtk::InputPurpose::Url);
        field.append(&ip);
        light_body.append(&field);
        let status = label("", "caption dim-label");
        status.set_xalign(0.0);
        status.set_wrap(true);
        status.set_visible(false);
        light_body.append(&status);
        light_panel.append(&light_body);
        main.append(&light_panel);

        let me = Rc::new(InPageControlsView {
            nav,
            win,
            loading: Cell::new(false),
            chromium: Cell::new(true),
            light_type: RefCell::new("wled".into()),
            lamp_on: Cell::new(false),
            pic_light_row,
            ext,
            ext_btn,
            ext_tag,
            ext_more,
            light_panel,
            light_switch,
            light_body,
            devices,
            test,
            test_label,
            ip,
            status,
        });
        *remove_cell.borrow_mut() = Some(me.clone());
        let m = me.clone();
        me.ext_btn.connect_clicked(move |_| {
            if m.chromium.get() {
                m.on_extension();
            } else {
                m.install_chromium();
            }
        });
        for (id, b) in &me.devices {
            let (m, id) = (me.clone(), *id);
            b.connect_clicked(move |_| {
                *m.light_type.borrow_mut() = id.to_string();
                m.show_device();
                m.save_light();
            });
        }
        let m = me.clone();
        me.light_switch.connect_active_notify(move |r| {
            let en = r.is_active();
            m.show_light_enabled(en);
            m.save_light();
            if !m.loading.get() {
                m.win.show_toast(if en { "Dartboard light button enabled." } else { "Dartboard light button disabled." });
            }
        });
        let m = me.clone();
        me.ip.connect_changed(move |_| m.save_light());
        let m = me.clone();
        me.test.connect_clicked(move |_| m.test_light(!m.lamp_on.get()));
        let m = me.clone();
        me.nav.connect_map(move |_| m.clone().refresh());
        me
    }

    fn show_device(&self) {
        let t = self.light_type.borrow().clone();
        for (id, b) in &self.devices {
            if *id == t { b.add_css_class("on") } else { b.remove_css_class("on") }
        }
    }

    fn show_light_enabled(&self, en: bool) {
        self.light_body.set_sensitive(en);
        self.light_body.set_opacity(if en { 1.0 } else { 0.5 });
        self.pic_light_row.set_visible(en);
    }

    fn install_chromium(self: &Rc<Self>) {
        self.ext_btn.set_sensitive(false);
        self.win.show_toast("Installing Chromium in background...");
        let m = self.clone();
        run_async(debloat::install_chromium, move |(_, msg)| {
            m.win.show_toast(&msg);
            m.ext_btn.set_sensitive(true);
            m.clone().refresh();
        });
    }

    /// Install the extension, or remove it when it is in.
    fn on_extension(self: &Rc<Self>) {
        self.ext_btn.set_sensitive(false);
        self.ext_more.set_sensitive(false);
        let inst = kiosk::is_permanent_extension_installed();
        let m = self.clone();
        run_async(
            move || if inst { kiosk::uninstall_permanent_extension() } else { kiosk::install_permanent_extension() },
            move |(_, msg)| {
                m.ext_btn.set_sensitive(true);
                m.ext_more.set_sensitive(true);
                m.clone().refresh();
                m.win.show_toast(&msg);
            },
        );
    }

    fn save_light(&self) {
        if self.loading.get() {
            return;
        }
        light::save_config(self.light_switch.is_active(), &self.light_type.borrow(), self.ip.text().trim(), 80);
        kiosk::sync_extension_files();
    }

    fn show_lamp(&self, on: bool) {
        self.lamp_on.set(on);
        if on { self.test.add_css_class("lamp-on") } else { self.test.remove_css_class("lamp-on") }
        self.test_label.set_label(&tr(if on { "Light On" } else { "Test" }));
    }

    fn test_light(self: &Rc<Self>, on: bool) {
        let ip = self.ip.text().trim().to_string();
        if ip.is_empty() {
            self.win.show_toast("Please enter a device IP address first.");
            return;
        }
        self.test.set_sensitive(false);
        self.status.set_visible(true);
        self.status.set_label(&tr("Sending..."));
        let cfg = LightConfig { light_enabled: true, light_device_type: self.light_type.borrow().clone(), light_ip: ip, light_port: 80 };
        let m = self.clone();
        run_async(move || light::set_power(on, Some(&cfg), 1.2), move |(ok, is_on, msg)| {
            m.test.set_sensitive(true);
            if ok {
                m.show_lamp(is_on);
                m.status.set_label(&tr(if is_on { "Connected. Light is on." } else { "Connected. Light is off." }));
            } else {
                let e = trf("Error: {msg}", &[("msg", &tr(&msg))]);
                m.status.set_label(&e);
                m.win.show_toast(&e);
            }
        });
    }
}
