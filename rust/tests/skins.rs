//! Estilos: el texto se lee sobre cualquier fondo y la forma nace del borde (`test_skins.py`).

use isla_dinamica::config::Config;
use isla_dinamica::ui::skins::{
    contrast, css_for, notch_path, skin_for, round_path, tinted, weather_tint, Rgb, THEMES, Seg, Skin, FLARE, hex, parse, with_colors,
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
                    let c = contrast(text, over(*fill, alpha, back));
                    assert!(c >= 4.5, "{} {text:?} {alpha} {back}: {c}", skin.name);
                }
            }
            for text in skin.accents {
                let c = contrast(text, over(*fill, skin.panel, back));
                assert!(c >= 4.5, "{} {text:?} {back}: {c}", skin.name);
            }
        }
    }
}

#[test]
fn texto_legible_sobre_cualquier_fondo() {
    for (key, name) in THEMES {
        for dark in [false, true] {
            let skin = skin_for(key, dark);
            assert_eq!(skin.name, name);
            check(&skin);
            let [main, over_main] = skin.main;
            assert!(contrast(main, over_main) >= 4.5, "{name}: texto sobre lo encendido");
            assert!(contrast(main, skin.fill[0]) >= 3.0, "{name}: la barra se distingue del fondo");
        }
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
    assert_eq!(Config::default().style(), "M");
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

#[test]
fn flotante_redondeada_y_dentro_de_su_caja() {
    for (w, h, r) in [(200.0, 32.0, 30.0), (200.0, 32.0, 8.0), (1.0, 1.0, 30.0)] {
        let path = round_path(w, h, r);
        let all: Vec<_> = path.iter().flat_map(points).collect();
        assert!(all.iter().all(|(x, y)| (-1e-9..=w + 1e-9).contains(x) && (-1e-9..=h + 1e-9).contains(y)));
        assert_eq!(all.first(), all.last(), "contorno cerrado");
    }
}

#[test]
fn tallas_y_sitio_de_un_tema_flotante() {
    use isla_dinamica::ui::paint::pad_for;
    use isla_dinamica::ui::style::{set_size, size, FLOAT, SIZES};
    assert!(SIZES.windows(2).all(|s| s[0].h > s[1].h && s[0].panel > s[1].panel && s[1].bub < s[1].h));
    set_size("mini", true);
    assert_eq!((size().h, size().gap), (26, FLOAT));
    set_size("no-existe", false);
    assert_eq!((size().key, size().gap), ("compacto", 14));
    assert_eq!(pad_for("top", "compact", true), (1, 6, 1, 1));
    assert_eq!(pad_for("right", "panel", true), (1, 1, 6, 1));
    // escondida o con un tema de muesca, pegada al borde como siempre
    assert_eq!(pad_for("top", "tab", true), (12, 0, 12, 0));
    assert_eq!(pad_for("top", "compact", false), (12, 0, 12, 0));
}

#[test]
fn colores_propios_siempre_legibles() {
    let pick = ["#000000", "#ffffff", "#808080", "#767676", "#ff0000", "#00ff00", "#0000ff", "#ffd60a", "#10233f", "#f1e9dc"];
    let all: Vec<_> = pick.iter().map(|c| parse(c)).chain([None]).collect();
    for (key, name) in THEMES {
        for dark in [false, true] {
            for p in &all {
                for s in &all {
                    let skin = with_colors(skin_for(key, dark), [*p, *s]);
                    check(&skin);
                    let [main, text] = skin.main;
                    assert!(contrast(main, text) >= 4.5, "{name} {p:?} {s:?}: texto sobre lo encendido");
                    assert!(skin.fill.iter().all(|f| contrast(main, *f) >= 3.0), "{name} {p:?} {s:?}: barra y fondo");
                    assert!(s.is_none_or(|s| skin.fill == [s]), "el fondo es el elegido, sin retoques");
                }
            }
        }
    }
}

#[test]
fn colores_propios_casos_limite() {
    for bad in ["", "#", "#12345", "#1234567", "#ggg000", "rojo", "#é1234", "+12345"] {
        assert_eq!(parse(bad), None, "{bad}");
    }
    assert_eq!(parse(" 3366FF ").map(hex).as_deref(), Some("#3366ff"));
    let m = skin_for("M", true);
    assert_eq!(with_colors(m.clone(), [None; 2]), m);
    let blue = parse("#60cdff");
    assert_eq!(with_colors(m, [blue, None]).main[0], blue.unwrap(), "si ya se distingue, no se toca");
    // los temas de muesca llevan el primario a los botones, y solo si se eligió
    assert!(css_for(&with_colors(skin_for("A", true), [blue, None])).contains("button.chip.on, button.tile.on, button.tile.on:hover, .badge.new, scale highlight { background: #60cdff"));
    assert!(!css_for(&skin_for("A", true)).contains("scale highlight { background: #60cdff"));
    // un fondo propio no se tiñe con la carátula
    let c = with_colors(skin_for("C", true), [None, blue]);
    assert_eq!(tinted(c.clone(), Some((1.0, 0.0, 0.0))), c);
    let conf = Config::from_json(r##"{"primary":"#60cdff","secondary":"nada"}"##);
    assert_eq!(conf.colors(), [blue, None]);
    assert_eq!(Config::default().colors(), [None; 2]);
}
