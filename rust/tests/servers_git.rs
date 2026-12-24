//! Servidores recordados (configuración, relanzar) y proyectos: sin red ni Docker.

use isla_dinamica::dev::servers::*;

#[test]
fn recordados_ida_y_vuelta_por_la_configuracion() {
    let r = Recent {
        name: "web".into(),
        port: Some(5173),
        kind: "Vite".into(),
        cwd: Some("/tmp".into()),
        argv: vec!["npm".into(), "run".into(), "dev".into()],
        path: Some("/usr/bin".into()),
        docker: vec![],
        when: 12.0,
    };
    assert_eq!(recent_from(&recent_json(&r)), Some(r));
    let d = Recent { name: "db".into(), docker: vec!["db_1".into()], ..Default::default() };
    let back = recent_from(&recent_json(&d)).unwrap();
    assert_eq!((back.docker, back.cwd), (vec!["db_1".to_string()], None));
}

#[cfg(unix)] // relanza `true` y mira permisos
#[test]
fn relanzar_explica_por_que_no_puede() {
    let logs = std::env::temp_dir().join(format!("isla-logs-{}", std::process::id()));
    let mut r = Recent { name: "x".into(), cwd: Some("/no/existe".into()), argv: vec!["true".into()], ..Default::default() };
    assert_eq!(launch(&r, &logs).1, "La carpeta ya no existe: /no/existe");
    r.cwd = Some("/tmp".into());
    r.argv = vec!["programa-que-no-existe".into()];
    r.path = Some("/usr/bin:.".into());
    assert_eq!(launch(&r, &logs).1, "No se encuentra «programa-que-no-existe»");
    r.argv = vec!["true".into()];
    let (ok, msg) = launch(&r, &logs);
    assert!(ok, "{msg}");
    let log = log_file("x", 0, &logs);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&log).unwrap().permissions().mode() & 0o777, 0o600);
    let _ = std::fs::remove_dir_all(&logs);
}

#[cfg(unix)] // lee /proc
#[test]
fn proc_propio_se_lee() {
    let me = std::process::id();
    let info = SysProc.proc_info(me).unwrap();
    assert!(!info.cwd.is_empty() && !info.argv.is_empty());
    assert!(started(me).is_some_and(|t| t > 1e9));
}
