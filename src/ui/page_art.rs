//! Made-up pictures of the pages a kiosk screen shows (a dartboard for Autodarts, a glow for AutoGlow Studio,
//! tiles for the dashboard), and screens showing them: the Kiosk Mode page draws its screens and scenes with these.
use super::screen_picture::{hand, rounded};
use crate::core::kiosk_screens as ks;
use gtk::cairo;
use gtk::prelude::*;
use std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Art {
    Autodarts,
    Board,
    Studio,
    AutoGlow,
    Dash,
    Web,
    /// A normal desktop screen; with the hand for the touchscreen.
    Desk,
    Touch,
}

impl Art {
    pub fn of(url: &str) -> Art {
        match ks::page_label(url).as_str() {
            "AD Follow Board" | "AD Follow Board (TV)" | "AG Club Stats + Board" => Art::Board,
            "Play Autodarts" => Art::Autodarts,
            "AG Studio" => Art::Studio,
            "AG Dashboard" | "AG Club Stats" => Art::Dash,
            "AutoGlow" => Art::AutoGlow,
            _ => Art::Web,
        }
    }
}

fn rgb(cr: &cairo::Context, hex: u32) {
    cr.set_source_rgb(((hex >> 16) & 255) as f64 / 255.0, ((hex >> 8) & 255) as f64 / 255.0, (hex & 255) as f64 / 255.0);
}

/// Centered bold text, shortened with … to fit `max_w`.
fn text(cr: &cairo::Context, t: &str, cx: f64, base: f64, size: f64, max_w: f64) {
    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(size);
    let (mut chars, mut s): (Vec<char>, String) = (t.chars().collect(), t.to_string());
    while chars.len() > 3 && cr.text_extents(&s).is_ok_and(|e| e.width() > max_w) {
        chars.pop();
        s = format!("{}…", chars.iter().collect::<String>().trim_end());
    }
    if let Ok(e) = cr.text_extents(&s) {
        cr.move_to(cx - e.width() / 2.0 - e.x_bearing(), base);
        let _ = cr.show_text(&s);
    }
}

fn dartboard(cr: &cairo::Context, cx: f64, cy: f64, r: f64) {
    rgb(cr, 0x111111);
    cr.arc(cx, cy, r, 0.0, 2.0 * PI);
    let _ = cr.fill();
    let seg = |r0: f64, r1: f64, i: usize, col: u32| {
        let a0 = (i as f64 * 18.0 - 99.0).to_radians();
        let a1 = a0 + 18f64.to_radians();
        rgb(cr, col);
        cr.arc(cx, cy, r1, a0, a1);
        cr.arc_negative(cx, cy, r0, a1, a0);
        cr.close_path();
        let _ = cr.fill();
    };
    for i in 0..20 {
        let even = i % 2 == 0;
        seg(r * 0.1, r * 0.86, i, if even { 0x1c1c1c } else { 0xe8dcc0 });
        seg(r * 0.78, r * 0.86, i, if even { 0xc0392b } else { 0x27ae60 });
        seg(r * 0.47, r * 0.54, i, if even { 0xc0392b } else { 0x27ae60 });
    }
    rgb(cr, 0x27ae60);
    cr.arc(cx, cy, r * 0.1, 0.0, 2.0 * PI);
    let _ = cr.fill();
    rgb(cr, 0xc0392b);
    cr.arc(cx, cy, r * 0.045, 0.0, 2.0 * PI);
    let _ = cr.fill();
}

fn gradient(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, a: u32, b: u32) {
    let g = cairo::LinearGradient::new(x, y, x + w * 0.5, y + h);
    let c = |hex: u32| (((hex >> 16) & 255) as f64 / 255.0, ((hex >> 8) & 255) as f64 / 255.0, (hex & 255) as f64 / 255.0);
    let (ar, ag, ab) = c(a);
    let (br, bg, bb) = c(b);
    g.add_color_stop_rgb(0.0, ar, ag, ab);
    g.add_color_stop_rgb(1.0, br, bg, bb);
    let _ = cr.set_source(&g);
    let _ = cr.paint();
}

/// The picture of a page in (x, y, w, h), corners `r`; `label` written along the bottom.
#[allow(clippy::too_many_arguments)]
pub fn draw(cr: &cairo::Context, art: Art, label: Option<&str>, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let _ = cr.save();
    rounded(cr, x, y, w, h, r);
    cr.clip();
    let small = w.min(h);
    let fs = (h * 0.11).clamp(7.0, 18.0);
    let has_label = label.is_some() && h > 28.0;
    let mid = if has_label { y + h * 0.43 } else { y + h / 2.0 };
    match art {
        Art::Autodarts | Art::Board => {
            let g = cairo::RadialGradient::new(x + w / 2.0, y + h * 0.45, 0.0, x + w / 2.0, y + h * 0.45, w.max(h) * 0.7);
            g.add_color_stop_rgb(0.0, 0.114, 0.169, 0.31);
            g.add_color_stop_rgb(1.0, 0.047, 0.067, 0.141);
            let _ = cr.set_source(&g);
            let _ = cr.paint();
            dartboard(cr, x + w / 2.0, mid, small * if has_label { 0.3 } else { 0.4 });
            if art == Art::Board && small > 20.0 {
                let (bw, bh) = ((small * 0.3).max(22.0), (small * 0.12).max(10.0));
                rgb(cr, 0xe01b24);
                rounded(cr, x + w * 0.06, y + h * 0.08, bw, bh, 3.0);
                let _ = cr.fill();
                cr.set_source_rgb(1.0, 1.0, 1.0);
                text(cr, "LIVE", x + w * 0.06 + bw / 2.0, y + h * 0.08 + bh * 0.78, bh * 0.7, bw);
            }
        }
        Art::Studio | Art::AutoGlow => {
            gradient(cr, x, y, w, h, if art == Art::Studio { 0x3d1a78 } else { 0x1a4a78 }, 0xc64600);
            let b = cairo::RadialGradient::new(x + w / 2.0, y + h / 2.0, 0.0, x + w / 2.0, y + h / 2.0, small * 0.6);
            b.add_color_stop_rgba(0.0, 1.0, 0.72, 0.42, 0.75);
            b.add_color_stop_rgba(1.0, 1.0, 0.72, 0.42, 0.0);
            let _ = cr.set_source(&b);
            let _ = cr.paint();
        }
        Art::Dash => {
            rgb(cr, 0x1b1f27);
            let _ = cr.paint();
            let (px, py) = (w * 0.1, h * 0.12);
            let gap = small * 0.05;
            let rows_h = if has_label { h * 0.6 } else { h - 2.0 * py };
            let (tw, th) = ((w - 2.0 * px - 2.0 * gap) / 3.0, (rows_h - gap) / 2.0);
            for (i, c) in [0x2f3a4c, 0x3584e4, 0x2f3a4c, 0x26a269, 0x2f3a4c, 0x2f3a4c].iter().enumerate() {
                rgb(cr, *c);
                rounded(cr, x + px + (i % 3) as f64 * (tw + gap), y + py + (i / 3) as f64 * (th + gap), tw, th, 3.0);
                let _ = cr.fill();
            }
        }
        Art::Web => {
            gradient(cr, x, y, w, h, 0x34495e, 0x1c2430);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.75);
            let gr = small * if has_label { 0.2 } else { 0.28 };
            cr.set_line_width((gr * 0.1).max(1.2));
            cr.arc(x + w / 2.0, mid, gr, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            cr.save().ok();
            cr.translate(x + w / 2.0, mid);
            cr.scale(0.45, 1.0);
            cr.arc(0.0, 0.0, gr, 0.0, 2.0 * PI);
            cr.restore().ok();
            let _ = cr.stroke();
            cr.move_to(x + w / 2.0 - gr, mid);
            cr.line_to(x + w / 2.0 + gr, mid);
            let _ = cr.stroke();
        }
        Art::Desk | Art::Touch => {
            gradient(cr, x, y, w, h, 0x4a6fa5, 0x2b3f63);
            if art == Art::Touch {
                cr.set_source_rgb(1.0, 1.0, 1.0);
                hand(cr, x + w / 2.0, mid, small * 0.42);
            }
        }
    }
    if let (true, Some(l)) = (has_label, label) {
        cr.set_source_rgb(1.0, 1.0, 1.0);
        let base = if matches!(art, Art::Studio | Art::AutoGlow) { y + h / 2.0 + fs * 0.35 } else { y + h * 0.91 };
        text(cr, l, x + w / 2.0, base, fs, w - 8.0);
    }
    let _ = cr.restore();
}

/// A screen without a stand: a dark frame around the picture.
#[allow(clippy::too_many_arguments)]
pub fn framed(cr: &cairo::Context, art: Art, label: Option<&str>, x: f64, y: f64, w: f64, h: f64) {
    let bezel = (w.min(h) * 0.04).clamp(2.0, 5.0);
    rgb(cr, 0x0b0b0d);
    rounded(cr, x, y, w, h, bezel * 2.5);
    let _ = cr.fill();
    draw(cr, art, label, x + bezel, y + bezel, w - 2.0 * bezel, h - 2.0 * bezel, bezel * 1.6);
}

/// A monitor on its stand showing a page, `w` x `h`; `selected` rings it in the accent colour.
pub fn monitor(art: Art, label: Option<String>, w: i32, h: i32, selected: bool) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_width(w + 16);
    a.set_content_height(h + 16 + 22);
    a.set_draw_func(move |_, cr, _, _| {
        let (x, y, w, h) = (8.0, 8.0, w as f64, h as f64);
        if selected {
            let c = adw::StyleManager::default().accent_color_rgba();
            cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, 1.0);
            cr.set_line_width(3.0);
            rounded(cr, x - 5.0, y - 5.0, w + 10.0, h + 10.0, 15.0);
            let _ = cr.stroke();
        }
        rgb(cr, 0x2c2c30);
        cr.rectangle(x + w / 2.0 - 8.0, y + h, 16.0, 14.0);
        let _ = cr.fill();
        rounded(cr, x + w * 0.3, y + h + 14.0, w * 0.4, 6.0, 3.0);
        let _ = cr.fill();
        framed(cr, art, label.as_deref(), x, y, w, h);
    });
    a
}

/// Screens side by side (size, picture, label), as big as fits in the area, centered.
pub fn screens(items: Vec<((f64, f64), Art, Option<String>)>, w: i32, h: i32) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_width(w);
    a.set_content_height(h);
    a.set_draw_func(move |_, cr, aw, ah| {
        const GAP: f64 = 6.0;
        let total_w: f64 = items.iter().map(|t| t.0 .0).sum();
        let max_h = items.iter().map(|t| t.0 .1).fold(1.0, f64::max);
        let gaps = GAP * items.len().saturating_sub(1) as f64;
        let s = ((aw as f64 - gaps) / total_w.max(1.0)).min(ah as f64 / max_h);
        let mut x = (aw as f64 - total_w * s - gaps) / 2.0;
        for ((sw, sh), art, label) in &items {
            let (w, h) = (sw * s, sh * s);
            framed(cr, *art, label.as_deref(), x, (ah as f64 - h) / 2.0, w, h);
            x += w + GAP;
        }
    });
    a
}

/// A small picture for a page chip.
pub fn chip(art: Art, w: i32, h: i32) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_width(w);
    a.set_content_height(h);
    a.set_valign(gtk::Align::Center);
    a.set_draw_func(move |_, cr, aw, ah| draw(cr, art, None, 0.0, 0.0, aw as f64, ah as f64, 5.0));
    a
}

/// A dartboard in a ring of LEDs, `size` square: glowing orange while `lit`, dark otherwise. The AutoGlow 2 page
/// shows it; call queue_draw after changing `lit`.
pub fn glow_board(size: i32, lit: std::rc::Rc<std::cell::Cell<bool>>) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_width(size);
    a.set_content_height(size);
    a.set_valign(gtk::Align::Center);
    a.set_draw_func(move |_, cr, aw, ah| {
        let (cx, cy) = (aw as f64 / 2.0, ah as f64 / 2.0);
        let r = cx.min(cy) * 0.8;
        if lit.get() {
            // a soft glow: wide faint strokes under narrower ones
            for i in 0..8 {
                cr.set_source_rgba(1.0, 0.6, 0.24, 0.07);
                cr.set_line_width(34.0 - i as f64 * 4.0);
                cr.arc(cx, cy, r, 0.0, 2.0 * PI);
                let _ = cr.stroke();
            }
        }
        for i in 0..48 {
            let t = i as f64 / 48.0 * 2.0 * PI;
            if lit.get() { rgb(cr, 0xffe2bd) } else { rgb(cr, 0x4a4a50) }
            cr.arc(cx + r * t.cos(), cy + r * t.sin(), 2.2, 0.0, 2.0 * PI);
            let _ = cr.fill();
        }
        rgb(cr, 0x0b0b0d);
        cr.arc(cx, cy, r * 0.9, 0.0, 2.0 * PI);
        let _ = cr.fill();
        dartboard(cr, cx, cy, r * 0.8);
    });
    a
}

/// Just a dartboard, `size` square.
pub fn board(size: i32) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_width(size);
    a.set_content_height(size);
    a.set_halign(gtk::Align::Center);
    a.set_valign(gtk::Align::Center);
    a.set_draw_func(|_, cr, w, h| dartboard(cr, w as f64 / 2.0, h as f64 / 2.0, w.min(h) as f64 / 2.0));
    a
}
