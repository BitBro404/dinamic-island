//! Executor CLI compartido: sin shell, PATH fijo y secretos por entorno del hijo.

use std::io::{self, Write};
use std::process::{Command, Output, Stdio};

/// PATH sin directorios de usuario: evita ejecutar binarios colocados por terceros.
#[cfg(not(windows))]
pub const SAFE_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
/// En Windows, solo carpetas en las que hace falta ser administrador para escribir.
#[cfg(windows)]
pub const SAFE_PATH: &str = r"C:\Windows\System32;C:\Windows;C:\Program Files\Git\cmd;C:\Program Files\GitHub CLI;C:\Program Files\Docker\Docker\resources\bin";

/// Prepara `program` con el PATH seguro; en Windows, además, sin abrir una consola.
pub fn command(program: &str) -> Command {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // Windows también buscaría junto a la isla y en el PATH del usuario: se le da la ruta ya resuelta
        let mut cmd = Command::new(find(program));
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new(program);
    cmd.env("PATH", SAFE_PATH);
    cmd
}

/// Ruta de un programa dentro de `SAFE_PATH`. Si no está, una que no existe: lanzarla falla sin buscar en otro sitio.
#[cfg(windows)]
pub fn find(program: &str) -> std::path::PathBuf {
    let path = std::path::Path::new(program);
    if path.is_absolute() {
        return path.into();
    }
    let file = format!("{program}.exe");
    let mut dirs = std::env::split_paths(SAFE_PATH).map(|d| d.join(&file));
    let first = dirs.next().unwrap_or_default();
    std::iter::once(first.clone()).chain(dirs).find(|p| p.is_file()).unwrap_or(first)
}

/// ¿Está instalado, donde `command` lo busca?
pub fn installed(program: &str) -> bool {
    #[cfg(windows)]
    return find(program).is_file();
    #[cfg(not(windows))]
    gtk::glib::find_program_in_path(program).is_some()
}

/// Nombres de archivo con los que puede estar un programa: en Windows se escribe sin extensión.
pub fn file_names(program: &str) -> Vec<String> {
    let low = program.to_lowercase();
    if cfg!(windows) && ![".exe", ".cmd", ".bat", ".com"].iter().any(|e| low.ends_with(e)) {
        // sin extensión no vale: junto a npm.cmd hay un «npm» que es un script de sh
        ["exe", "cmd", "bat"].iter().map(|e| format!("{program}.{e}")).collect()
    } else {
        vec![program.to_string()]
    }
}

/// Ejecuta `program` con `args` literales; `env` se añade solo al proceso hijo.
pub fn output(program: &str, args: &[&str], env: &[(&str, &str)]) -> io::Result<Output> {
    let mut cmd = command(program);
    cmd.args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output()
}

/// Igual que `output` pero con `env_clear` para los procesos que no deben heredar secretos.
pub fn output_clean(program: &str, args: &[&str], env: &[(&str, &str)]) -> io::Result<Output> {
    let mut cmd = command(program);
    cmd.args(args).env_clear().env("PATH", SAFE_PATH);
    // sin ella, muchos programas de Windows no encuentran sus DLL
    #[cfg(windows)]
    cmd.env("SystemRoot", r"C:\Windows");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output()
}

/// `output` con `input` por la entrada estándar: para secretos que no deben verse en los argumentos.
pub fn output_stdin(
    program: &str,
    args: &[&str],
    env: &[(&str, &str)],
    input: &str,
) -> io::Result<Output> {
    let mut cmd = command(program);
    cmd.args(args).envs(env.iter().copied());
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // si el programa ya terminó, su código de salida dirá qué pasó
        let _ = stdin.write_all(input.as_bytes());
    }
    child.wait_with_output()
}
