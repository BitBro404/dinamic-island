//! Estilos de la isla (A muesca, B cristal, C aurora, D papel) y su forma. Espejo de `ui/skins.py`.

use crate::ui::style::CSS;
use std::cell::RefCell;

pub type Rgb = (f64, f64, f64);
pub type Rgba = (f64, f64, f64, f64);
type P = (f64, f64);

/// Esquina cóncava junto al borde y esquina redondeada de fuera.
pub const FLARE: f64 = 12.0;
pub const RADIUS: f64 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Move(P),
    Line(P),
    /// Curva cuadrática: punto de control y final.
    Quad(P, P),
}

/// Contorno de una muesca de w×h que nace del borde `edge`; queda abierto en el borde de la pantalla.
/// Sin borde (mientras se arrastra) es un rectángulo redondeado.
pub fn notch_path(edge: Option<&str>, w: f64, h: f64) -> Vec<Seg> {
    use Seg::*;
    let side = matches!(edge, Some("left" | "right"));
    let (along, deep) = if side { (h, w) } else { (w, h) };
    let r = RADIUS.min(along / 2.0).min(deep / 2.0);
    let Some(edge) = edge else {
        return vec![
            Move((r, 0.0)),
            Line((w - r, 0.0)),
            Quad((w, 0.0), (w, r)),
            Line((w, h - r)),
            Quad((w, h), (w - r, h)),
            Line((r, h)),
            Quad((0.0, h), (0.0, h - r)),
            Line((0.0, r)),
            Quad((0.0, 0.0), (r, 0.0)),
        ];
    };
    let f = FLARE.min(deep / 2.0);
    let place = |(u, v): P| match edge {
        "bottom" => (u, h - v),
        "left" => (v, u),
        "right" => (w - v, u),
        _ => (u, v),
    };
    [
        Move((-f, 0.0)),
        Quad((0.0, 0.0), (0.0, f)),
        Line((0.0, deep - r)),
        Quad((0.0, deep), (r, deep)),
        Line((along - r, deep)),
        Quad((along, deep), (along, deep - r)),
        Line((along, f)),
        Quad((along, 0.0), (along + f, 0.0)),
    ]
    .into_iter()
    .map(|s| match s {
        Move(p) => Move(place(p)),
        Line(p) => Line(place(p)),
        Quad(c, p) => Quad(place(c), place(p)),
    })
    .collect()
}

pub fn rgb(hexa: &str) -> Rgb {
    let c = |i: usize| u8::from_str_radix(&hexa[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
    (c(1), c(3), c(5))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Skin {
    pub key: char,
    pub name: &'static str,
    /// Colores del fondo, de un extremo al otro.
    pub fill: Vec<Rgb>,
    /// Opacidad en reposo.
    pub alpha: f64,
    /// Opacidad del panel y las tarjetas (más texto: más opaco).
    pub panel: f64,
    /// Filo junto al borde de la pantalla y en el lado de fuera.
    pub edge: [Rgba; 2],
    pub fg: &'static str,
    pub muted: &'static str,
    /// Naranja, verde, rojo y azul para texto, en el orden de `ACCENTS`.
    pub accents: [&'static str; 4],
    pub light: bool,
}

const VIVID: [&str; 4] = ["#ff9f0a", "#30d158", "#ff453a", "#0a84ff"];
const PASTEL: [&str; 4] = ["#ffc266", "#5fe08a", "#ffb0a8", "#9dcbff"];
const DEEP: [&str; 4] = ["#8a4500", "#12602a", "#b3150f", "#0a4fb0"];

/// El estilo elegido (lo desconocido vuelve a «B»); «D» sigue el modo claro u oscuro del sistema.
pub fn skin_for(key: &str, dark: bool) -> Skin {
    let white = |a: f64, b: f64| [(1.0, 1.0, 1.0, a), (1.0, 1.0, 1.0, b)];
    let glass = Skin {
        key: 'B',
        name: "Cristal",
        fill: vec![rgb("#12141c")],
        alpha: 0.70,
        panel: 0.88,
        edge: white(0.10, 0.65),
        fg: "#ffffff",
        muted: "#d5d8e2",
        accents: PASTEL,
        light: false,
    };
    match key {
        "A" => Skin {
            key: 'A',
            name: "Muesca",
            fill: vec![(0.0, 0.0, 0.0)],
            alpha: 1.0,
            panel: 1.0,
            edge: white(0.0, 0.07),
            fg: "#f5f5f7",
            muted: "#a1a1a6",
            accents: VIVID,
            ..glass
        },
        "C" => {
            let ((ar, ag, ab), (br, bg, bb)) = (rgb("#8f7bff"), rgb("#ffb27a"));
            Skin {
                key: 'C',
                name: "Aurora",
                fill: vec![rgb("#1d1340"), rgb("#4a1a49"), rgb("#6b3226")],
                alpha: 0.88,
                panel: 0.94,
                edge: [(ar, ag, ab, 0.5), (br, bg, bb, 0.9)],
                muted: "#efe8fa",
                ..glass
            }
        }
        "D" if dark => Skin {
            key: 'D',
            name: "Papel",
            fill: vec![rgb("#1c1d21")],
            alpha: 0.84,
            panel: 0.94,
            edge: white(0.05, 0.22),
            fg: "#f5f5f7",
            muted: "#c4c7d0",
            ..glass
        },
        "D" => Skin {
            key: 'D',
            name: "Papel",
            fill: vec![rgb("#f7f6f3")],
            alpha: 0.84,
            panel: 0.94,
            edge: white(0.6, 1.0),
            fg: "#16181d",
            muted: "#4c515c",
            accents: DEEP,
            light: true,
        },
        _ => glass,
    }
}

pub fn luminance((r, g, b): Rgb) -> f64 {
    let lin = |c: f64| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Aurora sin música: el color sale del clima; lo que no está aquí usa el del estilo.
pub fn weather_tint(kind: &str) -> Option<Rgb> {
    Some(match kind {
        "drizzle" | "rain" => (0.2, 0.5, 0.9),
        "heavy-rain" => (0.2, 0.4, 0.8),
        "storm" => (0.5, 0.35, 0.9),
        "snow" => (0.5, 0.75, 0.95),
        "fog" => (0.5, 0.6, 0.7),
        "cloudy" => (0.4, 0.55, 0.75),
        "clear-night" | "partly-night" => (0.25, 0.3, 0.9),
        _ => return None,
    })
}

/// La aurora con `color` en su extremo, oscurecido hasta que el texto claro se lea encima.
pub fn tinted(mut skin: Skin, color: Option<Rgb>) -> Skin {
    let (Some(mut c), 'C') = (color, skin.key) else {
        return skin;
    };
    let last = skin.fill.len() - 1;
    let limit = luminance(skin.fill[last]);
    while luminance(c) > limit {
        c = (c.0 * 0.9, c.1 * 0.9, c.2 * 0.9);
    }
    skin.fill[last] = c;
    skin
}

/// La hoja de la isla con los colores del estilo.
pub fn css_for(skin: &Skin) -> String {
    let mut css = CSS.replace("rgba(255,255,255,0.55)", skin.muted);
    for (old, new) in [
        ("#8e8e93", skin.muted),
        ("#a1a1a6", skin.muted),
        ("#f5f5f7", skin.fg),
    ] {
        css = css.replace(old, new);
    }
    if skin.light {
        css = css.replace("rgba(255,255,255,", "rgba(0,0,0,");
    }
    for (k, v) in crate::ui::style::ACCENTS.iter().zip(skin.accents) {
        css += &format!(".{k} {{ color: {v}; }}\n");
    }
    css += &format!(
        "button.chip.danger label {{ color: {}; }}\n.pop {{ color: {}; }}\n",
        skin.accents[2], skin.accents[3]
    );
    css
}

thread_local! {
    static CURRENT: RefCell<Skin> = RefCell::new(skin_for("B", false));
    static PROVIDER: gtk::CssProvider = gtk::CssProvider::new();
}

/// El estilo con el que se pinta ahora (todas las ventanas comparten hilo y estilo).
pub fn current() -> Skin {
    CURRENT.with(|s| s.borrow().clone())
}

/// Aplica el estilo a toda la aplicación: colores de Cairo y hoja CSS.
pub fn apply(skin: Skin) {
    use gtk::prelude::CssProviderExt;
    PROVIDER.with(|p| {
        let _ = p.load_from_data(css_for(&skin).as_bytes());
        if let Some(screen) = gtk::gdk::Screen::default() {
            gtk::StyleContext::add_provider_for_screen(
                &screen,
                p,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });
    CURRENT.with(|s| *s.borrow_mut() = skin);
}
