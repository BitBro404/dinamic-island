//! T11: piezas puras del instalador, trasladadas de `legacy/tools/install_cli.py`.
//!
//! `install.sh` ejecuta el propio binario Rust con `--deps-plan`, `--deps-command`, `--autostart`
//! y `--hint`. No hay Python en el runtime; estas funciones solo calculan cadenas y listas, nunca
//! instalan nada ni reinician la isla.

use crate::platform::desktop::Desktop;
use std::collections::HashSet;
use std::path::Path;

type Lista = &'static [&'static str];
type Pares = &'static [(&'static str, Lista)];
type Tabla = &'static [(&'static str, Pares)];

const BASE: Pares = &[
    (
        "apt",
        &[
            "python3-gi",
            "gir1.2-gtk-3.0",
            "python3-dbus",
            "wl-clipboard",
            "grim",
            "slurp",
            "wf-recorder",
            "wireplumber",
            "pulseaudio-utils",
        ],
    ),
    (
        "dnf",
        &[
            "python3-gobject",
            "gtk3",
            "python3-dbus",
            "wl-clipboard",
            "grim",
            "slurp",
            "wf-recorder",
            "wireplumber",
        ],
    ),
    (
        "pacman",
        &[
            "python-gobject",
            "gtk3",
            "wl-clipboard",
            "grim",
            "slurp",
            "wf-recorder",
            "wireplumber",
        ],
    ),
    (
        "zypper",
        &[
            "python3-gobject-Gdk",
            "gtk3",
            "typelib-1_0-GtkLayerShell-0_1",
            "wl-clipboard",
            "grim",
            "slurp",
            "wf-recorder",
            "wireplumber",
        ],
    ),
];

const SESSION: Tabla = &[
    (
        "apt",
        &[
            ("wayland", &["gir1.2-gtklayershell-0.1"]),
            ("x11", &["x11-xserver-utils"]),
        ],
    ),
    (
        "dnf",
        &[("wayland", &["gtk-layer-shell"]), ("x11", &["xset"])],
    ),
    (
        "pacman",
        &[("wayland", &["gtk-layer-shell"]), ("x11", &["xset"])],
    ),
    (
        "zypper",
        &[
            ("wayland", &["typelib-1_0-GtkLayerShell-0_1"]),
            ("x11", &["xset"]),
        ],
    ),
];

const FAMILY: Tabla = &[
    (
        "apt",
        &[
            ("budgie", &["budgie-control-center"]),
            ("gnome", &["gnome-control-center"]),
            ("kde", &["plasma-workspace"]),
            ("cinnamon", &["cinnamon-control-center"]),
            ("mate", &["mate-control-center"]),
            ("xfce", &["xfce4-settings-manager"]),
            ("lxde", &["lxappearance"]),
            ("lxqt", &["lxqt-config"]),
            ("sway", &["swayidle", "swaylock", "wlopm"]),
            ("hyprland", &["hypridle", "hyprlock", "wlopm"]),
            ("labwc", &["wlopm"]),
            ("wayfire", &["wlopm"]),
            ("river", &["wlopm"]),
        ],
    ),
    (
        "dnf",
        &[
            ("budgie", &["budgie-desktop"]),
            ("gnome", &["gnome-control-center"]),
            ("kde", &["plasma-workspace"]),
            ("cinnamon", &["cinnamon-control-center"]),
            ("mate", &["mate-control-center"]),
            ("xfce", &["xfce4-settings-manager"]),
            ("sway", &["swayidle", "swaylock", "wlopm"]),
            ("hyprland", &["hypridle", "hyprlock"]),
        ],
    ),
    (
        "pacman",
        &[
            ("budgie", &["budgie-desktop"]),
            ("gnome", &["gnome-control-center"]),
            ("kde", &["plasma-workspace"]),
            ("cinnamon", &["cinnamon-control-center"]),
            ("mate", &["mate-control-center"]),
            ("xfce", &["xfce4-settings-manager"]),
            ("sway", &["swayidle", "swaylock", "wlopm"]),
            ("hyprland", &["hypridle", "hyprlock"]),
        ],
    ),
    (
        "zypper",
        &[
            ("gnome", &["gnome-control-center"]),
            ("kde", &["plasma-workspace"]),
            ("xfce", &["xfce4-settings-manager"]),
            ("sway", &["swayidle", "swaylock"]),
        ],
    ),
];

const PREFIXES: Pares = &[
    (
        "apt",
        &[
            "debian",
            "ubuntu",
            "linuxmint",
            "pop",
            "elementary",
            "raspbian",
            "zorin",
        ],
    ),
    ("dnf", &["fedora", "rhel", "centos", "almalinux", "rocky"]),
    ("pacman", &["arch", "manjaro", "endeavouros"]),
    ("zypper", &["suse", "opensuse"]),
];

fn entrada(tabla: Pares, clave: &str) -> Lista {
    tabla
        .iter()
        .find(|(k, _)| *k == clave)
        .map(|(_, v)| *v)
        .unwrap_or(&[])
}

fn entrada_anidada(tabla: Tabla, manager: &str, clave: &str) -> Lista {
    let Some((_, filas)) = tabla.iter().find(|(k, _)| *k == manager) else {
        return &[];
    };
    filas
        .iter()
        .find(|(k, _)| *k == clave)
        .map(|(_, v)| *v)
        .unwrap_or(&[])
}

/// Gestor de paquetes deducido de `/etc/os-release`; `apt` por defecto, como en el oráculo.
pub fn detect_manager(os_release: &str) -> &'static str {
    let mut ids = Vec::new();
    for line in os_release.lines() {
        if let Some(valor) = line
            .strip_prefix("ID=")
            .or_else(|| line.strip_prefix("ID_LIKE="))
        {
            ids.extend(
                valor
                    .trim()
                    .trim_matches('"')
                    .split_whitespace()
                    .map(|id| id.to_lowercase()),
            );
        }
    }
    for (manager, prefixes) in PREFIXES {
        if ids
            .iter()
            .any(|id| prefixes.iter().any(|p| id.starts_with(p)))
        {
            return manager;
        }
    }
    "apt"
}

/// Lista ordenada y sin duplicados, con la misma precedencia base → sesión → familia.
pub fn packages(manager: &str, family: &str, session: &str) -> Vec<String> {
    let mut salida: Vec<String> = Vec::new();
    for lista in [
        entrada(BASE, manager),
        entrada_anidada(SESSION, manager, session),
        entrada_anidada(FAMILY, manager, family),
    ] {
        salida.extend(lista.iter().map(|p| (*p).to_string()));
    }
    let mut vistos = HashSet::new();
    salida.retain(|p| vistos.insert(p.clone()));
    salida
}

/// Orden de instalación. `install.sh` la ejecuta solo tras confirmación explícita (regla D3).
pub fn install_command(manager: &str, pkgs: &[String]) -> Vec<String> {
    let mut cmd: Vec<String> = match manager {
        "pacman" => ["sudo", "pacman", "-S", "--noconfirm"],
        "dnf" => ["sudo", "dnf", "install", "-y"],
        "zypper" => ["sudo", "zypper", "install", "-y"],
        _ => ["sudo", "apt", "install", "-y"],
    }
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    cmd.extend(pkgs.iter().cloned());
    cmd
}

/// Binario que arranca con la sesión: el del paquete si es el que se está ejecutando; si no, el de `install.sh`.
pub fn autostart_exec(exe: &Path, home: Option<&Path>) -> String {
    let bin = match home {
        Some(h) if !exe.starts_with("/usr") => h.join(".local/bin/isla-dinamica"),
        _ => exe.to_path_buf(),
    };
    bin.to_string_lossy().into_owned()
}

/// Contenido de `~/.config/autostart/isla-dinamica.desktop` para el ELF instalado.
pub fn autostart_entry(exec_path: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Isla dinámica\n\
         Comment=Píldora tipo Dynamic Island arriba al centro\n\
         Exec={}\n\
         Hidden=false\n\
         NoDisplay=true\n\
         X-GNOME-Autostart-enabled=true\n\
         X-GNOME-Autostart-Delay=3\n",
        shlex_quote(exec_path)
    )
}

fn shlex_quote(texto: &str) -> String {
    if !texto.is_empty()
        && texto
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@%+=:,./-".contains(c))
    {
        return texto.to_string();
    }
    format!("'{}'", texto.replace('\'', "'\\''"))
}

/// Línea que el usuario debe añadir a compositores sin autoarranque estándar.
pub fn compositor_hint(family: &str) -> Option<&'static str> {
    match family {
        "sway" => Some("exec isla-dinamica"),
        "hyprland" => Some("exec = isla-dinamica"),
        "river" | "labwc" | "wayfire" => Some("isla-dinamica &"),
        "niri" => Some("exec isla-dinamica"),
        _ => None,
    }
}

fn plan(os_release: &str, desktop: &Desktop) -> (&'static str, Vec<String>) {
    let manager = detect_manager(os_release);
    (
        manager,
        packages(manager, &desktop.family, &desktop.session),
    )
}

/// Igual que `install_cli.py deps-plan`, pero calculado en Rust.
pub fn deps_plan(os_release: &str, desktop: &Desktop) -> String {
    let (manager, pkgs) = plan(os_release, desktop);
    let cmd = install_command(manager, &pkgs);
    format!(
        "Gestor: {manager} · Escritorio: {}\nPaquetes: {}\nOrden: {}\n",
        desktop.plain_label(),
        pkgs.join(" "),
        cmd.join(" ")
    )
}

/// Tokens que `install.sh` pasa a `mapfile` antes de pedir confirmación.
///
/// Igual que el oráculo: un argumento por línea, no una única cadena con espacios.
pub fn deps_command(os_release: &str, desktop: &Desktop) -> Vec<String> {
    let (manager, pkgs) = plan(os_release, desktop);
    install_command(manager, &pkgs)
}
