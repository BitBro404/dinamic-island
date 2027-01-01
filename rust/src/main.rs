//! Punto de entrada de la isla dinámica: `--doctor` o arranque del runtime GTK.

use gtk::prelude::*;
use isla_dinamica::config::Config;
use isla_dinamica::core::CoreState;
use isla_dinamica::install::{autostart_entry, autostart_exec, compositor_hint, deps_command, deps_plan};
use isla_dinamica::platform::chain::Tools;
use isla_dinamica::platform::desktop::Desktop;
use isla_dinamica::platform::doctor::{all_features, report};
use isla_dinamica::platform::placement::{backend_label, choose_backend, relaunch_env};
use isla_dinamica::services::runtime::Runtime;
use isla_dinamica::window::Islands;
use std::cell::RefCell;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

const SHELL_BUS: &str = "io.github.bitbro404.IslaDinamica.Shell";

fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("isla-dinamica").join("config.json")
}

/// `exec` una sola vez con XWayland; si falla, se informa y se sigue con el backend elegido.
fn relanzar(vars: Vec<(String, String)>) {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return,
    };
    let mut cmd = Command::new(exe);
    cmd.args(std::env::args_os().skip(1));
    for (k, v) in vars {
        cmd.env(k, v);
    }
    let err = cmd.exec();
    eprintln!("No se pudo relanzar en X11: {err}");
}

fn os_release() -> String {
    std::fs::read_to_string("/etc/os-release").unwrap_or_default()
}

/// Subcomandos del instalador: se ejecutan antes de GTK y sin Python.
fn install_cli(args: &[String], desktop: &Desktop) -> bool {
    if args.iter().any(|a| a == "--deps-plan") {
        print!("{}", deps_plan(&os_release(), desktop));
        return true;
    }
    if args.iter().any(|a| a == "--deps-command") {
        println!("{}", deps_command(&os_release(), desktop).join("\n"));
        return true;
    }
    if args.iter().any(|a| a == "--autostart") {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("isla-dinamica"));
        let home = std::env::var_os("HOME").map(PathBuf::from);
        print!("{}", autostart_entry(&autostart_exec(&exe, home.as_deref())));
        return true;
    }
    if args.iter().any(|a| a == "--hint") {
        if let Some(hint) = compositor_hint(&desktop.family) {
            println!("{hint}");
        }
        return true;
    }
    false
}

fn main() {
    let desktop = Desktop::real();
    let args: Vec<String> = std::env::args().collect();

    if install_cli(&args, &desktop) {
        return;
    }

    if args.iter().any(|arg| arg == "--doctor") {
        let tools = Tools::real();
        // sin pantalla (SSH, CI) GTK no arranca y preguntar por layer-shell abortaría
        let layer_shell_ok = gtk::init().is_ok() && gtk_layer_shell::is_supported();
        let gnome_ext = tools.has_name(SHELL_BUS);
        let backend = choose_backend(
            &desktop,
            |k| std::env::var(k).ok(),
            layer_shell_ok,
            gnome_ext,
        );
        print!(
            "{}",
            report(&desktop, &tools, &all_features(), backend_label(backend))
        );
        return;
    }

    if let Err(err) = gtk::init() {
        eprintln!("No se pudo iniciar GTK: {err}");
        std::process::exit(1);
    }
    let tools = Tools::real();
    let backend = choose_backend(
        &desktop,
        |k| std::env::var(k).ok(),
        gtk_layer_shell::is_supported(),
        tools.has_name(SHELL_BUS),
    );
    if let Some(vars) = relaunch_env(backend, |k| std::env::var(k).ok()) {
        relanzar(vars);
    }

    let app = gtk::Application::new(Some("cl.luis.IslaDinamica"), Default::default());
    let arrancada = Rc::new(RefCell::new(false));
    let señal = arrancada.clone();
    let islas = RefCell::new(None);
    app.connect_activate(move |app| {
        if *señal.borrow() {
            return;
        }
        *señal.borrow_mut() = true;
        let config = Config::load(&config_path());
        isla_dinamica::services::notifyd::set_dnd(config.extra.get("dnd").and_then(|v| v.as_bool()).unwrap_or(false));
        let mut core = CoreState::new();
        core.load_features(&config);
        let core = Rc::new(RefCell::new(core));
        let config_dir = config_path()
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let runtime = Rc::new(RefCell::new(Runtime::new(
            core.clone(),
            &config_dir,
            &config,
        )));
        Runtime::start(&runtime);
        // Los temporizadores solo guardan referencias débiles: la dueña es esta variable.
        *islas.borrow_mut() = Some(Islands::new(app, core, config, config_path(), backend, runtime));
    });
    app.run();
}
