//! TRM: parseo tolerante de separadores, conversión y texto de variación.

use crate::fmt::cop;

/// Equivale a `_num()` de `pages/fx.py`, incluidas sus ambigüedades heredadas.
pub fn parse_number(texto: &str) -> Option<f64> {
    let mut t = texto.trim().replace(['$', ' '], "");
    if t.is_empty() {
        return None;
    }
    let coma = t.rfind(',');
    let punto = t.rfind('.');
    match (coma, punto) {
        (Some(c), Some(p)) if c > p => {
            t = t.replace('.', "").replace(',', ".");
        }
        (Some(_), Some(_)) => t = t.replace(',', ""),
        (Some(c), None) => {
            let final_len = t[c + 1..].len();
            t = if final_len != 3 {
                t.replace(',', ".")
            } else {
                t.replace(',', "")
            };
        }
        (None, Some(p)) => {
            let final_len = t[p + 1..].len();
            if t.matches('.').count() == 1 && final_len == 3 && t.len() > 4 {
                t = t.replace('.', "");
            } else if t.matches('.').count() > 1 {
                let total = t.matches('.').count();
                let mut quitados = 0;
                t = t
                    .chars()
                    .filter(|c| {
                        if *c == '.' && quitados < total - 1 {
                            quitados += 1;
                            false
                        } else {
                            true
                        }
                    })
                    .collect();
            }
        }
        _ => {}
    }
    t.parse::<f64>().ok()
}

/// `desde_usd=true` rellena el campo COP; si no, rellena el de USD.
pub fn convert(texto: &str, trm: f64, desde_usd: bool) -> String {
    let Some(v) = parse_number(texto) else {
        return String::new();
    };
    if trm <= 0.0 {
        return String::new();
    }
    if desde_usd {
        cop(v * trm).trim_start_matches('$').to_string()
    } else {
        let valor = v / trm;
        let s = format!("{valor:.2}");
        let (enteros, decimales) = s.split_once('.').unwrap_or((&s, "00"));
        let mut con_comas = String::new();
        for (i, c) in enteros.chars().enumerate() {
            if i > 0 && (enteros.len() - i) % 3 == 0 {
                con_comas.push(',');
            }
            con_comas.push(c);
        }
        format!("{con_comas}.{decimales}")
    }
}

/// «▲ 2,50 % · $100,00», con el primer punto convertido en coma como en el original.
pub fn change_text(change: Option<f64>, trm: Option<f64>, prev: Option<f64>) -> String {
    let (Some(ch), Some(trm), Some(prev)) = (change, trm, prev) else {
        return String::new();
    };
    let flecha = if ch > 0.0 {
        "▲"
    } else if ch < 0.0 {
        "▼"
    } else {
        "="
    };
    let texto = format!("{} {:.2} % · {}", flecha, ch.abs(), cop((trm - prev).abs()));
    texto.replacen('.', ",", 1)
}
