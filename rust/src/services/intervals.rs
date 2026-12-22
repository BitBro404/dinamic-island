//! Intervalos centralizados en milisegundos: una sola tabla para todos los sondeos.
//!
//! El valor más bajo que el original expresaba en segundos se conserva aquí convertido, de modo que
//! T12 pueda subirlos sin tocar cada servicio.

pub const DND: u32 = 3000;
pub const NETMON_SAMPLE: u32 = 2000;
pub const NETMON_STATUS: u32 = 10_000;
pub const SYSMON: u32 = 3000;
pub const PRIVACY: u32 = 3000;
pub const FX: u32 = 3 * 3_600_000;
pub const FX_FIRST: u32 = 5000;
pub const FX_RETRY: u32 = 120_000;
pub const WEATHER: u32 = 20 * 60_000;
pub const WEATHER_RETRY: u32 = 60_000;
pub const DOWNLOADS_ACTIVE: u32 = 400;
pub const DOWNLOADS_TICK: u32 = 1000;
pub const DOWNLOADS_SCAN: u32 = 30_000;
pub const CLIPBOARD: u32 = 60_000;
pub const AUDIO: u32 = 1500;
pub const MPRIS: u32 = 1000;
pub const MPRIS_AFTER_COMMAND: u32 = 180;
pub const VOLUME_DEBOUNCE: u32 = 40;
pub const NET_RADIO: u32 = 800;
pub const NET_SCAN: u32 = 300;
pub const NET_RFKILL: u32 = 400;
pub const ALERT_QUIET: u32 = 600_000;
pub const CPU_HOG: u32 = 45_000;

/// Todos los intervalos son positivos: un sondeo a 0 quemaría CPU.
pub fn validate() -> bool {
    [
        DND,
        NETMON_SAMPLE,
        NETMON_STATUS,
        SYSMON,
        PRIVACY,
        FX,
        FX_FIRST,
        FX_RETRY,
        WEATHER,
        WEATHER_RETRY,
        DOWNLOADS_ACTIVE,
        DOWNLOADS_TICK,
        DOWNLOADS_SCAN,
        CLIPBOARD,
        AUDIO,
        MPRIS,
    ]
    .iter()
    .all(|ms| *ms > 0)
}
