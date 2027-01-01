//! Burbujas de la pestaña (isla escondida): cuelgan del lado contrario al borde de la pantalla.
//!
//! Cinco estilos: A muescas, B gotas, C cuentas colgantes, D pestañas de carpeta (por defecto),
//! E puntos. Arriba cuelgan hacia abajo; abajo, hacia arriba; a izquierda o derecha, hacia el centro.

use crate::ui::bubbles::Activity;
use std::cell::Cell;

pub const STYLES: [(&str, &str); 5] = [("A", "Muescas"), ("B", "Gotas"), ("C", "Cuentas"), ("D", "Carpeta"), ("E", "Puntos")];
pub const DEFAULT: &str = "D";
const GAP: f64 = 4.0;

thread_local! {
    static CURRENT: Cell<&'static str> = const { Cell::new(DEFAULT) };
}

/// Estilo válido para `key`; lo desconocido es D.
pub fn valid(key: &str) -> &'static str {
    STYLES.iter().map(|(k, _)| *k).find(|k| *k == key).unwrap_or(DEFAULT)
}

pub fn set(key: &str) {
    CURRENT.with(|c| c.set(valid(key)));
}

pub fn current() -> &'static str {
    CURRENT.with(Cell::get)
}

/// Texto corto de una burbuja: el % de un agente o «+N».
pub fn text_of(a: &Activity) -> Option<String> {
    a.badge.clone().or_else(|| a.count.map(|n| format!("+{n}")))
}

/// Ancho aproximado del texto en 9 px negrita.
fn text_w(t: &str) -> f64 {
    t.chars().count() as f64 * 6.0
}

/// (a lo largo de la pestaña, cuánto cuelga) de la burbuja `i`.
pub fn slot(style: &str, a: &Activity, i: usize, vertical: bool) -> (f64, f64) {
    let g = crate::ui::font::grow();
    let (l, d) = match style {
        "A" => (24.0, 16.0),
        "B" => (20.0, 24.0),
        "C" => (22.0, [22.0, 30.0, 18.0][i % 3]),
        "E" => (8.0, 9.0),
        _ => match text_of(a) {
            // D: icono y texto; en vertical el texto va hacia fuera
            Some(t) if vertical => (22.0, 22.0 + text_w(&t)),
            Some(t) => (26.0 + text_w(&t), 18.0),
            None => (24.0, 18.0),
        },
    };
    (l * g, d * g)
}

/// Rectángulo (x, y, ancho, alto).
pub type Rect = (f64, f64, f64, f64);

/// Tamaño de la ventana (sin márgenes) para una pestaña de `len`×`thick` con sus burbujas.
pub fn size(style: &str, edge: &str, len: f64, thick: f64, acts: &[Activity]) -> (f64, f64) {
    let vertical = matches!(edge, "left" | "right");
    let slots: Vec<_> = acts.iter().enumerate().map(|(i, a)| slot(style, a, i, vertical)).collect();
    let total = slots.iter().map(|s| s.0).sum::<f64>() + GAP * slots.len().saturating_sub(1) as f64;
    let along = len.max(total);
    let across = thick + slots.iter().map(|s| s.1).fold(0.0, f64::max);
    if vertical { (across, along) } else { (along, across) }
}

/// Pestaña y burbujas dentro de un área de `w`×`h`: centradas a lo largo y pegadas al borde.
pub fn place(style: &str, edge: &str, w: f64, h: f64, len: f64, thick: f64, acts: &[Activity]) -> (Rect, Vec<Rect>) {
    let vertical = matches!(edge, "left" | "right");
    let (along, across) = if vertical { (h, w) } else { (w, h) };
    let slots: Vec<_> = acts.iter().enumerate().map(|(i, a)| slot(style, a, i, vertical)).collect();
    let total = slots.iter().map(|s| s.0).sum::<f64>() + GAP * slots.len().saturating_sub(1) as f64;
    // del lado de la pantalla (0) hacia dentro (across)
    let far = matches!(edge, "bottom" | "right");
    let tab_at = if far { across - thick } else { 0.0 };
    let tab = ((along - len) / 2.0, tab_at, len, thick);
    let mut pos = (along - total) / 2.0;
    let mut rects = Vec::new();
    for (l, d) in slots {
        let at = if far { across - thick - d } else { thick };
        rects.push((pos, at, l, d));
        pos += l + GAP;
    }
    let flip = |r: Rect| if vertical { (r.1, r.0, r.3, r.2) } else { r };
    (flip(tab), rects.into_iter().map(flip).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(badge: Option<&str>) -> Activity {
        Activity { badge: badge.map(String::from), ..Default::default() }
    }

    #[test]
    fn estilo_por_defecto_y_validos() {
        assert_eq!(valid("x"), "D");
        assert_eq!(valid("B"), "B");
        set("C");
        assert_eq!(current(), "C");
        set("zz");
        assert_eq!(current(), "D");
    }

    #[test]
    fn cuelgan_hacia_dentro_segun_el_borde() {
        let acts = [act(None), act(Some("21%"))];
        // arriba: la pestaña en y=0 y las burbujas debajo
        let (w, h) = size("A", "top", 150.0, 8.0, &acts);
        assert_eq!((w, h), (150.0, 24.0));
        let (tab, r) = place("A", "top", w, h, 150.0, 8.0, &acts);
        assert_eq!(tab, (0.0, 0.0, 150.0, 8.0));
        assert_eq!(r[0].1, 8.0);
        assert_eq!(r[0].0, (150.0 - 52.0) / 2.0); // centradas: 24 + 4 + 24
        // abajo: la pestaña al fondo y las burbujas encima
        let (tab, r) = place("A", "bottom", w, h, 150.0, 8.0, &acts);
        assert_eq!((tab.1, r[0].1 + r[0].3), (16.0, 16.0));
        // izquierda: vertical, hacia la derecha
        let (w, h) = size("A", "left", 150.0, 8.0, &acts);
        assert_eq!((w, h), (24.0, 150.0));
        let (tab, r) = place("A", "left", w, h, 150.0, 8.0, &acts);
        assert_eq!((tab.0, tab.2, r[0].0, r[0].2), (0.0, 8.0, 8.0, 16.0));
        // derecha: pegada al borde derecho
        let (tab, r) = place("A", "right", w, h, 150.0, 8.0, &acts);
        assert_eq!((tab.0, r[0].0 + r[0].2), (16.0, 16.0));
    }

    #[test]
    fn carpeta_con_texto_y_ventana_que_crece() {
        let acts: Vec<Activity> = (0..8).map(|_| act(Some("100%"))).collect();
        assert_eq!(slot("D", &acts[0], 0, false), (50.0, 18.0));
        assert_eq!(slot("D", &acts[0], 0, true), (22.0, 46.0));
        // 8 carpetas no caben en 150: la ventana se ensancha
        let (w, _) = size("D", "top", 150.0, 8.0, &acts);
        assert_eq!(w, 8.0 * 50.0 + 7.0 * 4.0);
        assert_eq!(size("E", "top", 150.0, 8.0, &[]), (150.0, 8.0));
    }
}
