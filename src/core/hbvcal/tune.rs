//! Picture tuning against the dartboard itself, the same for every camera model.
//!
//! The board is the test chart: its white, black, red and green fields are found in the picture and every control is
//! searched until they measure the same on every camera, instead of copying numbers from one camera to another
//! (contrast 34 is neutral on an OV2710 and flat on an F2655HD). Searches start from the camera's own defaults and
//! stay near them. In this order:
//!   1. the camera's own auto mode, measured: the picture the result has to beat
//!   2. flicker of the light, end of the output scale (overexposed on purpose)
//!   3. white fields just below that end (exposure, gain only in the dark), black fields to BLACK (contrast),
//!      red and green to MID (gamma), repeated until they agree
//!   4. white balance: fixed gains that make the white fields neutral, where the model has them mapped (models.rs);
//!      otherwise the camera's auto white balance stays on
//!   5. sharpness: as much as possible without dark lines next to the wires
//!   6. a result that is not at least as good as (1) is thrown away for the camera's own look at a fixed exposure
use super::autocal::{percentile, CalError, Log, Session, FLICKER_CV, PREVIEW};
use super::models::{Gain, Model, WbRegs};
use super::settings::Settings;
use opencv::core::{Mat, Point, Scalar, Size, Vector, CV_32F, CV_8U};
use opencv::imgproc;
use opencv::prelude::*;
use serde_json::{json, Value};

/// luma of the black fields: deep, but the darkest parts keep their structure
const BLACK: f64 = 25.0;
/// mean luma of the red and green fields
const MID: f64 = 103.0;
/// brightest channel of the brightest white, as a part of the output scale
const WHITE_PART: f64 = 0.95;
/// the white sisal is slightly warm: blue this much below green
const WARM: f64 = 3.0;
/// the most the white balance may differ from the camera's own (red or blue against green)
const WB_REACH: f64 = 0.06;
/// dark line next to the wires, % of the black to white range
const HALO: f64 = 7.0;

/// Pixels of the board, by field colour (indices into the frame).
pub struct Fields {
    /// false: no red and green rings found; white and black are the brightest and darkest parts of the board area
    pub found: bool,
    pub white: Vec<usize>,
    pub black: Vec<usize>,
    pub red: Vec<usize>,
    pub green: Vec<usize>,
    pub board: Vec<usize>,
    /// border of the white fields, next to the wires
    pub rim: Vec<usize>,
}

fn mask(w: usize, h: usize, f: impl Fn(usize) -> bool) -> opencv::Result<Mat> {
    let mut m = Mat::new_rows_cols_with_default(h as i32, w as i32, CV_8U, Scalar::all(0.0))?;
    for (i, b) in m.data_bytes_mut()?.iter_mut().enumerate() {
        *b = f(i) as u8;
    }
    Ok(m)
}

fn kernel(k: i32) -> opencv::Result<Mat> {
    imgproc::get_structuring_element_def(imgproc::MORPH_RECT, Size::new(k, k))
}

fn erode(m: &Mat, k: i32) -> opencv::Result<Mat> {
    let mut o = Mat::default();
    imgproc::erode_def(m, &mut o, &kernel(k)?)?;
    Ok(o)
}

fn dilate(m: &Mat, k: i32) -> opencv::Result<Mat> {
    let mut o = Mat::default();
    imgproc::dilate_def(m, &mut o, &kernel(k)?)?;
    Ok(o)
}

fn indices(m: &Mat) -> opencv::Result<Vec<usize>> {
    Ok(m.data_bytes()?.iter().enumerate().filter(|(_, &v)| v > 0).map(|(i, _)| i).collect())
}

/// Best split of a luma histogram into dark and bright (Otsu).
fn split(hist: &[usize; 256]) -> usize {
    let total: f64 = hist.iter().sum::<usize>() as f64;
    let sum: f64 = hist.iter().enumerate().map(|(i, &n)| (i * n) as f64).sum();
    let (mut w0, mut s0, mut best) = (0.0, 0.0, (0.0, 127));
    for (i, &n) in hist.iter().enumerate() {
        w0 += n as f64;
        s0 += (i * n) as f64;
        if w0 == 0.0 || w0 == total {
            continue;
        }
        let d = s0 / w0 - (sum - s0) / (total - w0);
        let v = w0 * (total - w0) * d * d;
        if v > best.0 {
            best = (v, i);
        }
    }
    best.1
}

fn median(y: &[u8], idx: &[usize]) -> f64 {
    percentile(&mut idx.iter().map(|&i| y[i] as f32).collect::<Vec<_>>(), 50.0)
}

/// Find the board by its red and green rings, then its white and black fields inside them. None: no board seen.
pub fn find_fields(bgr: &Mat) -> opencv::Result<Option<Fields>> {
    let (w, h) = (bgr.cols() as usize, bgr.rows() as usize);
    // odd kernel sizes, made for 1280 pixels
    let k = |v: f64| ((v * w as f64 / 1280.0).round() as i32).max(3) | 1;
    let (mut hsv, mut gray) = (Mat::default(), Mat::default());
    imgproc::cvt_color_def(bgr, &mut hsv, imgproc::COLOR_BGR2HSV)?;
    imgproc::cvt_color_def(bgr, &mut gray, imgproc::COLOR_BGR2GRAY)?;
    let (hsv, y) = (hsv.data_bytes()?, gray.data_bytes()?);
    let coloured = |i: usize| hsv[3 * i + 1] > 110 && hsv[3 * i + 2] > 60;
    let red = |i: usize| coloured(i) && (hsv[3 * i] < 12 || hsv[3 * i] > 168);
    let green = |i: usize| coloured(i) && (51..95).contains(&hsv[3 * i]);
    let mut rings = Mat::default();
    imgproc::morphology_ex_def(&mask(w, h, |i| red(i) || green(i))?, &mut rings, imgproc::MORPH_OPEN, &kernel(3)?)?;
    let (mut labels, mut stats, mut cents) = (Mat::default(), Mat::default(), Mat::default());
    let n = imgproc::connected_components_with_stats_def(&dilate(&rings, k(25.0))?, &mut labels, &mut stats, &mut cents)?;
    let labels = labels.data_typed::<i32>()?;
    let ring = rings.data_bytes()?;
    // the board is where red and green are together
    let mut count = vec![(0usize, 0usize); n as usize];
    for i in (0..w * h).filter(|&i| ring[i] > 0) {
        let c = &mut count[labels[i] as usize];
        if green(i) { c.1 += 1 } else { c.0 += 1 }
    }
    let Some(best) = (1..n as usize).max_by_key(|&l| count[l].0.min(count[l].1)) else { return Ok(None) };
    let pts: Vector<Point> =
        (0..w * h).filter(|&i| ring[i] > 0 && labels[i] as usize == best).map(|i| Point::new((i % w) as i32, (i / w) as i32)).collect();
    let mut hull = Vector::<Point>::new();
    imgproc::convex_hull_def(&pts, &mut hull)?;
    let mut area = Mat::new_rows_cols_with_default(h as i32, w as i32, CV_8U, Scalar::all(0.0))?;
    imgproc::fill_convex_poly_def(&mut area, &hull, Scalar::all(1.0))?;
    let area = erode(&area, k(9.0))?;
    let a = area.data_bytes()?;
    let mut hist = [0usize; 256];
    for i in (0..w * h).filter(|&i| a[i] > 0 && ring[i] == 0) {
        hist[y[i] as usize] += 1;
    }
    let t = split(&hist) as u8;
    let near = dilate(&rings, k(5.0))?;
    let near = near.data_bytes()?;
    let white = mask(w, h, |i| a[i] > 0 && y[i] > t && hsv[3 * i + 1] < 90)?;
    let black = mask(w, h, |i| a[i] > 0 && y[i] < t && near[i] == 0)?;
    let inner = erode(&white, 9)?;
    let inner = inner.data_bytes()?;
    let f = Fields {
        found: true,
        rim: indices(&erode(&white, 3)?)?.into_iter().filter(|&i| inner[i] == 0).collect(),
        white: indices(&erode(&white, k(9.0))?)?,
        black: indices(&erode(&black, k(9.0))?)?,
        red: indices(&erode(&mask(w, h, |i| a[i] > 0 && red(i))?, k(5.0))?)?,
        green: indices(&erode(&mask(w, h, |i| a[i] > 0 && green(i))?, k(5.0))?)?,
        board: indices(&area)?,
    };
    let part = |v: &Vec<usize>| v.len() as f64 / (w * h) as f64;
    let ok = part(&f.white) > 0.015
        && part(&f.black) > 0.01
        && part(&f.red) > 0.001
        && part(&f.green) > 0.001
        && part(&f.board) > 0.05
        && median(y, &f.white) - median(y, &f.black) > 35.0;
    Ok(ok.then_some(f))
}

/// No rings seen (a board in other colours, a very odd light): the brightest and darkest parts of the board area.
fn fields_by_level(bgr: &Mat, area: &[bool]) -> opencv::Result<Fields> {
    let (w, h) = (bgr.cols() as usize, bgr.rows() as usize);
    let mut gray = Mat::default();
    imgproc::cvt_color_def(bgr, &mut gray, imgproc::COLOR_BGR2GRAY)?;
    let y = gray.data_bytes()?;
    let mut v: Vec<f32> = (0..w * h).filter(|&i| area[i]).map(|i| y[i] as f32).collect();
    let (lo, hi) = (percentile(&mut v, 25.0) as f32, percentile(&mut v, 75.0) as f32);
    let pick = |f: &dyn Fn(f32) -> bool| -> opencv::Result<Vec<usize>> {
        let m = mask(w, h, |i| area[i] && f(y[i] as f32))?;
        let e = indices(&erode(&m, 5)?)?;
        if e.is_empty() { indices(&m) } else { Ok(e) }
    };
    Ok(Fields {
        found: false,
        white: pick(&|v| v >= hi)?,
        black: pick(&|v| v <= lo)?,
        red: vec![],
        green: vec![],
        board: (0..w * h).filter(|&i| area[i]).collect(),
        rim: vec![],
    })
}

/// How the board looks right now (luma 0..255 unless noted).
#[derive(Debug, Clone, Default)]
pub struct Look {
    pub white: f64,
    pub black: f64,
    /// red and green fields
    pub mid: Option<f64>,
    /// brightest channel of the white fields (95th percentile)
    pub top: f64,
    /// white fields, per channel
    pub rgb: [f64; 3],
    /// dark line next to the wires, % of the range
    pub halo: Option<f64>,
    /// frame-to-frame noise in the white and black fields (0 with fewer than 6 frames)
    pub noise: f64,
    /// % of the white fields at the end of the scale
    pub clip: f64,
    /// % of the board without any detail left in the dark
    pub crush: f64,
}

impl Look {
    pub fn range(&self) -> f64 {
        self.white - self.black
    }
    /// distance of the white fields from neutral
    fn tint(&self) -> f64 {
        (self.rgb[0] - self.rgb[1]).abs().max((self.rgb[2] - self.rgb[1] + WARM).abs())
    }
    fn json(&self) -> Value {
        let r = |v: f64| (v * 100.0).round() / 100.0;
        json!({"white": r(self.white), "black": r(self.black), "mid": self.mid.map(r), "top": r(self.top), "noise": r(self.noise),
               "halo": self.halo.map(r), "clip_pct": r(self.clip), "crush_pct": r(self.crush), "rgb": self.rgb.map(r)})
    }
    fn text(&self) -> String {
        format!(
            "white {:.0} black {:.0} range {:.0} colours {:.0} noise {:.2} rim {:.1} % clipped {:.2} % crushed {:.2} % white rgb {:.0}/{:.0}/{:.0}",
            self.white,
            self.black,
            self.range(),
            self.mid.unwrap_or(0.0),
            self.noise,
            self.halo.unwrap_or(0.0),
            self.clip,
            self.crush,
            self.rgb[0],
            self.rgb[1],
            self.rgb[2]
        )
    }
}

/// Why `new` is not at least as good as the camera's own auto mode; empty: it is.
pub fn worse_than(new: &Look, auto: &Look) -> Vec<&'static str> {
    let mut v = Vec::new();
    if new.range() < auto.range() - 6.0 {
        v.push("less contrast");
    }
    if new.clip > auto.clip.max(1.0) {
        v.push("clipped white");
    }
    if new.crush > auto.crush.max(2.0) {
        v.push("crushed black");
    }
    if new.tint() > (auto.tint() + 2.0).max(4.0) {
        v.push("tinted white");
    }
    if new.noise > auto.noise * 1.5 + 0.5 {
        v.push("more noise");
    }
    v
}

fn luma3(p: &[f32]) -> f32 {
    0.114 * p[0] + 0.587 * p[1] + 0.299 * p[2]
}

pub fn look(frames: &[Mat], f: &Fields, end: f64) -> opencv::Result<Look> {
    let px = |i: usize| i * 3;
    let n = frames.len() as f32;
    let total = frames[0].total();
    let mut bgr = vec![0f32; total * 3];
    for m in frames {
        for (a, &b) in bgr.iter_mut().zip(m.data_bytes()?) {
            *a += b as f32;
        }
    }
    bgr.iter_mut().for_each(|v| *v /= n);
    let y: Vec<f32> = (0..total).map(|i| luma3(&bgr[px(i)..px(i) + 3])).collect();
    let med = |idx: &[usize]| percentile(&mut idx.iter().map(|&i| y[i]).collect::<Vec<_>>(), 50.0);
    let channel = |c: usize| percentile(&mut f.white.iter().map(|&i| bgr[px(i) + c]).collect::<Vec<_>>(), 50.0);
    let mut top: Vec<f32> = f.white.iter().map(|&i| bgr[px(i)].max(bgr[px(i) + 1]).max(bgr[px(i) + 2])).collect();
    let share = |n: usize, of: usize| 100.0 * n as f64 / of.max(1) as f64;
    let mut l = Look {
        white: med(&f.white),
        black: med(&f.black),
        mid: (!f.red.is_empty() && !f.green.is_empty()).then(|| (med(&f.red) + med(&f.green)) / 2.0),
        rgb: [channel(2), channel(1), channel(0)],
        clip: share(top.iter().filter(|&&v| v as f64 >= end - 1.0).count(), top.len()),
        crush: share(f.board.iter().filter(|&&i| y[i] <= 3.0).count(), f.board.len()),
        ..Default::default()
    };
    l.top = percentile(&mut top, 95.0);
    if !f.rim.is_empty() {
        let mut src = Mat::new_rows_cols_with_default(frames[0].rows(), frames[0].cols(), CV_32F, Scalar::all(0.0))?;
        src.data_typed_mut::<f32>()?.copy_from_slice(&y);
        let mut blur = Mat::default();
        imgproc::gaussian_blur_def(&src, &mut blur, Size::new(0, 0), 3.0)?;
        let b = blur.data_typed::<f32>()?;
        let mut d: Vec<f32> = f.rim.iter().map(|&i| b[i] - y[i]).collect();
        l.halo = Some(100.0 * percentile(&mut d, 95.0) / l.range().max(1.0));
    }
    if frames.len() >= 6 {
        let mut var = vec![0f32; total];
        for m in frames {
            let d = m.data_bytes()?;
            for &i in f.white.iter().chain(&f.black) {
                let p = [d[px(i)] as f32, d[px(i) + 1] as f32, d[px(i) + 2] as f32];
                var[i] += (luma3(&p) - y[i]).powi(2) / (n - 1.0);
            }
        }
        let mean = |idx: &[usize]| idx.iter().map(|&i| var[i] as f64).sum::<f64>() / idx.len().max(1) as f64;
        l.noise = ((mean(&f.white) + mean(&f.black)) / 2.0).sqrt();
    }
    Ok(l)
}

/// Red and blue of the white fields to aim for, as a part of green: neutral, but at most WB_REACH away from what the
/// camera's auto white balance makes of them. Cream or tan sisal is a colour of the board, not of the light.
pub fn white_aim(auto: [f64; 3]) -> [f64; 2] {
    let g = auto[1].max(1.0);
    [(0, 1.0), (2, 1.0 - WARM / 220.0)].map(|(c, neutral)| {
        let a = auto[c] / g;
        neutral.clamp(a - WB_REACH, a + WB_REACH)
    })
}

/// How far the white is from `aim`, in brightness levels.
fn wb_miss(rgb: [f64; 3], aim: [f64; 2]) -> f64 {
    (rgb[0] - aim[0] * rgb[1]).abs().max((rgb[2] - aim[1] * rgb[1]).abs())
}

/// The next gains (256 = 1x) towards that white, from the measured one.
pub fn next_gains((r, b): (i64, i64), rgb: [f64; 3], aim: [f64; 2]) -> (i64, i64) {
    let step = |g: i64, want: f64, have: f64| ((g as f64 * (want / have.max(1.0)).powf(1.05)).round() as i64).clamp(128, 1023);
    (step(r, aim[0] * rgb[1], rgb[0]), step(b, aim[1] * rgb[1], rgb[2]))
}

/// The gain control after the exposure: raw codes from 1x to the highest.
#[derive(Clone, Copy)]
enum Knob {
    Sensor(u32),
    Uvc,
}

/// Exposure already chosen by the model's own search (OV2710): only the gain matches the white.
pub struct Fixed {
    pub exposure: i64,
    pub sensor: (u32, i64),
    pub flicker: Value,
}

pub struct Tuned {
    pub settings: Settings,
    pub exposure: i64,
    pub gain: Option<i64>,
    pub flicker: Value,
    pub meta: Value,
    /// the white fields stay this far below the target: not enough light
    pub short: Option<(f64, f64)>,
}

pub struct Tuner<'s, 'a> {
    ses: &'s mut Session<'a>,
    log: Log<'a>,
    fields: Fields,
    want: Settings,
    applied: Settings,
    knob: Option<(Knob, i64, i64)>,
    /// raw gain code for 8x, for the measurements that need a bright picture
    boost: i64,
    wb: Option<&'static WbRegs>,
    exp: (i64, i64),
    unit_s: f64,
    step: i64,
    fixed: bool,
    end: f64,
}

const EXPOSURE: &str = "exposure_time_absolute";
const AUTO_WB: &str = "white_balance_automatic";

impl<'s, 'a> Tuner<'s, 'a> {
    pub fn new(ses: &'s mut Session<'a>, log: Log<'a>, model: Option<&'static Model>, hidden: bool, fps: u32, height: u32) -> Result<Self, CalError> {
        let unit_s = model.map(|m| m.exposure_unit(height)).unwrap_or(100e-6);
        let q = ses.cam.query(EXPOSURE)?;
        let shortest = q.min.max(1) as i64;
        let exp = (shortest, ((0.98 / fps as f64 / unit_s).round() as i64).min(q.max as i64).max(shortest));
        let uvc = ses.cam.query("gain").ok().map(|g| (g.min as i64, g.max as i64));
        let at8 = |lo: i64, hi: i64| lo + (hi - lo) * 7 / 15;
        let (knob, boost) = match (model.map(|m| m.gain), uvc) {
            (Some(Gain::Sensor { reg, unity, max }), _) if hidden => (Some((Knob::Sensor(reg), unity, max)), (unity * 8).min(max)),
            (Some(Gain::UvcScaled { unity, per_x }), Some((lo, hi))) => {
                let lo = unity.max(lo);
                (Some((Knob::Uvc, lo, hi)), (lo + (7.0 * per_x) as i64).min(hi))
            }
            (Some(Gain::Uvc), Some((lo, hi))) if hidden => (Some((Knob::Uvc, lo, hi)), hi),
            (_, Some((lo, hi))) => (Some((Knob::Uvc, lo, hi)), at8(lo, hi)),
            (_, None) => (None, 0),
        };
        Ok(Tuner {
            ses,
            log,
            fields: Fields { found: false, white: vec![], black: vec![], red: vec![], green: vec![], board: vec![], rim: vec![] },
            want: Settings::default(),
            applied: Settings::default(),
            knob,
            boost,
            wb: model.filter(|_| hidden).and_then(|m| m.wb.as_ref()),
            exp,
            unit_s,
            step: 1,
            fixed: false,
            end: 255.0,
        })
    }

    fn units(&self, s: f64) -> i64 {
        ((s / self.unit_s).round() as i64).clamp(self.exp.0, self.exp.1)
    }

    /// Set a control for the next picture; cameras without it are left alone.
    fn set(&mut self, name: &str, v: i64) {
        if let Ok(q) = self.ses.cam.query(name) {
            self.want.uvc.insert(name.into(), v.clamp(q.min as i64, q.max as i64));
        }
    }

    fn default_of(&self, name: &str) -> Option<i64> {
        self.ses.cam.query(name).ok().map(|q| q.default as i64)
    }

    fn set_gain(&mut self, code: i64) {
        match self.knob {
            Some((Knob::Sensor(reg), ..)) => {
                self.want.sensor.insert(reg, code);
            }
            Some((Knob::Uvc, ..)) => self.set("gain", code),
            None => {}
        }
    }

    fn gain(&self) -> Option<i64> {
        match self.knob? {
            (Knob::Sensor(reg), ..) => self.want.sensor.get(&reg).copied(),
            (Knob::Uvc, ..) => self.want.uvc.get("gain").copied(),
        }
    }

    /// Write what changed. An exposure write resets the sensor gain, so that goes with it.
    fn apply(&mut self, settle: usize) -> Result<(), CalError> {
        let changed = |k: &str| self.want.uvc.get(k) != self.applied.uvc.get(k);
        let mut d = Settings::default();
        d.uvc.extend(self.want.uvc.iter().filter(|(k, _)| changed(k)).map(|(k, v)| (k.clone(), *v)));
        if self.want.sensor != self.applied.sensor || changed(EXPOSURE) || changed("auto_exposure") {
            d.sensor = self.want.sensor.clone();
        }
        if self.want.isp != self.applied.isp {
            d.isp = self.want.isp.clone();
        }
        self.ses.apply(&d, settle)?;
        self.applied = self.want.clone();
        Ok(())
    }

    /// Frames with the wanted settings. Where the camera only sends broken ones (too big), with more compression.
    fn frames(&mut self, n: usize, settle: usize) -> Result<Vec<Mat>, CalError> {
        loop {
            self.apply(settle)?;
            match self.ses.color(n) {
                Err(CalError::Io(e)) if e.kind() == std::io::ErrorKind::Other && self.ses.coarser(self.log)? => {
                    self.applied = Settings::default(); // a stream start resets sensor and white balance gains
                }
                r => return r,
            }
        }
    }

    /// Measure the board; again if something moved through the picture meanwhile.
    fn look(&mut self, n: usize, settle: usize) -> Result<Look, CalError> {
        let mut settle = settle;
        for attempt in 0.. {
            let fr = self.frames(n, settle)?;
            let white = |m: &Mat| -> opencv::Result<f64> { Ok(look(std::slice::from_ref(m), &self.fields, self.end)?.white) };
            if attempt == 3 || (white(&fr[0])? - white(&fr[n - 1])?).abs() < 8.0 {
                return Ok(look(&fr, &self.fields, self.end)?);
            }
            settle = 15;
        }
        unreachable!()
    }

    /// Set `name` within lo..=hi to where `f` comes closest to the target. A control without effect stays as it is.
    fn search(&mut self, name: &str, (lo, hi): (i64, i64), target: f64, tol: f64, f: fn(&Look) -> Option<f64>) -> Result<(), CalError> {
        let Some(&start) = self.want.uvc.get(name) else { return Ok(()) };
        let mut best = (f64::INFINITY, start);
        let mut at = |t: &mut Self, v: i64| -> Result<Option<f64>, CalError> {
            t.set(name, v);
            let y = f(&t.look(3, 5)?);
            if let Some(y) = y {
                if (y - target).abs() < best.0 {
                    best = ((y - target).abs(), v);
                }
            }
            Ok(y)
        };
        let (mut a, mut b) = (lo, hi);
        if let (Some(ya), Some(yb)) = (at(self, a)?, at(self, b)?) {
            let rising = yb > ya;
            if (yb - ya).abs() < 1.0 {
                best.1 = start;
            } else if (ya.min(yb)..ya.max(yb)).contains(&target) {
                while b - a > 1 {
                    let m = (a + b) / 2;
                    let Some(y) = at(self, m)? else { break };
                    if (y - target).abs() <= tol {
                        break;
                    }
                    if (y <= target) == rising { a = m } else { b = m }
                }
            }
        } else {
            best.1 = start;
        }
        self.set(name, best.1);
        Ok(())
    }

    /// Bring the white fields just below the end of the scale: exposure at gain 1x, gain only where that is not
    /// enough (dark, or steps of the mains period). `near`: start from the current exposure.
    fn match_white(&mut self, near: bool) -> Result<(), CalError> {
        let target = WHITE_PART * self.end;
        let mut gain_too = self.fixed;
        if !self.fixed {
            if let Some((_, lo, _)) = self.knob {
                self.set_gain(lo);
            }
            let st = self.step;
            let (min, max) = ((self.exp.0 + st - 1) / st, (self.exp.1 / st).max(1));
            let min = min.max(1).min(max);
            let (mut lo, mut hi) = (min, max);
            if let (true, Some(&e)) = (near, self.want.uvc.get(EXPOSURE)) {
                (lo, hi) = ((e / st * 7 / 10).clamp(min, max), (e / st * 7 / 5 + 1).clamp(min, max));
            }
            let over = |t: &mut Self, v: i64| -> Result<bool, CalError> {
                t.set(EXPOSURE, v * st);
                Ok(t.look(3, 5)?.top > target)
            };
            if !over(self, hi)? {
                lo = hi;
                hi = max;
                if lo < max && !over(self, max)? {
                    lo = max;
                }
            } else if near && lo > min && over(self, lo)? {
                (lo, hi) = (min, lo);
            }
            if st > 1 && lo == min && over(self, min)? {
                (self.log)("  the light flickers and is too bright for a whole mains period: shorter exposure, the picture may pulse a little");
                self.step = 1;
                return self.match_white(false);
            }
            // hi is too bright, lo is not (or the shortest)
            while hi - lo > (lo / 80).max(1) {
                let m = ((lo as f64 * hi as f64).sqrt().round() as i64).clamp(lo + 1, hi - 1);
                if over(self, m)? { hi = m } else { lo = m }
            }
            self.set(EXPOSURE, lo * st);
            gain_too = lo == max || st > 1;
        }
        if let (true, Some((_, mut lo, mut hi))) = (gain_too, self.knob) {
            while hi - lo > 1 {
                let m = (lo + hi) / 2;
                self.set_gain(m);
                if self.look(3, 5)?.top > target { hi = m } else { lo = m }
            }
            self.set_gain(lo);
        }
        Ok(())
    }

    /// Frame-to-frame brightness at 1 ms, bright enough to see it but not saturated; the exposure step that cancels it.
    fn flicker(&mut self) -> Result<Value, CalError> {
        let one = self.knob.map(|k| k.1).unwrap_or(0);
        self.set(EXPOSURE, self.units(0.001));
        self.set_gain(one);
        let mut code = one;
        while self.look(3, 6)?.white < 90.0 && code < self.boost {
            code = (one + (code - one).max((self.boost - one) / 7) * 2).min(self.boost);
            self.set_gain(code);
        }
        let cv = |t: &mut Self, s: f64, code: i64| -> Result<f64, CalError> {
            t.set(EXPOSURE, t.units(s));
            t.set_gain(code);
            t.apply(6)?;
            let v = t.ses.frame_means(45)?;
            let mu = v.iter().sum::<f64>() / v.len() as f64;
            let sd = (v.iter().map(|x| (x - mu).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
            Ok((sd / mu.max(1e-3) * 10000.0).round() / 10000.0)
        };
        let c = cv(self, 0.001, code)?;
        let mut fl = json!({"flicker_cv_1ms": c, "flicker": c > FLICKER_CV, "step": 1});
        if c > FLICKER_CV {
            let (c50, c60) = (cv(self, 0.01, one)?, cv(self, 1.0 / 120.0, one)?);
            let hz = if c50 <= c60 { 50 } else { 60 };
            fl["cv_10ms"] = json!(c50);
            fl["cv_8ms"] = json!(c60);
            fl["mains_hz"] = json!(hz);
            fl["step"] = json!(self.units(1.0 / (2.0 * hz as f64)));
        }
        Ok(fl)
    }

    /// Fixed gains that bring the white fields to `aim`, starting from what the camera's auto white balance found.
    fn white_balance(&mut self, aim: [f64; 2]) -> Result<bool, CalError> {
        let Some(wb) = self.wb.filter(|_| self.fields.found) else { return Ok(false) };
        self.frames(1, 45)?; // auto white balance settles
        let d = self.ses.xu.mem_read(wb.gains, 6)?;
        let mut g = (d[0] as i64 | (d[1] as i64) << 8, d[4] as i64 | (d[5] as i64) << 8);
        let before = self.want.clone();
        self.set(AUTO_WB, 0);
        let mut best = (f64::INFINITY, g);
        for _ in 0..8 {
            self.want.isp = wb.settings(g.0, g.1);
            let l = self.look(4, 5)?;
            let miss = wb_miss(l.rgb, aim);
            if miss < best.0 {
                best = (miss, g);
            }
            if best.0 < 0.8 {
                break;
            }
            g = next_gains(g, l.rgb, aim);
        }
        if best.0 > 3.0 {
            (self.log)(&format!("  white balance: fixed gains stay {:.1} off the target, auto stays on", best.0));
            self.want = before;
            return Ok(false);
        }
        self.want.isp = wb.settings(best.1 .0, best.1 .1);
        (self.log)(&format!("  white balance fixed: red {:.2}x blue {:.2}x, {:.1} off the target", best.1 .0 as f64 / 256.0, best.1 .1 as f64 / 256.0, best.0));
        Ok(true)
    }

    /// The camera's own picture settings; exposure and white balance automatic.
    fn own_look(&mut self) {
        self.want = Settings::default();
        for n in ["brightness", "contrast", "saturation", "hue", "gamma", "sharpness"] {
            if let Some(d) = self.default_of(n) {
                self.set(n, d);
            }
        }
        self.set("power_line_frequency", 1);
        self.set("backlight_compensation", 0);
        self.set("exposure_dynamic_framerate", 0);
        self.set(AUTO_WB, 1);
        let auto = self.default_of("auto_exposure").filter(|&v| v != 1).unwrap_or(3);
        self.set("auto_exposure", auto);
    }

    /// Find the board in the camera's auto mode, else at a few fixed exposures.
    fn find_board(&mut self) -> Result<(), CalError> {
        let first = self.frames(1, 60)?.remove(0);
        if let Some(f) = find_fields(&first)? {
            self.fields = f;
            return Ok(());
        }
        let auto = self.want.clone();
        self.set("auto_exposure", 1);
        if let Some((_, lo, _)) = self.knob {
            self.set_gain(lo);
        }
        let mut found = None;
        for ms in [2.0, 8.0, 0.5, 30.0] {
            self.set(EXPOSURE, self.units(ms / 1000.0));
            let m = self.frames(1, 20)?.remove(0);
            found = find_fields(&m)?;
            if found.is_some() {
                break;
            }
        }
        self.want = auto;
        self.apply(45)?;
        self.fields = match found {
            Some(f) => f,
            None => {
                (self.log)("  no red and green rings seen: measuring the brightest and darkest parts of the board area");
                fields_by_level(&first, &self.ses.mask)?
            }
        };
        Ok(())
    }

    pub fn run(mut self, model_exposure: impl FnOnce(&mut Session<'a>) -> Result<Option<Fixed>, CalError>) -> Result<Tuned, CalError> {
        let log = self.log;
        let dev = self.ses.device.clone();
        PREVIEW.set(Some(&dev), Some("Looking for the board in the camera's own picture"), None);
        self.own_look();
        self.find_board()?;
        let f = &self.fields;
        if f.found {
            log(&format!("  board found: {} white, {} black, {} red, {} green pixels", f.white.len(), f.black.len(), f.red.len(), f.green.len()));
        }
        let auto = self.look(8, 0)?;
        log(&format!("  camera auto: {}", auto.text()));

        PREVIEW.set(None, Some("Checking the light for flicker (short exposure, grainy on purpose)"), None);
        let fixed = model_exposure(self.ses)?;
        self.applied = Settings::default();
        self.set("auto_exposure", 1);
        let mut fl = match &fixed {
            Some(x) => {
                self.fixed = true;
                self.want.sensor.insert(x.sensor.0, x.sensor.1);
                x.flicker.clone()
            }
            None => self.flicker()?,
        };
        log(&format!("  flicker: {}", fl));
        self.step = fl["step"].as_i64().unwrap_or(1).max(1);

        PREVIEW.set(None, Some("Measuring the sensor limit (overexposed on purpose)"), None);
        self.set(EXPOSURE, self.exp.1);
        self.set_gain(self.boost);
        let end = self.look(3, 8)?.top;
        self.end = if end < 200.0 { 255.0 } else { end }; // below: a dark board, not the end of the scale
        if let Some(x) = &fixed {
            self.set(EXPOSURE, x.exposure);
        }

        PREVIEW.set(None, Some("Searching the exposure"), None);
        let near = |t: &Self, n: &str, a: f64, b: f64| t.default_of(n).map(|d| ((d as f64 * a).round() as i64, (d as f64 * b).round() as i64));
        let (contrast, gamma, sharp) = (near(&self, "contrast", 0.8, 1.2), near(&self, "gamma", 0.5, 1.0), near(&self, "sharpness", 0.4, 0.75));
        if let Some((lo, hi)) = gamma {
            self.set("gamma", (2 * lo + hi) / 3);
        }
        if let Some((lo, hi)) = sharp {
            self.set("sharpness", (lo + hi) / 2);
        }
        self.match_white(false)?;
        PREVIEW.set(None, Some("Tuning contrast and colors on the board"), None);
        for round in 1..=3 {
            let before = self.want.clone();
            // the crushed part counts as darker than it measures
            let black = |l: &Look| Some(l.black - 20.0 * (l.crush - 0.5).max(0.0));
            if let Some(r) = contrast.filter(|r| r.0 < r.1) {
                self.search("contrast", r, BLACK, 1.5, black)?;
                self.match_white(true)?;
            }
            if let Some(r) = gamma.filter(|r| r.0 < r.1) {
                self.search("gamma", r, MID, 1.5, |l| l.mid)?;
                self.match_white(true)?;
            }
            let l = self.look(3, 5)?;
            log(&format!(
                "  round {}: contrast {:?} gamma {:?} exposure {} -> {}",
                round,
                self.want.uvc.get("contrast").copied().unwrap_or(-1),
                self.want.uvc.get("gamma").copied().unwrap_or(-1),
                self.want.uvc.get(EXPOSURE).copied().unwrap_or(-1),
                l.text()
            ));
            let settled = |k: &str| self.want.uvc.get(k) == before.uvc.get(k);
            if (l.black - BLACK).abs() < 2.5 && l.mid.map(|m| (m - MID).abs() < 4.0).unwrap_or(true) || settled("contrast") && settled("gamma") {
                break;
            }
        }
        let wb_fixed = self.white_balance(white_aim(auto.rgb))?;
        if wb_fixed {
            self.match_white(true)?;
        }
        if let Some(r) = sharp.filter(|r| r.0 < r.1) {
            self.search("sharpness", r, HALO, 0.4, |l| l.halo)?;
            self.match_white(true)?;
        }
        let mut fin = self.look(10, 8)?;
        log(&format!("  tuned: {}", fin.text()));
        let worse = worse_than(&fin, &auto);
        if !worse.is_empty() {
            log(&format!("  not better than the camera's own look ({}): keeping that, with a fixed exposure", worse.join(", ")));
            let keep = self.want.clone();
            self.own_look();
            self.set("auto_exposure", 1);
            self.set(EXPOSURE, keep.uvc.get(EXPOSURE).copied().unwrap_or(self.exp.0));
            self.want.sensor = keep.sensor;
            if let Some(&g) = keep.uvc.get("gain") {
                self.set("gain", g);
            }
            self.match_white(true)?;
            fin = self.look(10, 30)?;
            log(&format!("  own look: {}", fin.text()));
        }
        let target = WHITE_PART * self.end;
        fl["step"] = json!(self.step);
        Ok(Tuned {
            exposure: self.want.uvc.get(EXPOSURE).copied().unwrap_or(0),
            gain: self.gain(),
            flicker: fl,
            short: (fin.top < target - 15.0).then_some((fin.top, target)),
            meta: json!({
                "board_found": self.fields.found,
                "auto": auto.json(),
                "tuned": fin.json(),
                "white_balance": if wb_fixed && worse.is_empty() { "fixed" } else { "auto" },
                "own_look": worse,
            }),
            settings: self.want,
        })
    }
}
