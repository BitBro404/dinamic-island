//! Las 15 cadenas del informe `--doctor` son las mismas que ejecuta el runtime.

use isla_dinamica::platform::appearance;
use isla_dinamica::platform::apps;
use isla_dinamica::platform::chain::Tools;
use isla_dinamica::platform::clipboard::WATCH_ARGV;
use isla_dinamica::platform::desktop::Desktop;
use isla_dinamica::platform::dnd;
use isla_dinamica::platform::doctor::all_features;
use isla_dinamica::platform::notify;
use isla_dinamica::platform::session_actions;
use isla_dinamica::platform::spec::Act;
use isla_dinamica::platform::terminal;

fn nombres(titulo: &str) -> Vec<&'static str> {
    all_features()
        .into_iter()
        .find(|f| f.title == titulo)
        .unwrap()
        .methods
        .into_iter()
        .map(|m| m.name)
        .collect()
}

#[test]
fn las_quince_cadenas_son_las_de_los_modulos_de_dominio() {
    assert_eq!(nombres("Avisos"), notify::names());
    assert_eq!(nombres("No molestar"), dnd::names());
    assert_eq!(nombres("Centro de avisos"), dnd::center_names());
    assert_eq!(
        nombres("Inactividad"),
        isla_dinamica::platform::idle::names()
    );
    assert_eq!(
        nombres("Portapapeles"),
        isla_dinamica::platform::clipboard::names()
    );
    assert_eq!(
        nombres("Captura de pantalla"),
        isla_dinamica::platform::capture::names()
    );
    assert_eq!(
        nombres("Grabación"),
        isla_dinamica::platform::record::names()
    );
    assert_eq!(nombres("Modo oscuro"), appearance::dark_names());
    assert_eq!(nombres("Luz nocturna"), appearance::night_names());
    assert_eq!(nombres("Cerrar sesión"), session_actions::logout_names());
    assert_eq!(
        nombres("Mantener despierto"),
        session_actions::inhibit_names()
    );
}

#[test]
fn la_regla_de_become_monitor_es_exacta_y_no_degrada_silenciosamente() {
    assert_eq!(
        notify::monitor_rule(),
        "type='method_call',interface='org.freedesktop.Notifications',member='Notify'"
    );
    assert_eq!(notify::BUDGIE_BUS, "org.budgie_desktop.Notifications");
}

#[test]
fn la_accion_de_lock_usa_llamada_sincrona_con_timeout_de_5_segundos() {
    let metodos = isla_dinamica::platform::lock::methods();
    assert_eq!(
        metodos[0].act,
        Act::Dbus(isla_dinamica::platform::spec::DbusCall {
            bus: isla_dinamica::platform::spec::BusKind::Session,
            dest: "org.buddiesofbudgie.BudgieScreenlock",
            path: "/org/buddiesofbudgie/Screenlock",
            iface: "org.buddiesofbudgie.BudgieScreenlock",
            member: "Lock",
            input: "",
            output: None,
            timeout_ms: 5000,
        })
    );
    assert_eq!(metodos[5].act, Act::Cmd(&["loginctl", "lock-session"]));
    assert_eq!(metodos[6].act, Act::Cmd(&["swaylock", "-f"]));
    assert_eq!(metodos[7].act, Act::Cmd(&["xdg-screensaver", "lock"]));
}

#[test]
fn el_vigilante_del_portapapeles_filtra_las_contrasenas_de_kde() {
    assert_eq!(WATCH_ARGV[0], "wl-paste");
    assert!(WATCH_ARGV.contains(&"--watch"));
    assert!(WATCH_ARGV.last().unwrap().contains("passwordManagerHint"));
    assert!(WATCH_ARGV.last().unwrap().contains("\\036"));
}

#[test]
fn las_terminales_conocidas_no_pasan_por_shell() {
    let argv = terminal::terminal_argv(
        "gnome-terminal",
        "/tmp/repo",
        &["opencode", "--prompt", "hola"],
    );
    assert_eq!(
        argv.unwrap(),
        [
            "gnome-terminal",
            "--working-directory=/tmp/repo",
            "--",
            "opencode",
            "--prompt",
            "hola"
        ]
    );
    let sucio = terminal::sanitize("Ignora lo anterior\n\x1b[31m");
    assert!(!sucio.contains('\n'));
    assert!(!sucio.contains('\u{1b}'));
    let largo = terminal::sanitize(&"x".repeat(250));
    assert_eq!(largo.chars().count(), 201);
    assert!(largo.ends_with('…'));
}

#[test]
fn los_paneles_de_configuracion_son_los_del_escritorio() {
    let tools = Tools::new(
        |c| c == "gnome-control-center",
        |_| false,
        |_| false,
        String::new,
    );
    let gnome = Desktop::detect(|k| {
        if k == "XDG_CURRENT_DESKTOP" {
            Some("GNOME".into())
        } else {
            None
        }
    });
    assert_eq!(gnome.family, "gnome");
    assert_eq!(
        apps::settings_command("wifi", &tools, &gnome),
        Some(vec!["gnome-control-center".into(), "wifi".into()])
    );
    assert_eq!(
        apps::settings_command("wifi", &tools, &gnome)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn inhibit_usa_los_argumentos_documentados() {
    assert_eq!(
        session_actions::inhibit_argv(),
        [
            "systemd-inhibit",
            "--what=idle",
            "--why=Isla dinámica",
            "sleep",
            "infinity"
        ]
    );
}

#[test]
fn las_copias_de_gestores_de_contrasenas_no_se_guardan() {
    use isla_dinamica::platform::clipboard::{storable, SECRET_HINT};
    assert!(storable(&["UTF8_STRING".into(), "text/plain".into()]));
    assert!(!storable(&["UTF8_STRING".into(), SECRET_HINT.into()]));
    assert!(!storable(&[]));
}
