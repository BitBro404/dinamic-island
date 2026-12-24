//! Estado de batería de UPower (la parte pura se comparte con las pruebas).

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryState {
    Unknown,
    Charging,
    Discharging,
    Full,
    Pending,
}

impl From<i64> for BatteryState {
    fn from(v: i64) -> Self {
        match v {
            1 => BatteryState::Charging,
            2 => BatteryState::Discharging,
            4 => BatteryState::Full,
            5 => BatteryState::Pending,
            _ => BatteryState::Unknown,
        }
    }
}

/// El original considera «llena» también cuando se alcanza el tope de carga cuidada (`target - 1`).
pub fn is_full(state: BatteryState, pct: f64, target: f64) -> bool {
    state == BatteryState::Full || pct >= target - 1.0
}

/// Los valores de UPower fuera de [0,100] se recortan antes de dibujarlos.
pub fn clamp_pct(pct: f64) -> f64 {
    pct.clamp(0.0, 100.0)
}
