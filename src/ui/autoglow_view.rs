//! AutoGlow 2 Manager: install / replace older copies, service control, autostart, updates, repair, uninstall.
//! Laid out like Kiosk Mode: a glowing board with the state and one main action, a ⋮ menu for the rest, and a
//! notice for each thing waiting (an update, the browser extension, an older copy).
use super::dialogs::community::DISCORD_URL;
use super::helpers::{alert, ask, label, light_button, more_menu, open_browser_url, page_shell, run_async, set_button_label, set_tag, tag, tile, Tile};
use super::{Page, Win};
use crate::core::autoglow::{self, AutoGlowStatus, ExtensionState, OldInstall, WEB_URL};
use crate::core::i18n::{tr, trf};
use crate::core::update::UpdateInfo;
use crate::core::util::home;
use adw::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

fn short_path(p: &Path) -> String {
    let h = home().to_string_lossy().to_string();
    let s = p.to_string_lossy().to_string();
    if s.starts_with(&format!("{}/", h)) { format!("~{}", &s[h.len()..]) } else { s }
}

fn describe_old(old: &[OldInstall]) -> String {
    old.iter()
        .map(|o| {
            let mut d = if o.version.is_empty() { short_path(&o.path) } else { format!("{} ({})", short_path(&o.path), o.version) };
            if !o.units.is_empty() {
                d += &format!(" – {}", trf("service {unit}", &[("unit", &o.units.join(", "))]));
            }
            d
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What the white button does.
#[derive(Clone, Copy, PartialEq)]
enum Main {
    Install,
    Repair,
    Start,
    Open,
}

/// A notice tile with one button at its end.
fn notice(icon: &str, title: &str) -> (Tile, gtk::Button) {
    let t = tile(icon, title);
    t.root.add_css_class("ks-notice");
    let b = gtk::Button::with_label("");
    b.add_css_class("suggested-action");
    b.add_css_class("pill");
    t.end.append(&b);
    t.root.set_visible(false);
    (t, b)
}

pub struct AutoGlowView {
    nav: adw::NavigationPage,
    win: Win,
    status: RefCell<AutoGlowStatus>,
    busy: Cell<bool>,
    loading: Cell<bool>,
    update_info: RefCell<Option<UpdateInfo>>,
    stage: gtk::Box,
    board: gtk::DrawingArea,
    lit: Rc<Cell<bool>>,
    spinner: adw::Spinner,
    state_tag: gtk::Label,
    info: gtk::Label,
    main_btn: gtk::Button,
    main: Cell<Main>,
    more: gtk::MenuButton,
    /// ⋮ items: check for updates, restart, stop, repair, browser extension, Discord, uninstall
    items: Vec<gtk::Button>,
    autostart_tile: gtk::Box,
    autostart: gtk::Switch,
    /// What TVs and phones need from this PC: Ready, or what is missing with a Fix button
    screens: Tile,
    screens_ok: gtk::Label,
    screens_btn: gtk::Button,
    update_notice: Tile,
    update_btn: gtk::Button,
    ext_notice: Tile,
    ext_btn: gtk::Button,
    old_notice: Tile,
    old_btn: gtk::Button,
    /// Re-checks the browser extension while the page is open
    ext_timer: RefCell<Option<glib::SourceId>>,
    /// A second AutoGlow Bridge is removed on its own once per page visit; the notice's button stays for a retry
    bridge_fix_tried: Cell<bool>,
}

const I_UPDATE: usize = 0;
const I_RESTART: usize = 1;
const I_STOP: usize = 2;
const I_REPAIR: usize = 3;
const I_EXT: usize = 4;
const I_UNINSTALL: usize = 6;

impl Page for AutoGlowView {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }
    fn refresh(self: Rc<Self>) {
        self.do_refresh(false);
    }
}

impl AutoGlowView {
    pub fn new(win: Win) -> Rc<dyn Page> {
        let (scrolled, main) = page_shell();
        let nav = adw::NavigationPage::builder().title(tr("AutoGlow 2 Manager")).tag("autoglow").child(&scrolled).build();

        // the stage: the board in its LED ring, the name, the state and the main action
        let overlay = gtk::Overlay::new();
        let stage = gtk::Box::new(gtk::Orientation::Horizontal, 24);
        stage.add_css_class("ks-stage");
        stage.set_margin_top(4);
        let lit = Rc::new(Cell::new(false));
        let board = super::page_art::glow_board(216, lit.clone());
        board.set_margin_start(14);
        board.set_margin_top(14);
        stage.append(&board);
        let side = gtk::Box::new(gtk::Orientation::Vertical, 10);
        side.set_valign(gtk::Align::Center);
        side.set_hexpand(true);
        side.set_margin_top(14);
        side.set_margin_end(56);
        let name = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        name.append(&label("AutoGlow 2", "ks-hero-title"));
        name.append(&tag(&tr("BETA"), "warn"));
        side.append(&name);
        let state = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let spinner = adw::Spinner::new();
        spinner.set_visible(false);
        state.append(&spinner);
        let state_tag = tag(&tr("Checking..."), "");
        state.append(&state_tag);
        side.append(&state);
        let info = label("", "dim-label");
        info.set_xalign(0.0);
        info.set_wrap(true);
        info.set_max_width_chars(44);
        side.append(&info);
        let main_btn = light_button("folder-download-symbolic", "Install");
        main_btn.set_halign(gtk::Align::Start);
        main_btn.set_margin_top(8);
        side.append(&main_btn);
        stage.append(&side);
        overlay.set_child(Some(&stage));

        let me_cell: Rc<RefCell<Option<Rc<AutoGlowView>>>> = Rc::new(RefCell::new(None));
        let on = |f: fn(&Rc<AutoGlowView>)| -> Box<dyn Fn()> {
            let c = me_cell.clone();
            Box::new(move || {
                if let Some(m) = c.borrow().as_ref() {
                    f(m)
                }
            })
        };
        let (more, items) = more_menu(vec![
            (tr("Check for Updates"), on(|m| m.check_updates(false))),
            (tr("Restart"), on(|m| m.on_restart())),
            (tr("Stop"), on(|m| m.on_start_stop())),
            (tr("Repair"), on(|m| m.on_repair())),
            (tr("Reinstall Browser Extension"), on(|m| m.on_extension())),
            (tr("News on Discord"), Box::new(|| { open_browser_url(DISCORD_URL); })),
            (tr("Uninstall"), on(|m| m.on_uninstall())),
        ]);
        items[I_REPAIR].set_tooltip_text(Some(&tr("Reinstall packages, the browser extension and the service. Settings are kept.")));
        items[I_EXT].set_tooltip_text(Some(&tr("Removes AutoGlow Bridge from the browser and installs the latest version")));
        items[I_UNINSTALL].add_css_class("destructive");
        more.set_halign(gtk::Align::End);
        more.set_valign(gtk::Align::Start);
        more.set_margin_top(12);
        more.set_margin_end(12);
        overlay.add_overlay(&more);
        main.append(&overlay);

        let at = tile("system-shutdown-symbolic", &tr("Start with the PC"));
        let autostart = gtk::Switch::new();
        autostart.set_valign(gtk::Align::Center);
        at.end.append(&autostart);
        main.append(&at.root);

        let screens = tile("video-display-symbolic", &tr("TV screens"));
        let screens_ok = tag(&tr("Ready"), "ok");
        let screens_btn = gtk::Button::with_label(&tr("Fix it"));
        screens_btn.add_css_class("suggested-action");
        screens_btn.add_css_class("pill");
        screens_btn.set_valign(gtk::Align::Center);
        screens_btn.set_tooltip_text(Some(&tr("Opens ports 8080 and 80 in the firewall, lets AutoGlow use port 80 and turns WiFi power saving off.")));
        screens.end.append(&screens_ok);
        screens.end.append(&screens_btn);
        screens.root.set_visible(false);
        main.append(&screens.root);

        let (update_notice, update_btn) = notice("software-update-available-symbolic", "");
        update_btn.set_label(&tr("Update"));
        main.append(&update_notice.root);
        let (ext_notice, ext_btn) = notice("folder-download-symbolic", "");
        main.append(&ext_notice.root);
        let (old_notice, old_btn) = notice("edit-copy-symbolic", &tr("Older AutoGlow 2 found"));
        old_btn.set_label(&tr("Replace"));
        old_btn.set_tooltip_text(Some(&tr("Remove the older copy and keep its profiles")));
        main.append(&old_notice.root);

        let me = Rc::new(AutoGlowView {
            nav,
            win,
            status: RefCell::new(AutoGlowStatus::default()),
            busy: Cell::new(false),
            loading: Cell::new(false),
            update_info: RefCell::new(None),
            stage,
            board,
            lit,
            spinner,
            state_tag,
            info,
            main_btn,
            main: Cell::new(Main::Install),
            more,
            items,
            autostart_tile: at.root,
            autostart,
            screens,
            screens_ok,
            screens_btn,
            update_notice,
            update_btn,
            ext_notice,
            ext_btn,
            old_notice,
            old_btn,
            ext_timer: RefCell::new(None),
            bridge_fix_tried: Cell::new(false),
        });
        *me_cell.borrow_mut() = Some(me.clone());
        let m = me.clone();
        me.main_btn.connect_clicked(move |_| match m.main.get() {
            Main::Install => m.confirm_install("Installing...", true),
            Main::Repair => m.on_repair(),
            Main::Start => m.on_start_stop(),
            Main::Open => {
                open_browser_url(WEB_URL);
            }
        });
        let m = me.clone();
        me.ext_btn.connect_clicked(move |_| m.on_extension());
        let m = me.clone();
        me.screens_btn.connect_clicked(move |_| m.on_fix_screens());
        let m = me.clone();
        me.old_btn.connect_clicked(move |_| m.confirm_install("Repairing...", false));
        let m = me.clone();
        me.update_btn.connect_clicked(move |_| m.on_update());
        let m = me.clone();
        me.autostart.connect_active_notify(move |r| {
            if m.loading.get() {
                return;
            }
            let en = r.is_active();
            let m2 = m.clone();
            run_async(move || autoglow::set_enabled(en), move |ok| {
                m2.win.show_toast(if !ok {
                    "Failed changing AutoGlow autostart."
                } else if en {
                    "AutoGlow starts on boot."
                } else {
                    "AutoGlow no longer starts on boot."
                });
                m2.clone().refresh();
            });
        });
        let m = me.clone();
        me.nav.connect_map(move |_| {
            m.bridge_fix_tried.set(false);
            m.do_refresh(true);
            let m2 = m.clone();
            let id = super::helpers::every(10_000, move || {
                m2.check_extension();
                true
            });
            if let Some(old) = m.ext_timer.replace(Some(id)) {
                old.remove();
            }
        });
        let m = me.clone();
        me.nav.connect_unmap(move |_| {
            if let Some(id) = m.ext_timer.take() {
                id.remove();
            }
        });
        me
    }

    /// Compares the extension in the browsers with the one AutoGlow serves; cheap enough to run every few seconds.
    /// When the service started or stopped meanwhile, the whole page is refreshed.
    fn check_extension(self: &Rc<Self>) {
        if self.busy.get() || !self.status.borrow().service_present {
            return;
        }
        let m = self.clone();
        run_async(autoglow::live_extension, move |(running, e)| {
            if m.busy.get() {
                return;
            }
            if running != m.status.borrow().running {
                m.do_refresh(false);
                return;
            }
            if m.status.borrow().extension != e {
                m.status.borrow_mut().extension = e;
                m.apply_status();
            }
        });
    }

    fn do_refresh(self: &Rc<Self>, check_updates: bool) {
        let m = self.clone();
        run_async(autoglow::get_status, move |s| {
            let is_git = s.is_git;
            *m.status.borrow_mut() = s;
            m.apply_status();
            if !is_git {
                m.win.set_autoglow_update(false);
            }
            if check_updates && is_git && !m.busy.get() {
                m.check_updates(true);
            }
        });
    }

    /// Older copies the install replaces. A kept working copy that is not running is left alone.
    fn old_installs(&self) -> Vec<OldInstall> {
        self.status.borrow().old_installs.iter().filter(|o| !o.keep || o.active).cloned().collect()
    }

    fn set_main(&self, main: Main) {
        self.main.set(main);
        let (icon, text) = match main {
            Main::Install => ("folder-download-symbolic", "Install"),
            Main::Repair => ("emblem-system-symbolic", "Repair"),
            Main::Start => ("media-playback-start-symbolic", "Start"),
            Main::Open => ("web-browser-symbolic", "Open AutoGlow"),
        };
        if let Some(img) = self.main_btn.child().and_then(|b| b.first_child()).and_downcast::<gtk::Image>() {
            img.set_icon_name(Some(icon));
        }
        set_button_label(&self.main_btn, &tr(text));
        self.main_btn.set_tooltip_text(if main == Main::Open { Some(trf("Open the web interface ({url})", &[("url", &WEB_URL)])) } else { None }.as_deref());
    }

    fn apply_status(self: &Rc<Self>) {
        let s = self.status.borrow().clone();
        let old = self.old_installs();
        let has_service = s.installed && s.service_present;
        if !s.installed && !old.is_empty() {
            set_tag(&self.state_tag, &tr("Older Version"), "warn");
            self.info.set_label(&format!(
                "{} {}",
                trf("Found in {paths}.", &[("paths", &describe_old(&old))]),
                tr("Removes the older AutoGlow 2 first. Your profiles, flows and settings are carried over.")
            ));
        } else if !s.installed {
            set_tag(&self.state_tag, &tr("Not Installed"), "");
            self.info.set_label(&if s.legacy {
                tr("An AutoGlow 1 service was found. Installing replaces it.")
            } else {
                format!(
                    "{} {}",
                    tr("WLED lighting driven by your live games, with the AutoGlow Bridge browser extension."),
                    trf("Installs into {path}.", &[("path", &short_path(&autoglow::default_dir()))])
                )
            });
        } else if !s.service_present {
            set_tag(&self.state_tag, &tr("No Service"), "warn");
        } else if s.running {
            set_tag(&self.state_tag, &tr("Running"), "ok");
        } else if s.active_state == "activating" || s.active_state == "reloading" {
            set_tag(&self.state_tag, &tr("Starting"), "warn");
        } else if s.active_state == "failed" {
            set_tag(&self.state_tag, &tr("Failed"), "bad");
        } else {
            set_tag(&self.state_tag, &tr("Stopped"), "");
        }
        if s.installed {
            let mut parts = vec![];
            if !s.version.is_empty() {
                parts.push(trf("Version {version}", &[("version", &s.version)]));
            }
            if let Some(d) = &s.install_dir {
                parts.push(short_path(d));
            }
            self.info.set_label(&parts.join(" · "));
        }
        self.set_main(if !s.installed {
            Main::Install
        } else if !s.service_present {
            Main::Repair
        } else if s.running {
            Main::Open
        } else {
            Main::Start
        });
        self.lit.set(s.running);
        self.board.queue_draw();
        if s.running { self.stage.add_css_class("ag-lit") } else { self.stage.remove_css_class("ag-lit") }

        self.items[I_UPDATE].set_visible(s.is_git);
        self.items[I_RESTART].set_visible(has_service && s.running);
        self.items[I_STOP].set_visible(has_service && s.running);
        self.items[I_REPAIR].set_visible(s.installed);
        self.items[I_EXT].set_visible(matches!(s.extension, Some(ExtensionState::Current(_))));
        self.items[I_UNINSTALL].set_visible(s.installed);

        self.autostart_tile.set_visible(has_service);

        // TVs and phones: firewall, port 80, WiFi power saving
        let scr = &s.screens;
        let missing: Vec<String> = [
            (scr.firewall_closed, "The firewall blocks TVs and phones"),
            (scr.no_port80, "No short address without :8080"),
            (!scr.wifi_power_save.is_empty(), "WiFi power saving is on, TVs stutter"),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, t)| tr(t))
        .collect();
        self.screens.root.set_visible(has_service);
        self.screens.set_sub(&if missing.is_empty() { tr("Firewall, port and WiFi are set up for TVs and phones.") } else { missing.join(" · ") });
        self.screens_ok.set_visible(missing.is_empty());
        self.screens_btn.set_visible(!missing.is_empty());
        if missing.is_empty() { self.screens.root.remove_css_class("ks-notice") } else { self.screens.root.add_css_class("ks-notice") }
        self.loading.set(true);
        self.autostart.set_active(s.enabled);
        self.loading.set(false);

        // the browser extension: a notice only when it is missing or older than the one AutoGlow serves
        let ext = if has_service { s.extension.clone() } else { None };
        match &ext {
            Some(ExtensionState::Outdated { installed, latest, old_copy }) => {
                self.ext_notice.title.set_label(&trf("Browser extension {version}", &[("version", latest)]));
                self.ext_notice.set_sub(&if *old_copy {
                    tr("The browser has AutoGlow Bridge from an older AutoGlow install.")
                } else {
                    trf("You have {version}", &[("version", installed)])
                });
                self.ext_btn.set_label(&tr("Update"));
            }
            Some(ExtensionState::Missing) => {
                self.ext_notice.title.set_label(&tr("Browser extension"));
                self.ext_notice.set_sub(&tr("AutoGlow Bridge is not in the browser yet. Chrome, Chromium, Brave and Edge get it."));
                self.ext_btn.set_label(&tr("Install"));
            }
            _ => {}
        }
        self.ext_notice.root.set_visible(matches!(ext, Some(ExtensionState::Outdated { .. } | ExtensionState::Missing)));
        if matches!(ext, Some(ExtensionState::Outdated { old_copy: true, .. })) && !self.busy.get() && !self.bridge_fix_tried.replace(true) {
            self.remove_other_bridges();
        }

        self.old_notice.root.set_visible(s.installed && !old.is_empty());
        if s.installed && !old.is_empty() {
            self.old_notice.set_sub(&trf("{paths}. Replacing removes it and keeps its profiles.", &[("paths", &describe_old(&old))]));
        }
        let has_update = s.installed && self.update_info.borrow().as_ref().is_some_and(|i| i.has_update && i.error.is_none());
        self.update_notice.root.set_visible(has_update && s.is_git);
    }

    fn set_busy(&self, busy: bool, text: &str) {
        self.busy.set(busy);
        self.main_btn.set_sensitive(!busy);
        self.more.set_sensitive(!busy);
        self.autostart_tile.set_sensitive(!busy);
        self.screens.root.set_sensitive(!busy);
        self.update_notice.root.set_sensitive(!busy);
        self.ext_notice.root.set_sensitive(!busy);
        self.old_notice.root.set_sensitive(!busy);
        self.spinner.set_visible(busy);
        if busy {
            set_tag(&self.state_tag, &tr(text), "warn");
        }
    }

    /// Run a long action with the page locked, then toast its message and refresh.
    fn run_task(self: &Rc<Self>, work: Box<dyn FnOnce() -> (bool, String) + Send>, busy_text: &str, on_success: Option<Box<dyn Fn(&Rc<AutoGlowView>)>>) {
        self.set_busy(true, busy_text);
        let m = self.clone();
        run_async(work, move |(ok, msg)| {
            m.set_busy(false, "");
            // A report of what happened to older copies is too long for a toast
            if msg.contains('\n') {
                ask(&m.win.window, alert(&tr("AutoGlow 2"), &msg, &[("close", &tr("OK"))], Some("close"), None), |_| {});
            } else {
                m.win.show_toast(&msg);
            }
            if ok {
                if let Some(f) = on_success {
                    f(&m);
                }
            }
            m.clone().refresh();
        });
    }

    fn on_start_stop(self: &Rc<Self>) {
        let running = self.status.borrow().running;
        self.run_task(
            Box::new(move || {
                let ok = if running { autoglow::stop() } else { autoglow::start() };
                if !ok {
                    return (false, tr("Failed changing the AutoGlow service state."));
                }
                (true, tr(if running { "AutoGlow stopped." } else { "AutoGlow started." }))
            }),
            if running { "Stopping..." } else { "Starting..." },
            None,
        );
    }

    fn on_fix_screens(self: &Rc<Self>) {
        let (need, version) = {
            let s = self.status.borrow();
            (s.screens.clone(), s.version.clone())
        };
        self.run_task(Box::new(move || autoglow::fix_screen_setup(&need, &version)), "Setting up...", None);
    }

    fn on_restart(self: &Rc<Self>) {
        self.run_task(
            Box::new(|| {
                let ok = autoglow::restart();
                (ok, tr(if ok { "AutoGlow restarted." } else { "Failed restarting AutoGlow." }))
            }),
            "Restarting...",
            None,
        );
    }

    fn on_repair(self: &Rc<Self>) {
        if !self.old_installs().is_empty() {
            self.confirm_install("Repairing...", false);
        } else {
            self.run_task(Box::new(autoglow::install), "Repairing...", None);
        }
    }

    /// Has the browsers uninstall every AutoGlow Bridge but the running AutoGlow's (an older install's, or one added
    /// with "Load unpacked"), without asking: two Bridges in one browser both act on the board.
    fn remove_other_bridges(self: &Rc<Self>) {
        let m = self.clone();
        run_async(
            || autoglow::remove_other_bridges(&[]),
            move |ok| {
                if ok {
                    m.win.show_toast(&tr("Removing an older AutoGlow Bridge from the browser."));
                    let m = m.clone();
                    super::helpers::once(15_000, move || m.check_extension());
                }
            },
        );
    }

    fn on_extension(self: &Rc<Self>) {
        // The browser adds it a few seconds after the policy is written
        let after: Box<dyn Fn(&Rc<AutoGlowView>)> = Box::new(|m| {
            let m = m.clone();
            super::helpers::once(15_000, move || m.refresh());
        });
        let missing = self.status.borrow().extension == Some(ExtensionState::Missing);
        if missing {
            self.run_task(Box::new(autoglow::install_extension), "Installing...", Some(after));
        } else {
            self.run_task(Box::new(autoglow::reinstall_extension), "Reinstalling...", Some(after));
        }
    }

    /// Install or repair; with an older AutoGlow 2 around, first ask before it is removed.
    fn confirm_install(self: &Rc<Self>, busy_text: &'static str, hint: bool) {
        let run = {
            let m = self.clone();
            move || {
                m.win.show_toast("Installing AutoGlow 2. This takes a few minutes...");
                let succ: Option<Box<dyn Fn(&Rc<AutoGlowView>)>> = if hint { Some(Box::new(|m: &Rc<AutoGlowView>| m.show_browser_hint())) } else { None };
                m.run_task(Box::new(autoglow::install), busy_text, succ);
            }
        };
        let old = self.old_installs();
        if old.is_empty() {
            run();
            return;
        }
        let lines: Vec<String> = old
            .iter()
            .map(|o| {
                let mut l = format!("• {}", describe_old(std::slice::from_ref(o)));
                if o.keep {
                    l += &format!(" – {}", tr("the folder stays where it is (it has your own changes, or another service uses it)"));
                }
                l
            })
            .collect();
        let body = format!(
            "{}\n\n{}\n\n{}",
            trf("SUIT installs AutoGlow 2 into {path}. These older copies are stopped and their services removed:", &[("path", &short_path(&autoglow::default_dir()))]),
            lines.join("\n"),
            trf(
                "Your profiles, flows and settings are carried over. The old folders are moved to {path} and deleted after 30 days.",
                &[("path", &short_path(&autoglow::old_copies_root()))]
            )
        );
        let d = alert(&tr("Replace Older AutoGlow 2?"), &body, &[("cancel", &tr("Cancel")), ("replace", &tr("Replace"))], Some("replace"), None);
        ask(&self.win.window, d, move |r| {
            if r == "replace" {
                run();
            }
        });
    }

    fn show_browser_hint(&self) {
        let d = alert(
            &tr("AutoGlow 2 Installed"),
            &tr("AutoGlow gets your live games from the AutoGlow Bridge extension, which installs itself in Chrome and Chromium.\n\nRestart the browser, play on play.autodarts.com and set up your WLED lights in the AutoGlow web interface."),
            &[("close", &tr("Later")), ("open", &tr("Open AutoGlow"))],
            Some("open"),
            None,
        );
        ask(&self.win.window, d, |r| {
            if r == "open" {
                open_browser_url(WEB_URL);
            }
        });
    }

    fn check_updates(self: &Rc<Self>, quiet: bool) {
        self.items[I_UPDATE].set_sensitive(false);
        if !quiet {
            self.win.show_toast("Checking for updates...");
        }
        let m = self.clone();
        run_async(autoglow::check_update, move |info| {
            m.items[I_UPDATE].set_sensitive(true);
            if let Some(e) = &info.error {
                if !quiet {
                    m.win.show_toast(e);
                }
                *m.update_info.borrow_mut() = Some(info);
                m.apply_status();
                return;
            }
            m.win.set_autoglow_update(info.has_update);
            if info.has_update {
                m.update_notice.title.set_label(&if info.commits_behind == 1 {
                    tr("1 update available.")
                } else {
                    trf("{count} updates available.", &[("count", &info.commits_behind)])
                });
                m.update_notice.set_sub(&if info.latest_message.is_empty() { String::new() } else { trf("Latest: {msg}", &[("msg", &info.latest_message)]) });
            } else if !quiet {
                m.win.show_toast("AutoGlow 2 is up to date.");
            }
            *m.update_info.borrow_mut() = Some(info);
            m.apply_status();
        });
    }

    fn on_update(self: &Rc<Self>) {
        self.win.show_toast("Updating AutoGlow 2. Settings, flows and profiles are kept...");
        self.run_task(
            Box::new(autoglow::update),
            "Updating...",
            Some(Box::new(|m: &Rc<AutoGlowView>| {
                *m.update_info.borrow_mut() = None;
                m.win.set_autoglow_update(false);
            })),
        );
    }

    fn on_uninstall(self: &Rc<Self>) {
        let dir = self.status.borrow().install_dir.clone();
        let own = dir.as_deref().is_some_and(autoglow::is_own_folder);
        let mut body = tr("This stops AutoGlow and removes its service and the AutoGlow Bridge browser extension.");
        if own {
            body += &format!(
                "\n\n{}",
                trf("Delete the AutoGlow folder ({path}) as well? This also deletes your AutoGlow settings, flows and profiles.", &[("path", &short_path(dir.as_deref().unwrap_or(Path::new(""))))])
            );
        }
        let d = adw::AlertDialog::new(Some(&tr("Uninstall AutoGlow 2?")), Some(&body));
        d.add_response("cancel", &tr("Cancel"));
        if own {
            d.add_response("keep", &tr("Keep Settings"));
            d.add_response("delete", &tr("Delete Everything"));
            d.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        } else {
            d.add_response("keep", &tr("Uninstall"));
            d.set_response_appearance("keep", adw::ResponseAppearance::Destructive);
        }
        d.set_default_response(Some("cancel"));
        d.set_close_response("cancel");
        let m = self.clone();
        ask(&self.win.window, d, move |r| {
            if r == "keep" || r == "delete" {
                let rm = r == "delete";
                m.run_task(Box::new(move || autoglow::uninstall(rm)), "Removing...", None);
            }
        });
    }
}
