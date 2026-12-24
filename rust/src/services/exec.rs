//! Executor CLI compartido: sin shell, PATH fijo y secretos por entorno del hijo.

use std::io::{self, Write};
use std::process::{Command, Output, Stdio};

/// PATH sin directorios de usuario: evita ejecutar binarios colocados por terceros.
pub const SAFE_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// Ejecuta `program` con `args` literales; `env` se añade solo al proceso hijo.
pub fn output(program: &str, args: &[&str], env: &[(&str, &str)]) -> io::Result<Output> {
    let mut cmd = Command::new(program);
    cmd.args(args).env("PATH", SAFE_PATH);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output()
}

/// Igual que `output` pero con `env_clear` para los procesos que no deben heredar secretos.
pub fn output_clean(program: &str, args: &[&str], env: &[(&str, &str)]) -> io::Result<Output> {
    let mut cmd = Command::new(program);
    cmd.args(args).env_clear().env("PATH", SAFE_PATH);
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
    let mut cmd = Command::new(program);
    cmd.args(args).env("PATH", SAFE_PATH).envs(env.iter().copied());
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // si el programa ya terminó, su código de salida dirá qué pasó
        let _ = stdin.write_all(input.as_bytes());
    }
    child.wait_with_output()
}
