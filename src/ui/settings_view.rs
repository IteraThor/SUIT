//! Settings: SUIT's own preferences and upkeep. Language, SUIT updates, administrator access, System Repair,
//! the log file, and About with the Community links.
use super::helpers::{action_row, alert, ask, copy_to_clipboard, esc, group, icon_button, page_shell, run_async, switch_row, BadgeOrButton};
use super::{Page, Win};
use crate::core::i18n::{get_language, tr, trf, LANGUAGES};
use crate::core::{logger, privileges, settings, update, upgrade, util};
use adw::prelude::*;
use std::rc::Rc;

/// settings.json key: look for SUIT and AutoGlow 2 updates when SUIT opens
pub const CHECK_ON_START: &str = "check_updates_on_start";
const SOURCE_URL: &str = "https://github.com/IteraThor/SUIT";
/// Lines of suit.log "Copy" puts on the clipboard: enough for a Discord question
const LOG_COPY_LINES: usize = 300;

pub struct SettingsView {
    nav: adw::NavigationPage,
    win: Win,
    row_update: adw::ActionRow,
    btn_update: gtk::Button,
    row_admin: adw::ActionRow,
    admin: BadgeOrButton,
}

impl Page for SettingsView {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }

    fn refresh(self: Rc<Self>) {
        let m = self.clone();
        run_async(privileges::check_sudo_privileges, move |ok| m.show_admin(ok));
        self.show_update(self.win.suit_update.get());
    }

    fn set_flag(&self, name: &str, on: bool) {
        if name == "suit_update" {
            self.show_update(on);
        }
    }
}

/// Branch and commit of SUIT's git checkout, e.g. "main · 76248aa".
fn revision() -> String {
    let dir = util::project_dir();
    let git = |a: &[&str]| util::run_in(&dir, a, Some(5)).stdout.trim().to_string();
    let (b, c) = (git(&["git", "rev-parse", "--abbrev-ref", "HEAD"]), git(&["git", "rev-parse", "--short", "HEAD"]));
    [b, c].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn log_tail(n: usize) -> Option<String> {
    let s = std::fs::read_to_string(logger::default_log_file()).ok()?;
    let lines: Vec<&str> = s.lines().collect();
    Some(lines[lines.len().saturating_sub(n)..].join("\n"))
}

impl SettingsView {
    pub fn new(win: Win) -> Rc<dyn Page> {
        let (scrolled, main) = page_shell();
        let nav = adw::NavigationPage::builder().title(tr("Settings")).tag("settings").child(&scrolled).build();

        // General
        let gg = group(&tr("General"), "");
        main.append(&gg);
        let row_lang = adw::ComboRow::new();
        row_lang.set_title(&esc(&tr("Language")));
        row_lang.set_subtitle(&esc(&tr("The language SUIT speaks.")));
        row_lang.set_model(Some(&gtk::StringList::new(&["English", "Deutsch"])));
        row_lang.set_selected(LANGUAGES.iter().position(|l| *l == get_language()).unwrap_or(0) as u32);
        gg.add(&row_lang);

        // Updates
        let gu = group(&tr("Updates"), "");
        main.append(&gu);
        let row_update = action_row(&tr("SUIT for Fedora"), &format!("{} {}", tr("Version"), env!("CARGO_PKG_VERSION")));
        let btn_update = gtk::Button::new();
        btn_update.add_css_class("compact-btn");
        btn_update.set_valign(gtk::Align::Center);
        btn_update.set_size_request(-1, 36);
        row_update.add_suffix(&btn_update);
        gu.add(&row_update);
        let row_auto = switch_row("Check for updates on start", "Look for new SUIT and AutoGlow 2 versions each time SUIT opens.");
        row_auto.set_active(settings::get_bool(CHECK_ON_START, true));
        row_auto.connect_active_notify(|r| settings::set(CHECK_ON_START, r.is_active().into()));
        gu.add(&row_auto);

        // Maintenance
        let gm = group(&tr("Maintenance"), "");
        main.append(&gm);
        let row_admin = action_row(&tr("Administrator Access"), &tr("Checking..."));
        let admin = BadgeOrButton::new("dialog-password-symbolic", "Authorize", "suggested-action compact-btn", 36);
        row_admin.add_suffix(&admin.widget);
        gm.add(&row_admin);
        let row_repair = action_row(&tr("System Repair"), &tr("Find and fix what a Fedora upgrade broke in SUIT's features."));
        let btn_repair = icon_button("system-run-symbolic", "Check Now", "secondary-btn compact-btn", 36, false);
        btn_repair.set_valign(gtk::Align::Center);
        row_repair.add_suffix(&btn_repair);
        gm.add(&row_repair);
        let row_log = action_row(&tr("Log File"), &tr("What SUIT did, for help on Discord when something goes wrong."));
        let lb = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        lb.set_valign(gtk::Align::Center);
        let btn_log_open = icon_button("document-open-symbolic", "Open", "secondary-btn compact-btn", 36, false);
        let btn_log_copy = icon_button("edit-copy-symbolic", "Copy", "secondary-btn compact-btn", 36, false);
        btn_log_copy.set_tooltip_text(Some(&trf("Copy the last {n} lines", &[("n", &LOG_COPY_LINES)])));
        lb.append(&btn_log_open);
        lb.append(&btn_log_copy);
        row_log.add_suffix(&lb);
        gm.add(&row_log);

        // About
        let ga = group(&tr("About"), "");
        main.append(&ga);
        let row_ver = action_row(&tr("Version"), env!("CARGO_PKG_VERSION"));
        row_ver.set_subtitle_selectable(true);
        ga.add(&row_ver);
        let link_row = |title: &str, sub: &str, icon: &str| {
            let r = action_row(&tr(title), &tr(sub));
            r.set_activatable(true);
            let i = gtk::Image::from_icon_name(icon);
            i.set_opacity(0.5);
            r.add_suffix(&i);
            ga.add(&r);
            r
        };
        let row_comm = link_row("Community", "IteraThor Community, Discord & 3D Print Models", "go-next-symbolic");
        let row_src = link_row("Source Code", "SUIT on GitHub, MIT License.", "adw-external-link-symbolic");

        let me = Rc::new(SettingsView { nav, win: win.clone(), row_update, btn_update, row_admin, admin });

        let r = row_ver.clone();
        run_async(revision, move |rev| {
            if !rev.is_empty() {
                r.set_subtitle(&esc(&format!("{} · {}", env!("CARGO_PKG_VERSION"), rev)));
            }
        });
        let w = win.clone();
        row_lang.connect_selected_notify(move |r| {
            let lang = LANGUAGES.get(r.selected() as usize).copied().unwrap_or("en");
            if lang == get_language() {
                return;
            }
            log::info!("Switching UI language to {}", lang);
            // Rebuild after the signal returns: the rebuild drops this page, then Settings opens again
            let w2 = w.clone();
            gtk::glib::idle_add_local_once(move || {
                w2.set_language(lang);
                w2.open_settings_page();
            });
        });
        let m = me.clone();
        me.btn_update.connect_clicked(move |_| m.on_check_updates());
        let m = me.clone();
        me.admin.button.connect_clicked(move |b| {
            b.set_sensitive(false);
            let m2 = m.clone();
            run_async(|| privileges::setup_sudoers_pkexec(None), move |(ok, _)| {
                m2.win.show_toast(if ok { "Administrator privileges successfully authorized." } else { "Authorization was not completed." });
                m2.show_admin(ok || privileges::check_sudo_privileges());
            });
        });
        let w = win.clone();
        btn_repair.connect_clicked(move |b| {
            b.set_sensitive(false);
            let (w2, b2) = (w.clone(), b.clone());
            run_async(upgrade::find_problems, move |p| {
                b2.set_sensitive(true);
                if p.is_empty() {
                    w2.show_toast("Nothing to repair: all SUIT features work.");
                } else if p.iter().all(|p| p.waiting_for_login) {
                    w2.show_toast("Restart the computer to finish the repair after the system update.");
                } else {
                    w2.open_upgrade_repair_page(p, vec![], false);
                }
            });
        });
        let w = win.clone();
        btn_log_open.connect_clicked(move |_| {
            let p = logger::default_log_file();
            if !p.exists() || !util::spawn(&["xdg-open", &p.to_string_lossy()]) {
                w.show_toast("The log file could not be opened.");
            }
        });
        let w = win.clone();
        btn_log_copy.connect_clicked(move |_| match log_tail(LOG_COPY_LINES) {
            Some(t) if copy_to_clipboard(&t) => w.show_toast("Log copied to the clipboard."),
            _ => w.show_toast("The log file could not be read."),
        });
        let w = win.clone();
        row_comm.connect_activated(move |_| super::dialogs::community::present(&w));
        let w = win.clone();
        row_src.connect_activated(move |_| {
            if !super::helpers::open_browser_url(SOURCE_URL) {
                w.show_toast("Could not open the browser.");
            }
        });
        me.set_loading(false, "");
        me
    }

    fn show_admin(&self, ok: bool) {
        if ok {
            self.row_admin.set_subtitle(&esc(&tr("Authorized: SUIT sets up services and system settings without password prompts.")));
            self.admin.show_badge("Authorized", "status-pill-running");
        } else {
            self.row_admin.set_subtitle(&esc(&tr("Needed for services, kiosk mode and system settings. Asks for your password once.")));
            self.admin.show_button("dialog-password-symbolic", &tr("Authorize"));
        }
    }

    fn show_update(&self, available: bool) {
        if available {
            self.row_update.set_subtitle(&esc(&tr("A new version is available.")));
            self.btn_update.remove_css_class("suggested-action");
            self.btn_update.add_css_class("update-available-btn");
        } else {
            self.row_update.set_subtitle(&format!("{} {}", tr("Version"), env!("CARGO_PKG_VERSION")));
            self.btn_update.remove_css_class("update-available-btn");
            self.btn_update.add_css_class("suggested-action");
        }
        self.set_loading(false, "");
    }

    fn set_loading(&self, loading: bool, text: &str) {
        self.btn_update.set_sensitive(!loading);
        let bx = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        bx.set_halign(gtk::Align::Center);
        if loading {
            bx.append(&adw::Spinner::new());
            bx.append(&gtk::Label::new(Some(text)));
        } else {
            bx.append(&gtk::Image::from_icon_name("software-update-available-symbolic"));
            let t = if self.win.suit_update.get() { "Update Available" } else { "Check for Updates" };
            bx.append(&gtk::Label::new(Some(&tr(t))));
        }
        self.btn_update.set_child(Some(&bx));
    }

    fn on_check_updates(self: &Rc<Self>) {
        log::info!("Check for updates and requirements triggered");
        self.set_loading(true, &tr("Checking for Updates..."));
        let m = self.clone();
        run_async(
            || (update::check_requirements(), update::check_update(None)),
            move |(missing, info)| {
                m.set_loading(false, "");
                if !missing.is_empty() {
                    m.show_missing_requirements(missing, Some(info));
                    return;
                }
                if info.error.is_none() {
                    m.win.set_suit_update(info.has_update);
                }
                m.process_update_info(&info);
            },
        );
    }

    fn show_missing_requirements(self: &Rc<Self>, missing: Vec<String>, next: Option<update::UpdateInfo>) {
        let pk = missing.iter().map(|p| format!("• {}", p)).collect::<Vec<_>>().join("\n");
        let d = alert(
            &tr("Requirements Not Installed"),
            &trf("The following required packages are not installed:\n\n{pkgs}\n\nInstall missing requirements now?", &[("pkgs", &pk)]),
            &[("cancel", &tr("Later")), ("install", &tr("Install"))],
            Some("install"),
            None,
        );
        let m = self.clone();
        ask(&self.win.window, d, move |r| {
            if r != "install" {
                return;
            }
            m.win.show_toast("Installing requirements...");
            m.set_loading(true, &tr("Installing..."));
            let (m2, miss, nx) = (m.clone(), missing.clone(), next.clone());
            run_async(move || update::install_requirements(Some(miss)), move |(ok, msg)| {
                m2.set_loading(false, "");
                m2.win.show_toast(&msg);
                if let (true, Some(n)) = (ok, nx) {
                    m2.process_update_info(&n);
                }
            });
        });
    }

    fn process_update_info(self: &Rc<Self>, info: &update::UpdateInfo) {
        if let Some(e) = &info.error {
            self.win.show_toast(e);
            return;
        }
        if !info.has_update {
            self.win.show_toast("SUIT for Fedora is up to date.");
            return;
        }
        let mut body = if info.commits_behind == 1 {
            tr("A new version of SUIT is available (1 update).")
        } else {
            trf("A new version of SUIT is available ({count} updates).", &[("count", &info.commits_behind)])
        };
        if !info.latest_message.is_empty() {
            body += &format!("\n\n{}", trf("Latest: {msg}", &[("msg", &info.latest_message)]));
        }
        body += &format!("\n\n{}", tr("Install the latest updates now?"));
        let d = alert(&tr("Update Available"), &body, &[("cancel", &tr("Later")), ("update", &tr("Update Now"))], Some("update"), None);
        let m = self.clone();
        ask(&self.win.window, d, move |r| {
            if r == "update" {
                m.perform_update();
            }
        });
    }

    fn perform_update(self: &Rc<Self>) {
        self.win.show_toast("Downloading and applying update...");
        self.set_loading(true, &tr("Updating SUIT..."));
        let m = self.clone();
        run_async(|| update::apply_update(None), move |(ok, msg)| {
            m.set_loading(false, "");
            if !ok {
                m.win.show_toast(&msg);
                return;
            }
            m.win.set_suit_update(false);
            let d = alert(
                &tr("Update Complete"),
                &tr("SUIT has been successfully updated.\n\nRestart now to apply the changes?"),
                &[("later", &tr("Restart Later")), ("restart", &tr("Restart SUIT"))],
                Some("restart"),
                None,
            );
            ask(&m.win.window, d, |r| {
                if r == "restart" {
                    update::restart_application();
                }
            });
        });
    }
}
