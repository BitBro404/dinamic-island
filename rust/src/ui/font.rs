//! Letra de la isla: familia, tamaño y grosor elegidos en «Temas». De fábrica no cambia nada.

use gtk::pango::prelude::*;
use std::cell::RefCell;

/// Tamaño en %: mínimo, máximo y paso.
pub const SCALE: (u32, u32, u32) = (90, 150, 10);
/// Cuánto se suma al peso de cada texto.
pub const WEIGHTS: [(i32, &str); 3] = [(-200, "Ligera"), (0, "Normal"), (200, "Gruesa")];

#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    /// Vacía: la del tema.
    pub family: String,
    pub percent: u32,
    pub weight: i32,
}

impl Default for Font {
    fn default() -> Self {
        Self { family: String::new(), percent: 100, weight: 0 }
    }
}

thread_local! {
    static CURRENT: RefCell<Font> = RefCell::default();
}

/// Fija la letra; lo que esté fuera de lo que se ofrece se ajusta a lo más parecido.
pub fn set(family: &str, percent: u32, weight: i32) {
    // va entre comillas en la hoja
    let family = if family.contains(['"', '\\']) || family.contains(char::is_control) { "" } else { family.trim() };
    CURRENT.set(Font {
        family: family.into(),
        percent: percent.clamp(SCALE.0, SCALE.1),
        weight: weight.clamp(WEIGHTS[0].0, WEIGHTS[2].0),
    });
}

pub fn current() -> Font {
    CURRENT.with_borrow(Clone::clone)
}

pub fn scale() -> f64 {
    CURRENT.with_borrow(|f| f.percent as f64 / 100.0)
}

/// Cuánto crece la isla para que quepa la letra: con letra pequeña no encoge.
pub fn grow() -> f64 {
    scale().max(1.0)
}

pub fn grown(px: i32) -> i32 {
    (px as f64 * grow()).round() as i32
}

/// Familias instaladas, por orden alfabético.
pub fn installed() -> Vec<String> {
    let Some(ctx) = gtk::gdk::pango_context_get() else { return Vec::new() };
    let mut all: Vec<String> = ctx.list_families().iter().map(|f| f.name().to_string()).collect();
    all.sort_by_key(|f| f.to_lowercase());
    all.dedup();
    all
}

/// Hasta `max` familias que contengan `text`; primero las que empiezan por él.
pub fn search<'a>(all: &'a [String], text: &str, max: usize) -> Vec<&'a str> {
    let t = text.trim().to_lowercase();
    if t.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<&str> = all.iter().map(String::as_str).filter(|f| f.to_lowercase().contains(&t)).collect();
    hits.sort_by_key(|f| !f.to_lowercase().starts_with(&t));
    hits.truncate(max);
    hits
}

/// Cambia el número que sigue a cada `prop:` de la hoja.
fn each(css: &str, prop: &str, f: impl Fn(f64) -> String) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find(prop) {
        let (head, tail) = rest.split_at(i + prop.len());
        out += head;
        let tail = tail.trim_start();
        let n = tail.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(tail.len());
        match tail[..n].parse() {
            Ok(v) => out += &format!(" {}", f(v)),
            Err(_) => out += &tail[..n],
        }
        rest = &tail[n..];
    }
    out + rest
}

/// La hoja con la letra elegida.
pub fn css(sheet: &str) -> String {
    let f = current();
    if f == Font::default() {
        return sheet.into();
    }
    let k = scale();
    let sheet = each(sheet, "font-size:", |v| format!("{:.2}", v * k));
    let mut sheet = each(&sheet, "font-weight:", |v| format!("{}", (v as i32 + f.weight).clamp(100, 900)));
    // los textos sin tamaño propio heredan el de la ventana
    sheet += &format!("window {{ font-size: {}%; font-weight: {}; }}\n", f.percent, 400 + f.weight);
    if !f.family.is_empty() {
        sheet += &format!("* {{ font-family: \"{}\"; }}\n", f.family);
    }
    sheet
}
