//! Red: velocidad, VPN y conectividad, con los mismos textos que `services/netmon.py`.

/// B/s → `1023 B/s`, `2 KB/s`, `1.0 MB/s`.
pub fn fmt_rate(bps: f64) -> String {
    if bps >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", bps / (1024.0 * 1024.0))
    } else if bps >= 1024.0 {
        format!("{:.0} KB/s", bps / 1024.0)
    } else {
        format!("{:.0} B/s", bps)
    }
}

/// Nombres VPN bonitos, como `_pretty_vpn`.
pub fn pretty_vpn(nombre: &str) -> String {
    let low = nombre.to_lowercase();
    if low.contains("tailscale") {
        "Tailscale".into()
    } else if low.starts_with("wg") {
        format!("WireGuard ({nombre})")
    } else {
        nombre.to_string()
    }
}

/// Líneas `TYPE:NOMBRE` de `nmcli -t -f TYPE,NAME`; devuelve solo VPN ordenadas.
pub fn parse_active(salida: &str) -> Vec<String> {
    const VPN: &[&str] = &["vpn", "wireguard", "tun"];
    let mut nombres: Vec<String> = salida
        .lines()
        .filter_map(|ln| {
            let (tipo, nombre) = ln.split_once(':')?;
            if VPN.contains(&tipo) {
                Some(pretty_vpn(nombre))
            } else {
                None
            }
        })
        .collect();
    nombres.sort();
    nombres
}

/// `nmcli networking connectivity`: solo `full` significa Internet.
pub fn online_state(salida: &str) -> Option<bool> {
    let s = salida.trim();
    if s.is_empty() {
        None
    } else {
        Some(s == "full")
    }
}

/// `(t, rx, tx)` anterior y actual → `(bajada, subida)` en bytes/s, sin negativos.
pub fn sample_rates(antes: (f64, u64, u64), ahora: (f64, u64, u64)) -> (f64, f64) {
    let dt = (ahora.0 - antes.0).max(0.1);
    let down = (ahora.1 as f64 - antes.1 as f64).max(0.0) / dt;
    let up = (ahora.2 as f64 - antes.2 as f64).max(0.0) / dt;
    (down, up)
}

/// Interfaz por defecto de `/proc/net/route` (destino `00000000`).
pub fn default_iface(route: &str) -> Option<String> {
    route.lines().skip(1).find_map(|ln| {
        let c: Vec<&str> = ln.split_whitespace().collect();
        if c.get(1) == Some(&"00000000") {
            c.first().map(|s| s.to_string())
        } else {
            None
        }
    })
}

/// IP de `ip -4 -o addr show dev …`, o cadena vacía si la salida no sirve.
pub fn local_ip(salida: &str) -> String {
    salida
        .split_whitespace()
        .nth(3)
        .and_then(|s| s.split('/').next())
        .unwrap_or("")
        .to_string()
}
