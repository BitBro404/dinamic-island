//! El executor CLI compartido nunca interpreta la línea de comandos con un shell.

use isla_dinamica::services::exec::output;
#[cfg(unix)]
use isla_dinamica::services::exec::SAFE_PATH;
#[cfg(unix)]
use std::str;

#[cfg(unix)] // usa `printf` y `sh`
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

#[cfg(unix)] // usa `sh`
#[test]
fn el_path_es_fijo_y_no_incluye_directorios_del_usuario() {
    let out = output("sh", &["-c", "printf %s \"$PATH\""], &[]).unwrap();
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), SAFE_PATH);
    assert!(!SAFE_PATH.contains("/home/"));
    assert!(!SAFE_PATH.contains("$"));
}

#[cfg(unix)] // usa `sh`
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

/// Ni la carpeta de la isla ni el PATH del usuario sirven para colar un programa.
#[cfg(windows)]
#[test]
fn en_windows_solo_se_lanzan_programas_de_carpetas_protegidas() {
    let dir = std::env::temp_dir().join(format!("isla-exec-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(r"C:\Windows\System32\whoami.exe", dir.join("isla-colado.exe")).unwrap();
    let old = std::env::var_os("PATH").unwrap();
    let mut dirs: Vec<_> = std::env::split_paths(&old).collect();
    dirs.insert(0, dir.clone());
    std::env::set_var("PATH", std::env::join_paths(dirs).unwrap());
    let planted = output("isla-colado", &[], &[]);
    std::env::set_var("PATH", old);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(planted.is_err(), "se ejecutó un programa del PATH del usuario");
    let out = output("cmd", &["/c", "echo %ISLA_TEST_TOKEN%"], &[("ISLA_TEST_TOKEN", "secreto")]).unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "secreto");
}
