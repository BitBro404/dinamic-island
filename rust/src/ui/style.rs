//! Medidas y hoja CSS de la isla, espejo de `ui/style.py`.

/// Alto de la muesca compacta y de los avisos cortos.
pub const H: i32 = 44;
/// Ancho de la repisa pegada a un borde lateral.
pub const W_SIDE: i32 = 60;
pub const W_EXP: i32 = 460;
pub const W_CARD: i32 = 420;
/// Diámetro de las burbujas de actividades.
pub const BUB: i32 = 34;
/// Separación con las burbujas: deja sitio a la esquina cóncava.
pub const BUB_GAP: i32 = 14;
pub const BUB_MAX: usize = 3;
pub const DRAG_MIN: f64 = 8.0;
/// Pestaña en reposo: largo y grosor.
pub const TAB_LEN: i32 = 150;
pub const TAB_THICK: i32 = 8;
/// Milisegundos con el ratón encima antes de expandir.
pub const HOVER_DELAY: u64 = 80;

pub const ACCENTS: [&str; 4] = ["orange", "green", "red", "blue"];

pub const CSS: &str = include_str!("isla.css");
