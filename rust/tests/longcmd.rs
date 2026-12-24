use isla_dinamica::services::longcmd::*;

#[test]
fn nombre_sin_argumentos_ni_secretos() {
    assert_eq!(command_name("  512  TOKEN=x sudo npm test --key=1").as_deref(), Some("npm test"));
    assert_eq!(command_name("  7* /usr/bin/cargo build --release").as_deref(), Some("cargo build"));
    assert_eq!(command_name("  9  make").as_deref(), Some("make"));
    assert_eq!(command_name("  3  vim notas.txt"), None);
    assert_eq!(command_name("  4  FOO=1"), None);
}

#[test]
fn parse_filtra_cortos_y_ctrl_c() {
    assert_eq!(parse("0\n45\n  1  npm test"), Some(("npm test".into(), 0, 45)));
    assert_eq!(parse("1\n45\n  1  npm test"), Some(("npm test".into(), 1, 45)));
    assert_eq!(parse("0\n10\n  1  npm test"), None);
    assert_eq!(parse("130\n45\n  1  npm test"), None);
    assert_eq!(parse("basura"), None);
}

#[test]
fn install_pone_y_quita_una_sola_linea() {
    let dir = std::env::temp_dir().join(format!("isla-lc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rc = dir.join("bashrc");
    let hook = dir.join("h/hook.bash");
    std::fs::write(&rc, "alias l=ls").unwrap();
    install(true, &rc, &hook).unwrap();
    install(true, &rc, &hook).unwrap();
    let text = std::fs::read_to_string(&rc).unwrap();
    assert!(text.starts_with("alias l=ls\n"));
    assert_eq!(text.matches("aviso de comando largo").count(), 1);
    assert!(hook.exists());
    install(false, &rc, &hook).unwrap();
    assert_eq!(std::fs::read_to_string(&rc).unwrap(), "alias l=ls\n");
    let _ = std::fs::remove_dir_all(&dir);
}
