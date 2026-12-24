//! Lógica pura de los adaptadores de plataforma: parseos y selectores sin bus ni hardware.

use isla_dinamica::platform::appearance::parse_color_scheme;
use isla_dinamica::platform::audio::{
    mute_argv, parse_volume, play_argv, read_command, set_argv, step_argv,
};
use isla_dinamica::platform::capture::{
    grim_argv, maim_argv, scrot_argv, spectacle_argv, to_maim, to_scrot,
};
use isla_dinamica::platform::dnd::{parse_bool, parse_mako};
use isla_dinamica::platform::idle::{command_owned as idle_command, parse_line, poll_step};
use isla_dinamica::platform::record::{audio_argv, ffmpeg_argv, geometry, to_ffmpeg, wf_argv};
use isla_dinamica::platform::session_env::wayland_env;

#[test]
fn parseo_de_volumen_wpctl_y_pactl() {
    assert_eq!(parse_volume("Volume: 0.45"), (0.45, false));
    assert_eq!(parse_volume("Volume: 0.45 [MUTED]"), (0.45, true));
    assert_eq!(parse_volume("45% / Mute: yes"), (0.45, true));
    assert_eq!(parse_volume("100%"), (1.0, false));
    assert_eq!(parse_volume("-3%"), (0.03, false));
    assert_eq!(parse_volume("texto sin volumen"), (0.0, false));
}

#[test]
fn argv_de_volumen_y_sonido_son_literales() {
    assert_eq!(
        read_command("wpctl").unwrap(),
        ["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"]
    );
    assert_eq!(
        step_argv("pactl", -5),
        ["pactl", "set-sink-volume", "@DEFAULT_SINK@", "-5%"]
    );
    assert_eq!(
        set_argv("wpctl", 0.5),
        [
            "wpctl",
            "set-volume",
            "-l",
            "1.0",
            "@DEFAULT_AUDIO_SINK@",
            "0.50"
        ]
    );
    assert_eq!(
        mute_argv("pactl"),
        ["pactl", "set-sink-mute", "@DEFAULT_SINK@", "toggle"]
    );
    assert_eq!(
        play_argv("canberra-gtk-play", "-f {}", "/tmp/x.wav"),
        ["canberra-gtk-play", "-f", "/tmp/x.wav"]
    );
}

#[test]
fn estado_de_inactividad_no_se_repite_y_umbral_es_exacto() {
    assert!(!poll_step(60, false, 59_000));
    assert!(poll_step(60, false, 60_000));
    assert!(poll_step(60, true, 60_000));
    assert_eq!(parse_line(" idle \n"), Some("idle"));
    assert_eq!(parse_line("activo"), None);
    assert_eq!(
        idle_command(60),
        [
            "swayidle",
            "-w",
            "timeout",
            "60",
            "echo idle",
            "resume",
            "echo active"
        ]
    );
}

#[test]
fn parseo_de_no_molestar() {
    assert!(parse_bool("true\n"));
    assert!(!parse_bool("false"));
    assert!(parse_mako("default\ndo-not-disturb\n"));
    assert!(!parse_mako("do-not-disturb-otro"));
}

#[test]
fn esquema_de_color_del_portal() {
    assert!(parse_color_scheme(1));
    assert!(!parse_color_scheme(0));
    assert!(!parse_color_scheme(2));
}

#[test]
fn geometria_de_captura_espejo_del_original() {
    assert_eq!(to_maim("100,20 800x600"), "800x600+100+20");
    assert_eq!(to_scrot("100,20 800x600"), "100,20,800,600");
    assert_eq!(
        grim_argv("100,20 800x600", "/tmp/c.png"),
        ["grim", "-g", "100,20 800x600", "/tmp/c.png"]
    );
    assert_eq!(
        spectacle_argv("/tmp/c.png"),
        ["spectacle", "-b", "-f", "-o", "/tmp/c.png"]
    );
    assert_eq!(
        maim_argv(Some("100,20 800x600"), "/tmp/c.png"),
        ["maim", "-g", "800x600+100+20", "/tmp/c.png"]
    );
    assert_eq!(
        scrot_argv(None, "/tmp/c.png"),
        ["scrot", "-s", "/tmp/c.png"]
    );
}

#[test]
fn argv_de_grabacion_incluye_audio_si_hay_dispositivo() {
    assert_eq!(geometry("100,20 800x600").0, ":0+100+20");
    assert_eq!(geometry("100,20 800x600").1, "800x600");
    assert_eq!(to_ffmpeg("100,20 800x600", ":1").0, ":1+100,20");
    assert_eq!(to_ffmpeg("100,20 800x600", ":1").1, "800x600");
    assert_eq!(audio_argv(Some("mic")), ["-f", "pulse", "-i", "mic"]);
    assert_eq!(
        wf_argv("g", "/tmp/v.mp4", None),
        [
            "wf-recorder",
            "-y",
            "-g",
            "g",
            "-f",
            "/tmp/v.mp4",
            "-c",
            "libx264",
            "-p",
            "preset=veryfast",
            "-p",
            "crf=23",
            "-x",
            "yuv420p"
        ]
    );
    let ffmpeg = ffmpeg_argv(Some("100,20 800x600"), "/tmp/v.mp4", Some("mic"), ":0");
    assert!(ffmpeg.starts_with(&[
        "ffmpeg".to_string(),
        "-y".into(),
        "-f".into(),
        "x11grab".into(),
        "-video_size".into(),
        "800x600".into()
    ]));
    assert!(ffmpeg.contains(&":0+100,20".to_string()));
    assert!(ffmpeg.ends_with(&["-c:a".to_string(), "aac".into(), "/tmp/v.mp4".into()]));
}

#[test]
fn volver_a_wayland_respeta_las_banderas_y_elige_el_socket_corto() {
    let env: Vec<(String, String)> = [
        ("GDK_BACKEND", "x11"),
        ("DISPLAY", ":0"),
        ("XDG_SESSION_TYPE", "x11"),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v.into()))
    .collect();
    let fixed = wayland_env(
        &env,
        &[
            "wayland-10".into(),
            "wayland-0".into(),
            "wayland-0.lock".into(),
        ],
    )
    .unwrap();
    assert!(fixed.iter().all(|(k, _)| k != "GDK_BACKEND"));
    assert!(fixed.contains(&("WAYLAND_DISPLAY".into(), "wayland-0".into())));
    assert!(fixed.contains(&("XDG_SESSION_TYPE".into(), "wayland".into())));
    assert!(fixed.contains(&("DISPLAY".into(), ":0".into())));

    let relanzado: Vec<(String, String)> = [("ISLA_RELAUNCHED", "1"), ("GDK_BACKEND", "x11")]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
    assert!(wayland_env(&relanzado, &["wayland-0".into()]).is_none());
}

#[test]
fn windows_tiene_su_propia_ventana() {
    use isla_dinamica::platform::desktop::Desktop;
    use isla_dinamica::platform::placement::{backend_label, choose_backend};
    let env = |k: &str| (k == "OS").then(|| "Windows_NT".to_string());
    let d = Desktop::detect(env);
    assert!(!d.x11 && !d.wayland);
    assert_eq!(d.label(), "Windows");
    let backend = choose_backend(&d, env, false, false);
    assert_eq!((backend, backend_label(backend)), ("windows", "Windows"));
}

/// Lo que falta por portar no se puede encender ni desde la configuración guardada.
#[test]
fn lo_no_portado_queda_apagado() {
    use isla_dinamica::platform::{ported, UNPORTED};
    let mut config = isla_dinamica::config::Config::default();
    for key in UNPORTED.iter().chain(&["weather"]) {
        config.set_feature(key, true);
    }
    let mut core = isla_dinamica::core::CoreState::new();
    core.load_features(&config);
    assert!(UNPORTED.iter().all(|k| !ported(k) && !core.is_feature(k)));
    assert!(ported("weather") && core.is_feature("weather"));
}
