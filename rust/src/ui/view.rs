//! Medidas de la vista: cuánto crece la isla con burbujas.

use crate::ui::bubbles::bubble_extension;

/// Tamaño final de la isla para una vista (`_show` de `window.py`).
pub fn frame_size(view: &str, base: (i32, i32), vertical: bool, bubbles: usize) -> (i32, i32) {
    let (mut w, mut h) = base;
    if view == "compact" {
        let ext = bubble_extension(bubbles);
        if vertical {
            h += ext;
        } else {
            w += ext;
        }
    }
    (w.max(1), h.max(1))
}

/// Ancho del aviso corto según su contenido natural, entre `lo` y `hi` (`_fit` del original).
pub fn fit(natural: i32, lo: i32, hi: i32) -> i32 {
    (natural + 4).min(hi).max(lo)
}
