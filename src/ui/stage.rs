//! The stage: the screens side by side as they stand, sized by their inches, each on its stand showing its
//! page, with its name and a tag under it. Kiosk Mode and Display Rotation draw their screens with it.
use super::helpers::{clear_box, tag};
use super::page_art::{self, Art};
use super::screen_picture::short_name;
use crate::core::display::MutterState;
use adw::prelude::*;
use gtk::glib;
use std::rc::Rc;

/// One screen on the stage.
pub struct Screen {
    pub connector: String,
    pub art: Art,
    /// Written on the screen's picture
    pub page: Option<String>,
    /// Under the screen, next to its name; empty: no tag
    pub tag: String,
    /// helpers::tag kind
    pub tag_kind: &'static str,
}

/// The inches in a display's name: 27 for "HKC 27\"".
fn diagonal(name: &str) -> Option<f64> {
    let at = name.find('"')?;
    let num: String = name[..at].chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
    num.parse::<f64>().ok().filter(|d| (5.0..=120.0).contains(d))
}

/// Size of a screen as it stands, in inches: its shape from its picture size, its size from the inches in
/// its name (27" next to 16" looks bigger); 24" 16:9 when unknown.
pub fn shape(st: Option<&MutterState>, connector: &str) -> (f64, f64) {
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
pub fn shown(st: &MutterState) -> Vec<String> {
    let mut lms: Vec<_> = st.logical.iter().collect();
    lms.sort_by_key(|lm| (lm.x, lm.y));
    lms.iter().filter_map(|lm| lm.monitors.first().cloned()).collect()
}

/// A screen's short name ("HKC 27\""), or its connector when GNOME does not know it.
pub fn name(st: Option<&MutterState>, connector: &str) -> String {
    st.and_then(|st| st.monitors.iter().find(|m| m.connector == connector)).map_or(connector.to_string(), short_name)
}

/// The stage box: the dark rounded backdrop and the row the screens stand in. Returns (backdrop, row).
pub fn new_stage() -> (gtk::Box, gtk::Box) {
    let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    frame.add_css_class("ks-stage");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 28);
    row.set_halign(gtk::Align::Center);
    row.set_valign(gtk::Align::End);
    row.set_hexpand(true);
    frame.append(&row);
    (frame, row)
}

/// Put `screens` on the stage row; the `selected` one is ringed. Tapping a screen calls `pick` with its connector
/// (after the click, so `pick` may rebuild the stage).
pub fn fill(row: &gtk::Box, st: Option<&MutterState>, screens: &[Screen], selected: &str, pick: Rc<dyn Fn(String)>) {
    clear_box(row);
    const MAX_H: f64 = 150.0;
    const MAX_W: f64 = 500.0;
    let sizes: Vec<(f64, f64)> = screens.iter().map(|s| shape(st, &s.connector)).collect();
    let tallest = sizes.iter().map(|s| s.1).fold(1.0, f64::max);
    let total: f64 = sizes.iter().map(|s| s.0).sum();
    let gaps = 28.0 * screens.len().saturating_sub(1) as f64;
    let scale = (MAX_H / tallest).min((MAX_W - gaps) / total.max(1.0));
    for (s, (w, h)) in screens.iter().zip(sizes) {
        let b = gtk::Button::new();
        b.add_css_class("flat");
        b.add_css_class("ks-mon");
        b.set_valign(gtk::Align::End);
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 8);
        bx.append(&page_art::monitor(s.art, s.page.clone(), (w * scale) as i32, (h * scale) as i32, s.connector == selected));
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        line.set_halign(gtk::Align::Center);
        let n = gtk::Label::new(Some(&name(st, &s.connector)));
        n.add_css_class("heading");
        n.set_ellipsize(gtk::pango::EllipsizeMode::End);
        line.append(&n);
        if !s.tag.is_empty() {
            line.append(&tag(&s.tag, s.tag_kind));
        }
        bx.append(&line);
        b.set_child(Some(&bx));
        let (p, c) = (pick.clone(), s.connector.clone());
        b.connect_clicked(move |_| {
            let (p, c) = (p.clone(), c.clone());
            // picking rebuilds the stage, which removes this button: do it after the click
            glib::idle_add_local_once(move || p(c));
        });
        row.append(&b);
    }
}
