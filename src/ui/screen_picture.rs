//! Screens drawn as little monitors: the rotation page's poses and the Kiosk Mode cards.
use gtk::{cairo, gdk};
use std::f64::consts::{FRAC_PI_2, PI};

pub use crate::core::kiosk_screens::short_name;

pub fn rgba(cr: &cairo::Context, c: &gdk::RGBA, a: f64) {
    cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64 * a);
}

pub fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}

/// The pointing hand of the touch icon (assets/icons/touch-hand-symbolic.svg), `size` px tall around (cx, cy).
pub fn hand(cr: &cairo::Context, cx: f64, cy: f64, size: f64) {
    let _ = cr.save();
    cr.translate(cx, cy);
    cr.scale(size / 16.0, size / 16.0);
    cr.translate(-15.75, -13.0);
    cr.move_to(14.5, 5.0);
    cr.curve_to(13.67, 5.0, 13.0, 5.67, 13.0, 6.5);
    cr.line_to(13.0, 14.0);
    cr.line_to(11.5, 14.0);
    cr.curve_to(10.67, 14.0, 10.0, 14.67, 10.0, 15.5);
    cr.curve_to(10.0, 16.33, 10.67, 17.0, 11.5, 17.0);
    cr.line_to(13.0, 17.0);
    cr.line_to(13.0, 18.0);
    cr.curve_to(13.0, 19.66, 14.34, 21.0, 16.0, 21.0);
    cr.line_to(18.5, 21.0);
    cr.curve_to(20.16, 21.0, 21.5, 19.66, 21.5, 18.0);
    cr.line_to(21.5, 14.5);
    cr.curve_to(21.5, 13.12, 20.38, 12.0, 19.0, 12.0);
    cr.line_to(16.0, 12.0);
    cr.line_to(16.0, 6.5);
    cr.curve_to(16.0, 5.67, 15.33, 5.0, 14.5, 5.0);
    cr.close_path();
    let _ = cr.fill();
    let _ = cr.restore();
}

/// What a screen in the picture shows: a landscape (a plain screen), the hand (the touchscreen) or the
/// play mark (a kiosk screen).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Picture,
    Hand,
    Kiosk,
}

/// The play mark of a kiosk screen: a ring with a triangle, `size` px wide around (cx, cy).
pub fn play(cr: &cairo::Context, cx: f64, cy: f64, size: f64) {
    let r = size / 2.0;
    cr.set_line_width((size * 0.09).max(1.5));
    cr.arc(cx, cy, r * 0.9, 0.0, 2.0 * PI);
    let _ = cr.stroke();
    cr.move_to(cx - r * 0.28, cy - r * 0.42);
    cr.line_to(cx + r * 0.45, cy);
    cr.line_to(cx - r * 0.28, cy + r * 0.42);
    cr.close_path();
    let _ = cr.fill();
}

/// A screen standing as transform `trans` puts it: its thick bottom edge (and foot) turns with it, the picture
/// on it stays upright. `label` is written on the screen; `mark` is what it shows above the label.
#[allow(clippy::too_many_arguments)]
pub fn draw_screen(cr: &cairo::Context, [x, y, w, h]: [f64; 4], trans: u32, col: &gdk::RGBA, lit: bool, foot: bool, mark: Mark, label: Option<&str>) {
    let side = trans % 4; // where the physical bottom is: 0 below, 1 left (turned right), 2 above, 3 right
    let line = (w.min(h) * 0.05).clamp(1.5, 3.0);
    let chin = (w.min(h) * 0.12).clamp(3.0, 12.0);
    // body, chin and foot in a frame where down is the physical bottom
    let _ = cr.save();
    cr.translate(x + w / 2.0, y + h / 2.0);
    cr.rotate(side as f64 * FRAC_PI_2);
    let (fw, fh) = if side % 2 == 1 { (h, w) } else { (w, h) };
    rounded(cr, -fw / 2.0, -fh / 2.0, fw, fh, line * 2.5);
    rgba(cr, col, if lit { 0.22 } else { 0.07 });
    let _ = cr.fill_preserve();
    rgba(cr, col, 0.9);
    cr.set_line_width(line);
    let _ = cr.stroke();
    rounded(cr, -fw / 2.0, fh / 2.0 - chin, fw, chin, line * 2.0);
    let _ = cr.fill();
    if foot {
        cr.rectangle(-fw * 0.06, fh / 2.0, fw * 0.12, fh * 0.12);
        let _ = cr.fill();
        rounded(cr, -fw * 0.22, fh / 2.0 + fh * 0.12, fw * 0.44, line * 1.8, line);
        let _ = cr.fill();
    }
    let _ = cr.restore();
    // the picture area, upright
    let [ix, iy, iw, ih] = match side {
        0 => [x, y, w, h - chin],
        1 => [x + chin, y, w - chin, h],
        2 => [x, y + chin, w, h - chin],
        _ => [x, y, w - chin, h],
    };
    let label_h = if label.is_some() { 18.0 } else { 0.0 };
    let ph = ih - label_h;
    if mark == Mark::Hand {
        rgba(cr, col, 1.0);
        hand(cr, ix + iw / 2.0, iy + ph / 2.0 + 2.0, (iw.min(ph) * 0.6).min(64.0));
    } else if mark == Mark::Kiosk {
        rgba(cr, col, 1.0);
        play(cr, ix + iw / 2.0, iy + ph / 2.0 + 2.0, (iw.min(ph) * 0.55).min(56.0));
    } else {
        rgba(cr, col, 0.45);
        let (px, py, pw, phh) = (ix + iw * 0.18, iy + ph * 0.22, iw * 0.64, ph * 0.6);
        cr.arc(px + pw * 0.8, py + phh * 0.2, pw.min(phh) * 0.13, 0.0, 2.0 * PI);
        let _ = cr.fill();
        cr.move_to(px, py + phh);
        cr.line_to(px + pw * 0.35, py + phh * 0.35);
        cr.line_to(px + pw * 0.6, py + phh * 0.75);
        cr.line_to(px + pw * 0.75, py + phh * 0.55);
        cr.line_to(px + pw, py + phh);
        cr.close_path();
        let _ = cr.fill();
    }
    if let Some(l) = label {
        cr.select_font_face("Sans", cairo::FontSlant::Normal, if lit { cairo::FontWeight::Bold } else { cairo::FontWeight::Normal });
        cr.set_font_size(12.0);
        // shorten with … until it fits on the screen
        let (mut chars, mut text): (Vec<char>, String) = (l.chars().collect(), l.to_string());
        while chars.len() > 3 && cr.text_extents(&text).map_or(false, |e| e.width() > iw - 10.0) {
            chars.pop();
            text = format!("{}…", chars.iter().collect::<String>().trim_end());
        }
        if let Ok(e) = cr.text_extents(&text) {
            rgba(cr, col, if lit { 1.0 } else { 0.8 });
            cr.move_to(ix + (iw - e.width()) / 2.0 - e.x_bearing(), iy + ih - 7.0);
            let _ = cr.show_text(&text);
        }
    }
}
