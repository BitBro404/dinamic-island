//! Ajustes rápidos de Inicio: Wi-Fi, Bluetooth, avión, no molestar, oscuro, luz nocturna, ahorro,
//! despierto y cuidado de batería. Todo se lee y se cambia en un hilo aparte, solo con el panel abierto.

use crate::pages::data::BtDevice;
use crate::platform::appearance;
use crate::platform::chain::{pick, Method, Tools};
use crate::platform::desktop::Desktop;
use crate::platform::dnd;
use crate::platform::spec::Act;
use crate::services::audiowatch::tied;
use crate::services::notifyd;
use crate::services::exec;
use crate::services::network::nm_split;
use gtk::gio::{self, prelude::*, BusType, DBusCallFlags, DBusConnection};
use gtk::glib::{FromVariant, ToVariant, Variant, VariantTy};
use std::collections::HashMap;
use std::process::Child;
use std::sync::Mutex;

/// `None` en un campo: este equipo no lo tiene y su casilla no se muestra.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Quick {
    pub wifi: Option<bool>,
    pub wifi_active: String,
    pub wired: bool,
    pub bt: Option<bool>,
    /// Dispositivos vinculados o conectados, con los conectados primero.
    pub bt_devices: Vec<BtDevice>,
    pub airplane: Option<bool>,
    pub dnd: Option<bool>,
    pub dark: Option<bool>,
    pub night: Option<bool>,
    pub profile: Option<String>,
    pub awake: Option<bool>,
    /// Cuidado de batería: encendido y tope.
    pub charge: Option<(bool, u32)>,
    /// Brillo de la pantalla, de 0 a 1.
    pub brightness: Option<f64>,
}

const PROPS: &str = "org.freedesktop.DBus.Properties";
const NM: &str = "org.freedesktop.NetworkManager";
const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const POWER: &str = "net.hadess.PowerProfiles";
const UPOWER: &str = "org.freedesktop.UPower";
const UPOWER_DEV: &str = "org.freedesktop.UPower.Device";
const BUDGIE: (&str, &str, &str) = (
    "org.budgie_desktop.Notifications",
    "/org/budgie_desktop/Notifications",
    "org.buddiesofbudgie.budgie.Dispatcher",
);
const GNOME: (&str, &str) = ("org.gnome.SessionManager", "/org/gnome/SessionManager");
const INTERFACE: &str = "org.gnome.desktop.interface";
const COLOR: &str = "org.gnome.settings-daemon.plugins.color";

type Props = HashMap<String, Variant>;

impl Quick {
    /// Da por hecho el cambio al pulsar; la lectura siguiente trae el estado real.
    pub fn flip(&mut self, key: &str) {
        let field = match key {
            "wifi" => &mut self.wifi,
            "bt" => &mut self.bt,
            "airplane" => &mut self.airplane,
            "dnd" => &mut self.dnd,
            "dark" => &mut self.dark,
            "night" => &mut self.night,
            "awake" => &mut self.awake,
            _ => return,
        };
        *field = field.map(|on| !on);
    }
}

/// «Despierto» en marcha: número que dio la sesión o proceso `systemd-inhibit`.
enum Awake {
    Cookie(u32),
    Process(Child),
}
static AWAKE: Mutex<Option<Awake>> = Mutex::new(None);

fn bus(kind: BusType) -> Option<DBusConnection> {
    gio::bus_get_sync(kind, None::<&gio::Cancellable>).ok()
}

fn call<T: FromVariant>(
    bus: &DBusConnection,
    (dest, path, iface, method): (&str, &str, &str, &str),
    args: Option<Variant>,
    reply: &str,
    flags: DBusCallFlags,
) -> Option<T> {
    // autorizar puede pedir contraseña: se espera más
    let wait = if flags.is_empty() { 1500 } else { 30_000 };
    let ty = VariantTy::new(reply).ok();
    let none = None::<&gio::Cancellable>;
    bus.call_sync(Some(dest), path, iface, method, args.as_ref(), ty, flags, wait, none)
        .ok()?
        .get()
}

fn prop<T: FromVariant>(bus: &DBusConnection, dest: &str, path: &str, iface: &str, name: &str) -> Option<T> {
    let args = Some((iface, name).to_variant());
    let (v,): (Variant,) = call(bus, (dest, path, PROPS, "Get"), args, "(v)", DBusCallFlags::NONE)?;
    v.get()
}

fn set_prop(bus: &DBusConnection, dest: &str, path: &str, iface: &str, name: &str, value: Variant) {
    let args = Some((iface, name, value).to_variant());
    let _: Option<()> = call(bus, (dest, path, PROPS, "Set"), args, "()", DBusCallFlags::NONE);
}

fn run(argv: &[&str]) -> String {
    exec::output(argv[0], &argv[1..], &[("LC_ALL", "C")])
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Red activa y si hay cable, de `nmcli -t -f NAME,TYPE connection show --active`.
pub fn parse_active(out: &str) -> (String, bool) {
    let (mut wifi, mut wired) = (String::new(), false);
    for f in out.lines().map(nm_split).filter(|f| f.len() >= 2) {
        match f[1].as_str() {
            "802-11-wireless" => wifi = f[0].clone(),
            "802-3-ethernet" => wired = true,
            _ => {}
        }
    }
    (wifi, wired)
}

/// Adaptador (ruta y si está encendido) y dispositivos.
type Bluez = (Option<(String, bool)>, Vec<BtDevice>);

fn bluetooth(sys: &DBusConnection) -> Bluez {
    type Objects = HashMap<gtk::glib::variant::ObjectPath, HashMap<String, Props>>;
    let what = (BLUEZ, "/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects");
    let reply = "(a{oa{sa{sv}}})";
    let Some((objs,)) = call::<(Objects,)>(sys, what, None, reply, DBusCallFlags::NONE) else {
        return (None, Vec::new());
    };
    let flag = |p: &Props, k: &str| p.get(k).and_then(|v| v.get()).unwrap_or(false);
    let adapter = objs
        .iter()
        .find_map(|(path, i)| Some((path.as_str().into(), flag(i.get(ADAPTER)?, "Powered"))));
    let text = |p: &Props, k: &str| p.get(k).and_then(|v| v.get::<String>());
    let mut device: Vec<BtDevice> = objs
        .iter()
        .filter_map(|(path, i)| Some((path, i, i.get("org.bluez.Device1")?)))
        .filter(|(_, _, d)| flag(d, "Paired") || flag(d, "Connected"))
        .map(|(path, i, d)| BtDevice {
            path: path.as_str().into(),
            name: text(d, "Alias").unwrap_or_else(|| "Dispositivo".into()),
            icon: text(d, "Icon").unwrap_or_else(|| "bluetooth-active".into()) + "-symbolic",
            connected: flag(d, "Connected"),
            battery: i
                .get("org.bluez.Battery1")
                .and_then(|b| b.get("Percentage")?.get::<u8>())
                .map(i32::from),
            busy: false,
        })
        .collect();
    device.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    (adapter, device)
}

/// Modo avión: todas las radios bloqueadas. `None` si no hay ninguna.
fn airplane() -> Option<bool> {
    let states: Vec<String> = std::fs::read_dir("/sys/class/rfkill")
        .ok()?
        .flatten()
        .filter_map(|d| std::fs::read_to_string(d.path().join("soft")).ok())
        .collect();
    (!states.is_empty()).then(|| states.iter().all(|s| s.trim() == "1"))
}

fn has_key(schema: &str, key: &str) -> bool {
    gio::SettingsSchemaSource::default()
        .and_then(|s| s.lookup(schema, true))
        .is_some_and(|s| s.has_key(key))
}

fn setting(schema: &str, key: &str) -> Option<gio::Settings> {
    has_key(schema, key).then(|| gio::Settings::new(schema))
}

const NIGHT: &str = "org.kde.KWin.NightLight";

/// Órdenes (apagar, encender) si el método elegido es de órdenes, como en Plasma.
fn commands(methods: Vec<Method>) -> Option<(&'static [&'static str], &'static [&'static str])> {
    match pick(&methods, &Tools::real(), &Desktop::real())?.act {
        Act::CmdPair(off, on) => Some((off, on)),
        _ => None,
    }
}

/// Luz nocturna activada; en Plasma la publica KWin.
fn read_night(ses: Option<&DBusConnection>) -> Option<bool> {
    if commands(appearance::night_methods()).is_some() {
        return prop(ses?, "org.kde.KWin", "/org/kde/KWin/NightLight", NIGHT, "enabled");
    }
    setting(COLOR, "night-light-enabled").map(|s| s.boolean("night-light-enabled"))
}

/// «No molestar» del servidor de avisos que haya.
enum Dnd {
    Budgie,
    /// Esquema, clave y si va al revés («mostrar avisos»).
    Key(&'static str, &'static str, bool),
    Command(&'static [&'static str], &'static [&'static str]),
}

/// «No molestar» de Plasma; `None` si no es Plasma quien atiende los avisos.
fn plasma_dnd(ses: &DBusConnection) -> Option<bool> {
    let args = Some((notifyd::NAME, "Inhibited").to_variant());
    let what = (notifyd::NAME, notifyd::PATH, PROPS, "Get");
    call::<(Variant,)>(ses, what, args, "(v)", DBusCallFlags::NO_AUTO_START)?.0.get()
}

/// Lo que escribe el botón de Plasma: un año, o nada para apagarlo.
fn plasma_dnd_argv(on: bool, year: i32) -> Vec<String> {
    let mut argv: Vec<String> = ["kwriteconfig6", "--notify", "--file", "plasmanotifyrc", "--group", "DoNotDisturb", "--key", "Until"]
        .map(String::from)
        .into();
    argv.extend(if on { vec![format!("{},1,1,0,0,0", year + 2)] } else { vec!["--delete".into(), String::new()] });
    argv
}

fn dnd_backend() -> Option<Dnd> {
    let methods = dnd::methods();
    let m = pick(&methods, &Tools::real(), &Desktop::real())?;
    Some(match (m.name, m.act) {
        ("Budgie", _) => Dnd::Budgie,
        ("GNOME", _) => Dnd::Key("org.gnome.desktop.notifications", "show-banners", true),
        ("Cinnamon", _) => Dnd::Key(
            "org.cinnamon.desktop.notifications",
            "display-notifications",
            true,
        ),
        ("MATE", _) => Dnd::Key("org.mate.NotificationDaemon", "do-not-disturb", false),
        (_, Act::CmdPair(get, toggle)) => Dnd::Command(get, toggle),
        _ => return None,
    })
}

fn read_dnd(ses: &DBusConnection) -> Option<bool> {
    if notifyd::serving() {
        return Some(notifyd::dnd());
    }
    if let Some(on) = plasma_dnd(ses) {
        return Some(on);
    }
    match dnd_backend()? {
        Dnd::Budgie => {
            let what = (BUDGIE.0, BUDGIE.1, BUDGIE.2, "GetDoNotDisturb");
            call::<(bool,)>(ses, what, None, "(b)", DBusCallFlags::NONE).map(|v| v.0)
        }
        Dnd::Key(schema, key, inverted) => Some(setting(schema, key)?.boolean(key) != inverted),
        Dnd::Command(get, _) => {
            let out = run(get);
            Some(dnd::parse_bool(&out) || dnd::parse_mako(&out))
        }
    }
}

fn charge_device(sys: &DBusConnection) -> Option<String> {
    let what = (UPOWER, "/org/freedesktop/UPower", UPOWER, "EnumerateDevices");
    let (paths,): (Vec<gtk::glib::variant::ObjectPath>,) =
        call(sys, what, None, "(ao)", DBusCallFlags::NONE)?;
    paths.iter().map(|p| p.as_str().to_string()).find(|p| {
        prop::<u32>(sys, UPOWER, p, UPOWER_DEV, "Type") == Some(2)
            && prop(sys, UPOWER, p, UPOWER_DEV, "ChargeThresholdSupported") == Some(true)
    })
}

/// Lee todo. Bloquea: llamar desde un hilo.
pub fn read() -> Quick {
    let mut q = Quick {
        airplane: airplane(),
        brightness: crate::services::backlight::current(),
        // shortcut: gammastep y redshift sin casilla. Plasma mantiene al día esta clave de GNOME
        dark: setting(INTERFACE, "color-scheme").map(|s| s.string("color-scheme") == "prefer-dark"),
        awake: Some(AWAKE.lock().unwrap_or_else(|e| e.into_inner()).is_some()),
        ..Default::default()
    };
    if let Some(sys) = bus(BusType::System) {
        q.wifi = prop(&sys, NM, "/org/freedesktop/NetworkManager", NM, "WirelessEnabled");
        if q.wifi.is_some() {
            (q.wifi_active, q.wired) =
                parse_active(&run(&["nmcli", "-t", "-f", "NAME,TYPE", "connection", "show", "--active"]));
        }
        let (adapter, device) = bluetooth(&sys);
        q.bt = adapter.map(|a| a.1);
        q.bt_devices = device;
        q.profile = prop(&sys, POWER, "/net/hadess/PowerProfiles", POWER, "ActiveProfile");
        q.charge = charge_device(&sys).map(|p| {
            let on = prop(&sys, UPOWER, &p, UPOWER_DEV, "ChargeThresholdEnabled") == Some(true);
            let end = prop(&sys, UPOWER, &p, UPOWER_DEV, "ChargeEndThreshold").unwrap_or(80);
            (on, end)
        });
    }
    if let Some(ses) = bus(BusType::Session) {
        q.dnd = read_dnd(&ses);
        q.night = read_night(Some(&ses));
    } else {
        q.night = read_night(None);
    }
    q
}

fn toggle_dark() {
    let Some(s) = setting(INTERFACE, "color-scheme") else { return };
    let on = s.string("color-scheme") != "prefer-dark";
    if let Some((light, dark)) = commands(appearance::dark_methods()) {
        run(if on { dark } else { light });
        return;
    }
    let _ = s.set_string("color-scheme", if on { "prefer-dark" } else { "default" });
    // los temas GTK suelen tener una variante -dark
    let theme = s.string("gtk-theme").to_string();
    let wanted = theme_variant(&theme, on);
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = [
        "/usr/share/themes".to_string(),
        format!("{home}/.themes"),
        format!("{home}/.local/share/themes"),
    ];
    if wanted != theme && dirs.iter().any(|d| std::path::Path::new(d).join(&wanted).is_dir()) {
        let _ = s.set_string("gtk-theme", &wanted);
    }
}

/// «Pocillo» ↔ «Pocillo-dark».
pub fn theme_variant(theme: &str, dark: bool) -> String {
    let base = ["-darkest", "-dark", "-light"]
        .iter()
        .find_map(|s| theme.strip_suffix(s))
        .unwrap_or(theme);
    format!("{base}{}", if dark { "-dark" } else { "" })
}

fn toggle_awake(ses: &DBusConnection) {
    let mut state = AWAKE.lock().unwrap_or_else(|e| e.into_inner());
    match state.take() {
        Some(Awake::Cookie(c)) => {
            let what = (GNOME.0, GNOME.1, GNOME.0, "Uninhibit");
            let args = Some((c,).to_variant());
            let _: Option<()> = call(ses, what, args, "()", DBusCallFlags::NONE);
        }
        Some(Awake::Process(mut p)) => {
            let _ = p.kill();
            let _ = p.wait();
        }
        None => {
            let what = (GNOME.0, GNOME.1, GNOME.0, "Inhibit");
            // 4 = suspender, 8 = inactividad
            let args = Some(("isla-dinamica", 0u32, "Mantener despierto", 12u32).to_variant());
            *state = call::<(u32,)>(ses, what, args, "(u)", DBusCallFlags::NONE)
                .map(|c| Awake::Cookie(c.0))
                .or_else(|| {
                    let why = "--why=Isla dinámica";
                    let argv = ["systemd-inhibit", "--what=idle", why, "sleep", "infinity"];
                    tied(&argv).spawn().ok().map(Awake::Process)
                });
        }
    }
}

/// Cambia un ajuste partiendo de su estado real. Bloquea: llamar desde un hilo.
pub fn toggle(key: &str) {
    let (Some(sys), Some(ses)) = (bus(BusType::System), bus(BusType::Session)) else {
        return;
    };
    match key {
        "wifi" => {
            let on = prop(&sys, NM, "/org/freedesktop/NetworkManager", NM, "WirelessEnabled");
            run(&["nmcli", "radio", "wifi", if on == Some(true) { "off" } else { "on" }]);
        }
        "bt" => {
            if let Some((path, on)) = bluetooth(&sys).0 {
                set_prop(&sys, BLUEZ, &path, ADAPTER, "Powered", (!on).to_variant());
            }
        }
        "airplane" => {
            let verb = if airplane() == Some(true) { "unblock" } else { "block" };
            run(&["rfkill", verb, "all"]);
        }
        // el suyo lo guarda la ventana, con el resto de la configuración
        "dnd" if notifyd::serving() => {}
        "dnd" if plasma_dnd(&ses).is_some() => {
            let year = gtk::glib::DateTime::now_local().map_or(2100, |d| d.year());
            let argv = plasma_dnd_argv(plasma_dnd(&ses) == Some(false), year);
            run(&argv.iter().map(String::as_str).collect::<Vec<_>>());
        }
        "dnd" => match dnd_backend() {
            Some(Dnd::Budgie) => {
                let what = (BUDGIE.0, BUDGIE.1, BUDGIE.2, "ToggleDoNotDisturb");
                let _: Option<()> = call(&ses, what, None, "()", DBusCallFlags::NONE);
            }
            Some(Dnd::Key(schema, key, _)) => {
                if let Some(s) = setting(schema, key) {
                    let _ = s.set_boolean(key, !s.boolean(key));
                }
            }
            Some(Dnd::Command(_, toggle)) => {
                run(toggle);
            }
            None => {}
        },
        "dark" => toggle_dark(),
        "night" => {
            if let Some((off, on)) = commands(appearance::night_methods()) {
                if let Some(now) = read_night(Some(&ses)) {
                    run(if now { off } else { on });
                }
            } else if let Some(s) = setting(COLOR, "night-light-enabled") {
                let _ = s.set_boolean("night-light-enabled", !s.boolean("night-light-enabled"));
            }
        }
        "saver" => {
            let path = "/net/hadess/PowerProfiles";
            let now: Option<String> = prop(&sys, POWER, path, POWER, "ActiveProfile");
            if let Some(now) = now {
                let new = if now == "power-saver" { "balanced" } else { "power-saver" };
                set_prop(&sys, POWER, path, POWER, "ActiveProfile", new.to_variant());
            }
        }
        "awake" => toggle_awake(&ses),
        "charge" => {
            if let Some(p) = charge_device(&sys) {
                let on = prop(&sys, UPOWER, &p, UPOWER_DEV, "ChargeThresholdEnabled") == Some(true);
                let what = (UPOWER, p.as_str(), UPOWER_DEV, "EnableChargeThreshold");
                let flags = DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION;
                let _: Option<()> = call(&sys, what, Some((!on,).to_variant()), "()", flags);
            }
        }
        _ => {}
    }
    gio::Settings::sync();
}
