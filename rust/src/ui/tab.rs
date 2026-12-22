//! Pestaña escondida: qué avisos se dejan ver con la isla escondida. Espejo de `ui/tab.py`.

/// GitHub/git, agentes, correo, llamadas, alertas del sistema y respuestas a algo que hizo el usuario.
const TAB_CATS: [&str; 6] = ["github", "agent", "mail", "call", "system", "user"];

pub fn tab_shows(cat: Option<&str>) -> bool {
    cat.is_some_and(|c| TAB_CATS.contains(&c))
}

const AGENT: &[&str] = &["claude", "codex", "opencode", "gemini", "aider", "cursor", "copilot", "goose", "crush"];
const MAIL: &[&str] = &["mail", "email", "correo", "gmail", "thunderbird", "betterbird", "evolution", "geary", "kmail", "mailspring", "outlook", "protonmail"];
const CALL: &[&str] = &["llamada", "llamando", "call", "calling", "ringing", "zoom", "reunión", "reunion", "meeting"];
const CALL_PHRASES: &[&str] = &["te llama", "meet.google", "google meet"];
const SYSTEM: &[&str] = &[
    "networkmanager", "network", "red", "wifi", "bluetooth", "bluedevil", "upower", "battery", "batería", "bateria",
    "power", "energía", "energia", "device", "devices", "dispositivo", "dispositivos", "kdeconnect", "udisk", "udisks",
    "disk", "disks", "solid", "kded", "usb",
];

fn words(text: &str) -> Vec<String> {
    text.replace("wi-fi", "wifi").replace("e-mail", "email").replace("proton mail", "protonmail")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// Categoría de un aviso del escritorio (None = no se ve con la isla escondida). Espejo de `notif_cat`.
pub fn notif_cat(app: &str, desktop: &str, summary: &str, body: &str, ms: Option<&str>, urgent: bool) -> Option<&'static str> {
    let text = format!("{app} {desktop} {summary} {body}").to_lowercase();
    let who = format!("{app} {desktop}").to_lowercase();
    let (tw, aw) = (words(&text), words(&who));
    let any = |ws: &[String], list: &[&str]| ws.iter().any(|w| list.contains(&w.as_str()));
    if any(&aw, AGENT) {
        Some("agent")
    } else if ms == Some("outlook") || any(&tw, MAIL) {
        Some("mail")
    } else if any(&tw, CALL) || CALL_PHRASES.iter().any(|p| text.contains(p)) {
        Some("call")
    } else if text.contains("github") {
        Some("github")
    } else if urgent || any(&aw, SYSTEM) {
        Some("system")
    } else {
        None
    }
}
