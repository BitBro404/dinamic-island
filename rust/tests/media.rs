//! Música y audio en vivo: lógica pura, sin reproductores ni sonido.

use gtk::gdk_pixbuf::{Colorspace, Pixbuf};
use gtk::glib::{ToVariant, Variant};
use isla_dinamica::core::{AudioSnapshot, CoreState};
use isla_dinamica::services::audiowatch::{output_users, Analyzer};
use isla_dinamica::services::media::{decode_art, labels, parse_player, pick, seek_call, vivid_color, MediaNow, GREEN};
use isla_dinamica::services::privacy::mic_users_from_json;
use isla_dinamica::services::quick::{parse_active, theme_variant};
use isla_dinamica::ui::bubbles::activities;
use std::collections::HashMap;

fn player(name: &str, playing: bool) -> MediaNow {
    MediaNow {
        name: name.into(),
        title: "Tema".into(),
        artist: "Banda".into(),
        length: 200.0,
        position: 50.0,
        playing,
        ..Default::default()
    }
}

#[test]
fn lee_lo_que_publica_un_reproductor() {
    let meta: HashMap<String, Variant> = [
        ("xesam:title", "Tema".to_variant()),
        ("xesam:artist", vec!["A", "", "B"].to_variant()),
        ("mpris:length", 200_000_000u64.to_variant()),
    ]
    .map(|(k, v)| (k.to_string(), v))
    .into();
    let props = |status: &str| -> HashMap<String, Variant> {
        [
            ("PlaybackStatus", status.to_variant()),
            ("Position", 50_000_000i64.to_variant()),
            ("CanSeek", true.to_variant()),
            ("Metadata", meta.to_variant()),
        ]
        .map(|(k, v)| (k.to_string(), v))
        .into()
    };
    let m = parse_player("x", &props("Playing")).expect("suena");
    assert_eq!((m.artist.as_str(), m.length, m.position), ("A, B", 200.0, 50.0));
    assert!(m.playing && m.can_seek);
    assert!(!parse_player("x", &props("Paused")).expect("en pausa").playing);
    assert!(parse_player("x", &props("Stopped")).is_none());
    assert!(parse_player("x", &HashMap::new()).is_none());
}

#[test]
fn elige_el_que_suena_y_luego_el_ultimo_usado() {
    let name = |v, last| pick(v, None, last).map(|m| m.name);
    let found = || vec![player("a", false), player("b", true), player("c", true)];
    assert_eq!(name(found(), Some("a")).as_deref(), Some("b"));
    assert_eq!(name(found(), Some("c")).as_deref(), Some("c"));
    let quiet = vec![player("a", false), player("b", false)];
    assert_eq!(name(quiet, Some("b")).as_deref(), Some("b"));
    assert_eq!(name(vec![], Some("b")), None);
    let chosen = |c| pick(found(), Some(c), Some("c")).map(|m| m.name);
    assert_eq!(chosen("a").as_deref(), Some("a"), "el elegido manda aunque esté en pausa");
    assert_eq!(chosen("cerrado").as_deref(), Some("c"));
}

#[test]
fn nombres_de_reproductores_sin_repetir() {
    let p = |bus: &str, name: &str| (format!("org.mpris.MediaPlayer2.{bus}"), name.to_string());
    let got = labels(vec![p("a", "Chrome"), p("b", "Chrome"), p("vlc.instance7", " "), p("c", "Chrome")]);
    let got: Vec<_> = got.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(got, ["Chrome", "Chrome 2", "vlc", "Chrome 3"]);
}

#[test]
fn salta_solo_si_el_reproductor_deja() {
    let m = |track: &str| MediaNow { track: track.into(), can_seek: true, ..player("a", true) };
    let args = |m: &MediaNow, to| seek_call(m, to).map(|(k, v)| (k, v.print(false)));
    let ok = m("/org/pista/1");
    assert_eq!(args(&ok, 90.0), Some(("SetPosition", "('/org/pista/1', 90000000)".into())));
    assert_eq!(args(&ok, -5.0).unwrap().1, "('/org/pista/1', 0)");
    assert_eq!(args(&ok, 999.0).unwrap().1, "('/org/pista/1', 199000000)", "nunca el final exacto");
    for sin_pista in ["", "no es ruta", "/org/mpris/MediaPlayer2/TrackList/NoTrack"] {
        assert_eq!(args(&m(sin_pista), 40.0), Some(("Seek", "(-10000000,)".into())));
    }
    assert!(args(&MediaNow { can_seek: false, ..ok.clone() }, 9.0).is_none());
    assert!(args(&MediaNow { length: 0.0, ..ok.clone() }, 9.0).is_none(), "directo");
    assert!(args(&ok, f64::NAN).is_none());
}

#[test]
fn color_de_la_caratula() {
    let fill = |rgba| {
        let pb = Pixbuf::new(Colorspace::Rgb, false, 8, 32, 16).expect("pixbuf");
        pb.fill(rgba);
        pb
    };
    let (r, g, b) = vivid_color(Some(&fill(0x2040c0ff)));
    assert!(b > 0.85 && b > r && b > g, "azul: {r} {g} {b}");
    assert_eq!(vivid_color(Some(&fill(0x808080ff))), GREEN);
    assert_eq!(vivid_color(None), GREEN);
    let png = fill(0x2040c0ff).save_to_bufferv("png", &[]).expect("png");
    let art = decode_art(&png).expect("imagen");
    assert_eq!((art.width(), art.height()), (16, 16));
    assert!(decode_art(b"no es una imagen").is_none());
    assert!(decode_art(b"").is_none());
}

#[test]
fn el_medidor_separa_graves_de_agudos() {
    let tone = |f: f64| -> Vec<i16> {
        (0..400)
            .map(|i| ((i as f64 * f * std::f64::consts::TAU / 8000.0).sin() * 12000.0) as i16)
            .collect()
    };
    for detail in [false, true] {
        let mut an = Analyzer::default();
        let (low, level, rms) = an.analyze(&tone(125.0), detail);
        assert!(level > 0.5 && rms > 0.2);
        let last = low.len() - 1;
        assert!(low[0] > low[last], "{low:?}");
        let (high, ..) = an.analyze(&tone(3300.0), detail);
        assert!(high[last] > high[0], "{high:?}");
        let (mute, level, _) = an.analyze(&[0; 400], detail);
        assert!(level == 0.0 && mute.iter().all(|v| *v == 0.0));
    }
}

#[test]
fn el_propio_medidor_no_cuenta_como_app() {
    let stream = |name: &str, media: &str, corked: bool| {
        format!(
            r#"{{"corked":{corked},"properties":{{"application.name":"{name}","media.name":"{media}"}}}}"#
        )
    };
    let json = format!(
        "[{},{},{}]",
        stream("isla-dinamica-meter", "isla peak detect", false),
        stream("Firefox", "x", false),
        stream("Spotify", "x", true)
    );
    assert_eq!(output_users(&json), ["Firefox"]);
    assert_eq!(mic_users_from_json(&json), ["Firefox"]);
    assert!(output_users("basura").is_empty());
}

#[test]
fn la_musica_es_burbuja_y_la_llamada_va_antes() {
    let mut core = CoreState::new();
    core.services.media = Some(player("a", true));
    core.set_audio(AudioSnapshot {
        call: Some("Meet".into()),
        audible: true,
        outputs: vec!["Meet".into()],
        ..Default::default()
    });
    let acts = activities(&core, 0.0, None);
    let keys: Vec<&str> = acts.iter().map(|a| a.key.as_str()).collect();
    assert_eq!(keys, ["call", "media"]);
    assert_eq!(acts[1].progress, Some(0.25));
    assert_eq!(acts[1].tip, "Tema · Banda");
    // en pausa deja de ser burbuja; si suena otra cosa, se ve como audio
    core.services.media = Some(player("a", false));
    core.services.audio.call = None;
    let acts = activities(&core, 0.0, None);
    assert_eq!(acts[0].key, "audio");
}

#[test]
fn red_activa_y_variante_del_tema() {
    let out = "Casa\\: 5G:802-11-wireless\nCable:802-3-ethernet\n";
    assert_eq!(parse_active(out), ("Casa: 5G".to_string(), true));
    assert_eq!(theme_variant("Pocillo", true), "Pocillo-dark");
    assert_eq!(theme_variant("Pocillo-dark", false), "Pocillo");
}

#[test]
fn la_tarea_actual_es_burbuja_y_se_puede_apagar() {
    use isla_dinamica::pages::data::{DayInfo, DayRow};
    let mut core = CoreState::new();
    let row = DayRow { text: "Login".into(), secs: 4800.0, current: true, ..Default::default() };
    core.services.tools.day = DayInfo { running: true, rows: vec![row], ..Default::default() };
    let acts = activities(&core, 0.0, None);
    assert_eq!((acts[0].key.as_str(), acts[0].page.as_str(), acts[0].tip.as_str()), ("day", "day", "Login · 1:20:00"));
    core.services.tools.day.running = false;
    assert_eq!(activities(&core, 0.0, None)[0].tip, "Login · 1:20:00 · en pausa");
    core.services.tools.day.rows[0].current = false;
    assert!(activities(&core, 0.0, None).is_empty());
    core.services.tools.day.rows[0].current = true;
    core.feature("day_tasks", false);
    assert!(activities(&core, 0.0, None).is_empty());
}
