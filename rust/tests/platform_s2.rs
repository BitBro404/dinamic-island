//! S2: un bloqueo fallido NUNCA debe apagar la pantalla. Contrato ROJO de T5.

use isla_dinamica::platform::chain::{pick, Tools};
use isla_dinamica::platform::desktop::Desktop;
use isla_dinamica::platform::doctor::all_features;
use isla_dinamica::platform::lock::{after_lock, PowerAction, LOCK_FAILED};
use isla_dinamica::platform::screen;

fn tools() -> Tools {
    Tools::new(|_| false, |_| false, |_| false, String::new)
}

#[test]
fn bloqueo_fallido_no_devuelve_apagado_de_pantalla_y_explica_por_que() {
    assert_eq!(after_lock(false), Err(LOCK_FAILED));
    assert_eq!(
        LOCK_FAILED,
        "No se pudo bloquear la sesión: la pantalla sigue encendida"
    );
}

#[test]
fn solo_un_bloqueo_confirmado_autoriza_apagar_la_pantalla() {
    assert_eq!(after_lock(true), Ok(PowerAction::ScreenOff));
}

#[test]
fn la_cadena_de_bloqueo_es_la_misma_que_explica_el_doctor() {
    let nombres: Vec<&str> = all_features()
        .iter()
        .find(|f| f.title == "Bloqueo")
        .unwrap()
        .methods
        .iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(nombres, isla_dinamica::platform::lock::names());
    assert_eq!(nombres.first(), Some(&"Budgie Screenlock"));
    assert_eq!(nombres.last(), Some(&"xdg-screensaver"));
}

#[test]
fn la_cadena_de_apagado_es_la_misma_que_explica_el_doctor() {
    let nombres: Vec<&str> = all_features()
        .iter()
        .find(|f| f.title == "Apagar pantalla")
        .unwrap()
        .methods
        .iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(nombres, screen::names());
    assert_eq!(nombres.first(), Some(&"wlopm"));
    assert_eq!(nombres.last(), Some(&"xset"));
}

#[test]
fn sin_metodo_de_bloqueo_no_hay_exito() {
    let desktop = Desktop::real();
    assert!(pick(
        &isla_dinamica::platform::lock::methods(),
        &tools(),
        &desktop
    )
    .is_none());
}

#[test]
fn la_accion_de_cada_metodo_es_la_misma_para_doctor_y_ejecucion() {
    let features = all_features();
    let feature = features.iter().find(|f| f.title == "Bloqueo").unwrap();
    let metodos = isla_dinamica::platform::lock::methods();
    for (a, b) in feature.methods.iter().zip(metodos.iter()) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.hint, b.hint);
        assert_eq!(a.act, b.act);
    }
}

#[test]
fn kscreen_apaga_la_pantalla_sin_desactivar_monitores() {
    let m = screen::methods().into_iter().find(|m| m.name == "kscreen-doctor").unwrap();
    assert_eq!(
        m.act,
        isla_dinamica::platform::spec::Act::CmdPair(
            &["kscreen-doctor", "--dpms", "off"],
            &["kscreen-doctor", "--dpms", "on"],
        )
    );
}

/// Órdenes (apagar, encender) de Plasma para Oscuro y Luz nocturna.
#[test]
fn plasma_cambia_oscuro_y_luz_nocturna_con_sus_ordenes() {
    use isla_dinamica::platform::{appearance, spec::Act};
    let par = |metodos: Vec<isla_dinamica::platform::chain::Method>, nombre: &str| {
        match metodos.into_iter().find(|m| m.name == nombre).unwrap().act {
            Act::CmdPair(off, on) => (off.join(" "), on.join(" ")),
            otro => panic!("{nombre}: {otro:?}"),
        }
    };
    assert_eq!(
        par(appearance::dark_methods(), "KDE ColorScheme"),
        ("plasma-apply-colorscheme BreezeLight".into(), "plasma-apply-colorscheme BreezeDark".into())
    );
    let base = "kwriteconfig6 --notify --file kwinrc --group NightColor --key Active --type bool";
    assert_eq!(
        par(appearance::night_methods(), "KDE Night Light"),
        (format!("{base} false"), format!("{base} true"))
    );
}
