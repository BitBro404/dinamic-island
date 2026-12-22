//! Forma de la isla con Cairo: muesca que nace del borde, burbujas y tarjetas con sombra (`ui/paint.py`).

use crate::ui::bubbles::{bubble_extension, bubble_rects, Activity};
use crate::ui::skins::{notch_path, rgb, Rgb, Rgba, Seg, Skin, FLARE, RADIUS};
use crate::ui::style::{BUB, BUB_GAP};
use gtk::cairo::{Context, FillRule, LineCap, LinearGradient, Operator};

/// Color del borde/anillo según acento (None = gris), espejo de `BubblesMixin.RING`.
pub const RING: &[(&str, (f64, f64, f64))] = &[
    ("orange", (1.0, 0.62, 0.04)),
    ("green", (0.19, 0.82, 0.35)),
    ("red", (1.0, 0.27, 0.23)),
    ("blue", (0.04, 0.52, 1.0)),
    ("", (0.6, 0.6, 0.62)),
];

pub fn ring_color(accent: Option<&str>) -> (f64, f64, f64) {
    RING.iter()
        .find(|(name, _)| *name == accent.unwrap_or(""))
        .map(|(_, rgb)| *rgb)
        .unwrap_or((0.6, 0.6, 0.62))
}

/// Color de fondo de una tarjeta: carátula → acento → aplicación → azul por defecto.
pub fn card_color(app: &str, accent: Option<&str>) -> (f64, f64, f64) {
    if let Some(accent) = accent {
        if !accent.is_empty() {
            return ring_color(Some(accent));
        }
    }
    let app = app.to_lowercase();
    for (key, rgb) in [
        ("teams", (0.38, 0.39, 0.85)),
        ("outlook", (0.06, 0.47, 0.85)),
        ("correo", (0.06, 0.47, 0.85)),
        ("github", (0.62, 0.66, 0.78)),
        ("pomodoro", (1.0, 0.27, 0.23)),
        ("grabación", (1.0, 0.27, 0.23)),
        ("fallido", (1.0, 0.27, 0.23)),
        ("recordatorio", (0.04, 0.52, 1.0)),
        ("descarga", (0.04, 0.52, 1.0)),
        ("medio", (1.0, 0.62, 0.04)),
        ("captura", (0.6, 0.62, 0.7)),
    ] {
        if app.contains(key) {
            return rgb;
        }
    }
    (0.35, 0.45, 0.95)
}

/// Sitio alrededor del cuerpo (izq, arr, der, abj): las esquinas cóncavas o, en una tarjeta, la sombra.
pub fn pad_for_edge(edge: &str, card: bool) -> (i32, i32, i32, i32) {
    let f = FLARE as i32;
    match (edge, card) {
        ("left" | "right", false) => (0, f, 0, f),
        (_, false) => (f, 0, f, 0),
        ("top", true) => (16, 0, 16, 24),
        ("bottom", true) => (16, 24, 16, 0),
        ("left", true) => (0, 16, 24, 16),
        (_, true) => (24, 16, 0, 16),
    }
}

fn trace(cr: &Context, path: &[Seg]) {
    for seg in path {
        match *seg {
            Seg::Move((x, y)) => cr.move_to(x, y),
            Seg::Line((x, y)) => cr.line_to(x, y),
            Seg::Quad((cx, cy), (x, y)) => {
                // Cairo solo tiene curvas cúbicas
                let (x0, y0) = cr.current_point().unwrap_or((0.0, 0.0));
                let k = 2.0 / 3.0;
                cr.curve_to(
                    x0 + (cx - x0) * k,
                    y0 + (cy - y0) * k,
                    x + (cx - x) * k,
                    y + (cy - y) * k,
                    x,
                    y,
                );
            }
        }
    }
}

fn gradient((x0, y0, x1, y1): Rgba, colors: &[Rgba]) -> LinearGradient {
    let g = LinearGradient::new(x0, y0, x1, y1);
    let last = (colors.len() - 1).max(1) as f64;
    for (i, c) in colors.iter().enumerate() {
        g.add_color_stop_rgba(i as f64 / last, c.0, c.1, c.2, c.3);
    }
    g
}

/// Fondo y filo del estilo: el color va a lo largo del borde y el filo se aclara hacia fuera.
pub fn paint_body(cr: &Context, path: &[Seg], skin: &Skin, alpha: f64, w: f64, h: f64, edge: Option<&str>) {
    let side = matches!(edge, Some("left" | "right"));
    let fill: Vec<Rgba> = skin.fill.iter().map(|c| (c.0, c.1, c.2, alpha)).collect();
    let line = if side { (0.0, 0.0, 0.0, h) } else { (0.0, 0.0, w, 0.0) };
    let _ = cr.set_source(gradient(line, &fill));
    trace(cr, path);
    let _ = cr.fill();
    let out = match edge {
        Some("bottom") => (0.0, h, 0.0, 0.0),
        Some("left") => (0.0, 0.0, w, 0.0),
        Some("right") => (w, 0.0, 0.0, 0.0),
        _ => (0.0, 0.0, 0.0, h),
    };
    let _ = cr.set_source(gradient(out, &skin.edge));
    cr.set_line_width(1.2);
    trace(cr, path);
    let _ = cr.stroke();
}

fn rrect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}

/// Burbujas al lado de la muesca, con su anillo de progreso.
fn paint_bubbles(cr: &Context, w: f64, h: f64, vertical: bool, acts: &[Activity], skin: &Skin) {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let size = BUB as f64;
    let rects = bubble_rects(acts.len(), w, h, vertical, size, BUB_GAP as f64);
    for ((x, y), act) in rects.into_iter().zip(acts) {
        let r = size / 2.0;
        let (cx, cy) = (x + r, y + r);
        let (f, e) = (skin.fill[0], skin.edge[1]);
        cr.arc(cx, cy, r, 0.0, TAU);
        cr.set_source_rgba(f.0, f.1, f.2, skin.alpha);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(e.0, e.1, e.2, e.3);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        if let Some(prog) = act.progress {
            let fg = rgb(skin.fg);
            cr.set_line_width(2.5);
            cr.set_source_rgba(fg.0, fg.1, fg.2, 0.14);
            cr.arc(cx, cy, r - 3.0, 0.0, TAU);
            let _ = cr.stroke();
            let (rr, gg, bb) = ring_color(act.accent.as_deref());
            cr.set_source_rgb(rr, gg, bb);
            cr.arc(cx, cy, r - 3.0, -FRAC_PI_2, -FRAC_PI_2 + TAU * prog.clamp(0.0, 1.0));
            let _ = cr.stroke();
        }
    }
}

/// Todo lo que hace falta para pintar una isla.
pub struct Scene<'a> {
    /// Tamaño de la ventana, con el margen incluido.
    pub size: (f64, f64),
    pub pad: (i32, i32, i32, i32),
    pub view: &'a str,
    /// Borde del que nace; `None` mientras se arrastra.
    pub edge: Option<&'a str>,
    pub vertical: bool,
    pub bubbles: &'a [Activity],
    pub skin: &'a Skin,
    pub card_rgb: Rgb,
    /// Avisos sin leer: la raya de la pestaña va en rojo.
    pub unread: bool,
    /// Color y fuerza (0..1) del borde que brilla con la música.
    pub glow: (Rgb, f64),
}

pub fn paint(cr: &Context, s: &Scene) {
    cr.set_operator(Operator::Clear);
    let _ = cr.paint();
    cr.set_operator(Operator::Over);
    let _ = cr.save(); // GTK pinta después los widgets con este mismo lienzo
    let (pl, pt, pr, pb) = s.pad;
    let (mut w, mut h) = (s.size.0 - (pl + pr) as f64, s.size.1 - (pt + pb) as f64);
    cr.translate(pl as f64, pt as f64);
    if matches!(s.view, "compact" | "tab") && !s.bubbles.is_empty() {
        paint_bubbles(cr, w, h, s.vertical, s.bubbles, s.skin);
        let ext = bubble_extension(s.bubbles.len()) as f64;
        if s.vertical {
            h = (h - ext).max(1.0);
        } else {
            w = (w - ext).max(1.0);
        }
        if s.view == "tab" {
            // la raya conserva su grosor, pegada a su borde
            let t = crate::ui::style::TAB_THICK as f64;
            if s.vertical {
                if s.edge == Some("right") {
                    cr.translate(w - t, 0.0);
                }
                w = t;
            } else {
                if s.edge == Some("bottom") {
                    cr.translate(0.0, h - t);
                }
                h = t;
            }
        }
    }
    let path = notch_path(s.edge, w, h);
    if s.view == "card" {
        paint_card(cr, &path, w, h, s);
    } else {
        let quiet = matches!(s.view, "compact" | "tab");
        let alpha = if quiet { s.skin.alpha } else { s.skin.panel };
        paint_body(cr, &path, s.skin, alpha, w, h, s.edge);
        let ((r, g, b), level) = s.glow;
        if level > 0.02 {
            cr.set_source_rgba(r, g, b, 0.10 + 0.6 * level);
            cr.set_line_width(1.5);
            trace(cr, &path);
            let _ = cr.stroke();
        }
        if s.view == "tab" {
            paint_tab(cr, w, h, s);
        }
    }
    let _ = cr.restore();
}

/// Raya al centro de la pestaña de la isla escondida.
fn paint_tab(cr: &Context, w: f64, h: f64, s: &Scene) {
    let fg = rgb(s.skin.fg);
    if s.unread {
        cr.set_source_rgba(1.0, 0.27, 0.23, 0.95);
    } else {
        cr.set_source_rgba(fg.0, fg.1, fg.2, 0.5);
    }
    cr.set_line_width(2.0);
    cr.set_line_cap(LineCap::Round);
    let (dx, dy) = if w >= h { (18.0, 0.0) } else { (0.0, 18.0) };
    cr.move_to(w / 2.0 - dx, h / 2.0 - dy);
    cr.line_to(w / 2.0 + dx, h / 2.0 + dy);
    let _ = cr.stroke();
}

/// Notificación: sombra suave alrededor y un degradado del color de la app sobre el fondo del estilo.
fn paint_card(cr: &Context, path: &[Seg], w: f64, h: f64, s: &Scene) {
    let (dx, dy) = match s.edge {
        Some("bottom") => (0.0, -5.0),
        Some("left") => (5.0, 0.0),
        Some("right") => (-5.0, 0.0),
        _ => (0.0, 5.0),
    };
    let (rr, gg, bb) = s.card_rgb;
    let _ = cr.save(); // la sombra solo fuera: el fondo puede ser translúcido
    cr.rectangle(-40.0, -40.0, w + 80.0, h + 80.0);
    trace(cr, path);
    cr.set_fill_rule(FillRule::EvenOdd);
    cr.clip();
    cr.set_fill_rule(FillRule::Winding);
    const STEPS: usize = 12;
    for i in (1..=STEPS).rev() {
        let k = i as f64;
        let a = 0.05 * (1.0 - k / (STEPS + 1) as f64).powf(1.6) * 2.2;
        rrect(cr, dx - k, dy - k, w + 2.0 * k, h + 2.0 * k, RADIUS + k);
        cr.set_source_rgba(rr * 0.25, gg * 0.25, bb * 0.25, a);
        let _ = cr.fill();
    }
    let _ = cr.restore();
    paint_body(cr, path, s.skin, s.skin.panel, w, h, s.edge);
    let g = LinearGradient::new(0.0, 0.0, w, h);
    g.add_color_stop_rgba(0.0, rr, gg, bb, 0.28);
    g.add_color_stop_rgba(0.45, rr, gg, bb, 0.08);
    g.add_color_stop_rgba(1.0, rr, gg, bb, 0.0);
    let _ = cr.set_source(&g);
    trace(cr, path);
    let _ = cr.fill();
}
