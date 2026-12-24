//! El executor CLI compartido nunca interpreta la línea de comandos con un shell.

use isla_dinamica::services::exec::{output, SAFE_PATH};
use std::str;

#[test]
fn los_argumentos_van_literalmente_sin_shell() {
    let out = output("printf", &["%s", "a;touch /tmp/isla-shell-inyectado"], &[]).unwrap();
    assert!(out.status.success());
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap(),
        "a;touch /tmp/isla-shell-inyectado"
    );
    assert!(!std::path::Path::new("/tmp/isla-shell-inyectado").exists());
}

#[test]
fn el_path_es_fijo_y_no_incluye_directorios_del_usuario() {
    let out = output("sh", &["-c", "printf %s \"$PATH\""], &[]).unwrap();
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), SAFE_PATH);
    assert!(!SAFE_PATH.contains("/home/"));
    assert!(!SAFE_PATH.contains("$"));
}

#[test]
fn los_secretos_van_por_entorno_y_no_en_argv() {
    let out = output(
        "sh",
        &["-c", "printf %s \"$ISLA_TEST_TOKEN\""],
        &[("ISLA_TEST_TOKEN", "token-super-secreto")],
    )
    .unwrap();
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "token-super-secreto");
}

#[test]
fn un_programa_inexistente_falla_sin_panicar() {
    assert!(output("no-existe-isla-dinamica", &[], &[]).is_err());
}
