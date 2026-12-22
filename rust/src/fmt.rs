//! Formatos puros en español, portados de `util/fmt.py` y `services/{downloads,fx}.py`.

use gtk::glib::DateTime;

/// Icono de batería según nivel y estado de carga.
pub fn bat_icon(pct: f64, charging: bool) -> &'static str {
    let lvl = if pct > 85.0 {
        "full"
    } else if pct > 50.0 {
        "good"
    } else if pct > 20.0 {
        "low"
    } else {
        "caution"
    };
    if charging {
        match lvl {
            "full" => "battery-full-charging-symbolic",
            "good" => "battery-good-charging-symbolic",
            "low" => "battery-low-charging-symbolic",
            _ => "battery-caution-charging-symbolic",
        }
    } else {
        match lvl {
            "full" => "battery-full-symbolic",
            "good" => "battery-good-symbolic",
            "low" => "battery-low-symbolic",
            _ => "battery-caution-symbolic",
        }
    }
}

/// Segundos como `1:05` o `1:01:01`, nunca negativo (espejo de `util/fmt.py`).
pub fn fmt_secs(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Tamaño legible con el mismo formato que el lanzador anterior.
pub fn fmt_size(b: u64) -> String {
    for (unit, k) in [
        ("GB", 1024_u64.pow(3)),
        ("MB", 1024_u64.pow(2)),
        ("KB", 1024),
    ] {
        if b >= k {
            return format!("{:.1} {unit}", b as f64 / k as f64);
        }
    }
    format!("{b} B")
}

/// `$3.461,92`, formato colombiano de la TRM.
pub fn cop(v: f64) -> String {
    let s = format!("{v:.2}");
    let (enteros, decimales) = s.split_once('.').unwrap_or((&s, "00"));
    let mut con_puntos = String::new();
    for (i, c) in enteros.chars().enumerate() {
        if i > 0 && (enteros.len() - i) % 3 == 0 {
            con_puntos.push('.');
        }
        con_puntos.push(c);
    }
    format!("${con_puntos},{decimales}")
}

/// Hora corta: `15:58` o `3:58 pm`, según la preferencia `clock24`.
pub fn hm(ts: f64, h24: bool) -> String {
    let Some(dt) = DateTime::from_unix_local(ts as i64).ok() else {
        return String::new();
    };
    let hour = dt.hour();
    let minute = dt.minute();
    if h24 {
        format!("{hour:02}:{minute:02}")
    } else {
        let h = hour % 12;
        format!(
            "{}:{minute:02} {}",
            if h == 0 { 12 } else { h },
            if hour < 12 { "am" } else { "pm" }
        )
    }
}

/// «dom 20 dic» para la isla en reposo (`fecha_corta` de `util/fmt.py`).
pub fn fecha_corta(ts: f64) -> String {
    const DIAS: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];
    const MESES: [&str; 12] = [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
    ];
    DateTime::from_unix_local(ts as i64)
        .map(|d| {
            format!(
                "{} {} {}",
                DIAS[(d.day_of_week() - 1) as usize],
                d.day_of_month(),
                MESES[(d.month() - 1) as usize]
            )
        })
        .unwrap_or_default()
}

/// Fecha local `AAAA-MM-DD`, usada junto con la hora para deduplicar avisos.
pub fn fecha_actual() -> String {
    DateTime::now_local()
        .and_then(|dt| dt.format("%Y-%m-%d"))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// Clave local `AAAA-MM-DD HH:MM` para no repetir el aviso de lluvia en la misma hora.
pub fn hora_actual() -> String {
    DateTime::now_local()
        .and_then(|dt| dt.format("%Y-%m-%d %H:%M"))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// Solo las extensiones seguras se abren con un clic; lo ejecutable se muestra en su carpeta (S6).
pub fn safe_to_open(name: &str) -> bool {
    const SEGURAS: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "heic", "avif", "mp4", "mkv", "webm",
        "mov", "avi", "mp3", "ogg", "oga", "flac", "wav", "m4a", "opus", "pdf", "txt", "md", "csv",
        "json", "log", "odt", "ods", "odp", "docx", "xlsx", "pptx", "doc", "xls", "ppt", "zip",
        "tar", "gz", "xz", "7z", "rar",
    ];
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default();
    SEGURAS.contains(&ext.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miles_y_decimales() {
        assert_eq!(cop(3461.92), "$3.461,92");
        assert_eq!(cop(1234.5), "$1.234,50");
        assert_eq!(cop(999.0), "$999,00");
    }

    #[test]
    fn solo_extensiones_seguras() {
        assert!(safe_to_open("informe.PDF"));
        assert!(!safe_to_open("virus.exe"));
        assert!(!safe_to_open("sin_extension"));
    }
}
