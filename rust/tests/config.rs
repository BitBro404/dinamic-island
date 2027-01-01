use isla_dinamica::config::{Config, FEATURE_DEFAULTS};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

fn dir_prueba(nombre: &str) -> PathBuf {
    let ruta = std::env::temp_dir().join(format!("isla-rs-{}-{nombre}", std::process::id()));
    let _ = fs::remove_dir_all(&ruta);
    fs::create_dir_all(&ruta).unwrap();
    ruta
}

#[test]
fn defaults_y_features_apagadas() {
    let c = Config::default();
    assert_eq!(c.dock.edge, "top");
    assert_eq!(c.dock.pos, 0.5);
    assert_eq!(c.presence.minutes, 5);
    assert_eq!(c.pomodoro.work, 25);
    assert_eq!(FEATURE_DEFAULTS.len(), 6);
    assert!(!c.feature("presence"));
    assert!(!c.feature("dnd_auto"));
    assert!(c.feature("github"));
}

#[test]
fn proyectos_por_defecto_y_carpetas_guardadas() {
    assert_eq!(Config::default().git_folders, ["~/Proyectos"]);
    let c = Config::from_json(r#"{"git_folders": ["~/mis-repos"]}"#);
    assert_eq!(c.git_folders, ["~/mis-repos"], "lo que eligió el usuario se conserva");
}

#[test]
fn carga_config_real_valida_y_descarta_basura() {
    let json = r#"{
        "city": "Riohacha",
        "dock": {"edge": "bottom", "pos": 0.9},
        "features": {"presence": true, "github": "no", "weather": false},
        "collapsed": ["gh_merged", 7],
        "github_account": "usuario-ok",
        "account_folders": {"mala cuenta!": ["/x"], "otro": ["/proyectos", 3]},
        "git_ignored": ["~/repo", "/tmp/./repo", "relativo", "/tmp/uno", "/tmp/uno"],
        "git_folders": ["~/Proyectos"],
        "presence": {"minutes": 300, "warn": 30, "start": "25:99", "days": [1, 1, 9]},
        "pomodoro": {"work": 99, "short": 5},
        "extra_desconocido": {"se conserva": true}
    }"#;
    let c = Config::from_json(json);
    assert_eq!(c.city.as_deref(), Some("Riohacha"));
    assert_eq!(c.dock.edge, "top", "el arranque siempre va arriba");
    assert!(c.feature("presence"));
    assert!(c.feature("github"), "un valor no booleano se ignora");
    assert!(!c.feature("weather"));
    assert_eq!(c.collapsed, vec!["gh_merged"]);
    assert_eq!(c.github_account.as_deref(), Some("usuario-ok"));
    assert!(!c.account_folders.contains_key("mala cuenta!"));
    assert_eq!(
        c.account_folders.get("otro").unwrap(),
        &vec!["/proyectos".to_string()]
    );
    assert_eq!(c.presence.minutes, 5, "300 minutos fuera de rango");
    assert_eq!(c.presence.start, "08:00");
    assert_eq!(c.presence.days, vec![0, 1, 2, 3, 4]);
    assert_eq!(
        c.pomodoro.work, 99,
        "pomodoro conserva el valor del usuario"
    );
    assert!(c.extra.contains_key("extra_desconocido"));
}

#[test]
fn guarda_atomico_con_0600_y_conserva_claves_nuevas() {
    let dir = dir_prueba("save");
    let ruta = dir.join("config.json");
    let mut c = Config::default();
    c.set_feature("presence", true);
    c.extra.insert("clave_nueva".into(), serde_json::json!(42));
    c.save(&ruta).unwrap();

    let modo = fs::metadata(&ruta).unwrap().permissions().mode() & 0o777;
    assert_eq!(modo, 0o600);
    assert!(!dir.join("config.json.tmp").exists(), "no queda temporal");
    let guardado: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&ruta).unwrap()).unwrap();
    assert_eq!(guardado["features"]["presence"], true);
    assert_eq!(guardado["clave_nueva"], 42);
    assert_eq!(guardado["dock"]["edge"], "top");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn carpeta_para_clonar() {
    assert!(Config::from_json("{}").clone_dir.is_none());
    assert!(Config::from_json(r#"{"clone_dir": "relativa"}"#).clone_dir.is_none());
    let c = Config::from_json(r#"{"clone_dir": "~/repos"}"#);
    let back = Config::from_json(&serde_json::to_string(&c).unwrap());
    assert_eq!(back.clone_dir.as_deref(), Some("~/repos"));
}

#[test]
fn presencia_guarda_si_reconoce_el_rostro() {
    let c = Config::from_json(r#"{"presence": {"identity": false, "start": "07:30"}}"#);
    assert!(!c.presence.identity);
    assert_eq!(c.presence.start, "07:30");
    assert!(Config::from_json("{}").presence.identity);
    let back = Config::from_json(&serde_json::to_string(&c).unwrap());
    assert!(!back.presence.identity);
}
