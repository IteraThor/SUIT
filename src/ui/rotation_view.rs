//! Display Rotation with Touch Fix, picture first: the screens as they are arranged (tap one to pick it), four
//! poses to turn it, and a hand toggle that ties the touchscreen to it. GNOME then turns and places the touch
//! with that screen in every orientation. A new tie is kept only once confirmed within 15 s; a rotation is
//! confirmed in GNOME's own dialog.
use super::helpers::{page_shell, run_async};
use super::screen_picture::{draw_screen, hit, layout_rects, short_name, Mark};
use super::{Page, Win};
use crate::core::display::{self, MutterState, Touchscreen};
use crate::core::i18n::{tr, trf};
use adw::prelude::*;
use gtk::{cairo, gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The displays, and each touchscreen with the display GNOME keeps it on (None: automatic).
type Snapshot = (Option<MutterState>, Vec<(Touchscreen, Option<Vec<String>>)>);

fn snapshot() -> Snapshot {
    display::migrate_legacy();
    let st = display::get_current_mutter_state(1);
    if let Some(st) = &st {
        display::tie_lone_display(st);
    }
    let touches = display::get_touchscreens().into_iter().map(|t| {
        let out = display::touch_output(&t.id);
        (t, out)
    });
    (st, touches.collect())
}

/// Connector of the display each touchscreen is tied to (None: automatic or unplugged).
fn tied(st: &MutterState, touches: &[(Touchscreen, Option<Vec<String>>)]) -> Vec<Option<String>> {
    touches.iter().map(|(_, o)| o.as_deref().and_then(|o| display::tied_monitor(o, &st.monitors)).map(|m| m.connector.clone())).collect()
}

/// A numbered step: badge and title, a short dim line under them, then its content.
struct Step {
    bx: gtk::Box,
    title: gtk::Label,
    sub: gtk::Label,
}

fn step(n: u32, title: &str, sub: &str) -> Step {
    let bx = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let badge = gtk::Label::new(Some(&n.to_string()));
    badge.add_css_class("step-badge");
    badge.set_valign(gtk::Align::Center);
    row.append(&badge);
    let t = gtk::Label::new(Some(title));
    t.set_xalign(0.0);
    t.set_hexpand(true);
    t.add_css_class("title-4");
    row.append(&t);
    bx.append(&row);
    let s = super::helpers::wrap_label(sub, "dim-label");
    s.set_xalign(0.0);
    bx.append(&s);
    Step { bx, title: t, sub: s }
}


pub struct RotationView {
    nav: adw::NavigationPage,
    win: Win,
    pick_title: gtk::Label,
    pick_sub: gtk::Label,
    picture: gtk::DrawingArea,
    info: gtk::Label,
    touch_sub: gtk::Label,
    poses: gtk::Box,
    pose_buttons: RefCell<Vec<gtk::Button>>,
    touch_box: gtk::Box,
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
        // 1: the screens as arranged, the picked one named under them
        let s1 = step(1, &tr("Pick a screen"), &tr("Tap the screen you want to change."));
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 6);
        frame.add_css_class("tile-card");
        let picture = gtk::DrawingArea::new();
        picture.set_content_height(120);
        picture.set_hexpand(true);
        picture.set_cursor_from_name(Some("pointer"));
        frame.append(&picture);
        let info = gtk::Label::new(None);
        info.add_css_class("dim-label");
        frame.append(&info);
        s1.bx.append(&frame);
        main.append(&s1.bx);
        // 2: the poses
        let s2 = step(2, &tr("Turn it"), &tr("Tap the picture that stands like your screen. GNOME asks to keep it."));
        let poses = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        poses.set_homogeneous(true);
        s2.bx.append(&poses);
        main.append(&s2.bx);
        // 3: the hand toggle
        let s3 = step(3, &tr("Touch"), "");
        let touch_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
        s3.bx.append(&touch_box);
        main.append(&s3.bx);
        // a small way out to GNOME's own settings (resolution, arrangement)
        let more = super::helpers::icon_button("preferences-desktop-display-symbolic", "Open GNOME Display Settings", "flat", -1, false);
        more.set_halign(gtk::Align::Center);
        more.connect_clicked(|_| {
            display::open_display_settings();
        });
        main.append(&more);
        let me = Rc::new(RotationView {
            nav,
            win,
            pick_title: s1.title,
            pick_sub: s1.sub,
            picture,
            info,
            touch_sub: s3.sub,
            poses,
            pose_buttons: RefCell::new(vec![]),
            touch_box,
            data: RefCell::new((None, vec![])),
            selected: RefCell::new(String::new()),
            dialog: RefCell::new(None),
            timer: RefCell::new(None),
            watch: RefCell::new(None),
        });
        let w = Rc::downgrade(&me);
        me.picture.set_draw_func(move |a, cr, aw, ah| {
            if let Some(m) = w.upgrade() {
                m.draw_picture(a, cr, aw as f64, ah as f64);
            }
        });
        let click = gtk::GestureClick::new();
        let w = Rc::downgrade(&me);
        click.connect_released(move |g, _, x, y| {
            let Some(m) = w.upgrade() else { return };
            let hit = {
                let data = m.data.borrow();
                let Some(st) = &data.0 else { return };
                let (aw, ah) = (g.widget().map_or(0, |a| a.width()) as f64, g.widget().map_or(0, |a| a.height()) as f64);
                hit(st, aw, ah, x, y)
            };
            if let Some(c) = hit {
                *m.selected.borrow_mut() = c;
                m.update_controls();
            }
        });
        me.picture.add_controller(click);
        for (r, tip) in [(0u32, "0° Normal"), (1, "90° Right"), (2, "180° Inverted"), (3, "270° Left")] {
            let b = gtk::Button::new();
            b.add_css_class("touch-btn");
            b.set_tooltip_text(Some(&tr(tip)));
            let a = gtk::DrawingArea::new();
            a.set_content_width(84);
            a.set_content_height(76);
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
            let inner = gtk::Box::new(gtk::Orientation::Vertical, 2);
            inner.append(&a);
            let l = gtk::Label::new(Some(&tr(tip)));
            l.add_css_class("caption");
            inner.append(&l);
            b.set_child(Some(&inner));
            let w = Rc::downgrade(&me);
            b.connect_clicked(move |_| {
                if let Some(m) = w.upgrade() {
                    m.rotate(r);
                }
            });
            me.poses.append(&b);
            me.pose_buttons.borrow_mut().push(b);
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

    /// Pose buttons, hand toggles and the picture for the picked screen.
    fn update_controls(self: &Rc<Self>) {
        self.picture.queue_draw();
        super::helpers::clear_box(&self.touch_box);
        let data = self.data.borrow();
        let sel = self.selected.borrow().clone();
        let Some(st) = &data.0 else {
            self.pick_sub.set_label(&tr("No monitors detected via GNOME Mutter"));
            self.poses.set_sensitive(false);
            return;
        };
        let several_screens = st.logical.len() > 1;
        self.pick_title.set_label(&tr(if several_screens { "Pick a screen" } else { "Your screen" }));
        self.pick_sub.set_label(&tr("Tap the screen you want to change."));
        self.pick_sub.set_visible(several_screens);
        let mon = st.monitors.iter().find(|m| m.connector == sel);
        self.info.set_label(&mon.map_or(String::new(), |m| match &m.current {
            Some(c) => format!("{} · {} · {}×{}", short_name(m), m.connector, c.w, c.h),
            None => format!("{} · {}", short_name(m), m.connector),
        }));
        let trans = st.logical.iter().find(|lm| lm.monitors.first() == Some(&sel)).map(|lm| lm.trans);
        self.poses.set_sensitive(trans.is_some());
        for (r, b) in self.pose_buttons.borrow().iter().enumerate() {
            if trans == Some(r as u32) {
                b.add_css_class("suggested-action");
            } else {
                b.remove_css_class("suggested-action");
            }
        }
        let ties = tied(st, &data.1);
        let several = data.1.len() > 1;
        self.touch_sub.set_label(&match ties.first() {
            None => tr("No touchscreen found. Rotation works without one."),
            Some(_) if several => tr("Tap each touchscreen that sits on this screen."),
            Some(Some(c)) if *c == sel => tr("Touch follows this screen, whichever way it stands."),
            Some(Some(c)) => {
                let name = st.monitors.iter().find(|m| &m.connector == c).map(short_name).unwrap_or_else(|| c.clone());
                trf("Touch is on {screen} now. Tap to move it here.", &[("screen", &name)])
            }
            Some(None) => tr("Touch is not tied to a screen yet, so it may not turn along."),
        });
        for ((t, out), on) in data.1.iter().zip(ties) {
            let here = on.as_deref() == Some(sel.as_str());
            let b = gtk::ToggleButton::new();
            b.add_css_class("touch-btn");
            b.set_size_request(-1, 56);
            if here {
                b.add_css_class("suggested-action");
            }
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            row.set_halign(gtk::Align::Center);
            let i = gtk::Image::from_icon_name("touch-hand-symbolic");
            i.set_pixel_size(28);
            row.append(&i);
            let text = if several { t.name.clone() } else { tr("Touch on this screen") };
            row.append(&gtk::Label::new(Some(&text)));
            if here {
                row.append(&gtk::Image::from_icon_name("object-select-symbolic"));
            }
            b.set_child(Some(&row));
            b.set_active(here);
            let to = if here { None } else { st.monitors.iter().find(|m| m.connector == sel).map(display::output_of) };
            let (m, id, prev) = (self.clone(), t.id.clone(), out.clone());
            b.connect_toggled(move |_| m.tie(id.clone(), prev.clone(), to.clone()));
            self.touch_box.append(&b);
        }
    }

    fn draw_picture(&self, a: &gtk::DrawingArea, cr: &cairo::Context, aw: f64, ah: f64) {
        let data = self.data.borrow();
        let Some(st) = &data.0 else { return };
        let ties = tied(st, &data.1);
        let (fg, accent) = (a.color(), adw::StyleManager::default().accent_color_rgba());
        let sel = self.selected.borrow();
        for (c, name, r, trans) in layout_rects(st, aw, ah) {
            let lit = c == *sel;
            let mark = if ties.contains(&Some(c.clone())) { Mark::Hand } else { Mark::Picture };
            draw_screen(cr, r, trans, if lit { &accent } else { &fg }, lit, false, mark, Some(&name));
        }
    }

    fn rotate(self: &Rc<Self>, rotation: u32) {
        let connector = self.selected.borrow().clone();
        let current = self.data.borrow().0.as_ref().and_then(|st| st.logical.iter().find(|lm| lm.monitors.first() == Some(&connector)).map(|lm| lm.trans));
        if current.is_none() || current == Some(rotation) {
            return;
        }
        let m = self.clone();
        run_async(
            move || display::rotate(&connector, rotation),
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
