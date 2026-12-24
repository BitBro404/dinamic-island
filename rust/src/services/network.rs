//! Red y Bluetooth: argv seguro para Wi-Fi y lecturas puras de nmcli.

use crate::pages::data::WifiNet;
#[cfg(not(windows))]
use crate::services::exec::{output, output_stdin};
/// Red vista desde `nmcli`. `ssid` es genérico para poder usar literales en pruebas.
pub struct Net<S = String> {
    pub ssid: S,
    pub secure: bool,
}

/// Contraseña **siempre** por stdin con `--ask`: nunca en argv (`ps`, `/proc/<pid>/cmdline`).
///
/// Devuelve `(argv, stdin)`; un `argv` vacío significa «hay que pedir la contraseña en la UI».
pub fn wifi_connect_command<S: AsRef<str>>(
    net: &Net<S>,
    password: Option<&str>,
    known: &[String],
) -> (Vec<String>, String) {
    let ssid = net.ssid.as_ref();
    let argv = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
    if known.iter().any(|s| s == ssid) && password.is_none() {
        return (
            argv(&["nmcli", "connection", "up", "id", ssid]),
            String::new(),
        );
    }
    if net.secure && password.is_none() {
        return (Vec::new(), String::new());
    }
    if let Some(p) = password {
        return (
            argv(&["nmcli", "--ask", "device", "wifi", "connect", ssid]),
            format!("{p}\n"),
        );
    }
    (
        argv(&["nmcli", "device", "wifi", "connect", ssid]),
        String::new(),
    )
}

/// Split de `nmcli -t`: separa por ':' no escapado y desescapa `\:` y `\\`.
pub fn nm_split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(&n) = chars.peek() {
                    if n == ':' || n == '\\' {
                        cur.push(n);
                        chars.next();
                    } else {
                        cur.push(c);
                    }
                } else {
                    cur.push(c);
                }
            }
            ':' => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Texto de error al conectar: añade pista de contraseña solo si nmcli la menciona.
pub fn connect_error(stderr: &str) -> String {
    let mut s = "No se pudo conectar".to_string();
    let low = stderr.to_lowercase();
    if low.contains("secret") || low.contains("password") {
        s.push_str(" (¿contraseña?)");
    }
    s
}

/// Redes de `nmcli -t -f IN-USE,SSID,SIGNAL,SECURITY device wifi list`: una por nombre, la más fuerte,
/// con la conectada primero.
pub fn parse_scan(out: &str, known: &[String]) -> Vec<WifiNet> {
    let fields = out.lines().map(nm_split).filter(|f| f.len() >= 4 && !f[1].is_empty());
    let found = fields.map(|f| WifiNet {
        ssid: f[1].clone(),
        signal: f[2].parse().unwrap_or(0),
        inuse: f[0] == "*",
        secure: !matches!(f[3].as_str(), "" | "--"),
        known: known.contains(&f[1]),
    });
    rank(found.collect())
}

/// Una red por nombre, la más fuerte, con la conectada primero.
pub fn rank(found: Vec<WifiNet>) -> Vec<WifiNet> {
    let mut nets: Vec<WifiNet> = Vec::new();
    for net in found {
        match nets.iter_mut().find(|n| n.ssid == net.ssid) {
            Some(old) if net.signal > old.signal || net.inuse => {
                *old = WifiNet {
                    inuse: net.inuse || old.inuse,
                    ..net
                }
            }
            Some(_) => {}
            None => nets.push(net),
        }
    }
    nets.sort_by_key(|n| (!n.inuse, -n.signal));
    nets.truncate(15);
    nets
}

/// Busca redes cercanas. Bloquea varios segundos: llamar desde un hilo.
#[cfg(windows)]
pub fn scan() -> Result<Vec<WifiNet>, String> {
    crate::platform::win::devices::scan().map(rank)
}

#[cfg(not(windows))]
pub fn scan() -> Result<Vec<WifiNet>, String> {
    let run = |args: &[&str]| {
        output("nmcli", args, &[("LC_ALL", "C")])
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    let known: Vec<String> = run(&["-t", "-f", "NAME,TYPE", "connection", "show"])
        .lines()
        .map(nm_split)
        .filter(|f| f.len() > 1 && f[1] == "802-11-wireless")
        .map(|mut f| f.swap_remove(0))
        .collect();
    let fields = "IN-USE,SSID,SIGNAL,SECURITY";
    let list = ["-t", "-f", fields, "device", "wifi", "list", "--rescan", "auto"];
    Ok(parse_scan(&run(&list), &known))
}

/// Se conecta a una red. Bloquea: llamar desde un hilo.
#[cfg(windows)]
pub fn connect(net: &WifiNet, password: Option<&str>) -> Result<(), String> {
    crate::platform::win::devices::connect(net, password)
}

#[cfg(not(windows))]
pub fn connect(net: &WifiNet, password: Option<&str>) -> Result<(), String> {
    let known: &[String] = if net.known { &[net.ssid.clone()] } else { &[] };
    let target = Net {
        ssid: &net.ssid,
        secure: net.secure,
    };
    let (argv, input) = wifi_connect_command(&target, password, known);
    let Some((program, args)) = argv.split_first() else {
        return Err("Falta la contraseña".into());
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match output_stdin(program, &args, &[("LC_ALL", "C")], &input) {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(connect_error(&String::from_utf8_lossy(&o.stderr))),
        Err(_) => Err(connect_error("")),
    }
}
