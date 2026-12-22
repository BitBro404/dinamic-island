//! Contratos de los traductores puros del runtime de servicios (T6).
//!
//! No hay red, D-Bus ni GTK: solo JSON y un `CoreState` en memoria.

use isla_dinamica::config::Config;
use isla_dinamica::core::CoreState;
use isla_dinamica::services::runtime::{forecast_soon, parse_trm, url_encode, Runtime};
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn url_encode_escapea_como_el_oraculo() {
    assert_eq!(url_encode("Bogotá DC"), "Bogot%C3%A1%20DC");
    assert_eq!(url_encode("a-b_c.1~2"), "a-b_c.1~2");
}

#[test]
fn parse_trm_toma_el_primer_valor_de_cada_dia() {
    let datos = json!([
        {"vigenciadesde": "2026-03-20T00:00:00.000+00:00", "valor": "3900.10"},
        {"vigenciadesde": "2026-03-20T00:00:00.000+00:00", "valor": "3999.99"},
        {"vigenciadesde": "2026-03-21T00:00:00.000+00:00", "valor": "3905.20"},
        {"vigenciadesde": "roto", "valor": "1"}
    ]);
    assert_eq!(
        parse_trm(&datos),
        vec![
            ("2026-03-20".into(), 3900.10),
            ("2026-03-21".into(), 3905.20),
        ]
    );
}

fn forecast(code: i64, hour: &str, pop: i64) -> serde_json::Value {
    json!({
        "current": {"time": "2026-11-24T14:00", "weather_code": code, "is_day": 1},
        "hourly": {
            "time": ["2026-11-24T14:00", "2026-11-24T15:00", hour, "2026-11-24T17:00"],
            "weather_code": [0, 0, 61, 0],
            "is_day": [1, 1, 1, 0],
            "precipitation_probability": [0, 0, pop, 0]
        }
    })
}

#[test]
fn aviso_de_lluvia_solo_con_probabilidad_suficiente() {
    let some = forecast(0, "2026-11-24T16:00", 50);
    let aviso = forecast_soon(&some).expect("lluvia probable");
    assert_eq!(aviso.hour, "16:00");
    assert_eq!(aviso.kind, "rain");
    assert_eq!(aviso.pop, 50);

    let none = forecast(0, "2026-11-24T16:00", 49);
    assert!(forecast_soon(&none).is_none());
    // Si ya llueve, no se avisa de que va a llover.
    let lloviendo = forecast(61, "2026-11-24T16:00", 90);
    assert!(forecast_soon(&lloviendo).is_none());
}

#[test]
fn runtime_arranca_sin_red_y_publica_estado_inmutable() {
    let core = Rc::new(RefCell::new(CoreState::new()));
    let mut rt = Runtime::new(
        core.clone(),
        std::path::Path::new("/tmp/isla-runtime-test"),
        &Config::default(),
    );
    assert!(!rt.weather_city().is_empty());
    assert_eq!(rt.poller_count(), 0); // no hay sondeos hasta que se arranca el runtime
    rt.add_clipboard("ghp_abcdefghijklmnopqrstuvwxyz012345");
    assert_eq!(core.borrow().services.clipboard.len(), 0); // secretos nunca entran en la historia
}
