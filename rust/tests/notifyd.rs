//! Servidor de avisos de reserva, en un bus propio: nunca toca el de la sesión.

use gtk::gio::{self, DBusCallFlags, DBusConnection, DBusConnectionFlags};
use gtk::glib::{self, ToVariant, Variant};
use isla_dinamica::core::{CoreState, PomoSnapshot};
use isla_dinamica::services::notifyd::{grace, may_serve, serving, start, Ids, NAME, PATH};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

#[test]
fn identificadores_y_caducidad() {
    let mut ids = Ids::default();
    assert_eq!((ids.open(0), ids.open(0)), ((1, 1), (2, 1)));
    assert_eq!(ids.open(1), (1, 2), "el sustituto conserva el número");
    assert!(!ids.close(1, Some(1)), "el reloj del anterior no cierra al nuevo");
    assert!(ids.close(1, Some(2)) && !ids.close(1, None));
    assert_eq!(ids.open(40), (40, 1));
    assert_eq!(ids.open(0), (41, 1), "nunca repite uno en uso");
}

#[test]
fn solo_atiende_si_no_hay_nadie() {
    assert!(may_serve(false, true, true), "Plasma sin su complemento de avisos");
    assert!(may_serve(false, false, false));
    assert!(!may_serve(false, true, false), "mako o dunst arrancan con el primer aviso");
    assert!(!may_serve(true, true, true) && !may_serve(true, false, false));
}

#[test]
fn solo_espera_si_plasma_acaba_de_abrirse() {
    assert!(grace(Some(5.0)) > Duration::ZERO);
    assert!(grace(None) > Duration::ZERO, "aún no ha arrancado");
    assert_eq!(grace(Some(600.0)), Duration::ZERO);
}

#[test]
fn automatico_calla_en_enfoque_y_llamadas() {
    let mut core = CoreState::new();
    let focus = |core: &mut CoreState, work, running| {
        core.services.pomo = Some(PomoSnapshot { work, ..Default::default() });
        core.set_pomo(20, running);
    };
    focus(&mut core, true, true);
    assert!(!core.quiet(), "apagado de fábrica");
    CoreState::feature(&mut core, "dnd_auto", true);
    assert!(core.quiet());
    focus(&mut core, false, true);
    assert!(!core.quiet(), "en el descanso no");
    focus(&mut core, true, false);
    assert!(!core.quiet(), "en pausa no");
    core.services.audio.call = Some("Teams".into());
    assert!(core.quiet());
    core.services.audio.call = None;
    CoreState::feature(&mut core, "dnd_auto", false);
    core.services.quick.dnd = Some(true);
    assert!(core.quiet());
}

/// Bus que muere con la prueba, también si falla.
struct Bus(std::process::Child, String);

impl Bus {
    fn new() -> Option<Self> {
        use std::io::BufRead;
        let mut cmd = std::process::Command::new("dbus-daemon");
        cmd.args(["--session", "--nofork", "--print-address"]).stdout(std::process::Stdio::piped());
        let mut child = cmd.spawn().ok()?;
        let mut address = String::new();
        std::io::BufReader::new(child.stdout.take()?).read_line(&mut address).ok()?;
        Some(Self(child, address.trim().into()))
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn connect(bus: &Bus) -> DBusConnection {
    let flags = DBusConnectionFlags::AUTHENTICATION_CLIENT | DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
    DBusConnection::for_address_sync(&bus.1, flags, None, None::<&gio::Cancellable>).expect("conexión")
}

async fn ask(c: &DBusConnection, method: &str, args: Option<Variant>) -> Result<Variant, glib::Error> {
    c.call_future(Some(NAME), PATH, NAME, method, args.as_ref(), None, DBusCallFlags::NO_AUTO_START, 3000).await
}

async fn name(c: &DBusConnection, method: &str, args: Variant) {
    let bus = "org.freedesktop.DBus";
    let r = c.call_future(Some(bus), "/org/freedesktop/DBus", bus, method, Some(&args), None, DBusCallFlags::NONE, 3000);
    r.await.expect("bus");
    glib::timeout_future(Duration::from_millis(150)).await;
}

#[test]
fn contesta_cede_el_nombre_y_lo_recupera() {
    let ctx = glib::MainContext::new();
    let _ = ctx.with_thread_default(|| {
        let Some(bus) = Bus::new() else { return eprintln!("OMITIDA: no hay dbus-daemon") };
        let (isla, app, other) = (connect(&bus), connect(&bus), connect(&bus));
        ctx.block_on(async {
            let closed = Rc::new(RefCell::new(Vec::new()));
            let got = closed.clone();
            let _sub = app.signal_subscribe(None, Some(NAME), Some("NotificationClosed"), None, None, gio::DBusSignalFlags::NONE, move |_, _, _, _, _, v| {
                got.borrow_mut().push(v.get::<(u32, u32)>().expect("firma"));
            });
            assert!(ask(&app, "GetCapabilities", None).await.is_err(), "sin servidor no contesta nadie");
            start(isla.clone(), Duration::ZERO).await;
            glib::timeout_future(Duration::from_millis(150)).await;
            assert!(serving());

            let hints: HashMap<String, Variant> = HashMap::new();
            let notify = |replaces: u32| ("App", replaces, "", "Hola", "Cuerpo", Vec::<String>::new(), &hints, -1i32).to_variant();
            let id = ask(&app, "Notify", Some(notify(0))).await.expect("respuesta").get::<(u32,)>().expect("firma").0;
            let same = ask(&app, "Notify", Some(notify(id))).await.expect("respuesta").get::<(u32,)>();
            assert_eq!(same, Some((id,)));
            let info = ask(&app, "GetServerInformation", None).await.expect("respuesta");
            assert_eq!(info.child_value(0).str(), Some("Isla dinámica"));
            ask(&app, "CloseNotification", Some((id,).to_variant())).await.expect("cerrar");
            glib::timeout_future(Duration::from_millis(150)).await;
            assert_eq!(*closed.borrow(), [(id, 3)]);

            // 2 = sustituir al dueño actual
            name(&other, "RequestName", (NAME, 2u32).to_variant()).await;
            assert!(!serving(), "cede el nombre");
            name(&other, "ReleaseName", (NAME,).to_variant()).await;
            assert!(serving(), "y lo recupera");
        });
    });
}
