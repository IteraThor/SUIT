//! Main application window: header bar with back button, navigation view, toasts, page cache, first-run
//! privileges prompt, background heal and the post-upgrade repair offer.
use super::helpers::{alert, ask, once, run_async};
use super::Page;
use crate::core::i18n::{set_language, tr, trf};
use crate::core::{privileges, update, upgrade, util};
use adw::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Large pages with a live view: they open the window maximized
const CAMERA_PAGES: [&str; 2] = ["camera_controls", "camera_optimizer"];
/// The main menu's size. Every page keeps it unless its content needs more room; then the window grows (up to
/// the screen) instead of scrolling, and shrinks back on the next page.
const BASE_SIZE: (i32, i32) = (760, 640);
/// Pages that need a wider window than the menu: the focus tool's live views side by side
const WIDE_PAGES: [(&str, i32); 1] = [("camera_focus", 940)];
/// Longest the window stays open after a close request while a Camera Optimizer job runs
const JOB_WAIT_S: u64 = 360;

pub struct WinInner {
    pub window: adw::ApplicationWindow,
    pub toast_overlay: adw::ToastOverlay,
    pub nav: adw::NavigationView,
    pub btn_back: gtk::Button,
    pub title: adw::WindowTitle,
    /// A SUIT update was found (start-up check or Settings)
    pub suit_update: Cell<bool>,
    pages: RefCell<HashMap<String, Rc<dyn Page>>>,
    menu: RefCell<Option<Rc<dyn Page>>>,
    last_visible: RefCell<Option<adw::NavigationPage>>,
    close_ready: Cell<bool>,
}

/// Cheap handle to the window, shared by all pages.
#[derive(Clone)]
pub struct Win(pub Rc<WinInner>);

impl std::ops::Deref for Win {
    type Target = WinInner;
    fn deref(&self) -> &WinInner {
        &self.0
    }
}

/// Size of the screen `window` is on (the first screen before it shows).
fn screen_size(window: Option<&adw::ApplicationWindow>) -> (i32, i32) {
    let display = gdk::Display::default();
    let on = window.and_then(|w| w.surface()).zip(display.clone()).and_then(|(s, d)| d.monitor_at_surface(&s));
    on.or_else(|| display.and_then(|d| d.monitors().item(0)).and_then(|m| m.downcast::<gdk::Monitor>().ok()))
        .map(|m| (m.geometry().width(), m.geometry().height()))
        .unwrap_or((1280, 800))
}

impl Win {
    /// The connector of the screen SUIT's window is on: where the user is, so GNOME asks there to keep a display change.
    pub fn screen_connector(&self) -> Option<String> {
        let d = gdk::Display::default()?;
        d.monitor_at_surface(&self.window.surface()?)?.connector().map(String::from)
    }

    pub fn new(app: &adw::Application) -> Win {
        let (sw, sh) = screen_size(None);
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(tr("SUIT for Fedora"))
            .default_width(BASE_SIZE.0.min((sw - 60).max(420)))
            .default_height(BASE_SIZE.1.min((sh - 90).max(420)))
            .build();
        window.set_size_request(380, 420);
        window.set_icon_name(Some("de.iterathor.suit.gtk"));
        let pd = util::project_dir();
        if let Some(display) = gdk::Display::default() {
            let icons = pd.join("assets/icons");
            if icons.exists() {
                gtk::IconTheme::for_display(&display).add_search_path(&icons);
            }
            let css = pd.join("style_gtk.css");
            if css.exists() {
                let p = gtk::CssProvider::new();
                p.load_from_path(&css);
                gtk::style_context_add_provider_for_display(&display, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            }
        }
        let toast_overlay = adw::ToastOverlay::new();
        window.set_content(Some(&toast_overlay));
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 0);
        toast_overlay.set_child(Some(&bx));
        let header = adw::HeaderBar::new();
        bx.append(&header);
        let btn_back = gtk::Button::from_icon_name("go-previous-symbolic");
        btn_back.add_css_class("flat");
        btn_back.set_tooltip_text(Some(&tr("Back to Menu")));
        btn_back.set_size_request(30, 28);
        btn_back.set_visible(false);
        header.pack_start(&btn_back);
        let title = adw::WindowTitle::new(&tr("SUIT for Fedora"), "");
        header.set_title_widget(Some(&title));
        let nav = adw::NavigationView::new();
        nav.set_vexpand(true);
        bx.append(&nav);
        let w = Win(Rc::new(WinInner {
            window,
            toast_overlay,
            nav,
            btn_back,
            title,
            suit_update: Cell::new(false),
            pages: RefCell::new(HashMap::new()),
            menu: RefCell::new(None),
            last_visible: RefCell::new(None),
            close_ready: Cell::new(false),
        }));
        let w2 = w.clone();
        w.btn_back.connect_clicked(move |_| w2.on_back_clicked());
        let w2 = w.clone();
        w.nav.connect_visible_page_notify(move |_| w2.on_nav_changed());
        w.push_menu();
        let w2 = w.clone();
        if !super::wireless_screen_view::DEMO.load(std::sync::atomic::Ordering::Relaxed) {
            glib::idle_add_local_once(move || w2.check_first_run_privileges());
        }
        w.start_background_heal();
        let w2 = w.clone();
        w.window.connect_close_request(move |_| w2.on_close_request());
        if std::env::var_os("SUIT_SMOKE_PAGES").is_some() {
            w.smoke_pages();
        }
        // SUIT_OPEN_PAGE=keyboard|system|kiosk|camera_optimizer|camera_controls|autodarts: open that page at start (the SUIT
        // keyboard's gear key starts SUIT this way; also handy for testing without clicks)
        if let Ok(name) = std::env::var("SUIT_OPEN_PAGE") {
            w.open_named_page(&name);
        }
        w
    }

    /// SUIT_SMOKE_PAGES=1: open every page that does not touch the cameras once, then quit (a start-up test).
    fn smoke_pages(&self) {
        type Open = fn(&Win);
        let pages: Vec<(&str, Open)> = vec![
            ("system", |w| w.open_system_page()),
            ("fast_boot", |w| w.open_fast_boot_page()),
            ("hw_overlay", |w| w.open_hw_overlay_page()),
            ("keyboard", |w| w.open_keyboard_page()),
            ("advanced_users", |w| w.open_advanced_users_page()),
            ("autodarts", |w| w.open_autodarts_page()),
            ("camera_tools", |w| w.open_camera_tools_page()),
            ("camera_focus", |w| w.open_focus_page()),
            ("screen_touch", |w| w.open_screen_touch_page()),
            ("wireless_screen", |w| w.open_wireless_screen_page()),
            ("rotation", |w| w.open_rotation_page()),
            ("kiosk", |w| w.open_kiosk_page()),
            ("inpage_controls", |w| w.open_inpage_controls_page()),
            ("settings", |w| w.open_settings_page()),
            ("autoglow", |w| w.open_autoglow_page()),
        ];
        let w = self.clone();
        let i = std::rc::Rc::new(std::cell::Cell::new(0usize));
        super::helpers::every(2500, move || {
            let n = i.get();
            i.set(n + 1);
            if n > 0 {
                w.nav.pop_to_tag("main_menu");
            }
            match pages.get(n) {
                Some((tag, open)) => {
                    log::info!("smoke: opening {}", tag);
                    open(&w);
                    true
                }
                None => {
                    log::info!("smoke: done");
                    w.close_ready.set(true);
                    w.window.close();
                    false
                }
            }
        });
    }

    pub fn present(&self) {
        self.window.present();
    }

    fn push_menu(&self) {
        let m: Rc<dyn Page> = super::menu::MenuPage::new(self.clone());
        *self.last_visible.borrow_mut() = Some(m.nav().clone());
        // set before replace(): on_nav_changed needs it to see the menu (no back arrow)
        *self.menu.borrow_mut() = Some(m.clone());
        self.nav.replace(&[m.nav().clone()]);
    }

    fn page_for(&self, np: &adw::NavigationPage) -> Option<Rc<dyn Page>> {
        if let Some(m) = self.menu.borrow().as_ref() {
            if m.nav() == np {
                return Some(m.clone());
            }
        }
        self.pages.borrow().values().find(|p| p.nav() == np).cloned()
    }

    fn on_back_clicked(&self) {
        if let Some(np) = self.nav.visible_page() {
            if let Some(p) = self.page_for(&np) {
                let nav = self.nav.clone();
                if p.clone().confirm_leave(Box::new(move || {
                    nav.pop();
                })) {
                    return;
                }
            }
        }
        self.nav.pop();
    }

    fn on_close_request(&self) -> glib::Propagation {
        if self.close_ready.get() {
            return glib::Propagation::Proceed;
        }
        log::info!("Window close requested: running active page cleanup");
        if let Some(p) = self.nav.visible_page().and_then(|np| self.page_for(&np)) {
            p.clone().on_closed();
        }
        // A Camera Optimizer job runs in this process with Autodarts stopped: keep the window (insensitive)
        // until the job is done, or Autodarts would stay down.
        let job = crate::core::hbvcal::oneclick::JOB.clone();
        if !job.running() {
            return glib::Propagation::Proceed;
        }
        self.window.set_sensitive(false);
        self.title.set_subtitle(&tr("Finishing the camera optimization…"));
        let deadline = Instant::now() + Duration::from_secs(JOB_WAIT_S);
        let w = self.clone();
        super::helpers::every(100, move || {
            if job.running() && Instant::now() < deadline {
                return true;
            }
            if job.running() {
                log::error!("Camera Optimizer job still running after {} s; closing anyway", JOB_WAIT_S);
            }
            w.close_ready.set(true);
            w.window.close();
            false
        });
        glib::Propagation::Stop
    }

    /// Heal boot services (e.g. after a CLI git pull), then check for a Fedora upgrade.
    fn start_background_heal(&self) {
        // SUIT_NO_HEAL=1: a test run next to an installed SUIT must not point its services at this binary
        if std::env::var_os("SUIT_NO_HEAL").is_some() {
            log::info!("SUIT_NO_HEAL set: skipping the background service heal");
            return;
        }
        let w = self.clone();
        run_async(
            || {
                std::thread::sleep(Duration::from_millis(400)); // let the main menu render first
                update::ensure_camera_keeper();
                crate::core::display::migrate_legacy(false);
                update::ensure_shell_extensions_installed();
                crate::core::desktop::ensure_suit_keyboard_alone();
                crate::core::kiosk::sync_extension_files();
                crate::core::kiosk::ensure_lock_cleanup();
                if !crate::core::kiosk_screens::load().screens.is_empty() {
                    std::thread::spawn(|| {
                        if let Err(e) = crate::core::adblock::update() {
                            log::warn!("Kiosk screens, not updated: {}", e);
                        }
                    });
                }
                upgrade::startup_check()
            },
            move |r| w.on_upgrade_check(Rc::new(r)),
        );
    }

    fn check_first_run_privileges(&self) {
        let w = self.clone();
        run_async(privileges::check_sudo_privileges, move |ok| {
            if ok {
                return;
            }
            let d = alert(
                &tr("Administrator Privileges Required"),
                &tr("SUIT requires administrator rights to configure systemd background services, kiosk mode, and system settings without interrupting you.\n\nAuthorize once to enable seamless passwordless access for future runs?"),
                &[("cancel", &tr("Not Now")), ("auth", &tr("Authorize"))],
                Some("auth"),
                None,
            );
            let w2 = w.clone();
            ask(&w.window, d, move |r| {
                if r == "auth" {
                    let w3 = w2.clone();
                    run_async(
                        || privileges::setup_sudoers_pkexec(None),
                        move |(ok, _)| {
                            w3.show_toast(if ok { "Administrator privileges successfully authorized." } else { "Authorization was not completed." })
                        },
                    );
                }
            });
        });
    }

    /// Startup: after a Fedora upgrade, offer to repair what it broke.
    fn on_upgrade_check(&self, r: Rc<upgrade::StartupCheck>) {
        if r.problems.is_empty() {
            return;
        }
        if r.problems.iter().all(|p| p.waiting_for_login) {
            self.show_toast("Restart the computer to finish the repair after the system update.");
            return;
        }
        if self.window.visible_dialog().is_some() {
            // e.g. the privileges dialog: ask after it
            let w = self.clone();
            once(1000, move || w.on_upgrade_check(r));
            return;
        }
        let lines = r.problems.iter().map(|p| format!("• {}", p.title)).collect::<Vec<_>>().join("\n");
        let (heading, body) = if !r.changes.is_empty() {
            (
                tr("System Update Detected"),
                trf("{changes}\n\nThese SUIT features need repairs to work again:\n{list}", &[("changes", &r.changes.join("\n")), ("list", &lines)]),
            )
        } else {
            (tr("Repairs Needed"), trf("A system update left these SUIT features broken:\n{list}", &[("list", &lines)]))
        };
        let d = alert(&heading, &body, &[("later", &tr("Later")), ("fix", &tr("Fix All"))], Some("fix"), None);
        let w = self.clone();
        ask(&self.window, d, move |resp| {
            if resp == "fix" {
                w.open_upgrade_repair_page(r.problems.clone(), r.changes.clone(), true);
            }
        });
    }

    pub fn open_upgrade_repair_page(&self, problems: Vec<upgrade::Problem>, changes: Vec<String>, start: bool) {
        let p = super::upgrade_repair::UpgradeRepairPage::new(self.clone(), problems, changes);
        self.pages.borrow_mut().insert("upgrade_repair".into(), p.clone());
        self.show_page(p.nav());
        if start {
            p.fix_all();
        }
    }

    fn on_nav_changed(&self) {
        let page = self.nav.visible_page();
        let last = self.last_visible.borrow().clone();
        if let Some(l) = &last {
            if page.as_ref() != Some(l) {
                if let Some(p) = self.page_for(l) {
                    p.clone().on_closed();
                }
            }
        }
        *self.last_visible.borrow_mut() = page.clone();
        let is_menu = self.menu.borrow().as_ref().map(|m| Some(m.nav()) == page.as_ref()).unwrap_or(false);
        match &page {
            Some(p) if !is_menu => {
                self.btn_back.set_visible(true);
                let t = p.title();
                self.title.set_title(if t.is_empty() { tr("SUIT for Fedora") } else { t.to_string() }.as_str());
                self.title.set_subtitle(&tr("SUIT for Fedora"));
            }
            _ => {
                self.btn_back.set_visible(false);
                self.title.set_title(&tr("SUIT for Fedora"));
                self.title.set_subtitle("");
            }
        }
        if let Some(p) = page {
            self.adapt_window_size(&p);
        }
    }

    fn adapt_window_size(&self, page: &adw::NavigationPage) {
        let (sw, sh) = screen_size(Some(&self.window));
        let (mw, mh) = ((sw - 60).max(420), (sh - 90).max(420));
        let tag = page.tag().map(|t| t.to_string()).unwrap_or_default();
        if CAMERA_PAGES.contains(&tag.as_str()) {
            self.window.maximize();
            return;
        }
        if self.window.is_fullscreen() {
            self.window.unfullscreen();
        }
        if self.window.is_maximized() {
            self.window.unmaximize();
        }
        let w = WIDE_PAGES.iter().find(|p| p.0 == tag).map_or(BASE_SIZE.0, |p| p.1).min(mw);
        let h = self.wanted_height(page, w).clamp(BASE_SIZE.1.min(mh), mh);
        log::debug!("window for {}: {}x{}", tag, w, h);
        self.window.set_default_size(w, h);
        // Content that comes in later (a page's state, a notice) grows the window once it is there; it never
        // shrinks while the page stays open.
        for ms in [300, 1200, 3000] {
            let (me, p) = (self.clone(), page.clone());
            glib::timeout_add_local_once(Duration::from_millis(ms), move || {
                if me.nav.visible_page().as_ref() != Some(&p) || me.window.is_maximized() || me.window.is_fullscreen() {
                    return;
                }
                let (w, h) = (me.window.width(), me.window.height());
                if w <= 0 {
                    return; // not on screen yet
                }
                let need = me.wanted_height(&p, w).min(mh);
                if need > h {
                    log::debug!("window grows for {}: {}x{}", p.tag().unwrap_or_default(), w, need);
                    me.window.set_default_size(w, need);
                }
            });
        }
    }

    /// The window height that shows all of `page` at `width` without scrolling: the header plus the page with
    /// every scroller in it as tall as its content.
    fn wanted_height(&self, page: &adw::NavigationPage, width: i32) -> i32 {
        fn scrollers(w: &gtk::Widget, out: &mut Vec<gtk::ScrolledWindow>) {
            if let Some(s) = w.downcast_ref::<gtk::ScrolledWindow>() {
                out.push(s.clone());
            }
            let mut c = w.first_child();
            while let Some(x) = c {
                scrollers(&x, out);
                c = x.next_sibling();
            }
        }
        let mut list = vec![];
        scrollers(page.upcast_ref(), &mut list);
        let kept: Vec<bool> = list.iter().map(|s| s.propagates_natural_height()).collect();
        for s in &list {
            s.set_propagate_natural_height(true);
        }
        let page_h = page.measure(gtk::Orientation::Vertical, width).1;
        for (s, k) in list.iter().zip(kept) {
            s.set_propagate_natural_height(k);
        }
        let header_h = self.nav.prev_sibling().map_or(0, |h| h.measure(gtk::Orientation::Vertical, width).1);
        header_h + page_h
    }

    /// Switch the UI language: rebuild the main menu and drop cached pages so they rebuild on next open.
    pub fn set_language(&self, lang: &str) {
        let _ = set_language(lang);
        self.window.set_title(Some(&tr("SUIT for Fedora")));
        self.btn_back.set_tooltip_text(Some(&tr("Back to Menu")));
        // A running Camera Optimizer job needs its page; it keeps the old language until restart
        let keep_opt = crate::core::hbvcal::oneclick::JOB.running();
        self.pages.borrow_mut().retain(|k, _| keep_opt && k == "camera_optimizer");
        self.push_menu();
    }

    pub fn show_toast(&self, text: &str) {
        let t = adw::Toast::new(&tr(text));
        t.set_timeout(3);
        self.toast_overlay.add_toast(t);
    }

    /// Push a page, or pop back to it when it is already in the stack (the camera pages link to each other).
    pub fn show_page(&self, np: &adw::NavigationPage) {
        let stack = self.nav.navigation_stack();
        let in_stack = (0..stack.n_items()).any(|i| stack.item(i).and_then(|o| o.downcast::<adw::NavigationPage>().ok()).as_ref() == Some(np));
        if in_stack {
            self.nav.pop_to_page(np);
        } else {
            self.nav.push(np);
        }
    }

    /// Open (and cache) a page by tag.
    pub fn open<F: FnOnce(Win) -> Rc<dyn Page>>(&self, tag: &str, make: F) -> Rc<dyn Page> {
        let existing = self.pages.borrow().get(tag).cloned();
        let p = match existing {
            Some(p) => p,
            None => {
                let p = make(self.clone());
                self.pages.borrow_mut().insert(tag.into(), p.clone());
                p
            }
        };
        self.show_page(p.nav());
        p.clone().on_opened();
        p.clone().refresh();
        p
    }

    pub fn cached(&self, tag: &str) -> Option<Rc<dyn Page>> {
        self.pages.borrow().get(tag).cloned()
    }

    pub fn open_system_page(&self) {
        self.open("system", super::system_view::SystemView::new);
    }
    pub fn open_autodarts_page(&self) {
        self.open("autodarts", super::autodarts_view::AutodartsView::new);
    }
    pub fn open_camera_tools_page(&self) {
        self.open("camera_tools", super::camera_tools_view::CameraToolsView::new);
    }
    pub fn open_camera_controls_page(&self) {
        self.open("camera_controls", super::camera_controls_view::CameraControlsPage::new);
    }
    pub fn open_camera_optimizer_page(&self) {
        self.open("camera_optimizer", super::camera_optimizer_view::CameraOptimizerPage::new);
    }
    pub fn open_focus_page(&self) {
        self.open("camera_focus", super::camera_focus_view::CameraFocusView::new);
    }
    pub fn open_screen_touch_page(&self) {
        self.open("screen_touch", super::screen_touch_view::ScreenTouchView::new);
    }
    pub fn open_wireless_screen_page(&self) {
        self.open("wireless_screen", super::wireless_screen_view::WirelessScreenView::new);
    }

    /// After the Wireless Screen restart (`--resume`): an autostarted kiosk browser opens later and covers
    /// SUIT, so the user on the tablet would never see the wizard. For `secs` seconds, every 3 s, bring the
    /// window back to the front when it is not active. Stops once the user clicks or types in the window,
    /// once it stayed active for two polls after the first 15 s, or when a dialog is open.
    pub fn keep_in_front(&self, secs: u64) {
        let touched = Rc::new(Cell::new(false));
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        let t = touched.clone();
        key.connect_key_pressed(move |_, _, _, _| {
            t.set(true);
            glib::Propagation::Proceed
        });
        let click = gtk::GestureClick::new();
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let t = touched.clone();
        click.connect_pressed(move |_, _, _, _| t.set(true));
        self.window.add_controller(key.clone());
        self.window.add_controller(click.clone());
        let (w, start) = (self.window.clone(), Instant::now());
        let (mut active_polls, mut presented) = (0, false);
        super::helpers::every(3000, move || {
            let elapsed = start.elapsed();
            if w.is_active() {
                presented = false;
                active_polls = if elapsed.as_secs() >= 15 { active_polls + 1 } else { 0 };
            }
            let done = touched.get() || w.visible_dialog().is_some() || active_polls >= 2 || elapsed.as_secs() >= secs;
            if done {
                w.remove_controller(&key);
                w.remove_controller(&click);
                log::info!("Wireless Screen resume: stopped keeping SUIT in front after {} s", elapsed.as_secs());
                return false;
            }
            if !w.is_active() {
                if w.is_fullscreen() {
                    w.unfullscreen();
                }
                if w.is_suspended() || !w.is_visible() || presented {
                    // present() without a recent user action may only flash "ready" on GNOME Wayland: map the
                    // window again, a newly mapped window goes on top
                    log::info!("Wireless Screen resume: mapping SUIT again on top");
                    w.set_visible(false);
                    w.set_visible(true);
                }
                w.present();
                presented = true;
            }
            true
        });
    }
    pub fn open_rotation_page(&self) {
        self.open("rotation", super::rotation_view::RotationView::new);
    }
    pub fn open_kiosk_page(&self) {
        self.open("kiosk", super::kiosk_view::KioskView::new);
    }
    pub fn open_inpage_controls_page(&self) {
        self.open("inpage_controls", super::inpage_controls_view::InPageControlsView::new);
    }
    pub fn open_settings_page(&self) {
        self.open("settings", super::settings_view::SettingsView::new);
    }
    pub fn open_autoglow_page(&self) {
        self.open("autoglow", super::autoglow_view::AutoGlowView::new);
    }
    pub fn open_advanced_users_page(&self) {
        self.open("advanced_users", super::advanced_users_view::AdvancedUsersView::new);
    }
    pub fn open_fast_boot_page(&self) {
        self.open("fast_boot", super::fast_boot_view::FastBootView::new);
    }
    pub fn open_hw_overlay_page(&self) {
        self.open("hw_overlay", super::hw_overlay_view::HwOverlayView::new);
    }
    pub fn open_keyboard_page(&self) {
        self.open("keyboard", super::keyboard_view::KeyboardView::new);
    }

    /// A page by name, for SUIT_OPEN_PAGE and the `open-page` app action. Unknown names do nothing.
    pub fn open_named_page(&self, name: &str) {
        log::info!("Opening page {} on request", name);
        match name {
            "advanced_users" => self.open_advanced_users_page(),
            "keyboard" => self.open_keyboard_page(),
            "system" => self.open_system_page(),
            "hw_overlay" => self.open_hw_overlay_page(),
            "kiosk" => self.open_kiosk_page(),
            "camera_optimizer" => self.open_camera_optimizer_page(),
            "camera_controls" => self.open_camera_controls_page(),
            "autodarts" => self.open_autodarts_page(),
            _ => log::warn!("No page named {}", name),
        }
    }

    /// A SUIT update was found or installed: the menu's Update button and the Settings page follow.
    pub fn set_suit_update(&self, available: bool) {
        self.suit_update.set(available);
        if let Some(m) = self.menu.borrow().as_ref() {
            m.set_flag("suit_update", available);
        }
        if let Some(p) = self.cached("settings") {
            p.set_flag("suit_update", available);
        }
    }

    /// Main menu hook: AutoGlow update badge.
    pub fn set_autoglow_update(&self, available: bool) {
        if let Some(m) = self.menu.borrow().as_ref() {
            m.set_flag("autoglow_update", available);
        }
    }

}
