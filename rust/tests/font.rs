//! Letra elegida por el usuario y brillo de la pantalla.

use isla_dinamica::config::Config;
use isla_dinamica::services::backlight;
use isla_dinamica::ui::{font, style};

const SHEET: &str = ".a { font-size: 10px; font-weight: 700; color: red; }\n.b { font-size:13px }\n.c { min-width: 9px; }\n";

#[test]
fn de_fabrica_la_hoja_no_cambia() {
    assert_eq!(font::css(SHEET), SHEET);
    assert_eq!(Config::default().font(), ("", 100, 0));
}

#[test]
fn tamano_grosor_y_familia() {
    font::set("IBM Plex Sans", 120, 200);
    let css = font::css(SHEET);
    for part in [".a { font-size: 12.00px; font-weight: 900; color: red; }", ".b { font-size: 15.60px }", "min-width: 9px",
                 "window { font-size: 120%; font-weight: 600; }", "* { font-family: \"IBM Plex Sans\"; }"] {
        assert!(css.contains(part), "falta {part} en {css}");
    }
}

#[test]
fn valores_raros_no_rompen_la_hoja() {
    for bad in ["a\"; } * { color: red", "a\\", "a\nb"] {
        font::set(bad, 100, 0);
        assert_eq!(font::current().family, "", "{bad}");
    }
    font::set(" Ubuntu ", 9999, -9999);
    assert_eq!(font::current(), font::Font { family: "Ubuntu".into(), percent: 150, weight: -200 });
    font::set("", 0, 9999);
    assert_eq!((font::current().percent, font::current().weight), (90, 200));
    let c = Config::from_json(r#"{"font": 3, "font_scale": "x", "font_weight": -99999999999}"#);
    assert_eq!(c.font(), ("", 100, -999));
    assert_eq!(Config::from_json(r#"{"font_scale": -5}"#).font().1, 0);
}

#[test]
fn la_isla_crece_con_la_letra_pero_no_encoge() {
    let base = style::SIZES[1];
    font::set("", 90, 0);
    style::set_size("compacto", true);
    assert_eq!((style::size().h, style::size().panel), (base.h, base.panel));
    font::set("", 150, 0);
    style::set_size("compacto", true);
    assert_eq!((style::size().h, style::size().panel, style::size().bub), (48, 585, 39));
}

#[test]
fn buscador_de_fuentes() {
    let all: Vec<String> = ["DejaVu Sans", "Noto Sans", "Noto Serif", "Sans Dos", "Ubuntu Sans"].map(String::from).into();
    assert!(font::search(&all, "  ", 6).is_empty());
    assert_eq!(font::search(&all, "SANS", 3), ["Sans Dos", "DejaVu Sans", "Noto Sans"]);
    assert!(font::search(&all, "zzz", 6).is_empty());
}

#[test]
fn brillo_se_lee_y_nunca_apaga_la_pantalla() {
    let class = std::env::temp_dir().join(format!("isla-brillo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&class);
    assert_eq!(backlight::read(&class), None, "sin pantalla ajustable");
    let add = |name: &str, kind: &str, now: &str, max: &str| {
        let d = class.join(name);
        std::fs::create_dir_all(&d).unwrap();
        for (f, v) in [("type", kind), ("brightness", now), ("max_brightness", max)] {
            std::fs::write(d.join(f), format!("{v}\n")).unwrap();
        }
    };
    add("roto", "firmware", "3", "0");
    assert_eq!(backlight::read(&class), None, "un máximo de 0 no vale");
    add("intel", "raw", "4800", "19200");
    assert_eq!(backlight::read(&class), Some(0.25));
    add("acpi", "firmware", "5", "10");
    assert_eq!(backlight::read(&class), Some(0.5), "manda el firmware");
    std::fs::remove_dir_all(&class).unwrap();
    assert_eq!([backlight::raw(0.0, 19200), backlight::raw(1.0, 19200), backlight::raw(9.0, 7), backlight::raw(0.0, 7)], [960, 19200, 7, 1]);
}
