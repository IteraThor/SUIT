//! Reusable UI helpers for the GTK4 / Libadwaita pages: background work, page shell, buttons, clipboard,
//! QR codes, browser launching and small dialog shortcuts.
use crate::core::i18n::tr;
use adw::prelude::*;
use gtk::{gdk, gio, glib};

/// One content width, margin and rhythm for every page, so pages line up when navigating
pub const PAGE_MAX_WIDTH: i32 = 760;
pub const PAGE_TIGHTEN_AT: i32 = 600;
pub const PAGE_SPACING: i32 = 18;

/// Run `f` on a worker thread and hand its result to `done` on the GTK main loop.
pub fn run_async<T, F, D>(f: F, done: D)
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    D: FnOnce(T) + 'static,
{
    glib::spawn_future_local(async move {
        match gio::spawn_blocking(f).await {
            Ok(v) => done(v),
            Err(_) => log::error!("Async background worker panicked"),
        }
    });
}

/// Repeat `f` every `ms` on the main loop while it returns true.
pub fn every<F: FnMut() -> bool + 'static>(ms: u64, mut f: F) -> glib::SourceId {
    glib::timeout_add_local(std::time::Duration::from_millis(ms), move || if f() { glib::ControlFlow::Continue } else { glib::ControlFlow::Break })
}

pub fn once<F: FnOnce() + 'static>(ms: u64, f: F) -> glib::SourceId {
    glib::timeout_add_local_once(std::time::Duration::from_millis(ms), f)
}

/// Scrolling, width-clamped page body shared by all pages: (root, content).
pub fn build_page_shell(max_width: i32) -> (gtk::ScrolledWindow, gtk::Box) {
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .kinetic_scrolling(true)
        .overlay_scrolling(true)
        .vexpand(true)
        .build();
    let clamp = adw::Clamp::builder()
        .maximum_size(max_width)
        .tightening_threshold(PAGE_TIGHTEN_AT)
        .margin_top(12)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();
    scrolled.set_child(Some(&clamp));
    let content = gtk::Box::new(gtk::Orientation::Vertical, PAGE_SPACING);
    clamp.set_child(Some(&content));
    (scrolled, content)
}

pub fn page_shell() -> (gtk::ScrolledWindow, gtk::Box) {
    build_page_shell(PAGE_MAX_WIDTH)
}

pub fn add_classes(w: &impl IsA<gtk::Widget>, classes: &str) {
    for c in classes.split_whitespace() {
        w.add_css_class(c);
    }
}

/// A button with an icon and a (translated) text label.
pub fn icon_button(icon: &str, label: &str, classes: &str, height: i32, touch: bool) -> gtk::Button {
    let btn = gtk::Button::new();
    let bx = gtk::Box::new(gtk::Orientation::Horizontal, if touch { 8 } else { 6 });
    bx.set_halign(gtk::Align::Center);
    bx.set_valign(gtk::Align::Center);
    let img = gtk::Image::from_icon_name(icon);
    img.set_pixel_size(if touch { 18 } else { 16 });
    bx.append(&img);
    bx.append(&gtk::Label::new(Some(&tr(label))));
    btn.set_child(Some(&bx));
    if touch {
        btn.add_css_class("touch-btn");
    }
    add_classes(&btn, classes);
    btn.set_size_request(-1, height);
    btn
}

/// Replace the text of an icon_button.
pub fn set_button_label(btn: &gtk::Button, text: &str) {
    let mut c = btn.child().and_then(|b| b.first_child());
    while let Some(w) = c {
        if let Some(l) = w.downcast_ref::<gtk::Label>() {
            l.set_label(text);
        }
        c = w.next_sibling();
    }
}

pub fn label(text: &str, classes: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    add_classes(&l, classes);
    l
}

pub fn wrap_label(text: &str, classes: &str) -> gtk::Label {
    let l = label(text, classes);
    l.set_wrap(true);
    l.set_xalign(0.0);
    l
}

pub fn esc(s: &str) -> String {
    glib::markup_escape_text(s).to_string()
}

pub fn action_row(title: &str, subtitle: &str) -> adw::ActionRow {
    let r = adw::ActionRow::new();
    r.set_title(&esc(title));
    if !subtitle.is_empty() {
        r.set_subtitle(&esc(subtitle));
    }
    r
}

pub fn group(title: &str, description: &str) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    if !title.is_empty() {
        g.set_title(&esc(title));
    }
    if !description.is_empty() {
        g.set_description(Some(&esc(description)));
    }
    g
}

pub const PILL_CLASSES: [&str; 6] =
    ["status-pill-running", "status-pill-stopped", "status-pill-checking", "status-pill-pending", "status-pill-new", "status-pill-update"];

pub fn set_pill(l: &gtk::Label, text: &str, css: &str) {
    for c in PILL_CLASSES {
        l.remove_css_class(c);
    }
    l.add_css_class(css);
    l.set_label(text);
}

pub fn copy_to_clipboard(text: &str) -> bool {
    match gdk::Display::default() {
        Some(d) => {
            d.clipboard().set_text(text);
            true
        }
        None => false,
    }
}

/// QR code for `url` as a texture (5 px modules, 2 module border).
pub fn generate_qr_texture(url: &str) -> Option<gdk::Texture> {
    let code = qrcode::QrCode::with_error_correction_level(url.as_bytes(), qrcode::EcLevel::M).ok()?;
    let n = code.width();
    let colors = code.to_colors();
    let (box_size, border) = (5usize, 2usize);
    let size = (n + 2 * border) * box_size;
    let mut px = vec![255u8; size * size * 3];
    for y in 0..n {
        for x in 0..n {
            if colors[y * n + x] == qrcode::Color::Dark {
                for dy in 0..box_size {
                    for dx in 0..box_size {
                        let (yy, xx) = ((y + border) * box_size + dy, (x + border) * box_size + dx);
                        let i = (yy * size + xx) * 3;
                        px[i..i + 3].copy_from_slice(&[0, 0, 0]);
                    }
                }
            }
        }
    }
    let bytes = glib::Bytes::from_owned(px);
    Some(gdk::MemoryTexture::new(size as i32, size as i32, gdk::MemoryFormat::R8g8b8, &bytes, size * 3).upcast())
}

/// RGB bytes -> texture.
pub fn rgb_texture(w: i32, h: i32, data: Vec<u8>) -> gdk::Texture {
    let bytes = glib::Bytes::from_owned(data);
    gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8, &bytes, (w * 3) as usize).upcast()
}

/// BGR OpenCV mat -> texture.
pub fn mat_texture(m: &opencv::core::Mat) -> Option<gdk::Texture> {
    let (w, h, d) = crate::core::cvx::to_rgb_bytes(m).ok()?;
    Some(rgb_texture(w, h, d))
}

/// Open a URL in the browser, with Wayland flags for Chromium-based browsers.
pub fn open_browser_url(url: &str) -> bool {
    if url.is_empty() {
        return false;
    }
    use crate::core::util::which;
    let browser = ["chromium-browser", "chromium", "google-chrome", "brave-browser", "firefox"].iter().find_map(|b| which(b));
    if let Some(b) = browser {
        let bs = b.to_string_lossy().to_string();
        let mut cmd = std::process::Command::new(&b);
        if bs.contains("chromium") || bs.contains("chrome") || bs.contains("brave") {
            // Essential for Wayland on Fedora: prevents Ozone platform X11 crash
            cmd.args(["--ozone-platform-hint=auto", "--ozone-platform=wayland"]);
        }
        let uid = unsafe { libc::getuid() };
        if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::path::Path::new(&format!("/run/user/{}/wayland-0", uid)).exists() {
            cmd.env("WAYLAND_DISPLAY", "wayland-0");
        }
        if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
            cmd.env("XDG_RUNTIME_DIR", format!("/run/user/{}", uid));
        }
        use std::os::unix::process::CommandExt;
        cmd.arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0);
        if cmd.spawn().is_ok() {
            return true;
        }
    }
    if gio::AppInfo::launch_default_for_uri(url, gio::AppLaunchContext::NONE).is_ok() {
        return true;
    }
    crate::core::util::spawn(&["xdg-open", url])
}

/// Adw.AlertDialog with responses (id, label); `suggested`/`destructive` get their appearance.
pub fn alert(heading: &str, body: &str, responses: &[(&str, &str)], suggested: Option<&str>, destructive: Option<&str>) -> adw::AlertDialog {
    let d = adw::AlertDialog::new(Some(heading), Some(body));
    for (id, lbl) in responses {
        d.add_response(id, lbl);
    }
    if let Some(s) = suggested {
        d.set_response_appearance(s, adw::ResponseAppearance::Suggested);
        d.set_default_response(Some(s));
    }
    if let Some(s) = destructive {
        d.set_response_appearance(s, adw::ResponseAppearance::Destructive);
    }
    if let Some((first, _)) = responses.first() {
        d.set_close_response(first);
    }
    d
}

/// Show an alert and call `f(response_id)`.
pub fn ask<F: Fn(&str) + 'static>(parent: &impl IsA<gtk::Widget>, d: adw::AlertDialog, f: F) {
    d.connect_response(None, move |_, r| f(r));
    d.present(Some(parent));
}

/// Remove all children of a box-like container.
pub fn clear_box(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

/// Remove all rows a PreferencesGroup was given through `add`, tracked by the caller.
pub fn clear_rows(g: &adw::PreferencesGroup, rows: &mut Vec<gtk::Widget>) {
    for r in rows.drain(..) {
        g.remove(&r);
    }
}

/// Warning card with an icon and wrapped text.
pub fn warning_card(text: &str, compact: bool) -> (gtk::Box, gtk::Label) {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    b.add_css_class("warning-card");
    if compact {
        b.add_css_class("warning-card-compact");
    }
    let img = gtk::Image::from_icon_name("dialog-warning-symbolic");
    img.set_valign(gtk::Align::Start);
    b.append(&img);
    let l = wrap_label(text, "warning-text");
    l.set_hexpand(true);
    b.append(&l);
    (b, l)
}

/// Row suffix that shows either a status badge or an action button (the System page pattern).
#[derive(Clone)]
pub struct BadgeOrButton {
    pub widget: gtk::Box,
    pub badge: gtk::Label,
    pub button: gtk::Button,
}

impl BadgeOrButton {
    pub fn new(icon: &str, label: &str, classes: &str, height: i32) -> BadgeOrButton {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        widget.set_valign(gtk::Align::Center);
        let badge = gtk::Label::new(Some(&tr("Checking...")));
        badge.add_css_class("status-pill-checking");
        badge.set_valign(gtk::Align::Center);
        let button = icon_button(icon, label, classes, height, false);
        widget.append(&badge);
        BadgeOrButton { widget, badge, button }
    }

    pub fn show_badge(&self, text: &str, css: &str) {
        clear_box(&self.widget);
        set_pill(&self.badge, &tr(text), css);
        self.widget.append(&self.badge);
    }

    /// Show the button with a new icon and label.
    pub fn show_button(&self, icon: &str, text: &str) {
        clear_box(&self.widget);
        let bx = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        bx.set_halign(gtk::Align::Center);
        bx.set_valign(gtk::Align::Center);
        bx.append(&gtk::Image::from_icon_name(icon));
        bx.append(&gtk::Label::new(Some(text)));
        self.button.set_child(Some(&bx));
        self.button.remove_css_class("secondary-btn");
        self.button.add_css_class("suggested-action");
        self.button.set_sensitive(true);
        self.widget.append(&self.button);
    }

}

pub fn switch_row(title: &str, subtitle: &str) -> adw::SwitchRow {
    let r = adw::SwitchRow::new();
    r.set_title(&esc(&tr(title)));
    if !subtitle.is_empty() {
        r.set_subtitle(&esc(&tr(subtitle)));
    }
    r
}

/// Clamped header box above a view stack (pinned rows above tabs).
pub fn top_clamp(child: &impl IsA<gtk::Widget>) -> adw::Clamp {
    let c = adw::Clamp::builder().maximum_size(PAGE_MAX_WIDTH).tightening_threshold(PAGE_TIGHTEN_AT).margin_top(12).margin_start(16).margin_end(16).build();
    c.set_child(Some(child));
    c
}

// ---- Kiosk-style building blocks (the ks-* classes in style_gtk.css), shared by Kiosk Mode, AutoGlow 2,
// System Utilities, In-Page Controls and Display Rotation ----

/// A ⋮ button with a menu of (label, action) items. Also returns each item's button, to hide it or to mark it
/// with the "destructive" class.
pub fn more_menu(items: Vec<(String, Box<dyn Fn()>)>) -> (gtk::MenuButton, Vec<gtk::Button>) {
    let btn = gtk::MenuButton::new();
    btn.set_icon_name("view-more-symbolic");
    btn.add_css_class("flat");
    btn.add_css_class("circular");
    btn.set_valign(gtk::Align::Center);
    btn.set_tooltip_text(Some(&tr("More")));
    let bx = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let pop = gtk::Popover::new();
    pop.add_css_class("ks-more");
    let mut buttons = vec![];
    for (text, act) in items {
        let b = gtk::Button::with_label(&text);
        b.add_css_class("flat");
        b.add_css_class("ks-menu-item");
        if let Some(c) = b.child() {
            c.set_halign(gtk::Align::Start);
        }
        let p = pop.clone();
        b.connect_clicked(move |_| {
            p.popdown();
            act();
        });
        bx.append(&b);
        buttons.push(b);
    }
    pop.set_child(Some(&bx));
    btn.set_popover(Some(&pop));
    (btn, buttons)
}

/// A small pill: kind "" (grey), "kiosk" (accent), "ok" (green), "warn" (amber) or "bad" (red).
pub fn tag(text: &str, kind: &str) -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_valign(gtk::Align::Center);
    set_tag(&l, text, kind);
    l
}

pub fn set_tag(l: &gtk::Label, text: &str, kind: &str) {
    l.set_css_classes(&["ks-tag"]);
    if !kind.is_empty() {
        l.add_css_class(kind);
    }
    l.set_label(text);
}

/// A page's one main action, white like the scene that shows in Kiosk Mode. `icon` may be empty.
pub fn light_button(icon: &str, label: &str) -> gtk::Button {
    let b = if icon.is_empty() { gtk::Button::with_label(&tr(label)) } else { icon_button(icon, label, "", -1, true) };
    b.add_css_class("light-btn");
    b.set_valign(gtk::Align::Center);
    b
}

/// A rounded panel, like the tapped screen's panel in Kiosk Mode.
pub fn panel(spacing: i32) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, spacing);
    b.add_css_class("ks-sheet");
    b
}

/// A rounded row tile: round icon, title, a dim line under it, and `end` for its switch, button or check.
pub struct Tile {
    pub root: gtk::Box,
    /// The title's line, for a mark at its end
    pub head: gtk::Box,
    pub title: gtk::Label,
    pub sub: gtk::Label,
    pub end: gtk::Box,
}

pub fn tile(icon: &str, title: &str) -> Tile {
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    root.add_css_class("ks-row");
    let ib = gtk::Box::new(gtk::Orientation::Vertical, 0);
    ib.add_css_class("ks-icon");
    ib.set_valign(gtk::Align::Center);
    let img = gtk::Image::from_icon_name(icon);
    img.set_pixel_size(20);
    img.set_vexpand(true);
    img.set_hexpand(true);
    ib.append(&img);
    // the image fills the round box; don't let that make the whole tile grow
    ib.set_hexpand(false);
    ib.set_vexpand(false);
    root.append(&ib);
    let texts = gtk::Box::new(gtk::Orientation::Vertical, 1);
    texts.set_valign(gtk::Align::Center);
    texts.set_hexpand(true);
    let title = label(title, "heading");
    title.set_xalign(0.0);
    // long titles (German, big text) wrap instead of being cut off
    title.set_wrap(true);
    title.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    // a small natural width, so a tile_grid fits two per line; the labels still use all the room they get
    title.set_max_width_chars(10);
    title.set_hexpand(true);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    head.append(&title);
    texts.append(&head);
    let sub = label("", "caption dim-label");
    sub.set_xalign(0.0);
    sub.set_wrap(true);
    sub.set_lines(2);
    sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
    sub.set_max_width_chars(10);
    sub.set_visible(false);
    texts.append(&sub);
    root.append(&texts);
    let end = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    end.set_valign(gtk::Align::Center);
    root.append(&end);
    Tile { root, head, title, sub, end }
}

impl Tile {
    pub fn set_sub(&self, text: &str) {
        self.sub.set_label(text);
        self.sub.set_visible(!text.is_empty());
    }
}

/// A tile that opens a page: the whole tile is the button, with a chevron at its end.
pub fn nav_tile(icon: &str, title: &str) -> (gtk::Button, Tile) {
    let t = tile(icon, title);
    t.root.remove_css_class("ks-row");
    let chev = gtk::Image::from_icon_name("go-next-symbolic");
    chev.set_opacity(0.5);
    t.end.append(&chev);
    let b = gtk::Button::new();
    b.add_css_class("ks-row");
    b.set_child(Some(&t.root));
    (b, t)
}

/// The green check a finished tile shows.
pub fn check_badge() -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
    b.add_css_class("ks-check");
    b.set_valign(gtk::Align::Center);
    let i = gtk::Image::from_icon_name("object-select-symbolic");
    i.set_vexpand(true);
    b.append(&i);
    b.set_vexpand(false);
    b
}

/// Tiles side by side, two per line where they fit and one per line on a narrow window.
pub fn tile_grid() -> gtk::FlowBox {
    let f = gtk::FlowBox::new();
    f.set_selection_mode(gtk::SelectionMode::None);
    f.set_homogeneous(true);
    f.set_min_children_per_line(1);
    f.set_max_children_per_line(2);
    f.set_column_spacing(10);
    f.set_row_spacing(10);
    f
}

/// Add `w` to a tile_grid; the grid's own child stays out of the focus chain.
pub fn grid_add(f: &gtk::FlowBox, w: &impl IsA<gtk::Widget>) {
    w.set_size_request(280, -1);
    f.append(w);
    if let Some(c) = f.last_child() {
        c.set_focusable(false);
    }
}

/// Inline view switcher with labels for a stack.
pub fn view_switcher(stack: &adw::ViewStack, margin_top: i32) -> adw::InlineViewSwitcher {
    let s = adw::InlineViewSwitcher::new();
    s.set_stack(Some(stack));
    s.set_display_mode(adw::InlineViewSwitcherDisplayMode::Labels);
    s.set_halign(gtk::Align::Center);
    s.set_margin_top(margin_top);
    s
}
