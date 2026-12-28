//! Widgets dibujados con Cairo: ecualizador, gráfica, clima y puntos de privacidad.

use crate::ui::style::H;
use crate::ui::widgets::{dots_centers, dots_size, resample};
use gtk::cairo::{Context, LineCap, LinearGradient, Operator};
use gtk::prelude::*;
use gtk::{DrawingArea, TickCallbackId};
use std::cell::{Cell, RefCell};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
use std::rc::Rc;
use std::time::Instant;

const GREEN: (f64, f64, f64) = (0.19, 0.82, 0.35);

/// De dónde salen los niveles en cada cuadro; `None` si no se están midiendo.
type LevelSource = Rc<RefCell<Box<dyn Fn() -> Option<Vec<f64>>>>>;

/// Barras en espejo que siguen el sonido; el tick solo vive mientras suena.
pub struct Spectrum {
    pub area: DrawingArea,
    source: LevelSource,
    color: Rc<RefCell<(f64, f64, f64)>>,
    playing: Rc<Cell<bool>>,
    tick: RefCell<Option<TickCallbackId>>,
}

impl Default for Spectrum {
    fn default() -> Self {
        Self::new(H)
    }
}

impl Spectrum {
    pub fn new(h: i32) -> Self {
        let area = DrawingArea::new();
        area.set_hexpand(true);
        area.set_size_request(-1, h);
        let source: LevelSource = Rc::new(RefCell::new(Box::new(|| None)));
        let color = Rc::new(RefCell::new(GREEN));
        let playing = Rc::new(Cell::new(false));
        let shown = Rc::new(RefCell::new(Vec::<f64>::new()));
        let born = Instant::now();
        let ls = source.clone();
        let cs = color.clone();
        let ps = playing.clone();
        let ss = shown.clone();
        area.connect_draw(move |w, cr| {
            let (ww, hh) = (w.allocated_width() as f64, w.allocated_height() as f64);
            const BW: usize = 4;
            const GAP: usize = 3;
            let side = ((ww / 2.0 + GAP as f64) / (BW + GAP) as f64) as usize;
            let side = side.max(2);
            if ss.borrow().len() != side {
                *ss.borrow_mut() = vec![0.0; side];
            }
            let t = born.elapsed().as_secs_f64();
            let real = if ps.get() {
                (ls.borrow())().map(|v| resample(&v, side))
            } else {
                None
            };
            for j in 0..side {
                let tgt = match &real {
                    Some(v) => {
                        v[j] * (0.82 + 0.18 * (t * (5.0 + j as f64 * 0.7) + j as f64 * 1.9).sin())
                    }
                    None if ps.get() => 0.25 + 0.2 * (t * (3.0 + j as f64 * 0.4) + j as f64).sin(),
                    None => 0.0,
                };
                let cur = ss.borrow()[j];
                let k = if tgt > cur { 0.5 } else { 0.15 };
                ss.borrow_mut()[j] = cur + (tgt - cur) * k;
            }
            let (r, g, b) = *cs.borrow();
            let cx = ww / 2.0;
            let cy = hh / 2.0;
            for (j, v) in ss.borrow().iter().enumerate() {
                let bar_h = 3.0 + (hh - 3.0) * v.clamp(0.0, 1.0);
                let alpha = 1.0 - 0.55 * j as f64 / (side - 1).max(1) as f64;
                for sgn in [1.0_f64, -1.0] {
                    let x = cx + sgn * (GAP as f64 / 2.0 + j as f64 * (BW + GAP) as f64)
                        - if sgn < 0.0 { BW as f64 } else { 0.0 };
                    if x < 0.0 || x + BW as f64 > ww {
                        continue;
                    }
                    let grad = LinearGradient::new(0.0, cy - bar_h / 2.0, 0.0, cy + bar_h / 2.0);
                    grad.add_color_stop_rgba(
                        0.0,
                        (r + 0.25).min(1.0),
                        (g + 0.25).min(1.0),
                        (b + 0.25).min(1.0),
                        alpha,
                    );
                    grad.add_color_stop_rgba(0.5, r, g, b, alpha);
                    grad.add_color_stop_rgba(1.0, r * 0.6, g * 0.6, b * 0.6, alpha * 0.8);
                    let _ = cr.set_source(&grad);
                    let (rad, top) = (BW as f64 / 2.0, cy - bar_h / 2.0);
                    cr.new_sub_path();
                    cr.arc(x + rad, top + rad, rad, PI, 0.0);
                    cr.arc(x + rad, top + bar_h - rad, rad, 0.0, PI);
                    cr.close_path();
                    let _ = cr.fill();
                }
            }
            gtk::glib::Propagation::Proceed
        });
        Self {
            area,
            source,
            color,
            playing,
            tick: RefCell::new(None),
        }
    }

    pub fn set_source(&self, f: impl Fn() -> Option<Vec<f64>> + 'static) {
        *self.source.borrow_mut() = Box::new(f);
    }

    pub fn set_color(&self, color: (f64, f64, f64)) {
        *self.color.borrow_mut() = color;
    }

    /// Arranca/para el tick; parado no consume frames.
    pub fn set_playing(&self, on: bool) {
        if self.playing.get() == on {
            return;
        }
        self.playing.set(on);
        if on && self.tick.borrow().is_none() {
            let w = self.area.clone();
            *self.tick.borrow_mut() = Some(self.area.add_tick_callback(move |_, _| {
                w.queue_draw();
                gtk::glib::ControlFlow::Continue
            }));
        } else if !on {
            if let Some(id) = self.tick.borrow_mut().take() {
                id.remove();
            }
            self.area.queue_draw();
        }
    }
}

/// Gráfica pequeña de una serie (línea con relleno).
pub struct Spark {
    pub area: DrawingArea,
    values: Rc<RefCell<Vec<f64>>>,
    lo: Rc<Cell<f64>>,
    hi: Rc<Cell<f64>>,
}

impl Spark {
    pub fn new(color: (f64, f64, f64), lo: f64, hi: f64, h: i32) -> Self {
        let area = DrawingArea::new();
        area.set_size_request(-1, h);
        let values: Rc<RefCell<Vec<f64>>> = Rc::new(RefCell::new(Vec::new()));
        let low = Rc::new(Cell::new(lo));
        let high = Rc::new(Cell::new(hi));
        let vs = values.clone();
        let l = low.clone();
        let h2 = high.clone();
        area.connect_draw(move |w, cr| {
            let (ww, hh) = (w.allocated_width() as f64, w.allocated_height() as f64);
            let v = vs.borrow();
            if v.len() < 2 {
                return gtk::glib::Propagation::Proceed;
            }
            let span = (h2.get() - l.get()).max(1e-6);
            let step = ww / (v.len() - 1) as f64;
            let pts: Vec<(f64, f64)> = v
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    (
                        i as f64 * step,
                        hh - 1.0 - (x.clamp(l.get(), h2.get()) - l.get()) / span * (hh - 2.0),
                    )
                })
                .collect();
            cr.move_to(0.0, hh);
            for (x, y) in &pts {
                cr.line_to(*x, *y);
            }
            cr.line_to(ww, hh);
            cr.close_path();
            cr.set_source_rgba(color.0, color.1, color.2, 0.22);
            let _ = cr.fill();
            for (i, (x, y)) in pts.iter().enumerate() {
                if i == 0 {
                    cr.move_to(*x, *y);
                } else {
                    cr.line_to(*x, *y);
                }
            }
            cr.set_source_rgb(color.0, color.1, color.2);
            cr.set_line_width(1.6);
            let _ = cr.stroke();
            gtk::glib::Propagation::Proceed
        });
        Self {
            area,
            values,
            lo: low,
            hi: high,
        }
    }

    pub fn set_values(&self, values: Vec<f64>, lo: Option<f64>, hi: Option<f64>) {
        if let Some(lo) = lo {
            self.lo.set(lo);
        }
        if let Some(hi) = hi {
            self.hi.set(hi);
        }
        *self.values.borrow_mut() = values;
        self.area.queue_draw();
    }
}

/// Puntos verde/naranja/azul de cámara, micrófono y novedades sin leer.
pub struct PrivacyDots {
    pub area: DrawingArea,
    cam: Rc<Cell<bool>>,
    mic: Rc<Cell<bool>>,
    dev: Rc<Cell<bool>>,
}

impl PrivacyDots {
    pub fn new() -> Self {
        let area = DrawingArea::new();
        area.set_valign(gtk::Align::Center);
        area.set_halign(gtk::Align::Center);
        let cam = Rc::new(Cell::new(false));
        let mic = Rc::new(Cell::new(false));
        let dev = Rc::new(Cell::new(false));
        let c = cam.clone();
        let m = mic.clone();
        let d = dev.clone();
        area.connect_draw(move |w, cr| {
            let states = [
                (c.get(), (0.19, 0.82, 0.35)),
                (m.get(), (1.0, 0.62, 0.04)),
                (d.get(), (0.04, 0.52, 1.0)),
            ];
            let centers = dots_centers(
                states.iter().filter(|(on, _)| *on).count(),
                w.allocated_width() as f64,
            );
            for ((_, rgb), x) in states.iter().filter(|(on, _)| *on).zip(centers) {
                cr.set_source_rgb(rgb.0, rgb.1, rgb.2);
                cr.arc(
                    x,
                    w.allocated_height() as f64 / 2.0,
                    4.0,
                    0.0,
                    std::f64::consts::TAU,
                );
                let _ = cr.fill();
            }
            gtk::glib::Propagation::Proceed
        });
        Self {
            area,
            cam,
            mic,
            dev,
        }
    }

    pub fn count(&self) -> usize {
        usize::from(self.cam.get()) + usize::from(self.mic.get()) + usize::from(self.dev.get())
    }

    pub fn set_state(&self, cam: bool, mic: bool, dev: bool) {
        if (self.cam.get(), self.mic.get(), self.dev.get()) == (cam, mic, dev) {
            return;
        }
        self.cam.set(cam);
        self.mic.set(mic);
        self.dev.set(dev);
        let (w, h) = dots_size(self.count());
        self.area.set_size_request(w, h);
        self.area.queue_draw();
    }
}

impl Default for PrivacyDots {
    fn default() -> Self {
        Self::new()
    }
}

type C3 = (f64, f64, f64);
const SUN: C3 = (1.0, 0.84, 0.04);
const GREY: C3 = (0.64, 0.64, 0.68);
const DARK: C3 = (0.42, 0.42, 0.46);
const DROP: C3 = (0.39, 0.82, 1.0);

/// Icono del clima dibujado (sol, luna, nubes, lluvia, tormenta, nieve, niebla), espejo de
/// `ui/widgets/weather_icon.py`. `t` son segundos si está animado y 0 si no.
fn draw_weather(cr: &Context, kind: &str, t: f64, animated: bool) {
    // en el estilo claro, nubes y luna más oscuras para que se vean
    let paper = crate::ui::skins::current().light;
    let white = if paper { (0.62, 0.67, 0.75) } else { (0.95, 0.95, 0.97) };
    let moon_rgb = if paper { (0.40, 0.44, 0.60) } else { (0.93, 0.93, 0.95) };
    let color = |c: C3| cr.set_source_rgb(c.0, c.1, c.2);
    let dot = |x: f64, y: f64, r: f64| {
        cr.arc(x, y, r, 0.0, TAU);
        let _ = cr.fill();
    };
    let sun = |cx: f64, cy: f64, r: f64| {
        color(SUN);
        dot(cx, cy, r);
        cr.set_line_width(r * 0.28);
        cr.set_line_cap(LineCap::Round);
        for i in 0..8 {
            let a = i as f64 * FRAC_PI_4 + t * 0.4;
            cr.move_to(cx + a.cos() * r * 1.45, cy + a.sin() * r * 1.45);
            cr.line_to(cx + a.cos() * r * 1.85, cy + a.sin() * r * 1.85);
        }
        let _ = cr.stroke();
    };
    let moon = |cx: f64, cy: f64, r: f64| {
        cr.push_group(); // el recorte de la luna no debe borrar el fondo de la isla
        color(moon_rgb);
        dot(cx, cy, r);
        cr.set_operator(Operator::Clear);
        dot(cx + r * 0.55, cy - r * 0.35, r * 0.82);
        let _ = cr.pop_group_to_source();
        let _ = cr.paint();
    };
    let cloud = |dx: f64, dy: f64, k: f64, c: C3| {
        let _ = cr.save();
        cr.translate(dx, dy);
        cr.scale(k, k);
        color(c);
        for (x, y, r) in [(0.32, 0.56, 0.16), (0.52, 0.45, 0.22), (0.72, 0.57, 0.15)] {
            dot(x, y, r);
        }
        let (r, x0, x1, y0, y1) = (0.08, 0.16, 0.87, 0.52, 0.72);
        cr.new_sub_path();
        cr.arc(x1 - r, y1 - r, r, 0.0, FRAC_PI_2);
        cr.arc(x0 + r, y1 - r, r, FRAC_PI_2, PI);
        cr.line_to(x0, y0);
        cr.line_to(x1, y0);
        cr.close_path();
        let _ = cr.fill();
        let _ = cr.restore();
    };
    let phase = |i: usize, speed: f64, step: f64, still: f64| {
        if animated {
            (t * speed + i as f64 * step).fract()
        } else {
            0.3 + still * (i % 2) as f64
        }
    };
    let drops = |n: usize, len: f64| {
        color(DROP);
        cr.set_line_width(0.055);
        cr.set_line_cap(LineCap::Round);
        for i in 0..n {
            let x = 0.3 + i as f64 * (0.42 / (n - 1) as f64);
            let y = 0.66 + phase(i, 1.6, 0.37, 0.3) * 0.22;
            cr.move_to(x, y);
            cr.line_to(x - len * 0.35, y + len);
        }
        let _ = cr.stroke();
    };
    match kind {
        "clear" => sun(0.5, 0.5, 0.2),
        "clear-night" => {
            moon(0.48, 0.52, 0.27);
            color(moon_rgb);
            for (x, y, r) in [(0.8, 0.22, 0.03), (0.86, 0.5, 0.02)] {
                dot(x, y, r * (1.0 + 0.4 * (t * 2.0 + x * 9.0).sin()));
            }
        }
        "partly" | "partly-night" => {
            if kind == "partly" {
                sun(0.36, 0.34, 0.15);
            } else {
                moon(0.36, 0.34, 0.19);
            }
            cloud(0.12, 0.14, 0.86, white);
        }
        "fog" => {
            cloud(0.0, -0.1, 0.9, GREY);
            color(white);
            cr.set_line_width(0.06);
            cr.set_line_cap(LineCap::Round);
            for (i, y) in [(0.0, 0.7), (1.0, 0.82)] {
                let off = (t * 1.2 + i).sin() * 0.04;
                cr.move_to(0.2 + off + i * 0.08, y);
                cr.line_to(0.8 + off - i * 0.04, y);
            }
            let _ = cr.stroke();
        }
        "drizzle" => {
            cloud(0.0, -0.14, 0.95, white);
            drops(3, 0.08);
        }
        "rain" => {
            cloud(0.0, -0.14, 0.95, GREY);
            drops(4, 0.13);
        }
        "heavy-rain" => {
            cloud(0.0, -0.14, 0.95, DARK);
            drops(5, 0.17);
        }
        "storm" => {
            cloud(0.0, -0.16, 0.95, DARK);
            drops(2, 0.12);
            let flash = if !animated || t % 2.4 > 0.25 { 1.0 } else { 0.35 };
            cr.set_source_rgba(SUN.0, SUN.1, SUN.2, flash);
            for (x, y) in [
                (0.55, 0.5),
                (0.4, 0.72),
                (0.52, 0.72),
                (0.44, 0.94),
                (0.66, 0.66),
                (0.54, 0.66),
                (0.62, 0.5),
            ] {
                cr.line_to(x, y);
            }
            cr.close_path();
            let _ = cr.fill();
        }
        "snow" => {
            cloud(0.0, -0.14, 0.95, white);
            color(white);
            for (i, x) in [0.32, 0.5, 0.68].into_iter().enumerate() {
                let y = 0.72 + phase(i, 0.6, 0.33, 0.35) * 0.2;
                dot(x + (t * 2.0 + i as f64).sin() * 0.02, y, 0.045);
            }
        }
        _ => {
            cloud(-0.06, -0.05, 0.78, GREY);
            cloud(0.06, 0.04, 0.92, white);
        }
    }
}

/// El icono del clima como widget; animado solo mientras se llama a `start`.
pub struct WeatherIcon {
    pub area: DrawingArea,
    kind: Rc<RefCell<String>>,
    animated: bool,
    tick: RefCell<Option<TickCallbackId>>,
}

impl WeatherIcon {
    pub fn new(px: i32, animated: bool) -> Self {
        let area = DrawingArea::new();
        area.set_size_request(px, px);
        area.set_valign(gtk::Align::Center);
        area.set_halign(gtk::Align::Center);
        let kind = Rc::new(RefCell::new("cloudy".to_string()));
        let k = kind.clone();
        let born = Instant::now();
        area.connect_draw(move |w, cr| {
            let (ww, hh) = (w.allocated_width() as f64, w.allocated_height() as f64);
            let s = ww.min(hh);
            if s >= 2.0 {
                cr.translate((ww - s) / 2.0, (hh - s) / 2.0);
                cr.scale(s, s);
                let t = if animated { born.elapsed().as_secs_f64() } else { 0.0 };
                draw_weather(cr, &k.borrow(), t, animated);
            }
            gtk::glib::Propagation::Proceed
        });
        Self {
            area,
            kind,
            animated,
            tick: RefCell::new(None),
        }
    }

    pub fn set_kind(&self, kind: &str) {
        if *self.kind.borrow() != kind {
            *self.kind.borrow_mut() = kind.into();
            self.area.queue_draw();
        }
    }

    /// Animación de lluvia/sol: un tick solo mientras el icono está mapeado.
    pub fn start(&self) {
        if !self.animated || self.tick.borrow().is_some() {
            return;
        }
        let w = self.area.clone();
        *self.tick.borrow_mut() = Some(self.area.add_tick_callback(move |_, _| {
            w.queue_draw();
            gtk::glib::ControlFlow::Continue
        }));
    }

    pub fn stop(&self) {
        if let Some(id) = self.tick.borrow_mut().take() {
            id.remove();
        }
    }
}
