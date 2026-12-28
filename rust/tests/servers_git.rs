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

#[test]
fn proc_propio_se_lee() {
    let me = std::process::id();
    let info = SysProc.proc_info(me).unwrap();
    assert!(!info.cwd.is_empty() && !info.argv.is_empty());
    assert!(started(me).is_some_and(|t| t > 1e9));
}

#[test]
fn commits_de_hoy_desde_el_reflog() {
    use isla_dinamica::dev::gitwatch::parse_day_commits;
    let line = |gs: &str, sha: &str, s: &str| format!("{gs}\x1f{sha}\x1f{s}\n");
    let out = [
        line("commit (amend): Tres bien", "c3b", "Tres bien"),
        line("commit (amend): Tres casi", "c3a", "Tres casi"),
        line("commit: Tres", "c3", "Tres"),
        line("pull: Fast-forward", "aaa", "De otra persona"),
        line("checkout: moving from a to b", "bbb", "Viejo"),
        line("commit: Dos", "c2b", "Dos"), // rehecho tras un reset
        line("reset: moving to HEAD~1", "c1", "Uno"),
        line("commit: Dos", "c2", "Dos"),
        line("commit (merge): Une x", "m1", "Une x"),
        line("commit (initial): Uno", "c1", "Uno"),
    ]
    .concat();
    let got: Vec<_> = parse_day_commits(&out).into_iter().map(|c| (c.sha, c.subject)).collect();
    let want = [("c1", "Uno"), ("m1", "Une x"), ("c2b", "Dos"), ("c3b", "Tres bien")];
    assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())));
    assert!(parse_day_commits("").is_empty());
}
