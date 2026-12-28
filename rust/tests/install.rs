//! T11: instalador, lanzador ELF y portabilidad de `deps-plan/command`.
//!
//! Contratos puros frente al oráculo Python de `legacy/tools/`. Ninguna prueba instala paquetes
//! ni reinicia la isla: solo comprueba las cadenas que `install.sh` consume.

use isla_dinamica::install::{
    autostart_entry, compositor_hint, deps_command, deps_plan, detect_manager, install_command,
    packages,
};
use isla_dinamica::platform::desktop::Desktop;
use std::collections::HashMap;

fn desktop(env: &[(&str, &str)]) -> Desktop {
    let map: HashMap<&str, &str> = env.iter().copied().collect();
    Desktop::detect(|k| map.get(k).map(|v| (*v).to_string()))
}

#[test]
fn detect_manager_lee_os_release_como_el_oraculo() {
    assert_eq!(detect_manager("ID=ubuntu\nID_LIKE=debian\n"), "apt");
    assert_eq!(detect_manager("ID=fedora\n"), "dnf");
    assert_eq!(detect_manager("ID=arch\n"), "pacman");
    assert_eq!(detect_manager("ID=opensuse-leap\n"), "zypper");
    assert_eq!(detect_manager("ID=unknown\n"), "apt");
}

#[test]
fn packages_son_los_mismos_que_el_oraculo() {
    let base = packages("apt", "budgie", "wayland");
    let esperado: Vec<String> = [
        "python3-gi",
        "gir1.2-gtk-3.0",
        "python3-dbus",
        "wl-clipboard",
        "grim",
        "slurp",
        "wf-recorder",
        "wireplumber",
        "pulseaudio-utils",
        "gir1.2-gtklayershell-0.1",
        "budgie-control-center",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(base, esperado);
    let x11 = packages("apt", "xfce", "x11");
    assert!(x11.contains(&"x11-xserver-utils".to_string()));
    assert!(x11.contains(&"xfce4-settings-manager".to_string()));
    assert!(!x11.contains(&"gir1.2-gtklayershell-0.1".to_string()));
    assert_eq!(packages("dnf", "gnome", "wayland")[0], "python3-gobject");
}

#[test]
fn install_command_siempre_pide_confirmacion_explicita() {
    let cmd = install_command("apt", &["wl-clipboard".into(), "grim".into()]);
    let esperado: Vec<String> = ["sudo", "apt", "install", "-y", "wl-clipboard", "grim"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(cmd, esperado);
    assert_eq!(
        install_command("zypper", &["gtk3".into()]),
        ["sudo", "zypper", "install", "-y", "gtk3"]
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
    );
}

#[test]
fn autostart_apunta_al_binario_rust_y_no_a_python() {
    let entry = autostart_entry("/home/luchompi/.local/bin/isla-dinamica");
    assert!(entry.starts_with("[Desktop Entry]\nType=Application\n"));
    assert!(entry.contains("Exec=/home/luchompi/.local/bin/isla-dinamica\n"));
    assert!(!entry.contains("python"));
    assert!(entry.contains("X-GNOME-Autostart-Delay=3\n"));
}

#[test]
fn hints_de_compositores_son_los_mismos() {
    assert_eq!(compositor_hint("labwc"), Some("isla-dinamica &"));
    assert_eq!(compositor_hint("sway"), Some("exec isla-dinamica"));
    assert_eq!(compositor_hint("hyprland"), Some("exec = isla-dinamica"));
    assert_eq!(compositor_hint("budgie"), None);
}

#[test]
fn deps_plan_y_command_son_byte_a_byte_el_oraculo() {
    let d = desktop(&[
        ("XDG_CURRENT_DESKTOP", "Budgie"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("WAYLAND_DISPLAY", "wayland-0"),
    ]);
    let plan = deps_plan("ID=ubuntu\nID_LIKE=debian\n", &d);
    assert_eq!(
        plan,
        "Gestor: apt · Escritorio: Budgie · Wayland\n\
         Paquetes: python3-gi gir1.2-gtk-3.0 python3-dbus wl-clipboard grim slurp wf-recorder wireplumber pulseaudio-utils gir1.2-gtklayershell-0.1 budgie-control-center\n\
         Orden: sudo apt install -y python3-gi gir1.2-gtk-3.0 python3-dbus wl-clipboard grim slurp wf-recorder wireplumber pulseaudio-utils gir1.2-gtklayershell-0.1 budgie-control-center\n"
    );
    let tokens = deps_command("ID=ubuntu\n", &d);
    assert_eq!(tokens[0], "sudo");
    assert_eq!(tokens[1], "apt");
    assert_eq!(tokens[2], "install");
    assert_eq!(tokens[3], "-y");
    assert_eq!(
        tokens[4..].iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "python3-gi",
            "gir1.2-gtk-3.0",
            "python3-dbus",
            "wl-clipboard",
            "grim",
            "slurp",
            "wf-recorder",
            "wireplumber",
            "pulseaudio-utils",
            "gir1.2-gtklayershell-0.1",
            "budgie-control-center",
        ]
    );
}

#[test]
fn install_sh_instala_el_elf_y_no_el_lanzador_python() {
    let sh = include_str!("../install.sh");
    assert!(sh.contains("\"$CARGO\" build --release"));
    assert!(sh.contains("$BIN.new"));
    assert!(sh.contains("--deps-plan"));
    assert!(!sh.contains("python3 tools/install_cli.py"));
    assert!(!sh.contains("compileall"));
    assert!(!sh.contains("cp -r isla_dinamica"));
}

#[test]
fn apt_no_pide_paquetes_que_no_existen() {
    for sesion in ["wayland", "x11"] {
        let p = packages("apt", "kde", sesion);
        for malo in ["pactl", "xset", "plasma-workspace-wayland"] {
            assert!(!p.iter().any(|x| x == malo), "{malo} no existe en apt");
        }
        assert!(p.iter().any(|x| x == "pulseaudio-utils"));
        assert!(p.iter().any(|x| x == "plasma-workspace"));
    }
    assert!(packages("apt", "kde", "x11").iter().any(|x| x == "x11-xserver-utils"));
}

#[test]
fn el_autoarranque_apunta_al_binario_del_paquete_si_se_instalo_asi() {
    use isla_dinamica::install::autostart_exec;
    use std::path::Path;
    let casa = Some(Path::new("/home/ana"));
    assert_eq!(autostart_exec(Path::new("/usr/bin/isla-dinamica"), casa), "/usr/bin/isla-dinamica");
    // install.sh lo pide desde target/release, antes de copiar el binario
    assert_eq!(autostart_exec(Path::new("/repo/rust/target/release/isla-dinamica"), casa), "/home/ana/.local/bin/isla-dinamica");
}
