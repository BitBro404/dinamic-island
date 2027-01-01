//! Servidor de avisos de reserva: contesta a las apps cuando ningún otro programa lo hace.
//! Las tarjetas no salen de aquí: las pinta quien observa `Notify` en el bus (`runtime::notify_start`).

use gtk::gio::{self, BusNameOwnerFlags, DBusCallFlags, DBusConnection, DBusNodeInfo};
use gtk::glib::{self, ToVariant, Variant};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const NAME: &str = "org.freedesktop.Notifications";
pub const PATH: &str = "/org/freedesktop/Notifications";
const BUS: &str = "org.freedesktop.DBus";
/// Plasma no toma el nombre si ya tiene dueño: al iniciar sesión se le deja ir primero.
const GRACE: Duration = Duration::from_secs(30);
/// Edad a la que Plasma ya ha cargado sus complementos: si no atiende, no va a hacerlo.
const SETTLED: f64 = 60.0;
/// Lo que dura la tarjeta de un aviso.
const SHOWN: Duration = Duration::from_secs(9);
const XML: &str = r#"<node><interface name="org.freedesktop.Notifications">
<method name="Notify"><arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="as" direction="in"/><arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/></method>
<method name="CloseNotification"><arg type="u" direction="in"/></method>
<method name="GetCapabilities"><arg type="as" direction="out"/></method>
<method name="GetServerInformation"><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
<signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal>
</interface></node>"#;

static SERVING: AtomicBool = AtomicBool::new(false);
static DND: AtomicBool = AtomicBool::new(false);

/// ¿Atiende la isla los avisos ahora mismo?
pub fn serving() -> bool {
    SERVING.load(Ordering::Relaxed)
}

/// «No molestar» propio: vale cuando atiende la isla.
pub fn dnd() -> bool {
    DND.load(Ordering::Relaxed)
}

pub fn set_dnd(on: bool) {
    DND.store(on, Ordering::Relaxed);
}

/// Identificadores de los avisos abiertos.
#[derive(Debug, Default)]
pub struct Ids {
    last: u32,
    /// Cuántas veces se ha mostrado cada uno: un aviso sustituido no caduca con el reloj del anterior.
    open: HashMap<u32, u32>,
}

impl Ids {
    /// Identificador y vez de un aviso nuevo, o del que sustituye a `replaces`.
    pub fn open(&mut self, replaces: u32) -> (u32, u32) {
        let id = if replaces > 0 {
            replaces
        } else {
            self.last = self.last.checked_add(1).unwrap_or(1);
            self.last
        };
        self.last = self.last.max(id);
        let turn = self.open.entry(id).or_default();
        *turn += 1;
        (id, *turn)
    }

    /// Lo cierra; con `turn`, solo si no se ha sustituido. `false` si no había nada que cerrar.
    pub fn close(&mut self, id: u32, turn: Option<u32>) -> bool {
        let found = self.open.get(&id).is_some_and(|t| turn.is_none_or(|x| x == *t));
        found && self.open.remove(&id).is_some()
    }
}

/// ¿Puede la isla tomar el servicio? `activatable`: otro programa arrancaría al primer aviso.
pub fn may_serve(owned: bool, activatable: bool, kde: bool) -> bool {
    // en Plasma el nombre siempre es activable, pero solo por un programa que espera a que alguien lo tome
    !owned && (kde || !activatable)
}

/// Espera antes de tomar el servicio, según los segundos que lleva abierto Plasma.
pub fn grace(plasma_age: Option<f64>) -> Duration {
    if plasma_age.is_some_and(|s| s >= SETTLED) { Duration::ZERO } else { GRACE }
}

pub async fn plasma_age(bus: &DBusConnection) -> Option<f64> {
    let args = ("org.kde.plasmashell",).to_variant();
    let method = "GetConnectionUnixProcessID";
    let r = bus.call_future(Some(BUS), "/org/freedesktop/DBus", BUS, method, Some(&args), None, DBusCallFlags::NONE, 2000);
    let pid = r.await.ok()?.child_value(0).get::<u32>()?;
    Some(crate::services::runtime::epoch() - crate::dev::servers::started(pid)?)
}

async fn names(bus: &DBusConnection, method: &str) -> Option<Vec<String>> {
    let r = bus.call_future(Some(BUS), "/org/freedesktop/DBus", BUS, method, None, None, DBusCallFlags::NONE, 2000);
    r.await.ok()?.child_value(0).get()
}

fn closed(bus: &DBusConnection, id: u32, reason: u32) {
    let _ = bus.emit_signal(None, PATH, NAME, "NotificationClosed", Some(&(id, reason).to_variant()));
}

fn lock(ids: &Mutex<Ids>) -> std::sync::MutexGuard<'_, Ids> {
    ids.lock().unwrap_or_else(|e| e.into_inner())
}

fn answer(bus: &DBusConnection, ids: &Arc<Mutex<Ids>>, method: &str, args: &Variant) -> Option<Variant> {
    Some(match method {
        "Notify" => {
            let (id, turn) = lock(ids).open(args.child_value(1).get().unwrap_or(0));
            let (bus, ids) = (bus.clone(), ids.clone());
            glib::timeout_add_local_once(SHOWN, move || {
                if lock(&ids).close(id, Some(turn)) {
                    closed(&bus, id, 1);
                }
            });
            (id,).to_variant()
        }
        "CloseNotification" => {
            let id = args.child_value(0).get().unwrap_or(0);
            if lock(ids).close(id, None) {
                closed(bus, id, 3);
            }
            ().to_variant()
        }
        // «actions»: se aceptan aunque no se pinten; hay navegadores que sin ella usan sus propios avisos
        "GetCapabilities" => (vec!["body", "body-markup", "actions", "icon-static", "persistence"],).to_variant(),
        "GetServerInformation" => ("Isla dinámica", "isla-dinamica", env!("CARGO_PKG_VERSION"), "1.2").to_variant(),
        _ => return None,
    })
}

/// Toma el servicio si está libre.
pub async fn start(bus: DBusConnection, grace: Duration) {
    glib::timeout_future(grace).await;
    let Some(owners) = names(&bus, "ListNames").await else { return };
    let activatable = names(&bus, "ListActivatableNames").await.unwrap_or_default();
    let has = |all: &[String]| all.iter().any(|n| n == NAME);
    let kde = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().contains("KDE");
    if !may_serve(has(&owners), has(&activatable), kde) {
        return;
    }
    let Some(info) = DBusNodeInfo::for_xml(XML).ok().and_then(|n| n.lookup_interface(NAME)) else { return };
    let ids = Arc::new(Mutex::new(Ids::default()));
    let done = bus.register_object(
        PATH,
        &info,
        move |bus, _, _, _, method, args, call| match answer(&bus, &ids, method, &args) {
            Some(v) => call.return_value(Some(&v)),
            None => call.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", "método desconocido"),
        },
        |_, _, _, _, _| ().to_variant(),
        |_, _, _, _, _, _| false,
    );
    if let Err(e) = done {
        return eprintln!("avisos: no se pudo atender el bus: {e}");
    }
    let set = |on| move |_: DBusConnection, _: &str| SERVING.store(on, Ordering::Relaxed);
    // si otro servidor pide el nombre se le cede; al cerrarse ese, vuelve a la isla
    gio::bus_own_name_on_connection(&bus, NAME, BusNameOwnerFlags::ALLOW_REPLACEMENT, set(true), set(false));
}
