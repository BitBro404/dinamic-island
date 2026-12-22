//! Cuentas de `gh auth status`: parseo, selección y cambio (que pide contraseña con polkit).

/// Cambiar de cuenta pide la contraseña al usuario; nunca se hace desde el servicio.
pub const SWITCH_ARGV: [&str; 2] = ["pkexec", "/bin/true"];

/// (logins en orden, login activo) a partir de la salida de `gh auth status`.
pub fn parse_status(text: &str, host: &str) -> (Vec<String>, Option<String>) {
    let mut logins: Vec<String> = Vec::new();
    let mut active = None;
    let mut current: Option<String> = None;
    for line in text.lines() {
        if let Some(rest) = line
            .find("Logged in to ")
            .map(|i| &line[i + "Logged in to ".len()..])
        {
            let mut it = rest.split_whitespace();
            let found_host = it.next().unwrap_or("");
            let login = it.nth(1).unwrap_or(""); // salta «account»
            current = (found_host == host && !login.is_empty()).then(|| login.to_string());
            if let Some(login) = &current {
                if !logins.contains(login) {
                    logins.push(login.clone());
                }
            }
            continue;
        }
        if let Some(flag) = line
            .find("Active account:")
            .map(|i| &line[i + "Active account:".len()..])
        {
            if flag.trim_start().starts_with("true") {
                if let Some(cur) = &current {
                    active = Some(cur.clone());
                }
            }
        }
    }
    (logins, active)
}

/// La cuenta elegida, si sigue existiendo; si no, la activa.
pub fn current_account(
    want: Option<&str>,
    logins: &[String],
    active: Option<&str>,
) -> Option<String> {
    if let Some(want) = want {
        if logins.iter().any(|l| l == want) {
            return Some(want.to_string());
        }
    }
    active.map(str::to_string)
}

/// El token va en el entorno del hijo, jamás en argv ni en la línea de órdenes.
pub fn token_env(token: &str) -> Vec<(String, String)> {
    vec![("GH_TOKEN".to_string(), token.to_string())]
}
