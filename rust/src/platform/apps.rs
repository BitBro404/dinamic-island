//! Abrir los ajustes del escritorio y el monitor del sistema con la app nativa de cada uno.

use crate::platform::chain::Tools;
use crate::platform::desktop::Desktop;

type Panels = &'static [(&'static str, &'static str)];
type Settings = (&'static str, &'static str, Panels);

const SETTINGS: &[Settings] = &[
    (
        "budgie",
        "budgie-control-center",
        &[
            ("wifi", "wifi"),
            ("bluetooth", "bluetooth"),
            ("power", "power"),
            ("display", "display"),
        ],
    ),
    (
        "gnome",
        "gnome-control-center",
        &[
            ("wifi", "wifi"),
            ("bluetooth", "bluetooth"),
            ("power", "power"),
            ("display", "display"),
        ],
    ),
    (
        "kde",
        "systemsettings",
        &[
            ("wifi", "kcm_networkmanagement"),
            ("bluetooth", "kcm_bluetooth"),
            ("power", "kcm_power"),
            ("display", "kcm_screen"),
        ],
    ),
    (
        "cinnamon",
        "cinnamon-settings",
        &[
            ("wifi", "network"),
            ("bluetooth", "bluetooth"),
            ("power", "power"),
            ("display", "display"),
        ],
    ),
    (
        "mate",
        "mate-control-center",
        &[
            ("wifi", "network"),
            ("bluetooth", "bluetooth"),
            ("power", "power"),
            ("display", "display"),
        ],
    ),
    ("xfce", "xfce4-settings-manager", &[]),
    ("lxqt", "lxqt-config", &[]),
    ("lxde", "lxappearance", &[]),
];

const MONITORS: &[(&str, &[&str])] = &[
    ("kde", &["plasma-systemmonitor"]),
    ("xfce", &["xfce4-taskmanager"]),
    ("mate", &["mate-system-monitor"]),
    ("gnome", &["gnome-system-monitor"]),
    ("budgie", &["gnome-system-monitor"]),
    ("cinnamon", &["gnome-system-monitor"]),
];
const GENERIC_MONITORS: &[&str] = &[
    "gnome-system-monitor",
    "plasma-systemmonitor",
    "mate-system-monitor",
    "xfce4-taskmanager",
];

pub fn settings_command(panel: &str, tools: &Tools, desktop: &Desktop) -> Option<Vec<String>> {
    let entrada = SETTINGS
        .iter()
        .find(|entrada| entrada.0 == desktop.family)?;
    let (binary, panels) = (entrada.1, entrada.2);
    if !tools.has(&[binary]) {
        return None;
    }
    let mut argv = vec![(*binary).to_string()];
    if let Some((_, arg)) = panels.iter().find(|(name, _)| *name == panel) {
        argv.push((*arg).to_string());
    }
    Some(argv)
}

pub fn monitor_command(tools: &Tools, desktop: &Desktop) -> Vec<String> {
    let nativos = MONITORS
        .iter()
        .find(|(family, _)| *family == desktop.family)
        .map(|(_, names)| *names)
        .unwrap_or(&[]);
    for name in nativos
        .iter()
        .copied()
        .chain(GENERIC_MONITORS.iter().copied())
    {
        if tools.has(&[name]) {
            return vec![name.to_string()];
        }
    }
    vec!["x-terminal-emulator".into(), "-e".into(), "top".into()]
}
