use isla_dinamica::services::presence_rt::{faces_of, find_python_root, thumb_of};
use serde_json::json;

#[test]
fn respuesta_del_worker_se_valida() {
    assert_eq!(faces_of(&json!([[1, 2, 3, 4, 0.9]])).map(|f| f.len()), Some(1));
    assert!(faces_of(&json!([["x", 2, 3, 4]])).is_none());
    assert!(faces_of(&json!([[1, 2]])).is_none());
    let ok = json!({"thumb": {"w": 2, "h": 1, "rgb": "AAAAAAAA"}}).to_string();
    assert_eq!(thumb_of(ok.as_bytes()).map(|t| (t.0, t.1, t.2.len())), Some((2, 1, 6)));
    let bad = json!({"thumb": {"w": 3, "h": 1, "rgb": "AAAAAAAA"}}).to_string();
    assert!(thumb_of(bad.as_bytes()).is_none());
}

#[test]
fn el_modulo_de_camara_se_encuentra_tambien_en_el_paquete() {
    let base = std::env::temp_dir().join(format!("isla-raiz-{}", std::process::id()));
    let (usuario, paquete) = (base.join("usuario"), base.join("paquete"));
    let dirs = || [usuario.clone(), paquete.clone()];
    assert_eq!(find_python_root(dirs()), None);
    for d in [&paquete, &usuario] {
        std::fs::create_dir_all(d.join("isla_dinamica/services")).unwrap();
        std::fs::write(d.join("isla_dinamica/services/camera_worker.py"), "").unwrap();
        assert_eq!(find_python_root(dirs()).as_ref(), Some(d), "el del usuario va primero");
    }
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn el_vigilante_de_inactividad_no_se_reintenta_sin_parar() {
    use isla_dinamica::services::presence_rt::idle_due;
    use std::time::Duration;
    let s = |n| Some(Duration::from_secs(n));
    assert!(idle_due(None, 60, None), "primer arranque");
    assert!(!idle_due(Some(60), 60, None), "ya corre");
    assert!(idle_due(Some(60), 30, None), "cambió el umbral");
    assert!(!idle_due(None, 60, s(1)) && idle_due(None, 60, s(60)), "tras un fallo espera un minuto");
}
