//! Motor común de las cadenas de métodos (`Method` / `pick`) y las sondas reales.

use crate::platform::dbus::bus;
use crate::platform::desktop::Desktop;
use crate::platform::spec::Act;
use gtk::gio::{self, BusType, DBusCallFlags};
use gtk::glib::{self, ToVariant};
use std::env;
use std::path::Path;
use std::sync::OnceLock;

/// Condición de disponibilidad de un método.
pub type Probe = dyn Fn(&Tools, &Desktop) -> bool;

/// Un método candidato: nombre visible, condición de disponibilidad y paquete a sugerir.
pub struct Method {
    pub name: &'static str,
    pub ok: Box<Probe>,
    pub hint: &'static str,
    /// Acción real; `--doctor` y la ejecución comparten el mismo `Method`.
    pub act: Act,
}

impl Method {
    pub fn new<F>(name: &'static str, ok: F, hint: &'static str) -> Self
    where
        F: Fn(&Tools, &Desktop) -> bool + 'static,
    {
        Self::with_spec(name, ok, hint, Act::None)
    }

    pub fn with_spec<F>(name: &'static str, ok: F, hint: &'static str, act: Act) -> Self
    where
        F: Fn(&Tools, &Desktop) -> bool + 'static,
    {
        Self {
            name,
            ok: Box::new(ok),
            hint,
            act,
        }
    }
}

/// El primero de la cadena que responde `ok`; una sonda que falla se trata como no disponible.
pub fn pick<'a>(methods: &'a [Method], tools: &Tools, desktop: &Desktop) -> Option<&'a Method> {
    methods.iter().find(|m| (m.ok)(tools, desktop))
}

/// Sondas inyectables: las pruebas no necesitan bus, esquemas ni PATH reales.
pub struct Tools {
    which: Box<dyn Fn(&str) -> bool>,
    has_name: Box<dyn Fn(&str) -> bool>,
    has_schema: Box<dyn Fn(&str) -> bool>,
    notif_server: Box<dyn Fn() -> String>,
}

impl Tools {
    pub fn new<W, N, S, V>(which: W, has_name: N, has_schema: S, notif_server: V) -> Self
    where
        W: Fn(&str) -> bool + 'static,
        N: Fn(&str) -> bool + 'static,
        S: Fn(&str) -> bool + 'static,
        V: Fn() -> String + 'static,
    {
        Self {
            which: Box::new(which),
            has_name: Box::new(has_name),
            has_schema: Box::new(has_schema),
            notif_server: Box::new(notif_server),
        }
    }

    pub fn real() -> Self {
        static SERVER: OnceLock<String> = OnceLock::new();
        Self::new(which_real, bus_has_name, has_schema_real, move || {
            SERVER.get_or_init(notif_server_real).clone()
        })
    }

    pub fn has(&self, commands: &[&str]) -> bool {
        commands.iter().all(|c| (self.which)(c))
    }

    pub fn has_name(&self, name: &str) -> bool {
        (self.has_name)(name)
    }

    pub fn has_schema(&self, schema: &str) -> bool {
        (self.has_schema)(schema)
    }

    pub fn notif_server(&self) -> String {
        (self.notif_server)()
    }
}

pub fn ejecutable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    path.is_file()
}

fn which_real(cmd: &str) -> bool {
    let path = Path::new(cmd);
    if path.components().count() > 1 {
        return ejecutable(path);
    }
    env::var_os("PATH")
        .map(|paths| env::split_paths(&paths).any(|dir| ejecutable(&dir.join(cmd))))
        .unwrap_or(false)
}

fn bus_has_name(name: &str) -> bool {
    let Some(bus) = bus(BusType::Session) else {
        return false;
    };
    let parametros = (name,).to_variant();
    bus.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&parametros),
        Some(glib::VariantTy::new("(b)").expect("tipo (b) válido")),
        DBusCallFlags::NONE,
        500,
        None::<&gio::Cancellable>,
    )
    .ok()
    .and_then(|r| r.child_value(0).get::<bool>())
    .unwrap_or(false)
}

fn has_schema_real(schema: &str) -> bool {
    // en Windows GTK trae algunos esquemas, pero ningún escritorio los usa
    !cfg!(windows) &&
    gio::SettingsSchemaSource::default()
        .and_then(|s| s.lookup(schema, true))
        .is_some()
}

fn notif_server_real() -> String {
    let Some(bus) = bus(BusType::Session) else {
        return String::new();
    };
    bus.call_sync(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "GetServerInformation",
        None,
        None,
        DBusCallFlags::NONE,
        1000,
        None::<&gio::Cancellable>,
    )
    .ok()
    .and_then(|r| r.child_value(0).str().map(|s| s.to_lowercase()))
    .unwrap_or_default()
}
