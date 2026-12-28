//! Una firma D-Bus inesperada debe detectarse antes de usar la respuesta.

use gtk::glib::ToVariant;
use isla_dinamica::platform::dbus::{expect_signature, first_child};

#[test]
fn detecta_firma_erronea_en_lugar_de_interpretarla() {
    let respuesta = ("sí",).to_variant();
    assert!(expect_signature(&respuesta, "(b)").is_err());
    assert!(expect_signature(&respuesta, "(s)").is_ok());
}

#[test]
fn el_primer_hijo_se_lee_solo_si_el_contenedor_es_el_esperado() {
    let respuesta = (true, "extra").to_variant();
    assert_eq!(first_child::<bool>(&respuesta, "(bs)"), Some(true));
    assert_eq!(first_child::<bool>(&respuesta, "(s)"), None);
}
