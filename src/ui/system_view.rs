//! System Utilities and Tweaks: Essentials (what Apply All covers), Touchscreen and Extras tabs, with a progress overlay
//! for Apply All. Laid out like Kiosk Mode: a ring of how many essentials are done with one Apply All button,
//! then a tile per setting and the Minimal Desktop tile below them. Touch-only settings sit on their own tab.
use super::fast_boot_view::summarize_fast_boot;
use super::helpers::{alert, ask, check_badge, grid_add, label, light_button, nav_tile, page_shell, run_async, tile, tile_grid, view_switcher, Tile};
use super::hw_overlay_view::summarize_hw_overlay;
use super::camera_widgets::{opts, segmented};
use super::{Page, Win};
use crate::core::i18n::{tr, trf};
use crate::core::{boot, debloat, desktop, keyring, performance, power, system, touch_recovery, util, video_drivers};
use adw::prelude::*;
use gtk::cairo;
use std::cell::Cell;
use std::f64::consts::PI;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// One-line state for the Minimal Desktop switch.
pub fn summarize_minimal_desktop(enabled: bool, relogin: bool) -> String {
    tr(if !enabled {
        "Off. Desktop dock and a trimmed top bar and quick settings."
    } else if relogin {
        "On. Log out and back in once to apply."
    } else {
        "On. Dock on the desktop, top bar and quick settings trimmed."
    })
}

/// One-line state for the Performance Tweaks switch.
pub fn summarize_performance(s: &performance::Status) -> String {
    if let (false, Some(pc)) = (s.some, s.tested_pc) {
        return trf("Off. Recommended for this {pc}.", &[("pc", &pc)]);
    }
    tr(if s.all() && s.restart_browser {
        "On. Restart the browser once to finish."
    } else if s.all() {
        "On. Faster touch response and disk reads."
    } else if s.some {
        "Partly on. Turn on to apply the rest."
    } else {
        "Off. Faster touch response and disk reads."
    })
}

struct Data {
    status: power::Step1Status,
    keyring_blank: bool,
    bloat: Vec<String>,
    chromium: bool,
    video: (bool, bool),
    discord: bool,
    visuals_ok: bool,
    touch: desktop::TouchSettings,
    perf: performance::Status,
    minimal: (bool, bool),
    no_overview: bool,
    keyboard: (bool, bool, serde_json::Value),
    fast_boot: ((usize, usize), Option<f64>),
    hw_overlay: (bool, serde_json::Value),
    touch_recovery: Option<bool>,
}

/// A tile with a button that fixes it, or a green check once it is done.
struct Fix {
    tile: Tile,
    btn: gtk::Button,
    check: gtk::Box,
}

impl Fix {
    fn new(icon: &str, title: &str) -> Fix {
        let tile = tile(icon, &tr(title));
        let btn = gtk::Button::new();
        btn.add_css_class("suggested-action");
        btn.add_css_class("compact-btn");
        btn.set_valign(gtk::Align::Center);
        tile.end.append(&btn);
        btn.set_visible(false);
        let check = check_badge();
        check.set_visible(false);
        tile.end.append(&check);
        Fix { tile, btn, check }
    }

    /// Done: the check; otherwise the button, labelled `button`.
    fn set(&self, done: bool, sub: &str, button: &str) {
        self.tile.set_sub(sub);
        self.check.set_visible(done);
        self.btn.set_visible(!done);
        self.btn.set_label(button);
    }
}

/// A one-line tile with a small choice of values at its end.
fn choice_tile(icon: &str, title: &str, sub: &str, options: &[(&str, &str)]) -> (Tile, adw::ToggleGroup) {
    let t = tile(icon, &tr(title));
    t.set_sub(&tr(sub));
    let seg = segmented(&opts(options), "", Rc::new(|_| {}));
    seg.add_css_class("seg-compact");
    seg.set_homogeneous(true);
    t.end.append(&seg);
    (t, seg)
}

/// ToggleGroup name of a text scale ("1.2").
fn scale_name(f: f64) -> String {
    format!("{:.1}", f)
}

fn switch_tile(icon: &str, title: &str, sub: &str) -> (Tile, gtk::Switch) {
    let t = tile(icon, &tr(title));
    t.set_sub(&tr(sub));
    let s = gtk::Switch::new();
    s.set_valign(gtk::Align::Center);
    t.end.append(&s);
    (t, s)
}

/// The ring on the stage: `done` of `total` essentials.
fn progress_ring(size: i32, val: Rc<Cell<(usize, usize)>>) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_width(size);
    a.set_content_height(size);
    a.set_valign(gtk::Align::Center);
    a.set_draw_func(move |_, cr, w, h| {
        let (done, total) = val.get();
        let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
        let r = cx.min(cy) - 8.0;
        cr.set_line_width(12.0);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
        cr.arc(cx, cy, r, 0.0, 2.0 * PI);
        let _ = cr.stroke();
        if done > 0 && total > 0 {
            cr.set_source_rgb(0x57 as f64 / 255.0, 0xe3 as f64 / 255.0, 0x89 as f64 / 255.0);
            let end = -PI / 2.0 + 2.0 * PI * done as f64 / total as f64;
            cr.arc(cx, cy, r, -PI / 2.0, end);
            let _ = cr.stroke();
        }
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(r * 0.5);
        let t = format!("{}/{}", done, total);
        if let Ok(e) = cr.text_extents(&t) {
            cr.move_to(cx - e.width() / 2.0 - e.x_bearing(), cy - e.height() / 2.0 - e.y_bearing());
            let _ = cr.show_text(&t);
        }
    });
    a
}

pub struct SystemView {
    nav: adw::NavigationPage,
    win: Win,
    user: String,
    updating: Cell<bool>,
    refreshing: Cell<bool>,
    pending: Cell<bool>,
    keyring_oo7: bool,
    keyring_blank: Cell<bool>,
    ring: gtk::DrawingArea,
    ring_val: Rc<Cell<(usize, usize)>>,
    hero_title: gtk::Label,
    hero_sub: gtk::Label,
    btn_apply_all: gtk::Button,
    overlay_box: gtk::Box,
    lbl_step: gtk::Label,
    lbl_detail: gtk::Label,
    pbar: gtk::ProgressBar,
    power: Fix,
    autologin: gtk::Switch,
    blanking: gtk::Switch,
    no_overview: gtk::Switch,
    keyring: Fix,
    visuals: Fix,
    debloat: Fix,
    chromium: Fix,
    text_size: adw::ToggleGroup,
    top_bar: adw::ToggleGroup,
    win_buttons: adw::ToggleGroup,
    extra_buttons: gtk::Switch,
    gnome_osk: gtk::Switch,
    touch_recovery: (Tile, gtk::Switch),
    video: Fix,
    perf: (Tile, gtk::Switch),
    minimal: (Tile, gtk::Switch),
    keyboard: Tile,
    fast_boot: Tile,
    hw_overlay: Tile,
    discord: Fix,
}

impl Page for SystemView {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }

    fn refresh(self: Rc<Self>) {
        if self.refreshing.replace(true) {
            self.pending.set(true);
            return;
        }
        self.updating.set(true);
        let user = self.user.clone();
        let m = self.clone();
        run_async(
            move || Data {
                status: power::get_step1_status(&user),
                keyring_blank: keyring::is_keyring_blank_or_unlocked(None).0,
                bloat: debloat::get_installed_bloatware(None),
                chromium: debloat::is_app_installed("chromium"),
                video: video_drivers::get_status(),
                discord: debloat::is_discord_installed(),
                visuals_ok: desktop::get_visuals_status().all_ok,
                touch: desktop::get_touch_settings(),
                perf: performance::get_status(),
                minimal: (desktop::is_minimal_desktop_enabled(), desktop::minimal_desktop_needs_relogin()),
                no_overview: desktop::is_no_overview_enabled(),
                keyboard: (desktop::is_suit_keyboard_enabled(), desktop::suit_keyboard_needs_relogin(), desktop::get_osk_settings()),
                fast_boot: (boot::get_boot_tweak_counts(), boot::get_last_boot_time()),
                hw_overlay: (desktop::is_hw_overlay_enabled(), desktop::get_hw_overlay_config()),
                touch_recovery: touch_recovery::get_status(),
            },
            move |d| {
                m.show(&d);
                m.updating.set(false);
                m.refreshing.set(false);
                if m.pending.replace(false) {
                    m.clone().refresh();
                }
            },
        );
    }
}

impl SystemView {
    pub fn new(win: Win) -> Rc<dyn Page> {
        let root = gtk::Overlay::new();
        let (sc_e, main) = page_shell();
        let (sc_t, touch_page) = page_shell();
        let (sc_x, extra) = page_shell();
        let stack = adw::ViewStack::new();
        stack.add_titled(&sc_e, Some("essentials"), &tr("Essentials"));
        stack.add_titled(&sc_t, Some("touchscreen"), &tr("Touchscreen"));
        stack.add_titled(&sc_x, Some("extras"), &tr("Extras"));
        stack.set_vexpand(true);
        let pb = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let tabs = view_switcher(&stack, 8);
        tabs.add_css_class("light-tabs");
        pb.append(&tabs);
        pb.append(&stack);
        root.set_child(Some(&pb));
        let nav = adw::NavigationPage::builder().title(tr("System Utilities and Tweaks")).tag("system").child(&root).build();

        // Apply All progress overlay
        let overlay_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        overlay_box.add_css_class("apply-all-overlay");
        overlay_box.set_hexpand(true);
        overlay_box.set_vexpand(true);
        overlay_box.set_visible(false);
        let blocker = gtk::GestureClick::new();
        blocker.set_propagation_phase(gtk::PropagationPhase::Capture);
        overlay_box.add_controller(blocker);
        let card = gtk::Box::new(gtk::Orientation::Vertical, 14);
        card.add_css_class("apply-all-card");
        card.set_valign(gtk::Align::Center);
        card.set_halign(gtk::Align::Center);
        card.set_size_request(420, -1);
        let sp = adw::Spinner::new();
        sp.set_size_request(40, 40);
        card.append(&sp);
        let t = gtk::Label::new(Some(&tr("Applying System Configurations")));
        t.add_css_class("title");
        card.append(&t);
        let lbl_step = gtk::Label::new(Some(&tr("Preparing...")));
        lbl_step.add_css_class("step-title");
        card.append(&lbl_step);
        let pbar = gtk::ProgressBar::new();
        pbar.set_size_request(340, -1);
        pbar.set_halign(gtk::Align::Center);
        card.append(&pbar);
        let lbl_detail = gtk::Label::new(Some(&tr("Please wait...")));
        lbl_detail.add_css_class("detail-text");
        lbl_detail.set_wrap(true);
        lbl_detail.set_max_width_chars(45);
        card.append(&lbl_detail);
        overlay_box.append(&card);
        root.add_overlay(&overlay_box);

        // Essentials: the stage with the ring, then a tile each
        let stage = gtk::Box::new(gtk::Orientation::Horizontal, 24);
        stage.add_css_class("ks-stage");
        stage.add_css_class("hero");
        stage.set_margin_top(4);
        let ring_val = Rc::new(Cell::new((0, 9)));
        let ring = progress_ring(132, ring_val.clone());
        ring.set_margin_start(24);
        stage.append(&ring);
        let texts = gtk::Box::new(gtk::Orientation::Vertical, 6);
        texts.set_valign(gtk::Align::Center);
        texts.set_hexpand(true);
        let hero_title = label(&tr("Checking..."), "ks-hero-title");
        hero_title.set_xalign(0.0);
        hero_title.set_wrap(true);
        texts.append(&hero_title);
        let hero_sub = label("", "dim-label");
        hero_sub.set_xalign(0.0);
        hero_sub.set_wrap(true);
        texts.append(&hero_sub);
        let btn_apply_all = light_button("object-select-symbolic", "Apply All");
        btn_apply_all.set_halign(gtk::Align::Start);
        btn_apply_all.set_margin_top(8);
        btn_apply_all.set_visible(false);
        texts.append(&btn_apply_all);
        texts.set_margin_end(24);
        stage.append(&texts);
        main.append(&stage);

        let ge = tile_grid();
        let power = Fix::new("power-profile-performance-symbolic", "Power Profile");
        grid_add(&ge, &power.tile.root);
        let (al, autologin) = switch_tile("avatar-default-symbolic", "Automatic Login", "Bypass password prompt when turning on.");
        grid_add(&ge, &al.root);
        let (bl, blanking) = switch_tile("video-display-symbolic", "Display Always On", "Keep screen lit continuously.");
        grid_add(&ge, &bl.root);
        let (nt, no_overview) = switch_tile("go-home-symbolic", "Desktop at Login", "Skip the Activities overview after login.");
        grid_add(&ge, &nt.root);
        let keyring = Fix::new("dialog-password-symbolic", "Keyring Password");
        grid_add(&ge, &keyring.tile.root);
        let visuals = Fix::new("weather-clear-night-symbolic", "Appearance and Theme");
        grid_add(&ge, &visuals.tile.root);
        let debloat = Fix::new("user-trash-symbolic", "Remove Unused Apps");
        grid_add(&ge, &debloat.tile.root);
        let chromium = Fix::new("web-browser-symbolic", "Chromium Web Browser");
        grid_add(&ge, &chromium.tile.root);
        let video = Fix::new("video-x-generic-symbolic", "RPM Fusion Drivers");
        grid_add(&ge, &video.tile.root);
        let exp_badge = || {
            let exp = gtk::Image::from_icon_name("applications-science-symbolic");
            exp.add_css_class("ks-exp");
            exp.set_tooltip_text(Some(&tr("EXPERIMENTAL")));
            exp
        };
        let (mt, ms) = switch_tile("view-app-grid-symbolic", "Minimal Desktop", "Checking...");
        mt.head.append(&exp_badge());
        grid_add(&ge, &mt.root);
        main.append(&ge);

        // Touchscreen: only matters with a touch display. A row per value setting, then the switches.
        let rows = gtk::Box::new(gtk::Orientation::Vertical, 10);
        // line up with the tile grid below (its children are inset a little)
        rows.set_margin_start(3);
        rows.set_margin_end(3);
        let scales: Vec<(String, String)> = desktop::TEXT_SCALES.iter().map(|f| (scale_name(*f), format!("{:.0}%", f * 100.0))).collect();
        let scale_refs: Vec<(&str, &str)> = scales.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let (tt, text_size) = choice_tile("zoom-in-symbolic", "Text Size", "In every app and the top bar.", &scale_refs);
        rows.append(&tt.root);
        let sizes = [("medium", "M"), ("large", "L"), ("xlarge", "XL")];
        let (bt, top_bar) = choice_tile("go-top-symbolic", "Top Bar", "Taller, bigger icons.", &[&[("off", "Off")][..], &sizes].concat());
        rows.append(&bt.root);
        let (wt, win_buttons) = choice_tile("window-maximize-symbolic", "Window Buttons", "Title bar button size.", &[&[("standard", "Off")][..], &sizes].concat());
        rows.append(&wt.root);
        touch_page.append(&rows);
        let gt = tile_grid();
        let (et, extra_buttons) = switch_tile("view-restore-symbolic", "Minimize and Maximize", "Next to the close button.");
        grid_add(&gt, &et.root);
        let (ot, gnome_osk) = switch_tile("input-touchpad-symbolic", "Always Show Keyboard", "On every text field, not only after a touch.");
        grid_add(&gt, &ot.root);
        // only once a touchscreen is known
        let (ut, usb_sw) = switch_tile("ac-adapter-symbolic", "Touch After Power Cuts", "Checking...");
        grid_add(&gt, &ut.root);
        if let Some(c) = ut.root.parent() {
            c.set_visible(false);
        }
        // On/off and every keyboard setting live on its own page
        let (b_kb, keyboard) = nav_tile("input-keyboard-symbolic", &tr("SUIT Keyboard"));
        keyboard.set_sub(&tr("Checking..."));
        keyboard.head.append(&exp_badge());
        grid_add(&gt, &b_kb);
        touch_page.append(&gt);

        // Extras
        let gx = tile_grid();
        let (pt, perf) = switch_tile("system-run-symbolic", "Performance Tweaks", "Checking...");
        grid_add(&gx, &pt.root);
        let (b_fast, fast_boot) = nav_tile("thunderbolt-symbolic", &tr("Fast Boot"));
        grid_add(&gx, &b_fast);
        let (b_hw, hw_overlay) = nav_tile("preferences-desktop-wallpaper-symbolic", &tr("Hardware Overlay"));
        grid_add(&gx, &b_hw);
        let (b_adv, adv) = nav_tile("utilities-terminal-symbolic", &tr("Advanced Users"));
        adv.set_sub(&tr("Tailscale remote VPN and Android Darts Scorer app."));
        grid_add(&gx, &b_adv);
        let discord = Fix::new("system-users-symbolic", "Discord");
        discord.tile.set_sub(&tr("Autodarts and IteraThor community: help and news."));
        grid_add(&gx, &discord.tile.root);
        extra.append(&gx);

        let me = Rc::new(SystemView {
            nav,
            win: win.clone(),
            user: util::username(),
            updating: Cell::new(false),
            refreshing: Cell::new(false),
            pending: Cell::new(false),
            keyring_oo7: keyring::uses_oo7(),
            keyring_blank: Cell::new(false),
            ring,
            ring_val,
            hero_title,
            hero_sub,
            btn_apply_all,
            overlay_box,
            lbl_step,
            lbl_detail,
            pbar,
            power,
            autologin,
            blanking,
            no_overview,
            keyring,
            visuals,
            debloat,
            chromium,
            text_size,
            top_bar,
            win_buttons,
            extra_buttons,
            gnome_osk,
            touch_recovery: (ut, usb_sw),
            video,
            perf: (pt, perf),
            minimal: (mt, ms),
            keyboard,
            fast_boot,
            hw_overlay,
            discord,
        });
        let w = win.clone();
        b_kb.connect_clicked(move |_| w.open_keyboard_page());
        let w = win.clone();
        b_fast.connect_clicked(move |_| w.open_fast_boot_page());
        let w = win.clone();
        b_hw.connect_clicked(move |_| w.open_hw_overlay_page());
        let w = win.clone();
        b_adv.connect_clicked(move |_| w.open_advanced_users_page());
        let m = me.clone();
        me.btn_apply_all.connect_clicked(move |_| m.on_apply_all());
        let m = me.clone();
        me.autologin.connect_active_notify(move |r| {
            if m.updating.get() {
                return;
            }
            power_toggle(&m, r.is_active(), true);
        });
        let m = me.clone();
        me.blanking.connect_active_notify(move |r| {
            if m.updating.get() {
                return;
            }
            power_toggle(&m, r.is_active(), false);
        });
        let m = me.clone();
        me.no_overview.connect_active_notify(move |r| {
            if m.updating.get() {
                return;
            }
            let (_, msg) = desktop::set_no_overview(r.is_active());
            m.win.show_toast(&msg);
            m.clone().refresh();
        });
        let m = me.clone();
        me.power.btn.connect_clicked(move |b| m.run_and_refresh(b, power::apply_performance_profile));
        let m = me.clone();
        me.keyring.btn.connect_clicked(move |_| m.on_keyring());
        let m = me.clone();
        me.visuals.btn.connect_clicked(move |b| {
            m.win.show_toast("Applying desktop visuals and organizing App Grid...");
            m.run_and_refresh(b, desktop::apply_desktop_visuals);
        });
        let m = me.clone();
        me.text_size.connect_active_name_notify(move |g| {
            let Some(n) = g.active_name().filter(|_| !m.updating.get()) else { return };
            if let Ok(f) = n.parse::<f64>() {
                desktop::set_text_scale(f);
            }
        });
        let m = me.clone();
        me.top_bar.connect_active_name_notify(move |g| {
            let Some(n) = g.active_name().filter(|_| !m.updating.get()) else { return };
            let m2 = m.clone();
            run_async(move || desktop::set_top_bar(&n), move |(_, msg)| {
                m2.win.show_toast(&msg);
                m2.clone().refresh();
            });
        });
        let m = me.clone();
        me.win_buttons.connect_active_name_notify(move |g| {
            let Some(n) = g.active_name().filter(|_| !m.updating.get()) else { return };
            let (_, msg) = desktop::set_window_button_size(&n);
            m.win.show_toast(&msg);
        });
        let m = me.clone();
        me.extra_buttons.connect_active_notify(move |r| {
            if !m.updating.get() {
                desktop::set_extra_window_buttons(r.is_active());
            }
        });
        let m = me.clone();
        me.gnome_osk.connect_active_notify(move |r| {
            if !m.updating.get() {
                desktop::set_osk(r.is_active());
            }
        });
        let m = me.clone();
        me.touch_recovery.1.connect_active_notify(move |r| {
            if m.updating.get() {
                return;
            }
            r.set_sensitive(false);
            let (m, r, on) = (m.clone(), r.clone(), r.is_active());
            run_async(
                move || touch_recovery::set_enabled(on),
                move |(_, msg)| {
                    r.set_sensitive(true);
                    m.win.show_toast(&msg);
                    m.clone().refresh();
                },
            );
        });
        let m = me.clone();
        me.perf.1.connect_active_notify(move |r| {
            if m.updating.get() {
                return;
            }
            r.set_sensitive(false);
            let (m, r, on) = (m.clone(), r.clone(), r.is_active());
            run_async(
                move || performance::set_performance_tweaks(on),
                move |(_, msg)| {
                    r.set_sensitive(true);
                    m.win.show_toast(&msg);
                    m.clone().refresh();
                },
            );
        });
        let m = me.clone();
        me.minimal.1.connect_active_notify(move |r| {
            if m.updating.get() {
                return;
            }
            let (_, msg) = desktop::set_minimal_desktop(r.is_active());
            m.win.show_toast(&msg);
            m.clone().refresh();
        });
        let m = me.clone();
        me.debloat.btn.connect_clicked(move |_| {
            let details = debloat::get_installed_bloatware_details(true);
            let m2 = m.clone();
            super::dialogs::debloat::present(
                &m.win,
                details,
                Rc::new(move |_, msg| {
                    m2.win.show_toast(&msg);
                    m2.clone().refresh();
                }),
            );
        });
        let m = me.clone();
        me.chromium.btn.connect_clicked(move |b| {
            m.win.show_toast("Installing Chromium in background...");
            m.run_and_refresh(b, debloat::install_chromium);
        });
        let m = me.clone();
        me.video.btn.connect_clicked(move |b| {
            m.win.show_toast("Installing video drivers in background...");
            m.run_and_refresh(b, video_drivers::install_video_drivers);
        });
        let m = me.clone();
        me.discord.btn.connect_clicked(move |b| {
            m.win.show_toast("Installing Discord in background...");
            m.run_and_refresh(b, debloat::install_discord);
        });
        let m = me.clone();
        me.nav.connect_map(move |_| m.clone().refresh());
        me
    }

    fn run_and_refresh(self: &Rc<Self>, b: &gtk::Button, f: fn() -> (bool, String)) {
        b.set_sensitive(false);
        let (m, b) = (self.clone(), b.clone());
        run_async(f, move |(_, msg)| {
            b.set_sensitive(true);
            m.win.show_toast(&msg);
            m.clone().refresh();
        });
    }

    fn show(&self, d: &Data) {
        let s = &d.status;
        // (done, name) of what Apply All covers
        let essentials = [
            (s.profile_ok, "Power Profile"),
            (s.autologin_ok, "Automatic Login"),
            (s.power_ok, "Display Always On"),
            (d.no_overview, "Desktop at Login"),
            (d.keyring_blank, "Keyring Password"),
            (d.visuals_ok, "Appearance and Theme"),
            (d.bloat.is_empty(), "Remove Unused Apps"),
            (d.chromium, "Chromium Web Browser"),
            (d.video.1, "RPM Fusion Drivers"),
        ];
        let done = essentials.iter().filter(|e| e.0).count();
        let missing: Vec<String> = essentials.iter().filter(|e| !e.0).map(|e| tr(e.1)).collect();
        self.ring_val.set((done, essentials.len()));
        self.ring.queue_draw();
        if missing.is_empty() {
            self.hero_title.set_label(&tr("All set"));
            self.hero_sub.set_label(&tr("This PC is set up for Autodarts."));
        } else {
            self.hero_title.set_label(&tr(if missing.len() <= 2 { "Almost ready" } else { "Not set up yet" }));
            self.hero_sub.set_label(&trf("Still to do: {list}.", &[("list", &missing.join(", "))]));
        }
        self.btn_apply_all.set_visible(!missing.is_empty());

        self.power.set(
            s.profile_ok,
            &tr(if s.profile_ok { "Active: Performance" } else { "Not at full speed yet." }),
            &tr("Apply"),
        );
        self.autologin.set_active(s.autologin_ok);
        self.blanking.set_active(s.power_ok);
        self.no_overview.set_active(d.no_overview);
        self.keyring_blank.set(d.keyring_blank);
        self.keyring.set(
            d.keyring_blank,
            &tr(if d.keyring_blank { "Unlocked on boot." } else { "Password required on boot." }),
            &tr(if self.keyring_oo7 { "Set Up" } else { "Remove Password" }),
        );
        self.visuals.set(
            d.visuals_ok,
            &tr(if d.visuals_ok { "Dark theme and clean desktop active." } else { "Dark theme and wallpaper need setup." }),
            &tr("Apply Theme"),
        );
        if d.bloat.is_empty() {
            self.debloat.set(true, &tr("No unused apps detected."), "");
        } else {
            let n = d.bloat.len();
            let sample = d.bloat.iter().take(3).map(|p| p.split('-').next().unwrap_or(p).to_string()).collect::<Vec<_>>().join(", ");
            self.debloat.set(
                false,
                &trf("{count} default packages installed ({sample}).", &[("count", &n), ("sample", &sample)]),
                &trf("Review ({count})", &[("count", &n)]),
            );
        }
        self.chromium.set(
            d.chromium,
            &tr(if d.chromium { "Installed and ready for kiosk." } else { "Required for board display and kiosk." }),
            &tr("Install"),
        );
        let t = &d.touch;
        let scale = desktop::TEXT_SCALES.iter().find(|f| (*f - t.text_scale).abs() < 0.01).map(|f| scale_name(*f));
        self.text_size.set_active_name(scale.as_deref());
        self.top_bar.set_active_name(Some(&t.top_bar));
        self.win_buttons.set_active_name(Some(&t.window_buttons));
        self.extra_buttons.set_active(t.extra_buttons);
        self.gnome_osk.set_active(t.gnome_osk);
        if let Some(c) = self.touch_recovery.0.root.parent() {
            c.set_visible(d.touch_recovery.is_some());
        }
        if let Some(on) = d.touch_recovery {
            self.touch_recovery.1.set_active(on);
            self.touch_recovery.0.set_sub(&touch_recovery::summarize(on));
        }
        let (needed, video_ok) = d.video;
        self.video.set(
            video_ok,
            &tr(if !needed {
                "Not needed for this graphics chip."
            } else if video_ok {
                "Installed: the GPU decodes H.264 and HEVC video."
            } else {
                "Smoother video with less CPU: H.264 decoded by the GPU."
            }),
            &tr("Install"),
        );
        self.perf.1.set_active(d.perf.all());
        self.perf.0.set_sub(&summarize_performance(&d.perf));
        // only on the PCs it was measured on; elsewhere still shown while something is on, so it can be turned off
        if let Some(c) = self.perf.0.root.parent() {
            c.set_visible(d.perf.tested_pc.is_some() || d.perf.some);
        }
        self.minimal.1.set_active(d.minimal.0);
        self.minimal.0.set_sub(&summarize_minimal_desktop(d.minimal.0, d.minimal.1));
        let (kb_on, kb_relogin, kb_cfg) = &d.keyboard;
        self.keyboard.set_sub(&super::keyboard_view::summarize_suit_keyboard(*kb_on, *kb_relogin, kb_cfg));
        let ((a, t), bt) = d.fast_boot;
        self.fast_boot.set_sub(&summarize_fast_boot(a, t, bt));
        self.hw_overlay.set_sub(&summarize_hw_overlay(d.hw_overlay.0, &d.hw_overlay.1));
        self.discord.check.set_visible(d.discord);
        self.discord.btn.set_visible(!d.discord);
        self.discord.btn.set_label(&tr("Install"));
    }

    fn on_apply_all(self: &Rc<Self>) {
        let d = alert(
            &tr("Use Touchscreen Tweaks?"),
            &tr("Apply All will configure maximum performance, automatic login, display always-on, desktop at login, keyring unlock, dark theme, remove unused default apps, and install Chromium and the RPM Fusion video drivers.\n\nWill you be using a touchscreen display on this system?"),
            &[("cancel", &tr("Cancel")), ("no", &tr("No, Standard Display")), ("yes", &tr("Yes, Touchscreen"))],
            Some("yes"),
            None,
        );
        let m = self.clone();
        ask(&self.win.window, d, move |r| {
            if r == "yes" || r == "no" {
                m.start_apply_all(r == "yes");
            }
        });
    }

    fn start_apply_all(self: &Rc<Self>, touch: bool) {
        self.btn_apply_all.set_sensitive(false);
        self.win.btn_back.set_sensitive(false);
        self.lbl_step.set_label(&tr("Initializing..."));
        self.lbl_detail.set_label(&tr("Starting system optimization queue..."));
        self.pbar.set_fraction(0.0);
        self.overlay_box.set_visible(true);
        let prog: Arc<Mutex<Option<(usize, usize, String, String)>>> = Arc::new(Mutex::new(None));
        let done = Rc::new(Cell::new(false));
        let (p2, d2, m2) = (prog.clone(), done.clone(), self.clone());
        super::helpers::every(100, move || {
            if let Some((c, t, title, detail)) = p2.lock().unwrap().take() {
                m2.lbl_step.set_label(&trf("Step {cur} of {tot}: {title}", &[("cur", &c), ("tot", &t), ("title", &tr(&title))]));
                m2.lbl_detail.set_label(&tr(&detail));
                m2.pbar.set_fraction(if t > 0 { (c as f64 / t as f64).clamp(0.0, 1.0) } else { 0.0 });
            }
            !d2.get()
        });
        let user = self.user.clone();
        let m = self.clone();
        run_async(
            move || system::apply_all_system_and_apps(&user, touch, &|c, t, title, detail| *prog.lock().unwrap() = Some((c, t, title.into(), detail.into()))),
            move |(_, summary)| {
                done.set(true);
                m.overlay_box.set_visible(false);
                m.btn_apply_all.set_sensitive(true);
                m.win.btn_back.set_sensitive(true);
                m.win.show_toast(&summary);
                m.clone().refresh();
            },
        );
    }

    fn on_keyring(self: &Rc<Self>) {
        let blank = self.keyring_blank.get();
        let d = if self.keyring_oo7 {
            if blank {
                self.win.show_toast("The keyring already unlocks automatically on boot.");
                return;
            }
            // oo7 (Fedora 45+) has no blank keyring: it unlocks with a password stored for it in the TPM
            alert(
                &tr("Unlock the Keyring on Boot?"),
                &tr("SUIT stores a keyring password protected by this computer's TPM, so the keyring unlocks by itself after the automatic login.\n\nSaved entries are kept. If the keyring is locked now, it asks for its current password once."),
                &[("cancel", &tr("Cancel")), ("reset", &tr("Set Up"))],
                Some("reset"),
                None,
            )
        } else if blank {
            alert(
                &tr("Reset Keyring to Blank Password?"),
                &tr("Your keyring is already unencrypted and unlocks automatically.\n\nIf you choose to reset it, a fresh blank keyring will be created. Existing entries will be backed up to login.keyring.bak."),
                &[("cancel", &tr("Cancel")), ("reset", &tr("Reset Keyring"))],
                None,
                Some("reset"),
            )
        } else {
            alert(
                &tr("Remove Keyring Password?"),
                &tr("This automatically sets the login keyring to a blank password so it unlocks without prompting on boot.\n\nExisting keyring entries will be backed up to login.keyring.bak.\n\nIf you have personal saved passwords to preserve, choose 'Manual (Seahorse)' instead."),
                &[("cancel", &tr("Cancel")), ("seahorse", &tr("Manual (Seahorse)")), ("reset", &tr("Remove Password"))],
                Some("reset"),
                None,
            )
        };
        let m = self.clone();
        ask(&self.win.window, d, move |r| match r {
            "reset" => {
                m.win.show_toast("Removing keyring password in background...");
                let b = m.keyring.btn.clone();
                m.run_and_refresh(&b, || keyring::reset_keyring_to_blank(None));
            }
            "seahorse" => m.open_seahorse_guide(),
            _ => {}
        });
    }

    fn open_seahorse_guide(self: &Rc<Self>) {
        run_async(
            || {
                if !keyring::is_seahorse_installed() {
                    keyring::install_seahorse();
                }
                keyring::launch_seahorse();
            },
            |_| {},
        );
        let d = alert(
            &tr("Disable Keyring Password in Seahorse"),
            &tr("Due to security restrictions, GNOME requires entering your password to unlock the keyring.\n\nTo make the keyring unlock automatically on boot without prompts:\n\n1. In the opened Passwords and Keys (Seahorse) window, locate the 'Login' keyring under Passwords.\n2. Right-click on 'Login' and select 'Change Password'.\n3. Enter your current user password when prompted.\n4. Leave the new password and confirmation fields completely blank.\n5. Click Continue and confirm storing unencrypted passwords."),
            &[("ok", &tr("Got It"))],
            Some("ok"),
            None,
        );
        let m = self.clone();
        ask(&self.win.window, d, move |_| m.clone().refresh());
    }
}

fn power_toggle(m: &Rc<SystemView>, active: bool, autologin: bool) {
    if autologin {
        crate::core::power::set_auto_login(active, &m.user, None);
        m.win.show_toast(if active { "Automatic login enabled." } else { "Automatic login disabled." });
    } else {
        crate::core::power::set_screen_blanking(active);
        m.win.show_toast(if active { "Display always-on enabled." } else { "Display always-on disabled." });
    }
    m.clone().refresh();
}
