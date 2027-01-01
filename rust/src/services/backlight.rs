//! Brillo de la pantalla del portátil: se lee de sysfs y lo cambia logind, que no pide contraseña a la sesión activa.
// shortcut: sin monitores externos (DDC/CI); añadirlos con ddcutil si hacen falta.

use gtk::gio::{self, prelude::*};
use gtk::glib;
use std::path::Path;

/// Por debajo, algunos paneles se apagan del todo.
pub const MIN: f64 = 0.05;
const CLASS: &str = "/sys/class/backlight";

struct Device {
    name: String,
    now: u32,
    max: u32,
}

/// La luz de fondo más fiable: firmware, plataforma y, al final, la directa del controlador.
fn device(class: &Path) -> Option<Device> {
    let found = std::fs::read_dir(class).ok()?.flatten().filter_map(|d| {
        let text = |f: &str| std::fs::read_to_string(d.path().join(f)).ok().map(|s| s.trim().to_string());
        let (now, max) = (text("brightness")?.parse().ok()?, text("max_brightness")?.parse().ok()?);
        let rank = match text("type").as_deref() {
            Some("firmware") => 0,
            Some("platform") => 1,
            _ => 2,
        };
        let name = d.file_name().to_string_lossy().into_owned();
        (max > 0).then_some((rank, name, now, max))
    });
    let (_, name, now, max) = found.min()?;
    Some(Device { name, now, max })
}

/// De 0 a 1; `None` si no hay pantalla con brillo ajustable.
pub fn read(class: &Path) -> Option<f64> {
    device(class).map(|d| (d.now as f64 / d.max as f64).min(1.0))
}

pub fn current() -> Option<f64> {
    read(Path::new(CLASS))
}

/// Valor para el dispositivo; nunca apaga la pantalla.
pub fn raw(value: f64, max: u32) -> u32 {
    ((value.clamp(MIN, 1.0) * max as f64).round() as u32).clamp(1, max)
}

/// Bloquea: llamar desde un hilo.
pub fn set(value: f64) -> bool {
    let (Some(d), Ok(bus)) = (device(Path::new(CLASS)), gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)) else {
        return false;
    };
    let args = ("backlight", d.name.as_str(), raw(value, d.max)).to_variant();
    bus.call_sync(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
        "SetBrightness",
        Some(&args),
        None::<&glib::VariantTy>,
        gio::DBusCallFlags::NONE,
        2_000,
        gio::Cancellable::NONE,
    )
    .is_ok()
}
