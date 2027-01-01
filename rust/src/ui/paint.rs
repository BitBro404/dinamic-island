//! Forma de la isla con Cairo: muesca que nace del borde, burbujas y tarjetas con sombra (`ui/paint.py`).

use crate::ui::bubbles::{bubble_extension, bubble_rects, Activity};
use crate::ui::font;
use crate::ui::skins::{notch_path, round_path, Rgb, Rgba, Seg, Skin, FLARE, RADIUS};
use crate::ui::style;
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

/// El sitio de `pad_for_edge`, más la separación con el borde si el tema flota; la pestaña siempre va pegada.
pub fn pad_for(edge: &str, view: &str, floating: bool) -> (i32, i32, i32, i32) {
    let card = view == "card";
    if !floating || view == "tab" {
        return pad_for_edge(edge, card);
    }
    // 1 px por lado: si no, la ventana corta medio filo
    let (l, t, r, b) = if card { pad_for_edge(edge, true) } else { (1, 1, 1, 1) };
    match edge {
        "bottom" => (l, t, r, style::FLOAT),
        "left" => (style::FLOAT, t, r, b),
        "right" => (l, t, style::FLOAT, b),
        _ => (l, style::FLOAT, r, b),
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
    let (size, gap) = (style::size().bub as f64, style::size().gap as f64);
    let rects = bubble_rects(acts.len(), w, h, vertical, size, gap);
    for ((x, y), act) in rects.into_iter().zip(acts) {
        let r = size / 2.0;
        let (cx, cy) = (x + r, y + r);
        let (f, e) = (skin.fill[0], skin.edge[1]);
        rrect(cr, x, y, size, size, r.min(skin.radius[1]));
        cr.set_source_rgba(f.0, f.1, f.2, skin.alpha);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(e.0, e.1, e.2, e.3);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        if let Some(prog) = act.progress {
            let fg = skin.fg;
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

/// Icono simbólico de `px` centrado en (cx, cy), del color `c`.
fn icon_at(cr: &Context, name: &str, px: i32, c: (f64, f64, f64), cx: f64, cy: f64) {
    use gtk::gdk::prelude::GdkContextExt;
    use gtk::prelude::IconThemeExt;
    // al tamaño final, o la escala lo dejaría borroso
    let g = font::grow();
    let Some(theme) = gtk::IconTheme::default() else { return };
    let name = crate::ui::widgets::icon_name(name);
    let Some(info) = theme.lookup_icon(&name, (px as f64 * g).round() as i32, gtk::IconLookupFlags::FORCE_SIZE) else { return };
    let fg = gtk::gdk::RGBA::new(c.0, c.1, c.2, 1.0);
    if let Ok((pb, _)) = info.load_symbolic(&fg, None, None, None) {
        let _ = cr.save();
        cr.scale(1.0 / g, 1.0 / g);
        cr.set_source_pixbuf(&pb, (cx * g - pb.width() as f64 / 2.0).round(), (cy * g - pb.height() as f64 / 2.0).round());
        let _ = cr.paint();
        let _ = cr.restore();
    }
}

fn text_at(cr: &Context, t: &str, c: (f64, f64, f64), x: f64, cy: f64) {
    let f = font::current();
    let weight = if f.weight < 0 { gtk::cairo::FontWeight::Normal } else { gtk::cairo::FontWeight::Bold };
    cr.select_font_face(if f.family.is_empty() { "Sans" } else { &f.family }, gtk::cairo::FontSlant::Normal, weight);
    // el lienzo ya viene agrandado: aquí solo falta encoger la letra pequeña
    cr.set_font_size(9.0 * font::scale() / font::grow());
    cr.set_source_rgb(c.0, c.1, c.2);
    cr.move_to(x, cy + 3.0);
    let _ = cr.show_text(t);
}

/// Burbujas que cuelgan de la pestaña: muescas, gotas, cuentas, carpetas o puntos.
fn paint_tab_bubbles(cr: &Context, style: &str, edge: &str, rects: &[crate::ui::tabbub::Rect], acts: &[Activity], skin: &Skin) {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    let (f, e, fg) = (skin.fill[0], skin.edge[1], skin.fg);
    let (base, g) = (cr.matrix(), font::grow());
    for (i, (&(x, y, rw, rh), a)) in rects.iter().zip(acts).enumerate() {
        cr.set_matrix(base);
        cr.translate(x, y);
        cr.scale(g, g);
        let (x, y, rw, rh) = (0.0, 0.0, rw / g, rh / g);
        let accent = ring_color(a.accent.as_deref());
        let color = if a.accent.is_some() { accent } else { fg };
        // marco local: x a lo largo de la pestaña, y desde la pestaña hacia dentro
        let vertical = matches!(edge, "left" | "right");
        let (l, d) = if vertical { (rh, rw) } else { (rw, rh) };
        let m = match edge {
            "bottom" => gtk::cairo::Matrix::new(1.0, 0.0, 0.0, -1.0, x, y + rh),
            "left" => gtk::cairo::Matrix::new(0.0, 1.0, 1.0, 0.0, x, y),
            "right" => gtk::cairo::Matrix::new(0.0, 1.0, -1.0, 0.0, x + rw, y),
            _ => gtk::cairo::Matrix::new(1.0, 0.0, 0.0, 1.0, x, y),
        };
        let _ = cr.save();
        cr.transform(m);
        let body = |cr: &Context| {
            cr.set_source_rgba(f.0, f.1, f.2, skin.alpha);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(e.0, e.1, e.2, e.3);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        };
        // centro del icono en el marco local
        let (cu, cv) = match style {
            "A" => {
                let r = l / 2.0;
                cr.move_to(0.0, -1.0);
                cr.line_to(0.0, d - r);
                cr.arc_negative(r, d - r, r, PI, 0.0);
                cr.line_to(l, -1.0);
                cr.close_path();
                body(cr);
                (l / 2.0, d - r)
            }
            "B" => {
                let r = l / 2.0;
                let cy = d - r;
                cr.move_to(l / 2.0 - 3.0, -1.0);
                cr.curve_to(l / 2.0 - 3.0, 3.0, 0.0, cy - r * 0.6, 0.0, cy);
                cr.arc_negative(r, cy, r, PI, 0.0);
                cr.curve_to(l, cy - r * 0.6, l / 2.0 + 3.0, 3.0, l / 2.0 + 3.0, -1.0);
                cr.close_path();
                body(cr);
                (l / 2.0, cy)
            }
            "C" => {
                let r = 10.0;
                let cy = d - r - 1.0;
                cr.set_source_rgba(fg.0, fg.1, fg.2, 0.45);
                cr.set_line_width(1.2);
                cr.move_to(l / 2.0, 0.0);
                cr.line_to(l / 2.0, cy - r);
                let _ = cr.stroke();
                cr.arc(l / 2.0, cy, r, 0.0, TAU);
                cr.set_source_rgba(f.0, f.1, f.2, skin.alpha);
                let _ = cr.fill();
                cr.set_line_width(2.0);
                cr.set_source_rgb(accent.0, accent.1, accent.2);
                match a.progress {
                    Some(p) => cr.arc(l / 2.0, cy, r - 1.0, -FRAC_PI_2, -FRAC_PI_2 + TAU * p.clamp(0.0, 1.0)),
                    None => cr.arc(l / 2.0, cy, r - 1.0, 0.0, TAU),
                }
                let _ = cr.stroke();
                (l / 2.0, cy)
            }
            "E" => {
                cr.arc(l / 2.0, d / 2.0 + 1.0, 3.0, 0.0, TAU);
                cr.set_source_rgb(color.0, color.1, color.2);
                let _ = cr.fill();
                (-1.0, -1.0)
            }
            _ => {
                let r = 6.0;
                cr.move_to(0.0, -1.0);
                cr.line_to(0.0, d - r);
                cr.arc_negative(r, d - r, r, PI, FRAC_PI_2);
                cr.line_to(l - r, d);
                cr.arc_negative(l - r, d - r, r, FRAC_PI_2, 0.0);
                cr.line_to(l, -1.0);
                cr.close_path();
                body(cr);
                (l / 2.0, d / 2.0)
            }
        };
        let dev = cr.user_to_device(cu, cv);
        let _ = cr.restore();
        if style == "E" {
            continue;
        }
        let Ok((cx, cy)) = cr.device_to_user(dev.0, dev.1) else { continue };
        let icon = if a.art { "audio-x-generic-symbolic" } else { a.icon.as_deref().unwrap_or("dialog-information-symbolic") };
        let text = crate::ui::tabbub::text_of(a);
        if style == "D" {
            // icono pegado a la pestaña (o a la izquierda) y el dato al lado
            match (&text, edge) {
                (Some(t), "right") => {
                    let tw = t.chars().count() as f64 * 6.0;
                    icon_at(cr, icon, 12, color, x + rw - 11.0, cy);
                    text_at(cr, t, fg, x + rw - 20.0 - tw, cy);
                }
                (Some(t), _) => {
                    icon_at(cr, icon, 12, color, x + 11.0, cy);
                    text_at(cr, t, fg, x + 20.0, cy);
                }
                (None, _) => icon_at(cr, icon, 12, color, cx, cy),
            }
        } else if a.count.is_some() {
            let t = text.unwrap_or_default();
            text_at(cr, &t, fg, cx - t.chars().count() as f64 * 3.0, cy);
        } else {
            icon_at(cr, icon, if style == "B" { 10 } else { 12 }, color, cx, cy);
        }
        let _ = i;
    }
    cr.set_matrix(base);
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
    if s.view == "tab" {
        // la raya conserva su grosor, pegada a su borde; las burbujas cuelgan hacia dentro
        let edge = s.edge.unwrap_or(if s.vertical { "left" } else { "top" });
        let (len, thick) = (style::size().tab_len as f64, style::size().tab_thick as f64);
        let kind = crate::ui::tabbub::current();
        let (tab, rects) = crate::ui::tabbub::place(kind, edge, w, h, len, thick, s.bubbles);
        paint_tab_bubbles(cr, kind, edge, &rects, s.bubbles, s.skin);
        cr.translate(tab.0, tab.1);
        (w, h) = (tab.2, tab.3);
    } else if s.view == "compact" && !s.bubbles.is_empty() {
        paint_bubbles(cr, w, h, s.vertical, s.bubbles, s.skin);
        let ext = bubble_extension(s.bubbles.len()) as f64;
        if s.vertical {
            h = (h - ext).max(1.0);
        } else {
            w = (w - ext).max(1.0);
        }
    }
    let path = if s.skin.floating && s.view != "tab" {
        round_path(w, h, s.skin.radius[0])
    } else {
        notch_path(s.edge, w, h)
    };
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
    let fg = s.skin.fg;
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
