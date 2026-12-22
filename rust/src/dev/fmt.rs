//! Formato de fechas sin dependencias de zona horaria.

/// Segundos epoch de un timestamp ISO `YYYY-MM-DDTHH:MM:SSZ`; `now` si no se puede parsear.
pub fn iso_ts(s: Option<&str>, now: i64) -> i64 {
    let Some(s) = s else { return now };
    let b = s.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return now;
    }
    let num = |a: usize, b: usize| -> Option<i64> { s.get(a..b)?.parse().ok() };
    let (Some(y), Some(m), Some(d), Some(h), Some(min), Some(sec)) = (
        num(0, 4),
        num(5, 7),
        num(8, 10),
        num(11, 13),
        num(14, 16),
        num(17, 19),
    ) else {
        return now;
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || min > 59 || sec > 59 {
        return now;
    }
    days_from_civil(y, m, d) * 86_400 + h * 3600 + min * 60 + sec
}

/// Días desde 1970-01-01 (algoritmo civil de Hinnant).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// «ahora», «hace 5 min», «hace 3 h», «ayer»… con el reloj inyectado.
pub fn ago_long(ts: i64, now: i64) -> String {
    let d = now - ts;
    if d < 0 || d < 60 {
        return "ahora".into();
    }
    if d < 3600 {
        return format!("hace {} min", d / 60);
    }
    if d < 86_400 {
        return format!("hace {} h", d / 3600);
    }
    let days = d / 86_400;
    if days == 1 {
        return "ayer".into();
    }
    if days < 7 {
        return format!("hace {days} días");
    }
    format!("hace {days} días")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_conocido() {
        assert_eq!(iso_ts(Some("2026-11-22T10:00:00Z"), 42), 1_795_341_600);
        assert_eq!(iso_ts(Some("1970-01-01T00:00:00Z"), 42), 0);
        assert_eq!(iso_ts(Some("mal"), 42), 42);
    }
}
