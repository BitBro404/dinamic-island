//! Contratos T3: geometría de acople, gestos, monitores y relanzamiento X11.
//! Espejo de `legacy/tests/unit/test_dock.py` y `test_placement.py`.

use isla_dinamica::platform::placement::relaunch_env;
use isla_dinamica::ui::dock::{
    dock_xy, drop_position, layer_layout, nearest_edge, x11_origin, LayerLayout,
};
use isla_dinamica::window::{escape_closes, is_drag, is_tap, leave_delay, sync_monitors, MonitorChange};

const MW: f64 = 1920.0;
const MH: f64 = 1080.0;
const GAP: f64 = 6.0;

fn capas(anchors: &[&str], top: i32, right: i32, bottom: i32, left: i32) -> LayerLayout {
    LayerLayout {
        anchors: anchors.iter().map(|s| s.to_string()).collect(),
        margins: [top, right, bottom, left],
    }
}

#[test]
fn acople_bordes_y_sin_salir_de_pantalla() {
    assert_eq!(nearest_edge(960.0, 10.0, MW, MH), "top");
    assert_eq!(nearest_edge(960.0, 1070.0, MW, MH), "bottom");
    assert_eq!(nearest_edge(5.0, 540.0, MW, MH), "left");
    assert_eq!(nearest_edge(1915.0, 540.0, MW, MH), "right");

    assert_eq!(
        dock_xy(Some("top"), Some(0.5), 200.0, 34.0, MW, MH, GAP, None),
        (860.0, 6.0)
    );
    assert_eq!(
        dock_xy(Some("bottom"), Some(0.5), 200.0, 34.0, MW, MH, GAP, None),
        (860.0, MH - 34.0 - GAP)
    );
    assert_eq!(
        dock_xy(Some("left"), Some(0.5), 34.0, 200.0, MW, MH, GAP, None),
        (6.0, 440.0)
    );
    assert_eq!(
        dock_xy(Some("right"), Some(0.5), 34.0, 200.0, MW, MH, GAP, None),
        (MW - 34.0 - GAP, 440.0)
    );
    assert_eq!(
        dock_xy(Some("top"), Some(0.0), 200.0, 34.0, MW, MH, GAP, None),
        (6.0, 6.0)
    );
    assert_eq!(
        dock_xy(Some("top"), Some(1.0), 200.0, 34.0, MW, MH, GAP, None),
        (MW - 200.0 - GAP, 6.0)
    );
    assert_eq!(
        dock_xy(None, None, 100.0, 34.0, MW, MH, GAP, Some((500.0, 300.0))),
        (450.0, 283.0)
    );
}

#[test]
fn soltar_cerca_del_medio_centra_y_posicion_es_relativa() {
    assert_eq!(drop_position(480.0, 10.0, MW, MH), ("top", 0.25));
    assert_eq!(drop_position(10.0, 270.0, MW, MH), ("left", 0.25));
    assert_eq!(drop_position(1000.0, 10.0, MW, MH), ("top", 0.5));
    assert_eq!(drop_position(900.0, 1070.0, MW, MH), ("bottom", 0.5));
    assert_eq!(drop_position(10.0, 560.0, MW, MH), ("left", 0.5));
}

#[test]
fn layer_layout_crece_alejandose_del_borde() {
    assert_eq!(
        layer_layout(Some("top"), 400.0, 6.0, 200.0, 34.0, MW, MH),
        capas(&["top", "left"], 6, 0, 0, 400)
    );
    assert_eq!(
        layer_layout(Some("bottom"), 400.0, 1040.0, 200.0, 34.0, MW, MH),
        capas(&["bottom", "left"], 0, 0, 6, 400)
    );
    assert_eq!(
        layer_layout(Some("right"), 1880.0, 200.0, 34.0, 200.0, MW, MH),
        capas(&["top", "right"], 200, 6, 0, 0)
    );
    assert_eq!(
        layer_layout(None, 10.0, 20.0, 34.0, 200.0, MW, MH),
        capas(&["top", "left"], 20, 0, 0, 10)
    );

    for w in [200.0, 360.0, 520.0] {
        let (x, y) = dock_xy(Some("top"), Some(0.5), w, 34.0, MW, MH, GAP, None);
        assert_eq!(
            layer_layout(Some("top"), x, y, w, 34.0, MW, MH),
            capas(&["top"], 6, 0, 0, 0)
        );
    }
    let (x, y) = dock_xy(Some("bottom"), Some(0.5), 300.0, 34.0, MW, MH, GAP, None);
    assert_eq!(
        layer_layout(Some("bottom"), x, y, 300.0, 34.0, MW, MH),
        capas(&["bottom"], 0, 0, 6, 0)
    );
    let (x, y) = dock_xy(Some("left"), Some(0.5), 34.0, 300.0, MW, MH, GAP, None);
    assert_eq!(
        layer_layout(Some("left"), x, y, 34.0, 300.0, MW, MH),
        capas(&["left"], 0, 0, 0, 6)
    );

    let (x, _) = dock_xy(Some("top"), Some(0.25), 200.0, 34.0, MW, MH, GAP, None);
    assert_eq!(
        layer_layout(Some("top"), x, 6.0, 200.0, 34.0, MW, MH),
        capas(&["top", "left"], 6, 0, 0, 380)
    );
}

#[test]
fn centro_no_se_mueve_al_crecer_y_x11_suma_origen_del_monitor() {
    for pos in [0.25, 0.5, 0.8] {
        let centros: Vec<f64> = [180.0, 240.0, 400.0]
            .iter()
            .map(|w| dock_xy(Some("top"), Some(pos), *w, 34.0, MW, MH, GAP, None).0 + w / 2.0)
            .collect();
        assert!(centros.iter().all(|c| (c - pos * MW).abs() < 1e-9));
    }
    assert_eq!(x11_origin(100, 6, (1920, 0)), (2020, 6));
    assert_eq!(x11_origin(0, 0, (0, 1080)), (0, 1080));
}

#[test]
fn clic_corto_abre_pagina_y_arrastre_largo_no() {
    assert!(!is_drag(7.0, 0.0));
    assert!(!is_drag(3.0, 4.0));
    assert!(is_drag(8.0, 0.0));
    assert!(is_drag(6.0, 6.0));
    assert!(is_tap(7.0, 0.0, 10.0, 9.5));
    assert!(!is_tap(7.0, 0.0, 10.0, 9.8)); // recién soltado tras arrastrar
    assert!(!is_tap(8.0, 0.0, 10.0, 9.5)); // fue arrastre
}

#[test]
fn salida_espera_segun_pagina_y_espera_de_confirmacion() {
    assert_eq!(leave_delay(0.2, false, false, "home"), 8000); // recién cambió de página
    assert_eq!(leave_delay(5.0, true, false, "home"), 8000); // esperando confirmación
    assert_eq!(leave_delay(5.0, false, false, "home"), 1000);
    assert_eq!(leave_delay(5.0, false, false, "github"), 3000);
}

#[test]
fn monitor_nuevo_con_sesion_bloqueada_se_crea_oculto() {
    assert_eq!(
        sync_monitors(&[], &[1, 2], false),
        vec![MonitorChange::Add(1, false), MonitorChange::Add(2, false),]
    );
    assert_eq!(
        sync_monitors(&[1], &[1, 2], true),
        vec![MonitorChange::Add(2, true)]
    );
    assert_eq!(
        sync_monitors(&[1, 2], &[2], false),
        vec![MonitorChange::Remove(1)]
    );
    assert!(sync_monitors(&[1, 2], &[2, 1], false).is_empty());
    // reconectar un monitor que ya existía no duplica ventana
    assert!(sync_monitors(&[1], &[1], true).is_empty());
}

#[test]
fn relanzamiento_x11_una_sola_vez() {
    assert!(relaunch_env("x11", |_| None).is_none());
    assert!(relaunch_env("layer-shell", |_| None).is_none());
    assert!(relaunch_env("gnome-shell", |_| None).is_none());
    assert!(relaunch_env("toplevel", |_| None).is_none());
    assert_eq!(
        relaunch_env("relaunch-x11", |k| if k == "DISPLAY" {
            Some(":0".into())
        } else {
            None
        }),
        Some(vec![
            ("GDK_BACKEND".into(), "x11".into()),
            ("ISLA_RELAUNCHED".into(), "1".into())
        ])
    );
    assert!(relaunch_env("relaunch-x11", |k| match k {
        "ISLA_RELAUNCHED" => Some("1".into()),
        "DISPLAY" => Some(":0".into()),
        _ => None,
    })
    .is_none());
}

#[test]
fn escape_cierra_salvo_si_hay_texto() {
    assert!(escape_closes(true, None));
    assert!(escape_closes(true, Some("")));
    assert!(!escape_closes(true, Some("llamar a Ana"))); // primero borra lo escrito
    assert!(!escape_closes(false, None));
}
