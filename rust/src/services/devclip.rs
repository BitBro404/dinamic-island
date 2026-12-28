//! Portapapeles dev: qué se puede hacer con lo último copiado. Todo local, sin red.
//!
//! Solo se guarda el resultado (p. ej. el contenido de un JWT, nunca su firma), no el texto copiado:
//! los JWT y demás secretos no entran al historial.

use serde_json::Value;

const MAX: usize = 100_000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Out {
    pub title: String,
    /// Lo que se copia al pulsar la fila.
    pub value: String,
}

fn out(title: &str, value: String) -> Out {
    Out { title: title.into(), value }
}

/// Base64 normal o «url» (`-_`), con o sin `=` al final.
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut bits: u32 = 0;
    let mut n = 0;
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        bits = (bits << 6) | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    Some(out)
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

/// Lo que se ofrece para `text`. `date` da la fecha local de un epoch y `iso` lee una fecha ISO 8601.
pub fn inspect(text: &str, date: &dyn Fn(f64) -> String, iso: &dyn Fn(&str) -> Option<f64>) -> Vec<Out> {
    let t = text.trim();
    if t.is_empty() || t.len() > MAX {
        return Vec::new();
    }
    let mut v = Vec::new();
    if t.starts_with('{') || t.starts_with('[') {
        if let Ok(j) = serde_json::from_str::<Value>(t) {
            let (p, one) = (pretty(&j), j.to_string());
            if p != t {
                v.push(out("JSON formateado", p));
            }
            if one != t {
                v.push(out("JSON en una línea", one));
            }
            return v;
        }
    }
    let one_word = !t.chars().any(char::is_whitespace);
    let parts: Vec<&str> = t.split('.').collect();
    if one_word && parts.len() == 3 && parts[0].starts_with("eyJ") {
        let json = |p: &str| b64_decode(p).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        if let (Some(h), Some(body)) = (json(parts[0]), json(parts[1])) {
            v.push(out("JWT · cabecera", pretty(&h)));
            v.push(out("JWT · contenido", pretty(&body)));
            for (k, name) in [("exp", "JWT · caduca"), ("iat", "JWT · emitido"), ("nbf", "JWT · válido desde")] {
                if let Some(ts) = body.get(k).and_then(Value::as_f64) {
                    v.push(out(name, date(ts)));
                }
            }
            return v;
        }
    }
    if one_word && t.len() <= 13 && t.bytes().all(|b| b.is_ascii_digit()) {
        let n: f64 = t.parse().unwrap_or(0.0);
        let secs = if t.len() == 13 { n / 1000.0 } else { n };
        // 2001..2100: un número cualquiera no es una fecha
        if (t.len() == 10 || t.len() == 13) && (1e9..4.1e9).contains(&secs) {
            v.push(out("Marca de tiempo → fecha", date(secs)));
        }
        return v;
    }
    if let Some(secs) = iso(t) {
        v.push(out("Fecha → epoch (s)", format!("{}", secs as i64)));
        v.push(out("Fecha → epoch (ms)", format!("{}", (secs * 1000.0) as i64)));
        return v;
    }
    let b64_chars = t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_' | b'='));
    if one_word && t.len() >= 8 && b64_chars && t.trim_end_matches('=').len() % 4 != 1 {
        if let Some(s) = b64_decode(t).and_then(|b| String::from_utf8(b).ok()) {
            let legible = !s.is_empty() && s.chars().all(|c| !c.is_control() || c.is_whitespace());
            // una palabra suelta también es base64 válido: exige que lo decodificado se vea como texto
            if legible && s.chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).count() * 10 >= s.chars().count() * 7 {
                v.push(out("Base64 → texto", s));
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(ts: f64) -> String {
        format!("@{ts}")
    }
    fn iso(s: &str) -> Option<f64> {
        (s == "2026-12-21T10:00:00Z").then_some(1_797_847_200.0)
    }
    fn titles(v: &[Out]) -> Vec<&str> {
        v.iter().map(|o| o.title.as_str()).collect()
    }

    #[test]
    fn json() {
        let v = inspect(r#"{"a":1,"b":[1,2]}"#, &date, &iso);
        assert_eq!(titles(&v), ["JSON formateado"]);
        assert!(v[0].value.contains("\n  \"a\": 1"));
        let v = inspect("{\n  \"a\": 1\n}", &date, &iso);
        assert_eq!(v, [out("JSON en una línea", r#"{"a":1}"#.into())]);
        assert!(inspect("{no es json", &date, &iso).is_empty());
    }

    #[test]
    fn jwt_sin_firma() {
        // {"alg":"HS256","typ":"JWT"} . {"sub":"1","exp":1800000000}
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxIiwiZXhwIjoxODAwMDAwMDAwfQ.FIRMA-secreta";
        let v = inspect(jwt, &date, &iso);
        assert_eq!(titles(&v), ["JWT · cabecera", "JWT · contenido", "JWT · caduca"]);
        assert!(v[1].value.contains("\"sub\": \"1\""));
        assert_eq!(v[2].value, "@1800000000");
        assert!(v.iter().all(|o| !o.value.contains("FIRMA")));
    }

    #[test]
    fn fechas_y_base64() {
        assert_eq!(inspect("1800000000", &date, &iso), [out("Marca de tiempo → fecha", "@1800000000".into())]);
        assert_eq!(inspect("1800000000123", &date, &iso)[0].value, "@1800000000.123");
        assert!(inspect("12345", &date, &iso).is_empty());
        assert_eq!(titles(&inspect("2026-12-21T10:00:00Z", &date, &iso)), ["Fecha → epoch (s)", "Fecha → epoch (ms)"]);
        assert_eq!(inspect("aG9sYSBtdW5kbw==", &date, &iso), [out("Base64 → texto", "hola mundo".into())]);
        assert!(inspect("palabra", &date, &iso).is_empty());
        assert!(inspect("hola mundo", &date, &iso).is_empty());
        assert_eq!(b64_decode("_-8").unwrap(), [0xff, 0xef]);
    }
}
