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

/// Rectángulo redondeado. Cada esquina son dos curvas: con una sola, una píldora acaba en punta.
pub fn round_path(w: f64, h: f64, radius: f64) -> Vec<Seg> {
    use Seg::*;
    let r = radius.min(w / 2.0).min(h / 2.0);
    let k = r * (1.0 - (std::f64::consts::PI / 8.0).tan());
    let m = r * (1.0 - std::f64::consts::FRAC_1_SQRT_2);
    vec![
        Move((r, 0.0)),
        Line((w - r, 0.0)),
        Quad((w - k, 0.0), (w - m, m)),
        Quad((w, k), (w, r)),
        Line((w, h - r)),
        Quad((w, h - k), (w - m, h - m)),
        Quad((w - k, h), (w - r, h)),
        Line((r, h)),
        Quad((k, h), (m, h - m)),
        Quad((0.0, h - k), (0.0, h - r)),
        Line((0.0, r)),
        Quad((0.0, k), (m, m)),
        Quad((k, 0.0), (r, 0.0)),
    ]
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

/// `rgb` para lo que escribe el usuario: `#rrggbb`, con o sin almohadilla.
pub fn parse(text: &str) -> Option<Rgb> {
    let t = text.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    (t.len() == 6 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| rgb(&format!("#{t}")))
}

pub fn hex((r, g, b): Rgb) -> String {
    let c = |v: f64| (v * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", c(r), c(g), c(b))
}

pub type Own = [Option<Rgb>; 2];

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
    pub fg: Rgb,
    pub muted: Rgb,
    /// Naranja, verde, rojo y azul para texto, en el orden de `ACCENTS`.
    pub accents: [Rgb; 4],
    pub light: bool,
    /// Color de las barras y de lo encendido, y el del texto que va encima.
    pub main: [Rgb; 2],
    /// Separada del borde de la pantalla y redondeada por los cuatro lados; si no, muesca.
    pub floating: bool,
    /// Radio de la isla, de las burbujas y de los botones del panel.
    pub radius: [f64; 3],
    /// Primario y secundario elegidos por el usuario; `None` es el del tema.
    pub own: Own,
}

/// Temas en el orden en que se eligen: clave y nombre.
pub const THEMES: [(&str, &str); 7] = [
    ("W", "Windows"), ("I", "iOS"), ("M", "Material"), ("A", "Muesca"), ("B", "Cristal"), ("C", "Aurora"), ("D", "Papel"),
];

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
        fg: rgb("#ffffff"),
        muted: rgb("#d5d8e2"),
        accents: PASTEL.map(rgb),
        light: false,
        main: ["#f5f5f7", "#16181d"].map(rgb),
        floating: false,
        radius: [RADIUS, 99.0, 12.0],
        own: [None; 2],
    };
    let themed = Skin { floating: true, light: !dark, ..glass.clone() };
    match key {
        "W" => Skin {
            key: 'W',
            name: "Windows",
            fill: vec![rgb(if dark { "#202020" } else { "#f3f3f3" })],
            alpha: 0.90,
            panel: 0.95,
            edge: if dark { white(0.12, 0.12) } else { [(0.0, 0.0, 0.0, 0.10), (0.0, 0.0, 0.0, 0.16)] },
            fg: rgb(if dark { "#ffffff" } else { "#1a1a1a" }),
            muted: rgb(if dark { "#c8c8c8" } else { "#4a4a4a" }),
            accents: if dark { PASTEL } else { DEEP }.map(rgb),
            main: if dark { ["#60cdff", "#00202e"] } else { ["#005fb8", "#ffffff"] }.map(rgb),
            radius: [8.0, 8.0, 4.0],
            ..themed
        },
        "I" => Skin {
            key: 'I',
            name: "iOS",
            fill: vec![rgb(if dark { "#000000" } else { "#fafafc" })],
            alpha: if dark { 1.0 } else { 0.94 },
            panel: if dark { 1.0 } else { 0.97 },
            edge: white(0.0, 0.07),
            fg: rgb(if dark { "#ffffff" } else { "#111111" }),
            muted: rgb(if dark { "#a1a1a6" } else { "#5b5b60" }),
            accents: if dark { VIVID } else { DEEP }.map(rgb),
            main: if dark { ["#30d158", "#00280c"] } else { ["#1b7a36", "#ffffff"] }.map(rgb),
            radius: [30.0, 99.0, 14.0],
            ..themed
        },
        "M" => Skin {
            key: 'M',
            name: "Material",
            fill: vec![rgb(if dark { "#211f26" } else { "#f3edf7" })],
            alpha: 1.0,
            panel: 1.0,
            edge: white(0.0, 0.0),
            fg: rgb(if dark { "#e6e0e9" } else { "#1d1b20" }),
            muted: rgb(if dark { "#cac4d0" } else { "#49454f" }),
            accents: if dark { PASTEL } else { DEEP }.map(rgb),
            main: if dark { ["#d0bcff", "#381e72"] } else { ["#6750a4", "#ffffff"] }.map(rgb),
            radius: [24.0, 12.0, 12.0],
            ..themed
        },
        "A" => Skin {
            key: 'A',
            name: "Muesca",
            fill: vec![(0.0, 0.0, 0.0)],
            alpha: 1.0,
            panel: 1.0,
            edge: white(0.0, 0.07),
            fg: rgb("#f5f5f7"),
            muted: rgb("#a1a1a6"),
            accents: VIVID.map(rgb),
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
                muted: rgb("#efe8fa"),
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
            fg: rgb("#f5f5f7"),
            muted: rgb("#c4c7d0"),
            ..glass
        },
        "D" => Skin {
            key: 'D',
            name: "Papel",
            fill: vec![rgb("#f7f6f3")],
            alpha: 0.84,
            panel: 0.94,
            edge: white(0.6, 1.0),
            fg: rgb("#16181d"),
            muted: rgb("#4c515c"),
            accents: DEEP.map(rgb),
            light: true,
            main: ["#16181d", "#ffffff"].map(rgb),
            ..glass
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

const BLACK: Rgb = (0.0, 0.0, 0.0);
const WHITE: Rgb = (1.0, 1.0, 1.0);

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let m = |a: f64, b: f64| a + (b - a) * t;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// Negro o blanco, el que mejor se lea sobre `back` (siempre pasa de 4,5:1).
fn ink(back: Rgb) -> Rgb {
    if contrast(BLACK, back) > contrast(WHITE, back) { BLACK } else { WHITE }
}

/// El menor contraste de `c` sobre `fill` con lo que se transparente detrás, sea negro o blanco.
fn worst(c: Rgb, fill: Rgb, alpha: f64) -> f64 {
    contrast(c, mix(BLACK, fill, alpha)).min(contrast(c, mix(WHITE, fill, alpha)))
}

/// `c` acercado a `goal` lo justo para cumplir `ok`.
fn toward(c: Rgb, goal: Rgb, ok: impl Fn(Rgb) -> bool) -> Rgb {
    (0..50).map(|i| mix(c, goal, i as f64 / 50.0)).find(|c| ok(*c)).unwrap_or(goal)
}

/// El tema con los colores del usuario. El texto y los colores de estado se ajustan para leerse siempre.
pub fn with_colors(mut skin: Skin, own: Own) -> Skin {
    let [primary, secondary] = own;
    if own == [None; 2] {
        return skin;
    }
    skin.own = own;
    if let Some(fill) = secondary {
        let fg = ink(fill);
        skin.fill = vec![fill];
        skin.fg = fg;
        skin.light = fg == BLACK;
        for a in [&mut skin.alpha, &mut skin.panel] {
            while *a < 1.0 && worst(fg, fill, *a) < 4.5 {
                *a = (*a + 0.02).min(1.0);
            }
        }
        let alpha = skin.alpha.min(skin.panel);
        let read = |c| toward(c, fg, |c| worst(c, fill, alpha) >= 4.5);
        skin.muted = read(mix(fg, fill, 0.3));
        skin.accents = if skin.light { DEEP } else { PASTEL }.map(|c| read(rgb(c)));
        let line = |a| (fg.0, fg.1, fg.2, a);
        skin.edge = if skin.light { [line(0.10), line(0.16)] } else { [line(0.05), line(0.22)] };
    }
    let main = toward(primary.unwrap_or(skin.main[0]), skin.fg, |c| skin.fill.iter().all(|f| contrast(c, *f) >= 3.0));
    skin.main = [main, ink(main)];
    skin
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
    if skin.own[1].is_some() {
        return skin;
    }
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
    let mut css = CSS.replace("rgba(255,255,255,0.55)", &hex(skin.muted));
    for (old, new) in [
        ("#8e8e93", skin.muted),
        ("#a1a1a6", skin.muted),
        ("#f5f5f7", skin.fg),
        // los globos de ayuda, con el fondo del tema: en los claros el texto es oscuro
        ("#1c1c1e", skin.fill[0]),
    ] {
        css = css.replace(old, &hex(new));
    }
    if skin.light {
        css = css.replace("rgba(255,255,255,", "rgba(0,0,0,");
    }
    for (k, v) in crate::ui::style::ACCENTS.iter().zip(skin.accents) {
        css += &format!(".{k} {{ color: {}; }}\n", hex(v));
    }
    css += &format!(
        "button.chip.danger label {{ color: {}; }}\n.pop {{ color: {}; }}\n",
        hex(skin.accents[2]), hex(skin.accents[3])
    );
    if skin.floating || skin.own != [None; 2] {
        let [main, over] = skin.main.map(hex);
        css += &format!(
            "button.chip.on, button.tile.on, button.tile.on:hover, .badge.new, scale highlight {{ background: {main}; }}\n\
             button.chip.on label, button.tile.on *, .badge.new {{ color: {over}; }}\n\
             button.look.on {{ border-color: {main}; }}\n"
        );
    }
    if skin.floating {
        let r = skin.radius[2];
        css += &format!(
            "button.act, button.row, button.work, button.look, button.chip, button.big, .wtile, entry {{ border-radius: {r}px; }}\n"
        );
    }
    css
}

/// Windows lleva los botones redondos en cuadrado; va tras la talla, que también fija su radio.
fn squares(skin: &Skin) -> &'static str {
    match skin.key {
        'W' => "button.tile, button.ctrl, button.close { border-radius: 4px; }\n",
        _ => "",
    }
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
        let _ = p.load_from_data(crate::ui::font::css(&(css_for(&skin) + crate::ui::style::size().css() + squares(&skin))).as_bytes());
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
