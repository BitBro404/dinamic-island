//! Fábricas de widgets y dibujos pequeños (iconos, ecualizador, gráficas, puntos, carátulas).

use crate::ui::style::ACCENTS;
use gtk::prelude::*;
use gtk::{gdk_pixbuf, Button, Image, Label, Widget};
use std::cell::RefCell;
use std::collections::HashMap;

/// Nombres ausentes en bastantes temas de iconos → sustitutos que casi siempre existen.
pub const ICON_FALLBACKS: &[(&str, &[&str])] = &[
    ("dark-mode-symbolic", &["weather-clear-night-symbolic"]),
    (
        "caffeine-cup-full-symbolic",
        &["display-brightness-symbolic", "weather-clear-symbolic"],
    ),
    ("emblem-ok-symbolic", &["object-select-symbolic"]),
    ("emblem-synchronizing-symbolic", &["view-refresh-symbolic"]),
    ("money-symbolic", &["accessories-calculator-symbolic"]),
    (
        "system-suspend-symbolic",
        &["media-playback-pause-symbolic"],
    ),
    (
        "timer-symbolic",
        &["alarm-symbolic", "preferences-system-time-symbolic"],
    ),
    ("utilities-system-monitor-symbolic", &["computer-symbolic"]),
];

/// El nombre si el tema lo tiene; si no, el primer sustituto que exista (o el original).
pub fn resolve_icon(name: &str, has: impl Fn(&str) -> bool) -> String {
    if name.is_empty() {
        return name.into();
    }
    let fallback = ICON_FALLBACKS
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, names)| *names)
        .unwrap_or(&[]);
    std::iter::once(name)
        .chain(fallback.iter().copied())
        .find(|candidate| has(candidate))
        .unwrap_or(name)
        .into()
}

thread_local! {
    static RESUELTOS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// `resolve_icon` con el tema real y caché (el tema no cambia mientras corre la isla).
pub fn icon_name(name: &str) -> String {
    RESUELTOS.with(|cache| {
        if let Some(v) = cache.borrow().get(name) {
            return v.clone();
        }
        let theme = gtk::IconTheme::default();
        let resuelto = resolve_icon(name, |n| theme.as_ref().is_some_and(|t| t.has_icon(n)));
        cache.borrow_mut().insert(name.into(), resuelto.clone());
        resuelto
    })
}

pub fn set_accent<W: IsA<Widget>>(w: &W, accent: Option<&str>) {
    let ctx = w.style_context();
    for a in ACCENTS {
        ctx.remove_class(a);
    }
    if let Some(accent) = accent {
        ctx.add_class(accent);
    }
}

pub fn set_class<W: IsA<Widget>>(w: &W, cls: &str, on: bool) {
    let ctx = w.style_context();
    if on {
        ctx.add_class(cls);
    } else {
        ctx.remove_class(cls);
    }
}

pub fn label(text: &str, cls: Option<&str>) -> Label {
    let lb = Label::new(Some(text));
    lb.set_xalign(0.0);
    lb.set_ellipsize(gtk::pango::EllipsizeMode::End);
    if let Some(cls) = cls {
        for c in cls.split_whitespace() {
            lb.style_context().add_class(c);
        }
    }
    lb
}

pub fn icon_image(name: &str, px: i32) -> Image {
    let img = Image::new();
    img.set_from_icon_name(Some(&icon_name(name)), gtk::IconSize::Menu);
    if px > 0 {
        img.set_pixel_size(px);
    }
    img
}

pub fn button(cls: &str, text: Option<&str>, tooltip: Option<&str>) -> Button {
    // Un botón sin texto no debe crear un GtkLabel hijo: el icono se añade después con `add`.
    let b = match text {
        Some(t) => Button::with_label(t),
        None => Button::new(),
    };
    for c in cls.split_whitespace() {
        b.style_context().add_class(c);
    }
    if let Some(tip) = tooltip {
        b.set_tooltip_text(Some(tip));
    }
    b
}

/// Botón cuadrado de las páginas (`button.tile` del original).
pub fn tile(text: &str, on: bool) -> Button {
    let b = button("tile", Some(text), None);
    set_class(&b, "on", on);
    b
}

/// Casilla redonda de ajustes rápidos: círculo que conmuta y nombre que abre el detalle.
pub struct Tile {
    pub area: gtk::Box,
    img: Image,
    btn: Button,
    sub: Label,
}

impl Tile {
    pub fn new(
        icon_name: &str,
        title: &str,
        on_toggle: impl Fn() + 'static,
        on_open: Option<impl Fn() + 'static>,
    ) -> Self {
        let area = gtk::Box::new(gtk::Orientation::Vertical, 3);
        area.set_halign(gtk::Align::Center);
        let img = icon_image(icon_name, 24);
        let btn = button("tile", None, Some(title));
        btn.set_halign(gtk::Align::Center);
        btn.add(&img); // `set_image` no la muestra si el tema oculta los iconos de los botones
        let cb = std::cell::RefCell::new(on_toggle);
        // `connect_clicked` exige `'static`; el closures se guarda tal cual y no se recrea.
        btn.connect_clicked(move |_| cb.borrow()());
        area.pack_start(&btn, false, false, 0);
        match on_open {
            Some(open) => area.pack_start(
                &button("link", Some(&format!("{title} ›")), None).with_click(open),
                false,
                false,
                0,
            ),
            None => {
                let name = label(title, Some("dim small"));
                name.set_xalign(0.5);
                area.pack_start(&name, false, false, 0);
            }
        }
        let sub = label("", Some("time-small"));
        sub.set_xalign(0.5);
        sub.set_max_width_chars(11);
        area.pack_start(&sub, false, false, 0);
        Self {
            area,
            img,
            btn,
            sub,
        }
    }

    pub fn set(&self, on: bool, sub: &str, icon: Option<&str>) {
        set_class(&self.btn, "on", on);
        if let Some(name) = icon {
            self.img
                .set_from_icon_name(Some(&icon_name(name)), gtk::IconSize::LargeToolbar);
            self.img.set_pixel_size(24);
        }
        self.sub.set_text(sub);
    }
}

trait WithClick: Sized {
    fn with_click<F: Fn() + 'static>(self, cb: F) -> Self;
}

impl WithClick for Button {
    fn with_click<F: Fn() + 'static>(self, cb: F) -> Self {
        self.connect_clicked(move |_| cb());
        self
    }
}

/// Lleva una lista de niveles a `n` valores interpolando (ecualizador).
pub fn resample(levels: &[f64], n: usize) -> Vec<f64> {
    if n == 0 {
        return Vec::new();
    }
    if levels.is_empty() {
        return vec![0.0; n];
    }
    if levels.len() == n {
        return levels.to_vec();
    }
    (0..n)
        .map(|j| {
            let p = j as f64 * (levels.len() - 1) as f64 / (n - 1).max(1) as f64;
            let i = p as usize;
            let f = p - i as f64;
            let b = levels[(i + 1).min(levels.len() - 1)];
            levels[i] * (1.0 - f) + b * f
        })
        .collect()
}

/// Tamaño que ocupan los puntos de privacidad de `ui/widgets/charts.py`.
pub fn dots_size(n: usize) -> (i32, i32) {
    let w = if n == 0 {
        1
    } else {
        (n * 8 + (n - 1) * 4).max(1)
    };
    (w as i32, 8)
}

/// Centro X de cada punto, centrados en el ancho disponible.
pub fn dots_centers(n: usize, width: f64) -> Vec<f64> {
    let (total, _) = dots_size(n);
    let start = (width - total as f64) / 2.0 + 4.0;
    (0..n).map(|i| start + i as f64 * 12.0).collect()
}

/// Carátula cuadrada con esquinas redondeadas (o nota musical de relleno).
#[derive(Clone)]
pub struct Art {
    pub area: gtk::DrawingArea,
    size: std::rc::Rc<std::cell::Cell<i32>>,
    pixbuf: std::rc::Rc<RefCell<Option<gdk_pixbuf::Pixbuf>>>,
}

impl Art {
    pub fn new(size: i32, radius: i32) -> Self {
        let area = gtk::DrawingArea::new();
        area.set_size_request(size, size);
        area.set_valign(gtk::Align::Center);
        let pixbuf: std::rc::Rc<RefCell<Option<gdk_pixbuf::Pixbuf>>> =
            std::rc::Rc::new(RefCell::new(None));
        let size = std::rc::Rc::new(std::cell::Cell::new(size));
        let (buf, side) = (pixbuf.clone(), size.clone());
        area.connect_draw(move |_, cr| {
            let s = side.get() as f64;
            let r = (radius as f64).min(s / 2.0);
            cr.new_sub_path();
            cr.arc(s - r, r, r, -std::f64::consts::FRAC_PI_2, 0.0);
            cr.arc(s - r, s - r, r, 0.0, std::f64::consts::FRAC_PI_2);
            cr.arc(
                r,
                s - r,
                r,
                std::f64::consts::FRAC_PI_2,
                std::f64::consts::PI,
            );
            cr.arc(
                r,
                r,
                r,
                std::f64::consts::PI,
                3.0 * std::f64::consts::FRAC_PI_2,
            );
            cr.close_path();
            cr.clip();
            if let Some(pb) = buf.borrow().as_ref() {
                // ya viene cuadrada (`decode_art`); Cairo la reduce con la densidad real de la pantalla
                use gtk::gdk::prelude::GdkContextExt;
                let k = s / pb.width() as f64;
                cr.scale(k, k);
                cr.set_source_pixbuf(pb, 0.0, 0.0);
                let _ = cr.paint();
                return gtk::glib::Propagation::Stop;
            }
            cr.set_source_rgb(0.17, 0.17, 0.18);
            let _ = cr.paint();
            cr.set_source_rgb(0.55, 0.55, 0.58);
            cr.arc(s * 0.42, s * 0.66, s * 0.12, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.rectangle(s * 0.50, s * 0.26, s * 0.06, s * 0.42);
            let _ = cr.fill();
            gtk::glib::Propagation::Proceed
        });
        Self { area, size, pixbuf }
    }

    pub fn set_size(&self, size: i32) {
        self.size.set(size);
        self.area.set_size_request(size, size);
    }

    pub fn set_pixbuf(&self, pb: Option<gdk_pixbuf::Pixbuf>) {
        if *self.pixbuf.borrow() == pb {
            return;
        }
        *self.pixbuf.borrow_mut() = pb;
        self.area.queue_draw();
    }
}
