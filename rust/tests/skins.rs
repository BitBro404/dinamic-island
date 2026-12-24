//! Estilos: el texto se lee sobre cualquier fondo y la forma nace del borde (`test_skins.py`).

use isla_dinamica::config::Config;
use isla_dinamica::ui::skins::{
    contrast, css_for, notch_path, rgb, skin_for, tinted, weather_tint, Rgb, Seg, Skin, FLARE,
};

fn over(c: Rgb, a: f64, b: f64) -> Rgb {
    let m = |x: f64| x * a + b * (1.0 - a);
    (m(c.0), m(c.1), m(c.2))
}

fn check(skin: &Skin) {
    for back in [0.0, 1.0] {
        for fill in &skin.fill {
            for alpha in [skin.alpha, skin.panel] {
                for text in [skin.fg, skin.muted] {
                    let c = contrast(rgb(text), over(*fill, alpha, back));
                    assert!(c >= 4.5, "{} {text} {alpha} {back}: {c}", skin.name);
                }
            }
            for text in skin.accents {
                let c = contrast(rgb(text), over(*fill, skin.panel, back));
                assert!(c >= 4.5, "{} {text} {back}: {c}", skin.name);
            }
        }
    }
}

#[test]
fn texto_legible_sobre_cualquier_fondo() {
    for key in ["A", "B", "C", "D"] {
        check(&skin_for(key, false));
        check(&skin_for(key, true));
    }
    for color in [(1.0, 1.0, 1.0), (1.0, 1.0, 0.0), (0.0, 1.0, 1.0)] {
        check(&tinted(skin_for("C", false), Some(color)));
    }
    for kind in ["rain", "heavy-rain", "storm", "snow", "fog", "cloudy", "clear-night"] {
        check(&tinted(skin_for("C", false), weather_tint(kind)));
    }
    let b = skin_for("B", false);
    assert_eq!(tinted(b.clone(), Some((1.0, 0.0, 0.0))), b);
}

#[test]
fn estilo_por_defecto_y_papel() {
    assert_eq!(skin_for("Z", false).key, 'B');
    assert_eq!(Config::default().style(), "B");
    assert!(skin_for("D", false).light && !skin_for("D", true).light);
    assert!(!css_for(&skin_for("D", false)).contains("rgba(255,255,255"));
    assert!(!Config::default().feature("tab_hide"));
}

fn points(s: &Seg) -> Vec<(f64, f64)> {
    match *s {
        Seg::Move(p) | Seg::Line(p) => vec![p],
        Seg::Quad(c, p) => vec![c, p],
    }
}

#[test]
fn la_muesca_nace_del_borde() {
    for (edge, side, value) in [
        ("top", false, 0.0),
        ("bottom", false, 44.0),
        ("left", true, 0.0),
        ("right", true, 300.0),
    ] {
        let path = notch_path(Some(edge), 300.0, 44.0);
        let end = |s: &Seg| *points(s).last().unwrap();
        let (a, b) = (end(&path[0]), end(path.last().unwrap()));
        let (on_edge, along, size) = if side {
            ((a.0, b.0), (a.1, b.1), 44.0)
        } else {
            ((a.1, b.1), (a.0, b.0), 300.0)
        };
        assert_eq!(on_edge, (value, value), "{edge}");
        assert_eq!(along, (-FLARE, size + FLARE), "{edge}");
    }
}

#[test]
fn tamanos_minimos_no_se_cruzan() {
    for edge in [Some("top"), Some("right"), None] {
        for (w, h) in [(1.0, 1.0), (150.0, 8.0), (8.0, 150.0)] {
            for (x, y) in notch_path(edge, w, h).iter().flat_map(points) {
                assert!((-FLARE..=w + FLARE).contains(&x) && (-FLARE..=h + FLARE).contains(&y));
            }
        }
    }
}
