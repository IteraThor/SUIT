//! Display Rotation with Touch Fix, laid out like Kiosk Mode: the screens on the stage as they stand (tap one to
//! pick it), a panel for the picked screen with a switch that ties the touchscreen to it, and four poses to turn
//! it. GNOME then turns and places the touch with that screen in every orientation. A new tie is kept only once
//! confirmed within 15 s; a rotation is confirmed in GNOME's own dialog.
use super::helpers::{label, more_menu, page_shell, panel, run_async};
use super::page_art::Art;
use super::screen_picture::{draw_screen, Mark};
use super::stage;
use super::{Page, Win};
use crate::core::display::{self, MutterState, Touchscreen};
use crate::core::i18n::{tr, trf};
use crate::core::kiosk_screens as ks;
use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The displays, each touchscreen with the display GNOME keeps it on (None: automatic), and the kiosk setup
/// for the pages the screens show.
type Snapshot = (Option<MutterState>, Vec<(Touchscreen, Option<Vec<String>>)>, ks::Config);

fn snapshot() -> Snapshot {
    display::migrate_legacy(false);
    let st = display::get_current_mutter_state(1);
    if let Some(st) = &st {
        display::tie_lone_display(st);
    }
    let touches = display::get_touchscreens().into_iter().map(|t| {
        let out = display::touch_output(&t.id);
        (t, out)
    });
    (st, touches.collect(), ks::load())
}

/// Connector of the display each touchscreen is tied to (None: automatic or unplugged).
fn tied(st: &MutterState, touches: &[(Touchscreen, Option<Vec<String>>)]) -> Vec<Option<String>> {
    touches.iter().map(|(_, o)| o.as_deref().and_then(|o| display::tied_monitor(o, &st.monitors)).map(|m| m.connector.clone())).collect()
}

const POSES: [(u32, &str); 4] = [(0, "0° Normal"), (1, "90° Right"), (2, "180° Inverted"), (3, "270° Left")];

pub struct RotationView {
    nav: adw::NavigationPage,
    win: Win,
    stage: gtk::Box,
    hint: gtk::Label,
    name: gtk::Label,
    info: gtk::Label,
    touch_box: gtk::Box,
    touch_sub: gtk::Label,
    poses: gtk::Box,
    pose_buttons: Vec<gtk::Button>,
    data: RefCell<Snapshot>,
    selected: RefCell<String>,
    dialog: RefCell<Option<adw::AlertDialog>>,
    timer: RefCell<Option<glib::SourceId>>,
    watch: RefCell<Option<gio::SignalSubscription>>,
}

impl Page for RotationView {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }

    fn refresh(self: Rc<Self>) {
        let m = self.clone();
        run_async(snapshot, move |s| m.render(s));
    }
}

impl RotationView {
    pub fn new(win: Win) -> Rc<dyn Page> {
        let (scrolled, main) = page_shell();
        let nav = adw::NavigationPage::builder().title(tr("Display Rotation with Touch Fix")).tag("rotation").child(&scrolled).build();

        // the stage, with "Tap a screen" in its corner when there is more than one
        let over = gtk::Overlay::new();
        over.set_margin_top(4);
        let (frame, stage) = stage::new_stage();
        over.set_child(Some(&frame));
        let hint = label(&tr("Tap a screen"), "ip-caption");
        hint.set_halign(gtk::Align::Start);
        hint.set_valign(gtk::Align::Start);
        hint.set_margin_start(18);
        hint.set_margin_top(14);
        over.add_overlay(&hint);
        main.append(&over);

        // the picked screen: its name, its touchscreens and a way out to GNOME's own settings
        let sheet = panel(10);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let texts = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        texts.set_hexpand(true);
        let name = label("", "heading");
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        texts.append(&name);
        let info = label("", "dim-label");
        info.set_ellipsize(gtk::pango::EllipsizeMode::End);
        texts.append(&info);
        top.append(&texts);
        let (more, _) = more_menu(vec![(
            tr("Open GNOME Display Settings"),
            Box::new(|| {
                display::open_display_settings();
            }),
        )]);
        top.append(&more);
        sheet.append(&top);
        let touch_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        sheet.append(&touch_box);
        let touch_sub = label("", "caption dim-label");
        touch_sub.set_xalign(0.0);
        touch_sub.set_wrap(true);
        sheet.append(&touch_sub);
        main.append(&sheet);

        // the poses
        let turn = label(&tr("Turn it"), "heading");
        turn.set_xalign(0.0);
        turn.set_margin_top(6);
        main.append(&turn);
        let poses = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        poses.set_homogeneous(true);
        let mut pose_buttons = vec![];
        for (r, text) in POSES {
            let b = gtk::Button::new();
            b.add_css_class("ks-tile");
            b.add_css_class("compact");
            b.set_tooltip_text(Some(&tr(text)));
            let inner = gtk::Box::new(gtk::Orientation::Vertical, 10);
            inner.set_valign(gtk::Align::Center);
            let a = gtk::DrawingArea::new();
            a.add_css_class("ks-pic");
            a.set_content_width(84);
            a.set_content_height(76);
            a.set_halign(gtk::Align::Center);
            a.set_draw_func(move |a, cr, aw, ah| {
                let (aw, ah) = (aw as f64, ah as f64);
                let (w, h) = if r % 2 == 1 { (40.0, 58.0) } else { (58.0, 40.0) };
                let (dx, dy) = match r {
                    0 => (0.0, -6.0),
                    1 => (6.0, 0.0),
                    2 => (0.0, 6.0),
                    _ => (-6.0, 0.0),
                };
                draw_screen(cr, [(aw - w) / 2.0 + dx, (ah - h) / 2.0 + dy, w, h], r, &a.color(), false, true, Mark::Picture, None);
            });
            inner.append(&a);
            let l = label(&tr(text), "heading");
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            inner.append(&l);
            b.set_child(Some(&inner));
            poses.append(&b);
            pose_buttons.push(b);
        }
        main.append(&poses);
        let foot = label(&tr("Tap the picture that stands like your screen. GNOME asks to keep it."), "caption dim-label");
        foot.set_xalign(0.0);
        foot.set_wrap(true);
        main.append(&foot);

        let me = Rc::new(RotationView {
            nav,
            win,
            stage,
            hint,
            name,
            info,
            touch_box,
            touch_sub,
            poses,
            pose_buttons,
            data: RefCell::new((None, vec![], ks::Config::default())),
            selected: RefCell::new(String::new()),
            dialog: RefCell::new(None),
            timer: RefCell::new(None),
            watch: RefCell::new(None),
        });
        for (b, (r, _)) in me.pose_buttons.iter().zip(POSES) {
            let w = Rc::downgrade(&me);
            b.connect_clicked(move |_| {
                if let Some(m) = w.upgrade() {
                    m.rotate(r);
                }
            });
        }
        let m = me.clone();
        me.nav.connect_map(move |_| {
            m.clone().refresh();
            m.watch_monitors();
        });
        let m = me.clone();
        me.nav.connect_unmap(move |_| {
            m.watch.borrow_mut().take();
            m.cleanup_confirmation();
        });
        me
    }

    /// Refresh when the displays change: GNOME's keep/revert dialog, GNOME Settings, a plugged-in display.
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

    fn render(self: &Rc<Self>, s: Snapshot) {
        // keep the picked screen; else the touch screen, the primary one, the first one
        if let Some(st) = &s.0 {
            let sel = self.selected.borrow().clone();
            if !st.logical.iter().any(|lm| lm.monitors.first() == Some(&sel)) {
                let touch = tied(st, &s.1).into_iter().flatten().find(|c| st.logical.iter().any(|lm| lm.monitors.first() == Some(c)));
                let primary = st.logical.iter().find(|lm| lm.primary).or(st.logical.first()).and_then(|lm| lm.monitors.first().cloned());
                *self.selected.borrow_mut() = touch.or(primary).unwrap_or_default();
            }
        }
        *self.data.borrow_mut() = s;
        self.update_controls();
    }

    /// The stage: each screen showing its kiosk page, or the hand when its touchscreen is tied to it.
    fn fill_stage(self: &Rc<Self>) {
        let data = self.data.borrow();
        let Some(st) = &data.0 else {
            stage::fill(&self.stage, None, &[], "", Rc::new(|_| {}));
            return;
        };
        let ties = tied(st, &data.1);
        let screens: Vec<stage::Screen> = stage::shown(st)
            .into_iter()
            .map(|c| {
                let touch = ties.contains(&Some(c.clone()));
                let (art, page) = match data.2.screen_on(&c) {
                    Some(s) => {
                        let url = data.2.page(&s.id);
                        (Art::of(&url), Some(ks::page_label(&url)))
                    }
                    None if touch => (Art::Touch, None),
                    None => (Art::Desk, None),
                };
                let (tag, kind) = if touch { (tr("Touch"), "kiosk") } else { (String::new(), "") };
                stage::Screen { connector: c, art, page, tag, tag_kind: kind }
            })
            .collect();
        let w = Rc::downgrade(self);
        let pick: Rc<dyn Fn(String)> = Rc::new(move |c| {
            if let Some(m) = w.upgrade() {
                *m.selected.borrow_mut() = c;
                m.update_controls();
            }
        });
        stage::fill(&self.stage, Some(st), &screens, &self.selected.borrow(), pick);
        self.hint.set_visible(screens.len() > 1);
    }

    /// The stage, the panel and the poses for the picked screen.
    fn update_controls(self: &Rc<Self>) {
        self.fill_stage();
        super::helpers::clear_box(&self.touch_box);
        let data = self.data.borrow();
        let sel = self.selected.borrow().clone();
        let Some(st) = &data.0 else {
            self.name.set_label(&tr("No monitors detected via GNOME Mutter"));
            self.info.set_label("");
            self.touch_sub.set_visible(false);
            self.poses.set_sensitive(false);
            return;
        };
        self.name.set_label(&stage::name(Some(st), &sel));
        let mon = st.monitors.iter().find(|m| m.connector == sel);
        self.info.set_label(&mon.map_or(String::new(), |m| match &m.current {
            Some(c) => format!("· {} · {}×{}", m.connector, c.w, c.h),
            None => format!("· {}", m.connector),
        }));
        let trans = st.logical.iter().find(|lm| lm.monitors.first() == Some(&sel)).map(|lm| lm.trans);
        self.poses.set_sensitive(trans.is_some());
        for (r, b) in self.pose_buttons.iter().enumerate() {
            if trans == Some(r as u32) { b.add_css_class("on") } else { b.remove_css_class("on") }
        }
        let ties = tied(st, &data.1);
        let several = data.1.len() > 1;
        self.touch_sub.set_visible(true);
        self.touch_sub.set_label(&match ties.first() {
            None => tr("No touchscreen found. Rotation works without one."),
            Some(_) if several => tr("Tap each touchscreen that sits on this screen."),
            Some(Some(c)) if *c == sel => tr("Touch follows this screen, whichever way it stands."),
            Some(Some(c)) => trf("Touch is on {screen} now. Tap to move it here.", &[("screen", &stage::name(Some(st), c))]),
            Some(None) => tr("Touch is not tied to a screen yet, so it may not turn along."),
        });
        for ((t, out), on) in data.1.iter().zip(ties) {
            let here = on.as_deref() == Some(sel.as_str());
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let i = gtk::Image::from_icon_name("touch-hand-symbolic");
            i.set_pixel_size(20);
            row.append(&i);
            let l = label(&if several { t.name.clone() } else { tr("Touch on this screen") }, "");
            l.set_xalign(0.0);
            l.set_hexpand(true);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row.append(&l);
            let sw = gtk::Switch::new();
            sw.set_valign(gtk::Align::Center);
            sw.set_active(here);
            row.append(&sw);
            let to = if here { None } else { st.monitors.iter().find(|m| m.connector == sel).map(display::output_of) };
            let (m, id, prev) = (self.clone(), t.id.clone(), out.clone());
            sw.connect_active_notify(move |_| m.tie(id.clone(), prev.clone(), to.clone()));
            self.touch_box.append(&row);
        }
    }

    fn rotate(self: &Rc<Self>, rotation: u32) {
        let connector = self.selected.borrow().clone();
        let current = self.data.borrow().0.as_ref().and_then(|st| st.logical.iter().find(|lm| lm.monitors.first() == Some(&connector)).map(|lm| lm.trans));
        if current.is_none() || current == Some(rotation) {
            return;
        }
        let (m, at) = (self.clone(), self.win.screen_connector());
        run_async(
            move || display::rotate(&connector, rotation, at.as_deref()),
            move |res| {
                if let Err(e) = res {
                    m.win.show_toast(&trf("Rotation failed: {error}", &[("error", &e)]));
                }
                m.clone().refresh();
            },
        );
    }

    fn tie(self: &Rc<Self>, id: String, prev: Option<Vec<String>>, to: Option<Vec<String>>) {
        let m = self.clone();
        run_async(
            {
                let id = id.clone();
                move || display::set_touch_output(&id, to.as_deref())
            },
            move |ok| {
                if ok {
                    m.clone().refresh();
                    m.confirm_tie(id, prev);
                } else {
                    m.win.show_toast("Failed setting the touchscreen's display.");
                    m.clone().refresh();
                }
            },
        );
    }

    fn cleanup_timer(&self) {
        if let Some(id) = self.timer.borrow_mut().take() {
            id.remove();
        }
    }

    fn cleanup_confirmation(&self) {
        self.cleanup_timer();
        let d = self.dialog.borrow_mut().take();
        if let Some(d) = d {
            d.close();
        }
    }

    /// Keep the new tie only when the user can tap Yes: a touch that lands on the wrong screen cannot.
    fn confirm_tie(self: &Rc<Self>, id: String, prev: Option<Vec<String>>) {
        self.cleanup_confirmation();
        let body = |s: i32| trf("Going back in {seconds} s.", &[("seconds", &s)]);
        let d = super::helpers::alert(&tr("Does touch work?"), &body(15), &[("revert", &tr("No")), ("keep", &tr("Yes"))], Some("keep"), Some("revert"));
        let m = self.clone();
        d.connect_response(None, move |_, r| {
            m.cleanup_timer();
            m.dialog.borrow_mut().take();
            if r == "keep" {
                return;
            }
            let (m2, id, prev) = (m.clone(), id.clone(), prev.clone());
            run_async(move || display::set_touch_output(&id, prev.as_deref()), move |_| m2.clone().refresh());
        });
        let (m, left) = (self.clone(), Cell::new(15));
        let id = glib::timeout_add_seconds_local(1, move || {
            left.set(left.get() - 1);
            let d = m.dialog.borrow().clone();
            if left.get() <= 0 {
                *m.timer.borrow_mut() = None;
                if let Some(d) = d {
                    d.close(); // close response = revert
                }
                return glib::ControlFlow::Break;
            }
            if let Some(d) = d {
                d.set_body(&body(left.get()));
            }
            glib::ControlFlow::Continue
        });
        *self.timer.borrow_mut() = Some(id);
        d.present(Some(&self.win.window));
        *self.dialog.borrow_mut() = Some(d);
    }
}
