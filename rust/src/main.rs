//! Punto de entrada de la isla dinámica: `--doctor` o arranque del runtime GTK.
#![cfg_attr(windows, windows_subsystem = "windows")]

use gtk::prelude::*;
use isla_dinamica::config::Config;
use isla_dinamica::core::CoreState;
use isla_dinamica::install::{autostart_entry, compositor_hint, deps_command, deps_plan};
use isla_dinamica::platform::chain::Tools;
use isla_dinamica::platform::desktop::Desktop;
use isla_dinamica::platform::doctor::{all_features, report};
use isla_dinamica::platform::placement::{backend_label, choose_backend, layer_shell_supported};
#[cfg(unix)]
use isla_dinamica::platform::placement::relaunch_env;
use isla_dinamica::services::runtime::Runtime;
use isla_dinamica::window::Islands;
use std::cell::RefCell;
use std::path::PathBuf;
#[cfg(unix)]
use std::process::Command;
use std::rc::Rc;

const SHELL_BUS: &str = "io.github.bitbro404.IslaDinamica.Shell";

fn config_path() -> PathBuf {
    gtk::glib::user_config_dir().join("isla-dinamica").join("config.json")
}

/// `exec` una sola vez con XWayland; si falla, se informa y se sigue con el backend elegido.
#[cfg(unix)]
fn relanzar(vars: Vec<(String, String)>) {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return,
    };
    use std::os::unix::process::CommandExt;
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

fn installed_binary() -> PathBuf {
    std::env::var_os("HOME")
        .map(|h| {
            PathBuf::from(h)
                .join(".local")
                .join("bin")
                .join("isla-dinamica")
        })
        .unwrap_or_else(|| PathBuf::from("isla-dinamica"))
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
        print!("{}", autostart_entry(&installed_binary().to_string_lossy()));
        return true;
    }
    // al desinstalar en Windows: quita la línea de «Comando largo» del perfil de PowerShell
    #[cfg(windows)]
    if args.iter().any(|a| a == "--limpiar") {
        use isla_dinamica::services::longcmd;
        for profile in longcmd::shell_files(false) {
            if let Err(e) = longcmd::install(false, &profile, &longcmd::hook_path()) {
                eprintln!("{}: {e}", profile.display());
            }
        }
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
    #[cfg(windows)]
    isla_dinamica::platform::win::prepare();
    let desktop = Desktop::real();
    let args: Vec<String> = std::env::args().collect();

    if install_cli(&args, &desktop) {
        return;
    }

    if args.iter().any(|arg| arg == "--doctor") {
        let _ = gtk::init();
        let tools = Tools::real();
        let layer_shell_ok = layer_shell_supported();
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

    #[cfg(windows)]
    if !isla_dinamica::platform::win::first_instance() {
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
        layer_shell_supported(),
        tools.has_name(SHELL_BUS),
    );
    #[cfg(unix)]
    if let Some(vars) = relaunch_env(backend, |k| std::env::var(k).ok()) {
        relanzar(vars);
    }

    // sin D-Bus, GTK no puede garantizar una sola copia: en Windows ya lo hizo `first_instance`
    let flags = if cfg!(windows) { gtk::gio::ApplicationFlags::NON_UNIQUE } else { Default::default() };
    let app = gtk::Application::new(Some("cl.luis.IslaDinamica"), flags);
    let arrancada = Rc::new(RefCell::new(false));
    let señal = arrancada.clone();
    let islas = RefCell::new(None);
    app.connect_activate(move |app| {
        if *señal.borrow() {
            return;
        }
        *señal.borrow_mut() = true;
        let config = Config::load(&config_path());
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
