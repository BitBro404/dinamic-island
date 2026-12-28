//! Suscripción a logind ( PrepareForSleep / Lock / Unlock ) y lógica pura de visibilidad.
//!
//! La conexión D-Bus real se crea en T3 junto al loop de GLib; aquí ya está el contrato y los efectos.

use gtk::gio::{self, BusType, DBusCallFlags, DBusSignalFlags, SignalSubscriptionId};
use gtk::glib::{self, ToVariant};
use std::os::unix::fs::MetadataExt;
use std::time::Duration;

const LOGIN1: &str = "org.freedesktop.login1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockEffect {
    Hide,
    Show,
    ClearClipboard,
    Welcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepEffect {
    RefreshNetwork,
    RefreshBluetooth,
    WelcomeBack(Duration),
}

/// Mientras la sesión esté bloqueada la isla no se muestra ni responde (S2).
#[derive(Debug, Default)]
pub struct LockGuard {
    locked: bool,
}

impl LockGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Devuelve los efectos que hay que aplicar; repite el estado sin hacer nada.
    pub fn set_locked(&mut self, locked: bool) -> Vec<LockEffect> {
        if locked == self.locked {
            return Vec::new();
        }
        self.locked = locked;
        if locked {
            vec![LockEffect::Hide, LockEffect::ClearClipboard]
        } else {
            vec![LockEffect::Show, LockEffect::Welcome]
        }
    }

    /// Ocultaciones temporales (captura, grabación) nunca rompen el bloqueo.
    pub fn request_visible(&self, visible: bool) -> Option<LockEffect> {
        if visible && self.locked {
            return None;
        }
        Some(if visible {
            LockEffect::Show
        } else {
            LockEffect::Hide
        })
    }
}

/// `PrepareForSleep(true)` = se duerme; `false` = vuelve.
pub fn on_sleep(awake: bool) -> Vec<SleepEffect> {
    if awake {
        vec![
            SleepEffect::RefreshNetwork,
            SleepEffect::RefreshBluetooth,
            SleepEffect::WelcomeBack(Duration::from_millis(1200)),
        ]
    } else {
        Vec::new()
    }
}

fn current_uid() -> u32 {
    std::fs::metadata("/proc/self")
        .map(|m| m.uid())
        .unwrap_or(0)
}

/// Ruta de la sesión «Display» de logind; la isla puede no pertenecer a ella (setsid).
pub fn session_path(bus: &gio::DBusConnection) -> Option<String> {
    let uid = (current_uid(),).to_variant();
    let respuesta = bus
        .call_sync(
            Some(LOGIN1),
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "GetUser",
            Some(&uid),
            None,
            DBusCallFlags::NONE,
            3000,
            None::<&gio::Cancellable>,
        )
        .ok()?;
    let user = respuesta.child_value(0).str()?.to_string();

    let propiedad = ("org.freedesktop.login1.User", "Display").to_variant();
    let respuesta = bus
        .call_sync(
            Some(LOGIN1),
            &user,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&propiedad),
            None,
            DBusCallFlags::NONE,
            3000,
            None::<&gio::Cancellable>,
        )
        .ok()?;
    let valor = respuesta.child_value(0);
    let dentro;
    let ruta = if valor.is_container() {
        dentro = valor.child_value(0);
        dentro.str()?
    } else {
        valor.str()?
    }
    .to_string();
    if ruta.is_empty() || ruta == "/" {
        None
    } else {
        Some(ruta)
    }
}

/// Conecta `Lock`, `Unlock` y `PropertiesChanged` de la sesión. El valor es `"lock"`, `"unlock"`
/// o `"locked-hint:{sí|no}"`; el llamador decide los efectos con `LockGuard`.
pub fn subscribe_session<F>(
    bus: &gio::DBusConnection,
    path: &str,
    on_change: F,
) -> Vec<SignalSubscriptionId>
where
    F: Fn(&str) + 'static + Clone,
{
    let mut ids = Vec::new();
    for (miembro, valor) in [("Lock", "lock"), ("Unlock", "unlock")] {
        let cb = on_change.clone();
        ids.push(bus.signal_subscribe(
            Some(LOGIN1),
            Some("org.freedesktop.login1.Session"),
            Some(miembro),
            Some(path),
            None,
            DBusSignalFlags::NONE,
            move |_, _, _, _, _, _| cb(valor),
        ));
    }
    let cb = on_change.clone();
    ids.push(bus.signal_subscribe(
        Some(LOGIN1),
        Some("org.freedesktop.DBus.Properties"),
        Some("PropertiesChanged"),
        Some(path),
        None,
        DBusSignalFlags::NONE,
        move |_, _, _, _, _, params| {
            let Some((iface, changed, _)) =
                params.get::<(String, glib::VariantDict, Vec<String>)>()
            else {
                return;
            };
            if iface == "org.freedesktop.login1.Session" && changed.contains("LockedHint") {
                let locked: bool = changed
                    .lookup::<bool>("LockedHint")
                    .unwrap_or(Some(false))
                    .unwrap_or(false);
                cb(if locked {
                    "locked-hint:sí"
                } else {
                    "locked-hint:no"
                });
            }
        },
    ));
    ids
}

/// `PrepareForSleep` llega por el bus de sistema; `true` al dormir, `false` al despertar.
pub fn subscribe_sleep<F>(bus: &gio::DBusConnection, on_sleep: F) -> SignalSubscriptionId
where
    F: Fn(bool) + 'static,
{
    bus.signal_subscribe(
        Some(LOGIN1),
        Some("org.freedesktop.login1.Manager"),
        Some("PrepareForSleep"),
        Some("/org/freedesktop/login1"),
        None,
        DBusSignalFlags::NONE,
        move |_, _, _, _, _, params| {
            let awake = !params.child_value(0).get::<bool>().unwrap_or(true);
            on_sleep(awake);
        },
    )
}

/// Conexiones reales, con timeout corto: si logind no está, la isla sigue funcionando.
pub fn real_bus() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(BusType::System, None::<&gio::Cancellable>).ok()
}
