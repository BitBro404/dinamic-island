use isla_dinamica::platform::chain::{Method, Tools};
use isla_dinamica::platform::desktop::Desktop;
use isla_dinamica::platform::doctor::{all_features, report, Feature};
use isla_dinamica::platform::placement::{backend_label, choose_backend};

fn escritorio(vars: &[(&str, &str)]) -> Desktop {
    Desktop::detect(|k| {
        vars.iter()
            .find(|(key, _)| *key == k)
            .map(|(_, v)| v.to_string())
    })
}

fn herramientas(programas: &[&str], nombres: &[&str], esquemas: &[&str], servidor: &str) -> Tools {
    let programas = programas.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let nombres = nombres.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let esquemas = esquemas.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let servidor = servidor.to_string();
    Tools::new(
        move |cmd| programas.contains(&cmd.to_string()),
        move |name| nombres.contains(&name.to_string()),
        move |schema| esquemas.contains(&schema.to_string()),
        move || servidor.clone(),
    )
}

fn linea<'a>(informe: &'a str, titulo: &str) -> &'a str {
    informe
        .lines()
        .find(|ln| ln.trim_start().starts_with(titulo))
        .unwrap_or_else(|| panic!("falta la fila de {titulo} en:\n{informe}"))
}

#[test]
fn informe_con_cabecera_y_ancho_exacto() {
    let d = escritorio(&[
        ("XDG_CURRENT_DESKTOP", "XFCE"),
        ("XDG_SESSION_TYPE", "x11"),
        ("DISPLAY", ":0"),
    ]);
    let t = herramientas(&["maim"], &[], &[], "");
    let features = vec![Feature {
        title: "Captura",
        methods: vec![
            Method::new("grim + slurp", |_, _| false, "grim slurp"),
            Method::new("maim", |_, _| true, "maim"),
        ],
    }];
    let esperado = format!(
        "Isla dinámica — diagnóstico\n\nEscritorio: XFCE · X11\nVentana: X11\n\n  {:.<10} maim\n",
        "Captura"
    );
    assert_eq!(report(&d, &t, &features, "X11"), esperado);
}

#[test]
fn muestra_como_mucho_cuatro_hints_sin_repetir() {
    let d = escritorio(&[("XDG_SESSION_TYPE", "x11")]);
    let t = herramientas(&[], &[], &[], "");
    let nombres = ["a", "b", "c", "d", "e"];
    let methods = nombres
        .iter()
        .map(|n| Method::new(n, |_, _| false, n))
        .collect();
    let features = vec![Feature {
        title: "Prueba",
        methods,
    }];
    let salida = report(&d, &t, &features, "X11");
    assert!(
        salida.contains("no disponible — instala uno de: a, b, c, d"),
        "salida real: {salida}"
    );
    assert!(!salida.contains(", e"));
}

#[test]
fn las_quince_funciones_estan_en_orden() {
    let titulos: Vec<_> = all_features().iter().map(|f| f.title).collect();
    assert_eq!(
        titulos,
        vec![
            "Avisos",
            "No molestar",
            "Centro de avisos",
            "Bloqueo",
            "Apagar pantalla",
            "Inactividad",
            "Portapapeles",
            "Captura de pantalla",
            "Grabación",
            "Modo oscuro",
            "Luz nocturna",
            "Cerrar sesión",
            "Mantener despierto",
            "Volumen",
            "Sonidos",
        ]
    );
}

#[test]
fn cadenas_reales_sin_herramientas() {
    let d = escritorio(&[
        ("XDG_CURRENT_DESKTOP", "XFCE"),
        ("XDG_SESSION_TYPE", "x11"),
        ("DISPLAY", ":0"),
    ]);
    let salida = report(&d, &herramientas(&[], &[], &[], ""), &all_features(), "X11");

    assert!(linea(&salida, "Avisos").ends_with("D-Bus (cualquier servidor)"));
    assert!(linea(&salida, "No molestar").ends_with("no disponible — instala uno de: xfconf"));
    assert!(linea(&salida, "Bloqueo")
        .ends_with("no disponible — instala uno de: systemd-logind, swaylock, xdg-utils"));
    assert!(linea(&salida, "Apagar pantalla")
        .ends_with("no disponible — instala uno de: wlopm, kscreen-doctor, x11-xserver-utils"));
    assert!(linea(&salida, "Inactividad").ends_with("XScreenSaver"));
    assert!(linea(&salida, "Portapapeles").ends_with("Gtk.Clipboard"));
    assert!(linea(&salida, "Captura de pantalla").ends_with("portal"));
    assert!(linea(&salida, "Grabación").ends_with("portal"));
    assert!(linea(&salida, "Modo oscuro").ends_with("portal (solo lectura)"));
    assert!(linea(&salida, "Luz nocturna")
        .ends_with("no disponible — instala uno de: gammastep, redshift"));
    assert!(linea(&salida, "Cerrar sesión").ends_with("loginctl"));
    assert!(linea(&salida, "Mantener despierto").ends_with("no disponible"));
    assert!(linea(&salida, "Volumen").ends_with("no disponible"));
    assert!(linea(&salida, "Sonidos").ends_with("no disponible"));
}

#[test]
fn prioridades_budgie_y_extension_gnome() {
    let d = escritorio(&[
        ("XDG_CURRENT_DESKTOP", "Budgie:GNOME"),
        ("XDG_SESSION_TYPE", "wayland"),
    ]);
    let salida = report(
        &d,
        &herramientas(&[], &["org.budgie_desktop.Notifications"], &[], ""),
        &all_features(),
        "layer-shell",
    );
    assert!(linea(&salida, "Avisos").ends_with("Budgie (Dispatcher)"));
    assert!(linea(&salida, "No molestar").ends_with("Budgie"));

    let d = escritorio(&[
        ("XDG_CURRENT_DESKTOP", "GNOME"),
        ("XDG_SESSION_TYPE", "wayland"),
    ]);
    let salida = report(
        &d,
        &herramientas(
            &[],
            &["io.github.bitbro404.IslaDinamica.Shell"],
            &["org.gnome.desktop.notifications"],
            "gnome-shell",
        ),
        &all_features(),
        "GNOME Shell (extensión)",
    );
    assert!(linea(&salida, "No molestar").ends_with("GNOME"));
    assert!(linea(&salida, "Centro de avisos").ends_with("GNOME (extensión de la isla)"));
}

#[test]
fn cadenas_de_audio_captura_e_inactividad() {
    let d = escritorio(&[
        ("XDG_CURRENT_DESKTOP", "labwc"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("LABWC_PID", "42"),
    ]);
    let t = herramientas(
        &["grim", "slurp", "swayidle", "wlopm", "wpctl", "paplay"],
        &[],
        &[],
        "",
    );
    let salida = report(&d, &t, &all_features(), "layer-shell");

    assert!(linea(&salida, "Inactividad").ends_with("swayidle"));
    assert!(linea(&salida, "Apagar pantalla").ends_with("wlopm"));
    assert!(linea(&salida, "Captura de pantalla").ends_with("grim + slurp"));
    assert!(linea(&salida, "Volumen").ends_with("wpctl"));
    assert!(linea(&salida, "Sonidos").ends_with("paplay"));
}

#[test]
fn detecta_escritorio_sesion_y_wlroots() {
    let d = escritorio(&[
        ("XDG_CURRENT_DESKTOP", "Budgie:GNOME"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("LABWC_PID", "42"),
        ("DISPLAY", ":0"),
    ]);
    assert_eq!(d.family, "budgie");
    assert_eq!(d.label(), "Budgie · Wayland (protocolos wlroots)");
    assert!(d.wlr);
    assert!(d.xwayland);
    assert!(!d.x11);

    let d = escritorio(&[("WAYLAND_DISPLAY", "wayland-0")]);
    assert_eq!(d.session, "wayland");
    assert_eq!(d.family, "other");
    assert_eq!(d.label(), "Otro escritorio · Wayland");
}

#[test]
fn elige_backend_y_etiqueta_como_el_original() {
    let x11 = escritorio(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")]);
    let wayland = escritorio(&[
        ("XDG_SESSION_TYPE", "wayland"),
        ("WAYLAND_DISPLAY", "wayland-0"),
    ]);
    let gnome = escritorio(&[
        ("XDG_CURRENT_DESKTOP", "GNOME"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("WAYLAND_DISPLAY", "wayland-0"),
    ]);
    let env = |k: &str| match k {
        "DISPLAY" => Some(":0".to_string()),
        "GDK_BACKEND" => Some("x11".to_string()),
        _ => None,
    };
    assert_eq!(choose_backend(&x11, env, true, false), "x11");

    let env = |k: &str| {
        if k == "WAYLAND_DISPLAY" {
            Some("wayland-0".into())
        } else {
            None
        }
    };
    assert_eq!(choose_backend(&wayland, env, true, false), "layer-shell");
    assert_eq!(choose_backend(&gnome, env, false, true), "gnome-shell");

    let env = |k: &str| match k {
        "DISPLAY" => Some(":0".to_string()),
        "ISLA_RELAUNCHED" => Some("1".to_string()),
        _ => None,
    };
    assert_eq!(choose_backend(&wayland, env, false, false), "toplevel");

    let env = |k: &str| {
        if k == "DISPLAY" {
            Some(":0".into())
        } else {
            None
        }
    };
    assert_eq!(choose_backend(&wayland, env, false, false), "relaunch-x11");
    assert_eq!(backend_label("relaunch-x11"), "X11");
    assert_eq!(backend_label("x11"), "X11");
    assert_eq!(backend_label("layer-shell"), "layer-shell");
    assert_eq!(backend_label("gnome-shell"), "GNOME Shell (extensión)");
    assert_eq!(
        backend_label("toplevel"),
        "ventana normal (sin layer-shell)"
    );
}

/// Todo instalado, también lo de wlroots: en KWin esas herramientas fallan.
#[test]
fn kde_no_elige_herramientas_de_wlroots_ni_de_gnome() {
    let t = || {
        herramientas(
            &[
                "grim", "slurp", "wf-recorder", "wlopm", "spectacle", "ffmpeg", "kscreen-doctor",
                "plasma-apply-colorscheme", "kwriteconfig6", "gammastep", "xset",
            ],
            &[],
            &["org.gnome.desktop.interface", "org.gnome.settings-daemon.plugins.color"],
            "",
        )
    };
    let kde = |sesion: &str| {
        let d = escritorio(&[
            ("XDG_CURRENT_DESKTOP", "KDE"),
            ("XDG_SESSION_TYPE", sesion),
            ("DISPLAY", ":0"),
        ]);
        report(&d, &t(), &all_features(), "layer-shell")
    };
    let salida = kde("wayland");
    assert!(linea(&salida, "Captura de pantalla").ends_with(" spectacle"));
    assert!(linea(&salida, "Grabación").ends_with(" spectacle"));
    assert!(linea(&salida, "Apagar pantalla").ends_with("kscreen-doctor"));
    assert!(linea(&salida, "Modo oscuro").ends_with("KDE ColorScheme"));
    assert!(linea(&salida, "Luz nocturna").ends_with("KDE Night Light"));
    // `kscreen-doctor --dpms` solo existe en Wayland
    assert!(linea(&kde("x11"), "Apagar pantalla").ends_with("xset"));

    let labwc = escritorio(&[
        ("XDG_CURRENT_DESKTOP", "Budgie"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("LABWC_PID", "42"),
        ("DISPLAY", ":0"),
    ]);
    let salida = report(&labwc, &t(), &all_features(), "layer-shell");
    assert!(linea(&salida, "Captura de pantalla").ends_with("grim + slurp"));
    assert!(linea(&salida, "Grabación").ends_with("wf-recorder"));
    assert!(linea(&salida, "Apagar pantalla").ends_with("wlopm"));
    assert!(linea(&salida, "Modo oscuro").ends_with("GNOME color-scheme"));
    assert!(linea(&salida, "Luz nocturna").ends_with("GNOME night light"));
}
