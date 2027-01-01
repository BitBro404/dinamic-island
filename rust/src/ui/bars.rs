//! Barras de carga: seis dibujos con el mismo valor. El estilo y el grosor se eligen en «Temas».

use crate::ui::skins::{self, Rgb};
use gtk::cairo::{Context, LineCap, LinearGradient};
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::f64::consts::TAU;
use std::rc::Rc;
use std::time::Duration;

pub const STYLES: [(&str, &str); 6] = [
    ("tradicional", "Tradicional"),
    ("serpenteante", "Serpenteante"),
    ("puntos", "Puntos"),
    ("segmentos", "Segmentos"),
    ("pulso", "Pulso"),
    ("ecualizador", "Ecualizador"),
];
pub const DEFAULT: &str = "serpenteante";
/// Grosor en píxeles: mínimo, máximo y de fábrica.
pub const WIDTH: (u32, u32, u32) = (2, 6, 4);
const HEIGHT: i32 = 14;
/// Veinte cuadros por segundo: se ve fluido y GTK3 dibuja con la CPU.
const FRAME: u64 = 50;

thread_local! {
    static CURRENT: Cell<(&'static str, u32)> = const { Cell::new((DEFAULT, WIDTH.2)) };
}

/// Estilo válido para `key`; lo desconocido es el de fábrica.
pub fn valid(key: &str) -> &'static str {
    STYLES.iter().map(|(k, _)| *k).find(|k| *k == key).unwrap_or(DEFAULT)
}

pub fn set(key: &str, width: u32) {
    CURRENT.set((valid(key), width.clamp(WIDTH.0, WIDTH.1)));
}

pub fn current() -> (&'static str, u32) {
    CURRENT.get()
}

/// ¿Se mueve este dibujo? Sin porcentaje se mueven todos.
pub fn animated(kind: &str, value: Option<f64>) -> bool {
    match value {
        None => true,
        Some(v) => v > 0.0 && matches!(kind, "serpenteante" | "pulso" | "ecualizador"),
    }
}

/// Tramo lleno, en fracciones del ancho. Sin porcentaje, un tramo que cruza la barra.
pub fn span(value: Option<f64>, t: f64) -> (f64, f64) {
    match value {
        Some(v) => (0.0, if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }),
        None => {
            let a = (t * 0.6) % 1.35 - 0.35;
            (a.max(0.0), (a + 0.35).min(1.0))
        }
    }
}

/// Dibuja la barra en `w`×`h`; `t` son los segundos de animación.
#[allow(clippy::too_many_arguments)]
pub fn draw(cr: &Context, kind: &str, (w, h): (f64, f64), value: Option<f64>, t: f64, on: Rgb, off: (Rgb, f64), lw: f64) {
    let y = h / 2.0;
    let (a, b) = span(value, t);
    let (x0, x1) = (a * w, b * w);
    let full = || cr.set_source_rgb(on.0, on.1, on.2);
    let empty = || cr.set_source_rgba(off.0 .0, off.0 .1, off.0 .2, off.1);
    cr.set_line_width(lw);
    cr.set_line_cap(LineCap::Round);
    let line = |from: f64, to: f64| {
        if to - from >= lw {
            cr.move_to(from + lw / 2.0, y);
            cr.line_to(to - lw / 2.0, y);
            let _ = cr.stroke();
        }
    };
    match kind {
        "puntos" | "segmentos" | "ecualizador" => {
            let step = match kind {
                "puntos" => lw + 5.0,
                "segmentos" => 13.0,
                _ => lw + 3.0,
            };
            let n = (w / step).floor().max(1.0);
            for i in 0..n as usize {
                let x = (i as f64 + 0.5) * w / n;
                let lit = x1 > x0 && (x0..=x1).contains(&x);
                if lit { full() } else { empty() }
                match kind {
                    "puntos" => cr.arc(x, y, lw / 2.0 + if lit { 0.6 } else { 0.0 }, 0.0, TAU),
                    "segmentos" => cr.rectangle(x - 4.5, y - lw / 2.0, 9.0, lw),
                    _ => {
                        let tall = if lit { 4.0 + (h - 5.0) * (i as f64 * 1.7 + t * 2.4).sin().abs() } else { 3.0 };
                        cr.rectangle(x - lw / 3.0, y - tall / 2.0, lw / 1.5, tall);
                    }
                }
                let _ = cr.fill();
            }
        }
        "serpenteante" => {
            empty();
            let hole = lw + 2.0;
            line(if x1 > x0 { x1 + hole } else { 0.0 }, w);
            line(0.0, x0 - hole);
            full();
            let amp = (h - lw) / 2.0 - 1.0;
            let (from, to) = (x0 + lw / 2.0, x1 - lw / 2.0);
            let mut x = from;
            while x <= to {
                cr.line_to(x, y + amp * ((x / 18.0 - t * 0.8) * TAU).sin());
                x += 1.5;
            }
            let _ = cr.stroke();
        }
        _ => {
            empty();
            line(0.0, w);
            full();
            line(x0, x1);
            if kind == "pulso" && x1 - x0 > 8.0 {
                let at = x0 + (t * 0.7) % 1.0 * (x1 - x0);
                let g = LinearGradient::new(at - 22.0, 0.0, at + 22.0, 0.0);
                for (stop, alpha) in [(0.0, 0.0), (0.5, 0.9), (1.0, 0.0)] {
                    g.add_color_stop_rgba(stop, 1.0, 1.0, 1.0, alpha);
                }
                let _ = cr.set_source(&g);
                line(x0, x1);
            }
        }
    }
}

/// Fracción elegida y si ya se soltó el botón.
type OnSeek = Box<dyn Fn(f64, bool)>;

struct Inner {
    area: gtk::DrawingArea,
    /// Dibujo fijo (las muestras de «Temas»); si no, el elegido.
    kind: Option<&'static str>,
    value: Cell<Option<f64>>,
    moving: Cell<bool>,
    hot: Cell<bool>,
    time: Cell<f64>,
    tick: RefCell<Option<glib::SourceId>>,
    on_seek: RefCell<Option<OnSeek>>,
    /// Se puede mover ahora mismo: muestra el tirador.
    seekable: Cell<bool>,
    /// Posición bajo el ratón mientras se arrastra.
    drag: Cell<Option<f64>>,
}

/// Radio del tirador.
const KNOB: f64 = 5.0;

impl Inner {
    fn kind(&self) -> &'static str {
        self.kind.unwrap_or_else(|| current().0)
    }

    fn should_move(&self) -> bool {
        self.moving.get()
            && self.area.is_mapped()
            && animated(self.kind(), self.value.get())
            && gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations())
    }

    fn drag_to(&self, x: f64, done: bool) {
        let at = (x / (self.area.allocated_width() as f64).max(1.0)).clamp(0.0, 1.0);
        self.drag.set((!done).then_some(at));
        if done {
            self.value.set(Some(at));
        }
        self.area.queue_draw();
        if let Some(f) = self.on_seek.borrow().as_ref() {
            f(at, done);
        }
    }

    /// El reloj vive solo mientras la barra se ve y se mueve.
    fn sync(me: &Rc<Self>) {
        if me.tick.borrow().is_some() || !me.should_move() {
            return;
        }
        let weak = Rc::downgrade(me);
        *me.tick.borrow_mut() = Some(glib::timeout_add_local(Duration::from_millis(FRAME), move || {
            let Some(me) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !me.should_move() {
                me.tick.borrow_mut().take();
                return glib::ControlFlow::Break;
            }
            me.time.set(me.time.get() + FRAME as f64 / 1000.0);
            me.area.queue_draw();
            glib::ControlFlow::Continue
        }));
    }
}

/// Barra de carga. Clonarla comparte el mismo widget.
#[derive(Clone)]
pub struct Bar(Rc<Inner>);

impl Bar {
    /// `moving`: si la onda avanza. Un nivel fijo, como una cuota, se queda quieto.
    pub fn new(moving: bool) -> Self {
        Self::build(None, moving)
    }

    /// Muestra de un estilo concreto.
    pub fn sample(kind: &'static str) -> Self {
        Self::build(Some(kind), true)
    }

    fn build(kind: Option<&'static str>, moving: bool) -> Self {
        let area = gtk::DrawingArea::new();
        area.set_size_request(40, HEIGHT);
        area.set_valign(gtk::Align::Center);
        area.set_hexpand(true);
        let me = Rc::new(Inner {
            area,
            kind,
            value: Cell::new(Some(0.0)),
            moving: Cell::new(moving),
            hot: Cell::new(false),
            time: Cell::new(0.0),
            tick: RefCell::new(None),
            on_seek: RefCell::default(),
            seekable: Cell::new(false),
            drag: Cell::new(None),
        });
        let weak = Rc::downgrade(&me);
        me.area.connect_draw(move |a, cr| {
            if let Some(me) = weak.upgrade() {
                let skin = skins::current();
                let on = if me.hot.get() { skin.accents[0] } else { skin.main[0] };
                let size = (a.allocated_width() as f64, a.allocated_height() as f64);
                let value = me.drag.get().or(me.value.get());
                draw(cr, me.kind(), size, value, me.time.get(), on, (skin.fg, 0.18), current().1 as f64);
                if let (true, Some(v)) = (me.seekable.get(), value) {
                    let x = (v * size.0).clamp(KNOB + 1.5, (size.0 - KNOB - 1.5).max(KNOB + 1.5));
                    cr.set_source_rgb(skin.fg.0, skin.fg.1, skin.fg.2);
                    cr.new_path();
                    cr.arc(x, size.1 / 2.0, KNOB, 0.0, TAU);
                    let _ = cr.fill();
                    if a.has_focus() {
                        cr.set_source_rgb(on.0, on.1, on.2);
                        cr.set_line_width(2.0);
                        cr.arc(x, size.1 / 2.0, KNOB + 0.5, 0.0, TAU);
                        let _ = cr.stroke();
                    }
                }
            }
            glib::Propagation::Stop
        });
        let weak = Rc::downgrade(&me);
        me.area.connect_map(move |_| {
            if let Some(me) = weak.upgrade() {
                Inner::sync(&me);
            }
        });
        // el widget puede vivir más que esta estructura: que la conserve él
        let keep = RefCell::new(Some(me.clone()));
        me.area.connect_destroy(move |_| {
            keep.borrow_mut().take();
        });
        Self(me)
    }

    /// Deja elegir la posición con el ratón. `f` recibe cada punto del arrastre y el final.
    pub fn on_seek(&self, f: impl Fn(f64, bool) + 'static) {
        *self.0.on_seek.borrow_mut() = Some(Box::new(f));
        let area = &self.0.area;
        area.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK | gdk::EventMask::BUTTON_RELEASE_MASK | gdk::EventMask::BUTTON1_MOTION_MASK,
        );
        let weak = Rc::downgrade(&self.0);
        area.connect_button_press_event(move |a, e| match weak.upgrade() {
            Some(me) if e.button() == 1 && me.seekable.get() => {
                a.grab_focus();
                me.drag_to(e.position().0, false);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        let weak = Rc::downgrade(&self.0);
        area.connect_motion_notify_event(move |_, e| {
            if let Some(me) = weak.upgrade().filter(|me| me.drag.get().is_some()) {
                me.drag_to(e.position().0, false);
            }
            glib::Propagation::Proceed
        });
        let weak = Rc::downgrade(&self.0);
        area.connect_button_release_event(move |_, e| match weak.upgrade() {
            Some(me) if e.button() == 1 && me.drag.get().is_some() => {
                me.drag_to(e.position().0, true);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        // si el panel se cierra a mitad del arrastre no se salta
        let weak = Rc::downgrade(&self.0);
        area.connect_unmap(move |_| {
            if let Some(me) = weak.upgrade() {
                me.drag.set(None);
            }
        });
    }

    pub fn set_seekable(&self, on: bool) {
        if self.0.seekable.replace(on) != on {
            self.0.area.set_can_focus(on);
            self.0.drag.set(None);
            self.0.area.queue_draw();
        }
    }

    pub fn dragging(&self) -> bool {
        self.0.drag.get().is_some()
    }

    pub fn area(&self) -> &gtk::DrawingArea {
        &self.0.area
    }

    /// Fracción llena; `None` si no se sabe cuánto falta.
    pub fn set_value(&self, value: Option<f64>) {
        self.0.value.set(value);
        self.0.area.queue_draw();
        Inner::sync(&self.0);
    }

    pub fn set_moving(&self, on: bool) {
        self.0.moving.set(on);
        Inner::sync(&self.0);
    }

    /// Cerca del límite: en naranja.
    pub fn set_hot(&self, on: bool) {
        self.0.hot.set(on);
    }

    pub fn is_ticking(&self) -> bool {
        self.0.tick.borrow().is_some()
    }
}
