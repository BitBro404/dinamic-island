//! Horario local del sensor y hora aleatoria de la muestra diaria.
//!
//! `days` usa 0 = lunes … 6 = domingo. Si `start > end`, la ventana cruza medianoche y la
//! madrugada pertenece al día en que empezó. Sin crate de fechas: aritmética civil propia.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl WallTime {
    pub fn new(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Self {
        Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        }
    }

    /// 0 = lunes, 6 = domingo.
    pub fn weekday(self) -> u8 {
        (days_from_civil(self.year, self.month, self.day) + 3)
            .rem_euclid(7)
            .unsigned_abs() as u8
    }

    pub fn minute_of_day(self) -> i64 {
        self.hour as i64 * 60 + self.minute as i64
    }

    pub fn date(self) -> Self {
        Self {
            hour: 0,
            minute: 0,
            second: 0,
            ..self
        }
    }

    pub fn add_days(self, days: i64) -> Self {
        let (year, month, day) =
            civil_from_days(days_from_civil(self.year, self.month, self.day) + days);
        Self {
            year,
            month,
            day,
            ..self
        }
    }

    pub fn add_seconds(self, seconds: i64) -> Self {
        let total = self.total_seconds() + seconds;
        let (days, rest) = (total.div_euclid(86_400), total.rem_euclid(86_400));
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month,
            day,
            hour: (rest / 3600) as u32,
            minute: ((rest % 3600) / 60) as u32,
            second: (rest % 60) as u32,
        }
    }

    /// Segundos desde 1970-01-01 UTC. El cableo debe convertir a epoch local si aplica.
    pub fn total_seconds(self) -> i64 {
        days_from_civil(self.year, self.month, self.day) * 86_400
            + self.minute_of_day() * 60
            + self.second as i64
    }

    pub fn unix_utc(self) -> f64 {
        self.total_seconds() as f64
    }
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month as i64 + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (
        (y + if month <= 2 { 1 } else { 0 }) as i32,
        month as u32,
        day as u32,
    )
}

pub fn parse_hhmm(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || !bytes[0].is_ascii_digit()
        || !bytes[1].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !bytes[4].is_ascii_digit()
    {
        return None;
    }
    let hour = ((bytes[0] - b'0') * 10 + (bytes[1] - b'0')) as i64;
    let minute = ((bytes[3] - b'0') * 10 + (bytes[4] - b'0')) as i64;
    if hour < 24 && minute < 60 {
        Some(hour * 60 + minute)
    } else {
        None
    }
}

pub fn in_schedule(when: WallTime, start: &str, end: &str, days: &[u8]) -> bool {
    let (Some(s), Some(e)) = (parse_hhmm(start), parse_hhmm(end)) else {
        return false;
    };
    let now = when.minute_of_day();
    let weekday = when.weekday();
    if s == e {
        return days.contains(&weekday);
    }
    if s < e {
        return days.contains(&weekday) && s <= now && now < e;
    }
    if now >= s {
        return days.contains(&weekday);
    }
    now < e && days.contains(&((weekday + 6) % 7))
}

/// Próxima hora aleatoria dentro de la franja, posterior a `now` y en día permitido.
pub fn next_sample_time<F>(now: WallTime, start: &str, end: &str, days: &[u8], rand: F) -> WallTime
where
    F: Fn() -> f64,
{
    let (Some(s), Some(e)) = (parse_hhmm(start), parse_hhmm(end)) else {
        return now.add_days(1);
    };
    for delta in 0..8 {
        let day = now.add_days(delta);
        if !days.contains(&day.weekday()) {
            continue;
        }
        let (lo, hi) = if s == e {
            (0, 1440)
        } else if s < e {
            (s, e)
        } else {
            (s, 1440 + e)
        };
        let fraction = rand();
        let fraction = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let offset = ((lo as f64) + fraction * ((hi - lo) as f64)) * 60.0;
        let when = day.date().add_seconds(offset.round() as i64);
        if when.total_seconds() > now.total_seconds() {
            return when;
        }
    }
    now.add_days(1)
}
