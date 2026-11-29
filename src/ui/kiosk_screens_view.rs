//! Kiosk Mode → screens and scenes, for several screens:
//! - the stage: the screens as they stand, each showing what it shows now; tap one for its panel (kiosk on or
//!   off, sound, and which page it shows now);
//! - the scenes as tiles: a scene is a page per kiosk screen; tap one to show it (also from GNOME's power menu),
//!   its ⋮ → Adjust pages to pick each screen's page, from pictures or any address.
//! The main screen (GNOME's primary display, most likely the touchscreen) is where apps open; one sign-in on
//! it logs every kiosk screen in.
use super::helpers::{alert, ask, run_async, warning_card};
use super::page_art::{self, Art};
use super::screen_picture::short_name;
use super::Win;
use crate::core::display::{self, MutterState};
use crate::core::i18n::{tr, trf};
use crate::core::kiosk_screens::{self as ks, Config};
use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What the section shows, read off the UI thread.
#[derive(Default)]
struct Snap {
    st: Option<MutterState>,
    master: Option<String>,
    touch: Vec<String>,
    cfg: Config,
    relogin: bool,
    /// Kiosk screens whose browser runs.
    running: Vec<String>,
}

fn snapshot() -> Snap {
    ks::migrate_single_kiosk();
    let st = display::get_current_mutter_state(1);
    let master = st.as_ref().and_then(ks::master);
    let touch = st.as_ref().map(ks::touch_connectors).unwrap_or_default();
    let cfg = ks::load();
    // only pages on screens other than the main one need the shell extension
    let relogin = cfg.screens.iter().any(|s| Some(&s.connector) != master.as_ref()) && !ks::guard_active();
    let running = ks::running().into_keys().collect();
    Snap { st, master, touch, cfg, relogin, running }
}

/// The inches in a display's name: 27 for "HKC 27\"".
fn diagonal(name: &str) -> Option<f64> {
    let at = name.find('"')?;
    let num: String = name[..at].chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
    num.parse::<f64>().ok().filter(|d| (5.0..=120.0).contains(d))
}

fn label(t: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(Some(t));
    l.set_xalign(0.0);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    for c in classes {
        l.add_css_class(c);
    }
    l
}

fn tag(t: &str, kiosk: bool) -> gtk::Label {
    let l = gtk::Label::new(Some(t));
    l.add_css_class("ks-tag");
    if kiosk {
        l.add_css_class("kiosk");
    }
    l.set_valign(gtk::Align::Center);
    l
}

/// A ⋮ menu: (label, action) items.
fn more_menu(items: Vec<(String, Box<dyn Fn()>)>) -> gtk::MenuButton {
    let btn = gtk::MenuButton::new();
    btn.set_icon_name("view-more-symbolic");
    btn.add_css_class("flat");
    btn.add_css_class("circular");
    btn.set_valign(gtk::Align::Center);
    let bx = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let pop = gtk::Popover::new();
    for (text, act) in items {
        let b = gtk::Button::with_label(&text);
        b.add_css_class("flat");
        if let Some(c) = b.child() {
            c.set_halign(gtk::Align::Start);
        }
        let p = pop.clone();
        b.connect_clicked(move |_| {
            p.popdown();
            act();
        });
        bx.append(&b);
    }
    pop.set_child(Some(&bx));
    btn.set_popover(Some(&pop));
    btn
}

pub struct KioskScreens {
    win: Win,
    pub root: gtk::Box,
    stage: gtk::Box,
    hint: gtk::Label,
    sheet: gtk::Box,
    relogin: gtk::Box,
    scenes_box: gtk::Box,
    scenes: gtk::FlowBox,
    btn_signin: gtk::Button,
    selected: RefCell<String>,
    data: RefCell<Snap>,
    loading: Cell<bool>,
    signing_in: Cell<bool>,
    watch: RefCell<Option<gio::SignalSubscription>>,
}

impl KioskScreens {
    pub fn new(win: Win) -> Rc<KioskScreens> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let (relogin, _) = warning_card(&tr("Log out and in once to turn kiosk screens on."), true);
        relogin.set_visible(false);
        root.append(&relogin);
        // the stage
        let overlay = gtk::Overlay::new();
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        frame.add_css_class("ks-stage");
        let stage = gtk::Box::new(gtk::Orientation::Horizontal, 28);
        stage.set_halign(gtk::Align::Center);
        stage.set_valign(gtk::Align::End);
        stage.set_hexpand(true);
        frame.append(&stage);
        overlay.set_child(Some(&frame));
        let hint = label(&tr("Tap a screen"), &["dim-label", "caption"]);
        hint.set_visible(false);
        hint.set_halign(gtk::Align::Start);
        hint.set_valign(gtk::Align::Start);
        hint.set_margin_start(18);
        hint.set_margin_top(14);
        overlay.add_overlay(&hint);
        root.append(&overlay);
        let sheet = gtk::Box::new(gtk::Orientation::Vertical, 12);
        sheet.add_css_class("ks-sheet");
        root.append(&sheet);
        // the scenes
        let scenes_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        scenes_box.set_margin_top(12);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let h = label(&tr("Scenes"), &["heading"]);
        h.set_hexpand(true);
        head.append(&h);
        let btn_signin = gtk::Button::new();
        btn_signin.add_css_class("flat");
        btn_signin.set_child(Some(&adw::ButtonContent::builder().icon_name("system-users-symbolic").label(tr("Sign in")).build()));
        btn_signin.set_tooltip_text(Some(&tr("Log in once on the main screen. Every kiosk screen uses it.")));
        head.append(&btn_signin);
        scenes_box.append(&head);
        let scenes = gtk::FlowBox::new();
        scenes.set_selection_mode(gtk::SelectionMode::None);
        scenes.set_homogeneous(true);
        scenes.set_min_children_per_line(2);
        scenes.set_max_children_per_line(4);
        scenes.set_column_spacing(12);
        scenes.set_row_spacing(12);
        scenes_box.append(&scenes);
        root.append(&scenes_box);
        let me = Rc::new(KioskScreens {
            win,
            root,
            stage,
            hint,
            sheet,
            relogin,
            scenes_box,
            scenes,
            btn_signin,
            selected: RefCell::new(String::new()),
            data: RefCell::new(Snap::default()),
            loading: Cell::new(false),
            signing_in: Cell::new(false),
            watch: RefCell::new(None),
        });
        let w = Rc::downgrade(&me);
        me.btn_signin.connect_clicked(move |_| {
            if let Some(m) = w.upgrade() {
                m.sign_in();
            }
        });
        let m = me.clone();
        me.root.connect_map(move |_| m.watch_monitors());
        let m = me.clone();
        me.root.connect_unmap(move |_| {
            m.watch.borrow_mut().take();
        });
        me
    }

    pub fn refresh(self: &Rc<Self>) {
        let m = self.clone();
        run_async(snapshot, move |s| m.render(s));
    }

    /// Refresh when the displays change (a TV switched on or off, GNOME Settings).
    fn watch_monitors(self: &Rc<Self>) {
        let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else { return };
        let (weak, pending) = (Rc::downgrade(self), Rc::new(Cell::new(false)));
        let sub = bus.subscribe_to_signal(
            None,
            Some("org.gnome.Mutter.DisplayConfig"),
            Some("MonitorsChanged"),
            Some("/org/gnome/Mutter/DisplayConfig"),
            None,
            gio::DBusSignalFlags::NONE,
            move |_| {
                if pending.replace(true) {
                    return;
                }
                let (w, p) = (weak.clone(), pending.clone());
                glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || {
                    p.set(false);
                    if let Some(m) = w.upgrade() {
                        m.refresh();
                    }
                });
            },
        );
        *self.watch.borrow_mut() = Some(sub);
    }

    fn screen_name(&self, connector: &str) -> String {
        let data = self.data.borrow();
        data.st.as_ref().and_then(|st| st.monitors.iter().find(|m| m.connector == connector)).map_or(connector.to_string(), short_name)
    }

    /// Size of a screen as it stands, in inches: its shape from its picture size, its size from the inches in
    /// its name (27" next to 16" looks bigger); 24" 16:9 when unknown.
    fn shape(&self, connector: &str) -> (f64, f64) {
        let data = self.data.borrow();
        let st = data.st.as_ref();
        let (w, h) = st
            .and_then(|st| {
                let lm = st.logical.iter().find(|lm| lm.monitors.iter().any(|c| c == connector))?;
                let (w, h) = st.logical_size(lm, lm.trans);
                (w > 0 && h > 0).then_some((w as f64, h as f64))
            })
            .unwrap_or((16.0, 9.0));
        let inch = st.and_then(|st| st.monitors.iter().find(|m| m.connector == connector)).and_then(|m| diagonal(&m.display_name)).unwrap_or(24.0);
        let hyp = (w * w + h * h).sqrt();
        (inch * w / hyp, inch * h / hyp)
    }

    /// The connected screens, left to right as they stand.
    fn shown(&self) -> Vec<String> {
        let data = self.data.borrow();
        let Some(st) = &data.st else { return vec![] };
        let mut lms: Vec<_> = st.logical.iter().collect();
        lms.sort_by_key(|lm| (lm.x, lm.y));
        lms.iter().filter_map(|lm| lm.monitors.first().cloned()).collect()
    }

    fn render(self: &Rc<Self>, s: Snap) {
        *self.data.borrow_mut() = s;
        self.loading.set(true);
        let shown = self.shown();
        let (multi, any_kiosk, relogin) = {
            let d = self.data.borrow();
            (shown.len() > 1, !d.cfg.screens.is_empty(), d.relogin)
        };
        self.hint.set_visible(multi);
        self.relogin.set_visible(relogin);
        // keep the tapped screen; else the first kiosk screen, the first other one, the main one
        if !shown.contains(&self.selected.borrow()) {
            let d = self.data.borrow();
            let pick = shown.iter().find(|c| d.cfg.screen_on(c).is_some()).or(shown.iter().find(|c| d.master.as_ref() != Some(*c))).or(shown.first()).cloned();
            drop(d);
            *self.selected.borrow_mut() = pick.unwrap_or_default();
        }
        self.fill_stage(&shown);
        self.fill_sheet();
        self.scenes_box.set_visible(any_kiosk);
        self.btn_signin.set_sensitive(!self.signing_in.get());
        self.fill_scenes();
        self.loading.set(false);
    }

    /// What a screen shows now: its picture and label.
    fn showing(&self, connector: &str) -> (Art, Option<String>) {
        let d = self.data.borrow();
        if let Some(s) = d.cfg.screen_on(connector) {
            let url = d.cfg.page(&s.id);
            return (Art::of(&url), Some(ks::page_label(&url)));
        }
        if d.master.as_deref() == Some(connector) && d.touch.iter().any(|t| t == connector) {
            (Art::Touch, None)
        } else {
            (Art::Desk, None)
        }
    }

    fn fill_stage(self: &Rc<Self>, shown: &[String]) {
        while let Some(c) = self.stage.first_child() {
            self.stage.remove(&c);
        }
        const MAX_H: f64 = 150.0;
        const MAX_W: f64 = 500.0;
        let sizes: Vec<(f64, f64)> = shown.iter().map(|c| self.shape(c)).collect();
        let tallest = sizes.iter().map(|s| s.1).fold(1.0, f64::max);
        let total: f64 = sizes.iter().map(|s| s.0).sum();
        let gaps = 28.0 * shown.len().saturating_sub(1) as f64;
        let scale = (MAX_H / tallest).min((MAX_W - gaps) / total.max(1.0));
        let (master, sel) = (self.data.borrow().master.clone(), self.selected.borrow().clone());
        for (c, (w, h)) in shown.iter().zip(sizes) {
            let (art, page) = self.showing(c);
            let kiosk = self.data.borrow().cfg.screen_on(c).is_some();
            let b = gtk::Button::new();
            b.add_css_class("flat");
            b.add_css_class("ks-mon");
            b.set_valign(gtk::Align::End);
            let bx = gtk::Box::new(gtk::Orientation::Vertical, 8);
            bx.append(&page_art::monitor(art, page, (w * scale) as i32, (h * scale) as i32, *c == sel));
            let name = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            name.set_halign(gtk::Align::Center);
            name.append(&label(&self.screen_name(c), &["heading"]));
            let main = master.as_ref() == Some(c);
            let t = match (main, kiosk) {
                (true, true) => tr("Main · Kiosk"),
                (true, false) => tr("Main"),
                (false, true) => tr("Kiosk"),
                (false, false) => tr("Desktop"),
            };
            name.append(&tag(&t, kiosk));
            bx.append(&name);
            b.set_child(Some(&bx));
            let (w, c2) = (Rc::downgrade(self), c.clone());
            b.connect_clicked(move |_| {
                let Some(m) = w.upgrade() else { return };
                *m.selected.borrow_mut() = c2.clone();
                // rebuilding the stage removes this button: do it after the click
                glib::idle_add_local_once(move || {
                    let shown = m.shown();
                    m.fill_stage(&shown);
                    m.fill_sheet();
                });
            });
            self.stage.append(&b);
        }
    }

    /// The tapped screen's panel: kiosk or not, sound, and its page in the scene shown now.
    fn fill_sheet(self: &Rc<Self>) {
        while let Some(c) = self.sheet.first_child() {
            self.sheet.remove(&c);
        }
        let sel = self.selected.borrow().clone();
        let (main, kiosk, scene, running) = {
            let d = self.data.borrow();
            let kiosk = d.cfg.screen_on(&sel).cloned();
            let running = kiosk.as_ref().is_some_and(|s| d.running.contains(&s.id));
            (d.master.as_deref() == Some(sel.as_str()), kiosk, d.cfg.scene.clone(), running)
        };
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let title = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        title.set_hexpand(true);
        title.append(&label(&self.screen_name(&sel), &["heading"]));
        top.append(&title);
        self.sheet.append(&top);
        if main {
            let l = label(&tr("· main screen"), &["dim-label"]);
            l.set_tooltip_text(Some(&tr("Apps and dialogs open here.")));
            title.append(&l);
        }
        if kiosk.is_some() {
            title.append(&label(&trf("· in {scene}", &[("scene", &scene)]), &["dim-label"]));
        }
        // a kiosk closed with Exit kiosk (or that could not start): start it again
        if kiosk.is_some() && !running {
            let b = gtk::Button::new();
            b.add_css_class("flat");
            b.set_child(Some(&adw::ButtonContent::builder().icon_name("media-playback-start-symbolic").label(tr("Start")).build()));
            b.set_tooltip_text(Some(&tr("The kiosk page is closed. Start it again.")));
            b.set_valign(gtk::Align::Center);
            let w = Rc::downgrade(self);
            b.connect_clicked(move |b| {
                let Some(m) = w.upgrade() else { return };
                b.set_sensitive(false);
                run_async(ks::start, move |_| m.refresh());
            });
            top.append(&b);
        }
        if let Some(s) = &kiosk {
            let sound = gtk::ToggleButton::new();
            sound.set_icon_name(if s.sound { "audio-volume-high-symbolic" } else { "audio-volume-muted-symbolic" });
            sound.set_tooltip_text(Some(&tr("Sound")));
            sound.set_valign(gtk::Align::Center);
            sound.add_css_class("flat");
            sound.add_css_class("circular");
            sound.set_active(s.sound);
            let (w, id) = (Rc::downgrade(self), s.id.clone());
            sound.connect_toggled(move |b| {
                let Some(m) = w.upgrade() else { return };
                let (on, id) = (b.is_active(), id.clone());
                b.set_sensitive(false);
                run_async(move || ks::set_sound(&id, on), move |_| m.refresh());
            });
            top.append(&sound);
        }
        top.append(&label(&tr("Kiosk"), &["dim-label"]));
        let sw = gtk::Switch::new();
        sw.set_valign(gtk::Align::Center);
        sw.set_active(kiosk.is_some());
        let (w, c) = (Rc::downgrade(self), sel.clone());
        sw.connect_active_notify(move |sw| {
            let Some(m) = w.upgrade() else { return };
            if !m.loading.get() {
                sw.set_sensitive(false);
                m.set_kiosk(&c, sw.is_active());
            }
        });
        top.append(&sw);
        if !main {
            let (w, c) = (Rc::downgrade(self), sel.clone());
            top.append(&more_menu(vec![(
                tr("Make main screen"),
                Box::new(move || {
                    if let Some(m) = w.upgrade() {
                        m.set_main(&c);
                    }
                }),
            )]));
        }
        if kiosk.is_none() {
            self.sheet.append(&label(&tr("Switch Kiosk on to show a page on this screen."), &["dim-label"]));
        }
    }

    fn fill_scenes(self: &Rc<Self>) {
        self.scenes.remove_all();
        let cfg = self.data.borrow().cfg.clone();
        let sizes: Vec<(String, (f64, f64))> = cfg.screens.iter().map(|s| (s.id.clone(), self.shape(&s.connector))).collect();
        for (i, sc) in cfg.scenes.iter().enumerate() {
            let active = sc.name == cfg.scene;
            let page = |id: &str| sc.pages.get(id).cloned().unwrap_or_else(|| ks::DEFAULT_URL.into());
            let btn = gtk::Button::new();
            btn.add_css_class("ks-tile");
            if active {
                btn.add_css_class("on");
            }
            let bx = gtk::Box::new(gtk::Orientation::Vertical, 4);
            // one little screen per kiosk screen, each with its page in this scene
            let items = sizes.iter().map(|(id, size)| (*size, Art::of(&page(id)), Some(ks::page_label(&page(id))))).collect();
            let pic = page_art::screens(items, 140, 84);
            pic.set_hexpand(true);
            pic.set_margin_bottom(10);
            bx.append(&pic);
            bx.append(&label(&format!("{}. {}", i + 1, sc.name), &["heading"]));
            let labels: Vec<String> = sizes.iter().map(|(id, _)| ks::page_label(&page(id))).collect();
            bx.append(&label(&if active { tr("Showing") } else { labels.join(" · ") }, &["caption", "ks-sub"]));
            btn.set_child(Some(&bx));
            let (w, n) = (Rc::downgrade(self), sc.name.clone());
            btn.connect_clicked(move |_| {
                if let Some(m) = w.upgrade() {
                    if m.data.borrow().cfg.scene != n {
                        m.switch_scene(&n);
                    }
                }
            });
            let overlay = gtk::Overlay::new();
            overlay.set_child(Some(&btn));
            let mut items: Vec<(String, Box<dyn Fn()>)> = vec![];
            let (w, n) = (Rc::downgrade(self), sc.name.clone());
            items.push((tr("Adjust pages"), Box::new(move || if let Some(m) = w.upgrade() { m.edit_pages(&n) })));
            let (w, n) = (Rc::downgrade(self), sc.name.clone());
            items.push((tr("Rename"), Box::new(move || if let Some(m) = w.upgrade() { m.name_dialog(&tr("Rename scene"), &n, Some(n.clone())) })));
            if cfg.scenes.len() > 1 {
                let (w, n) = (Rc::downgrade(self), sc.name.clone());
                items.push((
                    tr("Delete"),
                    Box::new(move || {
                        let Some(m) = w.upgrade() else { return };
                        let n = n.clone();
                        run_async(move || ks::delete_scene(&n), move |_| m.refresh());
                    }),
                ));
            }
            let more = more_menu(items);
            more.set_halign(gtk::Align::End);
            more.set_valign(gtk::Align::End);
            more.set_margin_bottom(22);
            more.set_margin_end(8);
            more.add_css_class("ks-tile-more");
            if active {
                more.add_css_class("on");
            }
            overlay.add_overlay(&more);
            self.scenes.append(&overlay);
        }
        let add = gtk::Button::new();
        add.add_css_class("ks-tile");
        add.add_css_class("add");
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 6);
        bx.set_valign(gtk::Align::Center);
        let icon = gtk::Image::from_icon_name("list-add-symbolic");
        icon.set_pixel_size(28);
        bx.append(&icon);
        bx.append(&gtk::Label::new(Some(&tr("New scene"))));
        add.set_child(Some(&bx));
        let w = Rc::downgrade(self);
        add.connect_clicked(move |_| {
            if let Some(m) = w.upgrade() {
                // prefilled "Scene" (or "Scene 2"… when taken), selected so typing replaces it
                let taken: Vec<String> = m.data.borrow().cfg.scenes.iter().map(|s| s.name.clone()).collect();
                let base = tr("Scene");
                let name = (1..).map(|i| if i == 1 { base.clone() } else { format!("{} {}", base, i) }).find(|n| !taken.contains(n)).unwrap_or(base);
                m.name_dialog(&tr("New scene"), &name, None);
            }
        });
        self.scenes.append(&add);
    }

    /// One screen's page in a scene: a button with the page's picture and name; it opens the pages to pick
    /// from (Autodarts, this PC's board, AG Studio and Dashboard, pages used before with a × to forget
    /// them) and a field for any other address. `page` holds the pick.
    fn page_picker(cfg: &Config, page: Rc<RefCell<String>>) -> gtk::MenuButton {
        let mb = gtk::MenuButton::new();
        mb.add_css_class("ks-picker");
        mb.set_valign(gtk::Align::Center);
        // one width for every screen's button, so the pictures line up
        mb.set_size_request(200, -1);
        let show: Rc<dyn Fn(&str)> = {
            let mb = mb.clone();
            Rc::new(move |u: &str| {
                let c = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                c.append(&page_art::chip(Art::of(u), 56, 32));
                let l = gtk::Label::new(Some(&ks::page_label(u)));
                l.add_css_class("heading");
                l.set_ellipsize(gtk::pango::EllipsizeMode::End);
                l.set_max_width_chars(14);
                l.set_hexpand(true);
                l.set_xalign(0.0);
                c.append(&l);
                c.append(&gtk::Image::from_icon_name("pan-down-symbolic"));
                mb.set_child(Some(&c));
                mb.set_tooltip_text(Some(u));
            })
        };
        show(&page.borrow());
        let pop = gtk::Popover::new();
        pop.add_css_class("ks-pick-pop");
        mb.set_popover(Some(&pop));
        let fixed = ks::suggested();
        let recent: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(cfg.recent.iter().filter(|u| !fixed.contains(u)).take(3).cloned().collect()));
        // filled each time it opens, so the tick follows the pick and a forgotten page is gone
        type Fill = Rc<RefCell<Option<Box<dyn Fn()>>>>;
        let fill: Fill = Rc::new(RefCell::new(None));
        let f = {
            let (pop, page, show, recent, fill2) = (pop.clone(), page.clone(), show.clone(), recent.clone(), fill.clone());
            move || {
                let now = page.borrow().clone();
                let bx = gtk::Box::new(gtk::Orientation::Vertical, 2);
                let pick: Rc<dyn Fn(String)> = {
                    let (pop, page, show) = (pop.clone(), page.clone(), show.clone());
                    Rc::new(move |u: String| {
                        show(&u);
                        *page.borrow_mut() = u;
                        pop.popdown();
                    })
                };
                let used = recent.borrow().clone();
                for (u, forget) in fixed.iter().map(|u| (u.clone(), false)).chain(used.into_iter().map(|u| (u, true))) {
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
                    let b = gtk::Button::new();
                    b.add_css_class("flat");
                    b.add_css_class("ks-pick-row");
                    b.set_hexpand(true);
                    b.set_tooltip_text(Some(&u));
                    let c = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                    c.append(&page_art::chip(Art::of(&u), 44, 26));
                    let l = gtk::Label::new(Some(&ks::page_label(&u)));
                    l.set_hexpand(true);
                    l.set_xalign(0.0);
                    c.append(&l);
                    let tick = gtk::Image::from_icon_name("object-select-symbolic");
                    tick.set_opacity(if u == now { 1.0 } else { 0.0 });
                    c.append(&tick);
                    b.set_child(Some(&c));
                    let (p, u2) = (pick.clone(), u.clone());
                    b.connect_clicked(move |_| p(u2.clone()));
                    row.append(&b);
                    if forget {
                        let x = gtk::Button::from_icon_name("window-close-symbolic");
                        x.add_css_class("flat");
                        x.add_css_class("circular");
                        x.set_valign(gtk::Align::Center);
                        x.set_tooltip_text(Some(&tr("Remove from suggestions")));
                        let (recent, fill) = (recent.clone(), fill2.clone());
                        x.connect_clicked(move |_| {
                            recent.borrow_mut().retain(|r| *r != u);
                            let u = u.clone();
                            run_async(move || ks::edit_scenes(move |cfg| {
                                cfg.recent.retain(|r| *r != u);
                                true
                            }), |_| {});
                            if let Some(f) = fill.borrow().as_ref() {
                                f();
                            }
                        });
                        row.append(&x);
                    }
                    bx.append(&row);
                }
                let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
                sep.set_margin_top(4);
                sep.set_margin_bottom(4);
                bx.append(&sep);
                let e = gtk::Entry::new();
                e.set_placeholder_text(Some(&tr("Other address…")));
                e.set_primary_icon_name(Some("web-browser-symbolic"));
                let listed = fixed.contains(&now) || recent.borrow().contains(&now);
                if !listed {
                    e.set_text(&now);
                }
                let p = pick.clone();
                e.connect_activate(move |e| {
                    let t = e.text().trim().to_string();
                    if !t.is_empty() {
                        p(ks::normalize_url(&t));
                    }
                });
                bx.append(&e);
                pop.set_child(Some(&bx));
            }
        };
        *fill.borrow_mut() = Some(Box::new(f));
        let fill2 = fill.clone();
        pop.connect_show(move |_| {
            if let Some(f) = fill2.borrow().as_ref() {
                f();
            }
        });
        mb
    }

    /// The page every kiosk screen shows in scene `name`: one row per screen, its page picked from pictures.
    fn edit_pages(self: &Rc<Self>, name: &str) {
        let cfg = ks::load();
        let Some(sc) = cfg.scenes.iter().find(|s| s.name == name).cloned() else { return };
        let d = alert(&sc.name, &tr("What each kiosk screen shows in this scene."), &[("cancel", &tr("Cancel")), ("save", &tr("Save"))], Some("save"), None);
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        let mut picks: Vec<(String, Rc<RefCell<String>>)> = vec![];
        for s in &cfg.screens {
            let page = Rc::new(RefCell::new(sc.pages.get(&s.id).cloned().unwrap_or_else(|| ks::DEFAULT_URL.into())));
            let row = adw::ActionRow::new();
            row.set_title(&self.screen_name(&s.connector));
            row.set_title_lines(1);
            row.add_prefix(&gtk::Image::from_icon_name("video-display-symbolic"));
            row.add_suffix(&Self::page_picker(&cfg, page.clone()));
            list.append(&row);
            picks.push((s.id.clone(), page));
        }
        d.set_extra_child(Some(&list));
        let w = Rc::downgrade(self);
        let scene = sc.name.clone();
        ask(&self.root, d, move |r| {
            if r != "save" {
                return;
            }
            let Some(m) = w.upgrade() else { return };
            let changes: Vec<(String, String)> = picks
                .iter()
                .map(|(id, p)| (id.clone(), p.borrow().clone()))
                .filter(|(id, u)| sc.pages.get(id).map_or(ks::DEFAULT_URL, |p| p.as_str()) != ks::normalize_url(u))
                .collect();
            if changes.is_empty() {
                return;
            }
            let (scene, m2) = (scene.clone(), m.clone());
            run_async(
                move || changes.iter().map(|(id, u)| ks::set_scene_page(&scene, id, u)).find_map(|r| r.err()),
                move |err| {
                    if let Some(e) = err {
                        m2.win.show_toast(&e);
                    }
                    m2.refresh();
                },
            );
        });
    }

    /// Ask for a scene name: a new scene (a copy of the one shown now, then its pages), or rename `old`.
    fn name_dialog(self: &Rc<Self>, heading: &str, text: &str, old: Option<String>) {
        let d = alert(heading, &tr("Give it a name, like Match or Break."), &[("cancel", &tr("Cancel")), ("save", &tr("Save"))], Some("save"), None);
        let entry = gtk::Entry::new();
        entry.set_text(text);
        entry.set_activates_default(true);
        d.set_extra_child(Some(&entry));
        let w = Rc::downgrade(self);
        let e = entry.clone();
        ask(&self.root, d, move |r| {
            if r != "save" {
                return;
            }
            let Some(m) = w.upgrade() else { return };
            let name = e.text().trim().to_string();
            if name.is_empty() {
                return;
            }
            let (m2, n2, new) = (m.clone(), name.clone(), old.is_none());
            let old = old.clone();
            run_async(
                move || ks::edit_scenes(move |c| match &old {
                    Some(old) => c.rename_scene(old, &name),
                    None => c.add_scene(&name),
                }),
                move |ok| {
                    if !ok {
                        m2.win.show_toast(&tr("That name is taken."));
                    } else if new {
                        m2.edit_pages(&n2);
                    }
                    m2.refresh();
                },
            );
        });
        entry.grab_focus();
    }

    fn switch_scene(self: &Rc<Self>, name: &str) {
        let (m, name) = (self.clone(), name.to_string());
        run_async(move || ks::switch_scene(&name), move |r| {
            if let Err(e) = r {
                m.win.show_toast(&e);
            }
            m.refresh();
        });
    }

    fn set_main(self: &Rc<Self>, connector: &str) {
        let (m, c, name) = (self.clone(), connector.to_string(), self.screen_name(connector));
        run_async(move || ks::set_main(&c), move |r| {
            match r {
                Ok(_) => m.win.show_toast(&trf("{screen} is the main screen now.", &[("screen", &name)])),
                Err(e) => m.win.show_toast(&trf("Could not change the screen: {error}", &[("error", &e)])),
            }
            m.refresh();
        });
    }

    fn set_kiosk(self: &Rc<Self>, connector: &str, kiosk: bool) {
        let (m, c, name) = (self.clone(), connector.to_string(), self.screen_name(connector));
        run_async(move || ks::set_kiosk(&c, kiosk), move |r| {
            match r {
                Ok(ks::Outcome::Relogin) => m.win.show_toast(&tr("Log out and in once to turn kiosk screens on.")),
                Ok(_) if kiosk => m.win.show_toast(&trf("{screen} is a kiosk screen now.", &[("screen", &name)])),
                Ok(_) => m.win.show_toast(&trf("{screen} is a desktop screen again.", &[("screen", &name)])),
                Err(e) => m.win.show_toast(&trf("Could not change the screen: {error}", &[("error", &e)])),
            }
            m.refresh();
        });
    }

    /// The sign-in browser opens on the main screen; once it is closed the kiosk screens restart logged in.
    fn sign_in(self: &Rc<Self>) {
        self.signing_in.set(true);
        self.btn_signin.set_sensitive(false);
        self.win.show_toast(&tr("Log in in the browser window on the main screen, then close it."));
        let m = self.clone();
        run_async(ks::sign_in, move |r| {
            m.signing_in.set(false);
            match r {
                Ok(_) => m.win.show_toast(&tr("The kiosk screens restarted with your login.")),
                Err(e) => m.win.show_toast(&e),
            }
            m.refresh();
        });
    }
}
