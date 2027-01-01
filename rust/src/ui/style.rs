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

/// Separación de un tema flotante con el borde de la pantalla y con sus burbujas.
pub const FLOAT: i32 = 6;

/// Medidas de la isla según la talla elegida en «Temas».
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub key: &'static str,
    pub name: &'static str,
    /// Alto de la píldora y los avisos cortos.
    pub h: i32,
    pub bub: i32,
    pub gap: i32,
    /// Ancho en un borde lateral.
    pub side: i32,
    pub panel: i32,
    pub card: i32,
    pub tab_len: i32,
    pub tab_thick: i32,
    /// Margen a los lados del texto.
    pub pad: i32,
    pub icon: i32,
    /// Reglas que encogen letra y botones.
    css: &'static str,
}

pub const SIZES: [Size; 3] = [
    Size {
        key: "actual", name: "Normal", h: H, bub: BUB, gap: BUB_GAP, side: W_SIDE, panel: W_EXP, card: W_CARD,
        tab_len: TAB_LEN, tab_thick: TAB_THICK, pad: 16, icon: 16, css: "",
    },
    Size {
        key: "compacto", name: "Compacto", h: 32, bub: 26, gap: BUB_GAP, side: 48, panel: 390, card: 360,
        tab_len: 120, tab_thick: 6, pad: 12, icon: 14, css: include_str!("compacto.css"),
    },
    Size {
        key: "mini", name: "Mini", h: 26, bub: 22, gap: BUB_GAP, side: 42, panel: 360, card: 320,
        tab_len: 100, tab_thick: 5, pad: 10, icon: 12, css: concat!(include_str!("compacto.css"), include_str!("mini.css")),
    },
];

thread_local! {
    static SIZE: std::cell::Cell<Size> = const { std::cell::Cell::new(SIZES[0]) };
}

/// La talla con la que se dibuja ahora.
pub fn size() -> Size {
    SIZE.get()
}

/// Talla `key` (lo desconocido es «compacto»), crecida según la letra, que se fija antes; un tema flotante no necesita sitio para la esquina cóncava.
pub fn set_size(key: &str, floating: bool) {
    let mut s = *SIZES.iter().find(|s| s.key == key).unwrap_or(&SIZES[1]);
    if floating {
        s.gap = FLOAT;
    }
    for px in [&mut s.h, &mut s.bub, &mut s.side, &mut s.panel, &mut s.card, &mut s.pad, &mut s.icon] {
        *px = crate::ui::font::grown(*px);
    }
    SIZE.set(s);
}

impl Size {
    pub fn css(&self) -> &'static str {
        self.css
    }
}

pub const ACCENTS: [&str; 4] = ["orange", "green", "red", "blue"];

pub const CSS: &str = include_str!("isla.css");
