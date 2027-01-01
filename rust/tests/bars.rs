//! Barras de carga: lo lleno coincide con el valor en los seis estilos.

use gtk::cairo::{Context, Format, ImageSurface};
use isla_dinamica::config::Config;
use isla_dinamica::ui::bars::{animated, current, draw, set, span, STYLES, WIDTH};

const W: i32 = 200;
const H: i32 = 14;

/// Columnas pintadas con el color de lo lleno (rojo) y de lo vacío (azul).
fn columns(kind: &str, value: Option<f64>, t: f64, lw: u32) -> (Vec<i32>, Vec<i32>) {
    let mut img = ImageSurface::create(Format::ARgb32, W, H).unwrap();
    {
        let cr = Context::new(&img).unwrap();
        draw(&cr, kind, (W as f64, H as f64), value, t, (1.0, 0.0, 0.0), ((0.0, 0.0, 1.0), 1.0), lw as f64);
    }
    let stride = img.stride();
    let data = img.data().unwrap();
    let has = |channel: i32| {
        (0..W).filter(|x| (0..H).any(|y| data[(y * stride + x * 4 + channel) as usize] > 200)).collect()
    };
    (has(2), has(0))
}

#[test]
fn lo_lleno_coincide_con_el_valor() {
    for (kind, _) in STYLES {
        for lw in WIDTH.0..=WIDTH.1 {
            let (on, off) = columns(kind, Some(0.5), 0.3, lw);
            let (last, first) = (*on.last().unwrap(), *off.iter().find(|x| **x > 105).unwrap());
            assert!((85..=106).contains(&last), "{kind} {lw}: lleno hasta {last}");
            assert!(first > last, "{kind} {lw}");
            assert!(columns(kind, Some(0.0), 0.3, lw).0.is_empty(), "{kind} {lw}: a cero no hay nada lleno");
            assert!(*columns(kind, Some(1.0), 0.3, lw).0.last().unwrap() > W - 12, "{kind} {lw}: al 100 % llega al final");
        }
    }
}

#[test]
fn valores_raros_y_espera() {
    assert_eq!(span(Some(7.0), 0.0), (0.0, 1.0));
    assert_eq!(span(Some(-1.0), 0.0), (0.0, 0.0));
    assert_eq!(span(Some(f64::NAN), 0.0), (0.0, 0.0));
    for i in 0..100 {
        let (a, b) = span(None, i as f64 * 0.05);
        assert!((0.0..=1.0).contains(&a) && (0.0..=1.0).contains(&b) && a <= b, "{a} {b}");
    }
    assert!(!animated("tradicional", Some(0.5)) && animated("tradicional", None));
    assert!(animated("serpenteante", Some(0.5)) && !animated("serpenteante", Some(0.0)));
}

#[test]
fn preferencias_validas() {
    set("no-existe", 99);
    assert_eq!(current(), ("serpenteante", 6));
    let c = Config::default();
    assert_eq!((c.style(), c.size(), c.bar(), c.bar_width()), ("M", "compacto", "serpenteante", 4));
    let old = Config::from_json(&serde_json::json!({"style": "C", "bar_width": "x", "size": 3}).to_string());
    assert_eq!((old.style(), old.size(), old.bar_width()), ("C", "compacto", 4));
}
