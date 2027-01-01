//! Lógica pura del panel expandido (sin GTK): vista, tap, plegado, rueda, tamaño y `LiveCtx`.

use isla_dinamica::core::{AudioSnapshot, CoreState};
use isla_dinamica::pages::data::Battery;
use isla_dinamica::panel::{
    collapse_page, live_ctx, panel_height, panel_width, scroll_delta, stack_request, tap_page,
};

#[test]
fn tap_en_compacta_abre_inicio_o_la_pagina_de_la_burbuja() {
    assert_eq!(tap_page("compact", None, 5.0).as_deref(), Some("home"));
    assert_eq!(
        tap_page("compact", Some("notifs"), 5.0).as_deref(),
        Some("notifs")
    );
    // Recién soltada tras arrastrar: no es un clic (`_drag_end < 0.3` del original).
    assert_eq!(tap_page("compact", None, 0.1), None);
    // En otras vistas el clic es de sus propios botones.
    assert_eq!(tap_page("panel", None, 5.0), None);
    assert_eq!(tap_page("card", None, 5.0), None);
}

#[test]
fn plegar_vuelve_a_inicio_o_a_grabacion() {
    assert_eq!(collapse_page(false), "home");
    assert_eq!(collapse_page(true), "record");
}

#[test]
fn rueda_solo_en_compacta_o_tarjeta() {
    assert_eq!(scroll_delta("compact", 1), Some(5));
    assert_eq!(scroll_delta("card", -1), Some(-5));
    assert_eq!(scroll_delta("panel", 1), None);
    assert_eq!(scroll_delta("alert", 1), None);
}

#[test]
fn panel_cabe_en_la_pantalla_y_crece_con_la_letra() {
    use isla_dinamica::ui::{font, style};
    assert_eq!((panel_width(300), panel_height(300, 1080)), (460, 300));
    assert_eq!((panel_width(500), panel_height(900, 1080), panel_height(900, 800)), (500, 864, 640));
    font::set("", 150, 0);
    style::set_size("actual", false);
    assert_eq!(panel_width(300), 690);
    font::set("", 100, 0);
    style::set_size("actual", false);
}

#[test]
fn el_stack_descuenta_las_burbujas_como_el_original() {
    // `_anim_step`: horizontal resta la extensión al ancho; vertical, al alto.
    let ext = isla_dinamica::ui::bubbles::bubble_extension(2);
    assert_eq!(
        stack_request("compact", (300, 34), false, 2),
        (300 - ext, 34)
    );
    assert_eq!(
        stack_request("compact", (34, 300), true, 2),
        (34, 300 - ext)
    );
    assert_eq!(stack_request("panel", (460, 400), false, 2), (460, 400));
    assert_eq!(stack_request("compact", (0, 0), false, 0), (1, 1));
}

#[test]
fn live_ctx_lleva_reloj_bateria_y_volumen_del_core() {
    let mut core = CoreState::new();
    core.set_audio(AudioSnapshot {
        volume: 0.42,
        muted: true,
        ..Default::default()
    });
    let bat = Battery {
        present: true,
        percent: 81.0,
        charging: true,
        limit: None,
    };
    let ctx = live_ctx(&core, 1_700_000_000.0, bat);
    assert_eq!(ctx.now, 1_700_000_000.0);
    assert!(ctx.clock24);
    assert!(ctx.battery.present);
    assert_eq!(ctx.battery.percent, 81.0);
    assert_eq!(ctx.volume.value, 0.42);
    assert!(ctx.volume.muted);
}

#[test]
fn bateria_desde_sysfs() {
    use isla_dinamica::panel::read_battery;
    let base = std::env::temp_dir().join(format!("isla-bat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    // Sin batería (sobremesa): no presente.
    std::fs::create_dir_all(base.join("AC")).unwrap();
    std::fs::write(base.join("AC/type"), "Mains\n").unwrap();
    assert!(!read_battery(&base).present);
    std::fs::create_dir_all(base.join("BAT0")).unwrap();
    std::fs::write(base.join("BAT0/type"), "Battery\n").unwrap();
    std::fs::write(base.join("BAT0/capacity"), "73\n").unwrap();
    std::fs::write(base.join("BAT0/status"), "Charging\n").unwrap();
    let b = read_battery(&base);
    assert!(b.present);
    assert_eq!(b.percent, 73.0);
    assert!(b.charging);
    std::fs::write(base.join("BAT0/status"), "Discharging\n").unwrap();
    assert!(!read_battery(&base).charging);
    std::fs::remove_dir_all(&base).unwrap();
}
