//! Notificaciones de Microsoft (Teams / Outlook) que llegan desde Chrome o sus PWA.

/// PWA de Teams en Chrome.
pub const TEAMS_APP: &str = "chrome-ompifgpmddkgmclendfeacglnodjjndh-Default";
/// Teams para Windows.
pub const TEAMS_WINDOWS: &str = "MSTeams_8wekyb3d8bbwe!MSTeams";
pub const OUTLOOK_URL: &str = "https://outlook.office.com/mail/";

/// Clasifica una notificación por aplicación, escritorio, resumen y cuerpo.
pub fn ms_kind(app: &str, desktop: &str, summary: &str, body: &str) -> Option<&'static str> {
    let text = format!("{app} {desktop} {summary} {body}").to_ascii_lowercase();
    if text.contains("ompifgpmddkgmclendfeacglnodjjndh") || text.contains("teams") {
        return Some("teams");
    }
    if text.contains("outlook") || text.contains("office.com") || text.contains("office365") {
        return Some("outlook");
    }
    None
}

/// ¿Lo envía una web desde el navegador? Entonces abrir la app no lleva al mensaje.
pub fn from_browser(app: &str) -> bool {
    let app = app.to_ascii_lowercase();
    ["chrome", "edge", "firefox", "brave", "opera"].iter().any(|b| app.contains(b))
}

/// Quita la línea con el dominio que Chrome añade al texto, y recorta los espacios sobrantes.
pub fn clean_body(body: &str) -> String {
    body.lines()
        .filter(|ln| {
            let ln = ln.trim();
            !ln.is_empty()
                && !ln.starts_with("www.")
                && !(ln.ends_with(".com") || ln.ends_with(".office.com") || ln.ends_with(".es"))
        })
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
}
