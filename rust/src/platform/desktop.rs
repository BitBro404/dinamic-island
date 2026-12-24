//! Detección pura del escritorio y la sesión a partir de variables de entorno.

const TOKENS: &[(&str, &str)] = &[
    ("budgie", "budgie"),
    ("cinnamon", "cinnamon"),
    ("x-cinnamon", "cinnamon"),
    ("kde", "kde"),
    ("plasma", "kde"),
    ("mate", "mate"),
    ("xfce", "xfce"),
    ("lxqt", "lxqt"),
    ("lxde", "lxde"),
    ("pantheon", "pantheon"),
    ("deepin", "deepin"),
    ("dde", "deepin"),
    ("unity", "unity"),
    ("cosmic", "cosmic"),
    ("sway", "sway"),
    ("hyprland", "hyprland"),
    ("wayfire", "wayfire"),
    ("river", "river"),
    ("labwc", "labwc"),
    ("niri", "niri"),
    ("gnome", "gnome"),
];
const COMPOSITOR_ENV: &[(&str, &str)] = &[
    ("SWAYSOCK", "sway"),
    ("HYPRLAND_INSTANCE_SIGNATURE", "hyprland"),
    ("WAYFIRE_SOCKET", "wayfire"),
    ("LABWC_PID", "labwc"),
    ("NIRI_SOCKET", "niri"),
];
const WLR: &[&str] = &["sway", "hyprland", "wayfire", "river", "labwc"];
const NAMES: &[(&str, &str)] = &[
    ("budgie", "Budgie"),
    ("gnome", "GNOME"),
    ("kde", "KDE Plasma"),
    ("cinnamon", "Cinnamon"),
    ("mate", "MATE"),
    ("xfce", "XFCE"),
    ("lxde", "LXDE"),
    ("lxqt", "LXQt"),
    ("pantheon", "Pantheon"),
    ("deepin", "Deepin"),
    ("unity", "Unity"),
    ("cosmic", "COSMIC"),
    ("sway", "sway"),
    ("hyprland", "Hyprland"),
    ("wayfire", "Wayfire"),
    ("river", "river"),
    ("labwc", "labwc"),
    ("niri", "niri"),
    ("other", "Otro escritorio"),
];

#[derive(Debug, Clone)]
pub struct Desktop {
    pub family: String,
    pub session: String,
    pub compositor: String,
    pub wayland: bool,
    pub x11: bool,
    pub xwayland: bool,
    pub wlr: bool,
}

impl Desktop {
    pub fn detect<E>(env: E) -> Self
    where
        E: Fn(&str) -> Option<String>,
    {
        let get = |k: &str| env(k).filter(|v| !v.is_empty());
        let declarada = get("XDG_SESSION_TYPE").unwrap_or_default().to_lowercase();
        let session = if get("OS").as_deref() == Some("Windows_NT") {
            "windows".into()
        } else if declarada == "wayland" || declarada == "x11" {
            declarada
        } else if get("WAYLAND_DISPLAY").is_some() {
            "wayland".into()
        } else if get("DISPLAY").is_some() {
            "x11".into()
        } else {
            "unknown".into()
        };

        let compositor = COMPOSITOR_ENV
            .iter()
            .find(|(var, _)| get(var).is_some())
            .map(|(_, name)| name.to_string())
            .unwrap_or_default();

        let mut family = None;
        for var in [
            "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_DESKTOP",
            "DESKTOP_SESSION",
            "GDMSESSION",
        ] {
            if let Some(valor) = get(var) {
                if let Some(f) = family_from(&valor) {
                    family = Some(f);
                    break;
                }
            }
        }
        let family = family.unwrap_or_else(|| {
            if compositor.is_empty() {
                "other".into()
            } else {
                compositor.clone()
            }
        });
        let wayland = session == "wayland";
        let x11 = session == "x11";
        let xwayland = wayland && get("DISPLAY").is_some();
        let wlr = wayland && (WLR.contains(&family.as_str()) || WLR.contains(&compositor.as_str()));

        Self {
            family,
            session,
            compositor,
            wayland,
            x11,
            xwayland,
            wlr,
        }
    }

    pub fn real() -> Self {
        Self::detect(|k| std::env::var(k).ok())
    }

    /// Etiqueta sin el sufijo de wlroots; la usa el instalador para igualar `desktop.label` de Python.
    pub fn plain_label(&self) -> String {
        if self.session == "windows" {
            return "Windows".into();
        }
        let nombre = NAMES
            .iter()
            .find(|(clave, _)| *clave == self.family)
            .map(|(_, nombre)| nombre.to_string())
            .unwrap_or_else(|| self.family.clone());
        let mut chars = self.session.chars();
        let sesion = match chars.next() {
            Some(c) => c.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
            None => String::new(),
        };
        let sesion = if self.x11 { "X11".to_string() } else { sesion };
        format!("{nombre} · {sesion}")
    }

    pub fn label(&self) -> String {
        let mut texto = self.plain_label();
        if self.wlr {
            texto.push_str(" (protocolos wlroots)");
        }
        texto
    }
}

fn family_from(valor: &str) -> Option<String> {
    let tokens: Vec<String> = valor
        .replace('/', ":")
        .split(':')
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    for (clave, familia) in TOKENS {
        if tokens
            .iter()
            .any(|t| *clave == t || (clave.len() > 3 && t.contains(clave)))
        {
            return Some(familia.to_string());
        }
    }
    None
}
