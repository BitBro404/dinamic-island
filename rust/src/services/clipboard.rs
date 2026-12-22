//! Historial del portapapeles: solo RAM, sin secretos y con caducidad.
//!
//! Equivale a `services/clipboard.py::History` y `looks_secret`. Nunca se escribe en disco.

use std::collections::HashMap;

const UUID_LEN: [usize; 5] = [8, 4, 4, 4, 12];

/// Heurística conservadora del original: tokens conocidos, JWT, PEM y contraseñas aleatorias.
pub fn looks_secret(text: &str) -> bool {
    let t = text.trim();
    if t.contains("PRIVATE KEY-----") {
        return true;
    }
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return false;
    }
    let b = t.as_bytes();
    let prefijos: &[&[u8]] = &[
        b"ghp_",
        b"gho_",
        b"ghu_",
        b"ghs_",
        b"ghr_",
        b"github_pat_",
        b"sk-",
        b"sk_live_",
        b"rk_live_",
        b"pk_live_",
        b"xoxa-",
        b"xoxb-",
        b"xoxp-",
        b"xoxr-",
        b"xoxs-",
        b"glpat-",
        b"npm_",
        b"ya29.",
    ];
    if prefijos.iter().any(|p| t.as_bytes().starts_with(p)) {
        return true;
    }
    if (t.starts_with("AKIA") || t.starts_with("ASIA"))
        && b.len() >= 16
        && b[4..16]
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return true;
    }
    if t.starts_with("AIza")
        && b.len() >= 24
        && b[4..24]
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
    {
        // El original exige 20 caracteres tras `AIza`; los comprobamos con el recuento real.
        let tail = &t[4..];
        if tail
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .count()
            >= 20
        {
            return true;
        }
    }
    let partes: Vec<&str> = t.split('.').collect();
    if partes.len() == 3
        && partes[0].starts_with("eyJ")
        && !partes[0].is_empty()
        && !partes[1].is_empty()
        && !partes[2].is_empty()
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        return true;
    }
    if t.len() < 16 || t.contains('/') || t.contains('@') || es_uuid(t) {
        return false;
    }
    let digitos = t.bytes().filter(u8::is_ascii_digit).count();
    digitos >= 3
        && t.bytes().any(|c| c.is_ascii_lowercase())
        && t.bytes().any(|c| c.is_ascii_uppercase())
}

fn es_uuid(t: &str) -> bool {
    let partes: Vec<&str> = t.split('-').collect();
    partes.len() == 5
        && partes
            .iter()
            .zip(UUID_LEN)
            .all(|(p, n)| p.len() == n && p.bytes().all(|c| c.is_ascii_hexdigit()))
}

/// Historial de textos copiados, del más reciente al más viejo.
pub struct History {
    items: Vec<String>,
    at: HashMap<String, f64>,
    reloj: Box<dyn Fn() -> f64>,
    limit: usize,
    max_age: f64,
}

impl History {
    pub fn new() -> Self {
        let inicio = std::time::Instant::now();
        Self::with_clock(
            Box::new(move || inicio.elapsed().as_secs_f64()),
            40,
            30.0 * 60.0,
        )
    }

    /// Reloj inyectado para pruebas deterministas, en segundos.
    pub fn with_clock(reloj: Box<dyn Fn() -> f64>, limit: usize, max_age_secs: f64) -> Self {
        Self {
            items: Vec::new(),
            at: HashMap::new(),
            reloj,
            limit,
            max_age: max_age_secs.max(0.0),
        }
    }

    /// Guarda `text` arriba; devuelve `false` si está vacío o parece un secreto.
    pub fn add(&mut self, text: &str) -> bool {
        if text.trim().is_empty() || looks_secret(text) {
            return false;
        }
        if let Some(i) = self.items.iter().position(|s| s == text) {
            self.items.remove(i);
        }
        self.items.insert(0, text.to_string());
        self.at.insert(text.to_string(), (self.reloj)());
        while self.items.len() > self.limit {
            if let Some(viejo) = self.items.pop() {
                self.at.remove(&viejo);
            }
        }
        true
    }

    pub fn remove(&mut self, text: &str) {
        self.items.retain(|s| s != text);
        self.at.remove(text);
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.at.clear();
    }

    pub fn prune(&mut self) {
        let corte = (self.reloj)() - self.max_age;
        self.items
            .retain(|s| self.at.get(s).is_none_or(|t| *t >= corte));
        self.at.retain(|_, t| *t >= corte);
    }

    pub fn items(&self) -> &[String] {
        &self.items
    }
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}
