//! Contratos puros de los servicios del grupo A (T6). Sin D-Bus, red ni escritorio.

use isla_dinamica::services::clipboard::{looks_secret, History};
use isla_dinamica::services::fx::{change_text, convert, parse_number};
use isla_dinamica::services::netmon::{
    fmt_rate, online_state, parse_active, pretty_vpn, sample_rates,
};
use isla_dinamica::services::network::wifi_connect_command;
use isla_dinamica::services::pomodoro::{Conf, Phase, Pomodoro};
use isla_dinamica::services::power::{is_full, BatteryState};
use isla_dinamica::services::privacy::pretty;
use isla_dinamica::services::reminders::{parse, when};
use isla_dinamica::services::sysmon::{
    cpu_percent, gb, parse_cpu_line, parse_stat, temp_hot, top, Alerts, Raw,
};
use isla_dinamica::services::weather::{
    hour_label, pop_text, rain_text, status_text, uv_text, weather_icon, weather_kind, wind_text,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Once;
use std::time::Instant;

const NOW: i64 = 1_795_532_400; // 2026-11-24 15:00 UTC

fn utc() {
    static INIT: Once = Once::new();
    INIT.call_once(|| std::env::set_var("TZ", "UTC"));
}

#[test]
fn recordatorios_en_espanol() {
    utc();
    assert_eq!(
        parse("llamar a Ana en 20 min", NOW),
        ("llamar a Ana".into(), Some(NOW + 1200))
    );
    assert_eq!(
        parse("en media hora pausa", NOW),
        ("pausa".into(), Some(NOW + 1800))
    );
    assert_eq!(
        parse("dentro de media hora", NOW),
        ("".into(), Some(NOW + 1800))
    );
    assert_eq!(parse("en 2,5 horas", NOW), ("".into(), Some(NOW + 9000)));
    assert_eq!(
        parse("avísame en 1.5 h", NOW),
        ("avísame".into(), Some(NOW + 5400))
    );
    assert_eq!(parse("sin hora", NOW), ("sin hora".into(), None));
}

#[test]
fn recordatorios_con_hora_y_ampm() {
    utc();
    assert_eq!(
        parse("daily a las 9:30", NOW).1,
        Some(NOW + 18 * 3600 + 30 * 60)
    );
    assert_eq!(
        parse("mañana a las 8 pagar luz", NOW),
        ("pagar luz".into(), Some(NOW + 17 * 3600))
    );
    assert_eq!(parse("pagar luz mañana", NOW).1, Some(NOW + 18 * 3600));
    assert_eq!(
        parse("pasado mañana a las 8 pagar luz", NOW),
        ("pagar luz".into(), Some(NOW + 41 * 3600))
    );
    assert_eq!(
        parse("dentista pasado mañana", NOW),
        ("dentista".into(), Some(NOW + 42 * 3600))
    );
    assert_eq!(parse("café a la 1 pm", NOW).1, Some(NOW + 22 * 3600));
    assert_eq!(parse("meditar a las 12 am", NOW).1, Some(NOW + 9 * 3600));
    assert_eq!(parse("reunión a las 4 pm", NOW).1, Some(NOW + 3600));
    assert_eq!(
        parse("reunión a las 3", 1_795_528_800).1,
        Some(1_795_532_400)
    );
    assert_eq!(parse("reunión a las 3", NOW).1, Some(NOW + 12 * 3600));
    // 09:30 del día siguiente en UTC: coincide con el oráculo Python con TZ=UTC.
    assert_eq!(
        parse("café a las 9.30", 1_795_528_800).1,
        Some(1_795_599_000)
    );
    assert_eq!(
        parse("café a las 9h30", 1_795_528_800).1,
        Some(1_795_599_000)
    );
}

#[test]
fn recordatorios_como_el_original_de_python() {
    utc();
    let casos = [
        ("En 20 min llamar a Ana", "llamar a Ana", 1200),
        ("Dentro de 2 horas salir", "salir", 7200),
        ("En media hora pausa", "pausa", 1800),
        ("A las 9:30 daily", "daily", 18 * 3600 + 1800),
        ("daily A LAS 9:30", "daily", 18 * 3600 + 1800),
        ("cita en casa en 20 min", "cita en casa", 1200),
        ("ir a la tienda a la 1 pm", "ir a la tienda", 22 * 3600),
        ("reunión a las 5 p. m.", "reunión", 2 * 3600),
        // Ya funcionaban y no deben cambiar.
        ("reunión en Teams a las 9:30", "reunión en Teams", 18 * 3600 + 1800),
        ("café con Carmen en 5 min", "café con Carmen", 300),
        ("ir a la tienda a las 6 pm", "ir a la tienda", 3 * 3600),
    ];
    let fallos: Vec<_> = casos
        .iter()
        .map(|(frase, texto, dt)| (parse(frase, NOW), (texto.to_string(), Some(NOW + dt))))
        .filter(|(sale, esperado)| sale != esperado)
        .collect();
    assert!(fallos.is_empty(), "{fallos:#?}");
}

#[test]
fn texto_de_recordatorio_segun_tiempo_y_formato() {
    utc();
    assert_eq!(when(NOW + 1200, NOW, true), "en 20 min · 15:20");
    assert_eq!(when(NOW + 1200, NOW, false), "en 20 min · 3:20 pm");
    assert_eq!(when(NOW - 10, NOW, true), "ahora · 14:59");
    assert_eq!(when(NOW + 7200, NOW, true), "en 2 h · 17:00");
    assert_eq!(when(NOW + 18 * 3600, NOW, true), "mañana · 09:00");
}

#[test]
fn ciclo_pomodoro_y_texto() {
    let conf = Conf {
        work: 25,
        short: 5,
        long: 15,
        every: 4,
        auto: false,
    };
    let t = Instant::now();
    let mut p = Pomodoro::new(conf);
    assert_eq!(p.length(Phase::Work), 1500.0);
    assert_eq!(p.cycle_text(), "Sesión 1 de 4");
    assert_eq!(p.skip(t), Some(Phase::Work));
    assert_eq!(p.phase, Phase::Short);
    assert_eq!(p.done, 1);
    // El oráculo cuenta la sesión en curso solo en fase de trabajo.
    assert_eq!(p.cycle_text(), "Sesión 1 de 4");
    p.skip(t);
    assert_eq!(p.phase, Phase::Work);
    assert_eq!(p.cycle_text(), "Sesión 2 de 4");
    // Faltan tres sesiones de trabajo para llegar a la cuarta y al descanso largo.
    for _ in 0..5 {
        p.skip(t);
    }
    assert_eq!(p.phase, Phase::Long);
    assert_eq!(p.cycle_text(), "Sesión 4 de 4");
    p.skip(t);
    assert_eq!(p.phase, Phase::Work);
    assert_eq!(p.done, 0);
    assert_eq!(p.left(t), 1500.0);
}

#[test]
fn pausa_y_autoarranque_del_pomodoro() {
    let t = Instant::now();
    let mut p = Pomodoro::new(Conf {
        work: 25,
        short: 5,
        long: 15,
        every: 4,
        auto: false,
    });
    p.start(t);
    assert!(p.running);
    p.pause(t);
    assert!(!p.running);
    assert!((p.left(t) - 1500.0).abs() < 0.01);
    let mut auto = Pomodoro::new(Conf {
        work: 1,
        short: 1,
        long: 1,
        every: 2,
        auto: true,
    });
    auto.start(t);
    assert_eq!(
        auto.tick(t + std::time::Duration::from_secs(61)),
        Some(Phase::Work)
    );
    assert!(auto.running);
}

#[test]
fn velocidad_y_estado_de_red() {
    assert_eq!(fmt_rate(0.0), "0 B/s");
    assert_eq!(fmt_rate(1023.0), "1023 B/s");
    assert_eq!(fmt_rate(1024.0), "1 KB/s");
    assert_eq!(fmt_rate(1048576.0), "1.0 MB/s");
    assert_eq!(
        sample_rates((0.0, 100, 50), (2.0, 1100, 250)),
        (500.0, 100.0)
    );
    assert_eq!(pretty_vpn("tailscale0"), "Tailscale");
    assert_eq!(pretty_vpn("wg0"), "WireGuard (wg0)");
    assert_eq!(pretty_vpn("nordlynx"), "nordlynx");
    assert_eq!(
        parse_active("vpn:tailscale0\nwifi:Casa\nwireguard:wg0\n"),
        vec!["Tailscale", "WireGuard (wg0)"]
    );
    assert_eq!(online_state("full"), Some(true));
    assert_eq!(online_state("none"), Some(false));
    assert_eq!(online_state(""), None);
}

#[test]
fn cpu_ram_y_temperatura() {
    assert_eq!(gb(2_147_483_648), "2.0 GB");
    assert_eq!(parse_cpu_line("cpu  100 2 3 50 10 0 0 0"), Some((165, 60)));
    assert_eq!(cpu_percent((100, 50), (200, 75)), 75.0);
    assert!(temp_hot(90.0));
    assert!(!temp_hot(89.9));
}

#[test]
fn formatos_del_clima() {
    assert_eq!(uv_text(2.0), "Bajo");
    assert_eq!(uv_text(3.0), "Moderado");
    assert_eq!(uv_text(6.0), "Alto");
    assert_eq!(uv_text(8.0), "Muy alto");
    assert_eq!(uv_text(11.0), "Extremo");
    assert_eq!(wind_text(180.0), "180 km/h S");
    assert_eq!(wind_text(0.0), "0 km/h N");
    assert_eq!(rain_text(Some(40), Some(1.26)), "40% · 1.3 mm");
    assert_eq!(rain_text(None, None), "—");
    assert_eq!(status_text(true, Some("sin red")), "Actualizando…");
    assert_eq!(status_text(false, Some("sin red")), "sin red");
    assert_eq!(weather_kind(0, false), "clear-night");
    assert_eq!(weather_icon(0, false), "weather-clear-night-symbolic");
    assert_eq!(weather_kind(95, true), "storm");
    assert_eq!(hour_label("2026-11-24T15:00"), "15 h");
    assert_eq!(pop_text(19), " ");
    assert_eq!(pop_text(20), "20%");
}

#[test]
fn numero_y_conversion_del_dolar() {
    assert_eq!(parse_number("1.234,5"), Some(1234.5));
    assert_eq!(parse_number("1,234.5"), Some(1234.5));
    assert_eq!(parse_number("1234.5"), Some(1234.5));
    assert_eq!(parse_number("$ 3.461,92"), Some(3461.92));
    assert_eq!(parse_number("1.000"), Some(1000.0));
    assert_eq!(parse_number("1.000.000"), Some(1000.0));
    assert_eq!(parse_number("12,345"), Some(12345.0));
    assert_eq!(parse_number("abc"), None);
    assert_eq!(convert("1", 3461.92, true), "3.461,92");
    assert_eq!(convert("3461,92", 3461.92, false), "1.00");
    assert_eq!(
        change_text(Some(2.5), Some(3400.0), Some(3300.0)),
        "▲ 2,50 % · $100,00"
    );
    assert_eq!(
        change_text(Some(-1.0), Some(3300.0), Some(3400.0)),
        "▼ 1,00 % · $100,00"
    );
    assert_eq!(change_text(None, Some(3300.0), Some(3400.0)), "");
}

#[test]
fn historial_del_portapapeles_es_solo_ram_y_sin_secretos() {
    assert!(looks_secret("ghp_abcdefghijklmnopqrstuvwxyz"));
    assert!(looks_secret("sk_live_1234567890abcdef"));
    assert!(!looks_secret("https://example.com/clave"));
    assert!(!looks_secret("2e7b1f6a-1234-5678-9abc-def012345678"));
    let now = Rc::new(RefCell::new(0.0));
    let reloj = now.clone();
    let mut h = History::with_clock(Box::new(move || *reloj.borrow()), 2, 60.0);
    assert!(!h.add("  "));
    assert!(h.add("hola"));
    assert!(h.add("mundo"));
    assert!(h.add("hola"));
    assert_eq!(h.items(), ["hola", "mundo"]);
    *now.borrow_mut() = 61.0;
    h.prune();
    assert!(h.items().is_empty());
}

#[test]
fn bateria_y_contraseña_de_wifi() {
    assert!(is_full(BatteryState::Full, 80.0, 100.0));
    assert!(is_full(BatteryState::Discharging, 99.0, 100.0));
    assert!(!is_full(BatteryState::Discharging, 98.0, 100.0));
    let net = |ssid, secure| isla_dinamica::services::network::Net { ssid, secure };
    assert_eq!(
        wifi_connect_command(&net("Casa", false), None, &[]),
        (
            vec![
                "nmcli".into(),
                "device".into(),
                "wifi".into(),
                "connect".into(),
                "Casa".into()
            ],
            String::new()
        )
    );
    assert_eq!(
        wifi_connect_command(&net("Casa", true), None, &[]),
        (vec![], String::new())
    );
    assert_eq!(
        wifi_connect_command(&net("Casa", true), Some("clave"), &[]),
        (
            vec![
                "nmcli".into(),
                "--ask".into(),
                "device".into(),
                "wifi".into(),
                "connect".into(),
                "Casa".into()
            ],
            "clave\n".into()
        )
    );
    assert_eq!(
        wifi_connect_command(&net("Casa", true), None, &["Casa".into()]),
        (
            vec![
                "nmcli".into(),
                "connection".into(),
                "up".into(),
                "id".into(),
                "Casa".into()
            ],
            String::new()
        )
    );
}

#[test]
fn recordatorios_se_guardan_con_permisos_estrictos() {
    use isla_dinamica::services::reminders::Store;
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("isla-reminders-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut store = Store::load(&dir);
    let r = store
        .add("llamar a Ana en 20 min", None)
        .expect("recordatorio");
    assert_eq!(r.text, "llamar a Ana");
    let path = dir.join("reminders.json");
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let recargado = Store::load(&dir);
    assert!(recargado.items.iter().any(|x| x.id == r.id));
    assert!(store.tick(r.at + 1.0).iter().any(|(x, _)| x.id == r.id));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn usuarios_de_camara_y_microfono() {
    use isla_dinamica::services::privacy::{camera_users, mic_users_from_json};
    let proc = std::env::temp_dir().join(format!("isla-proc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&proc);
    let pid = proc.join("4242");
    let fd = pid.join("fd");
    std::fs::create_dir_all(&fd).unwrap();
    std::fs::write(pid.join("comm"), "chrome\n").unwrap();
    std::fs::write(fd.join("3"), "").unwrap();
    // read_link necesita un enlace simbólico, no un archivo normal.
    let _ = std::fs::remove_file(fd.join("3"));
    std::os::unix::fs::symlink("/dev/video0", fd.join("3")).unwrap();
    assert_eq!(camera_users(&proc, 1), ["Chrome"]);
    let json = r#"[{"corked":false,"media":{"name":"charla"},"properties":{"application.name":"zoom"}},
                    {"corked":false,"media":{"name":"peak detect"},"properties":{"application.name":"Chrome"}}]"#;
    assert_eq!(mic_users_from_json(json), ["Zoom"]);
    let _ = std::fs::remove_dir_all(&proc);
}

#[test]
fn nombres_de_apps_y_secuencias_de_intervalos() {
    assert_eq!(pretty("google-chrome"), "Chrome");
    assert_eq!(pretty("zoom"), "Zoom");
    assert_eq!(pretty(""), "Una app");
    use isla_dinamica::services::intervals;
    assert_eq!(intervals::DND, 3000);
    assert_eq!(intervals::NETMON_SAMPLE, 2000);
    assert_eq!(intervals::NETMON_STATUS, 10_000);
    assert_eq!(intervals::SYSMON, 3000);
    assert_eq!(intervals::WEATHER, 1_200_000);
    assert_eq!(intervals::WEATHER_RETRY, 60_000);
    assert_eq!(intervals::CLIPBOARD, 60_000);
    assert_eq!(intervals::AUDIO, 1500);
    assert_eq!(intervals::DOWNLOADS_ACTIVE, 400);
}

#[test]
fn redes_wifi_una_por_nombre_y_la_conectada_primero() {
    use isla_dinamica::services::network::parse_scan;
    let out = "\
 :Casa:40:WPA2\n*:Mi\\:red:55:WPA2\n :Casa:80:WPA2\n :Plaza:90:--\n ::70:WPA2\nrota\n";
    let nets = parse_scan(out, &["Casa".into()]);
    let names: Vec<_> = nets.iter().map(|n| (n.ssid.as_str(), n.signal)).collect();
    assert_eq!(names, [("Mi:red", 55), ("Plaza", 90), ("Casa", 80)]);
    assert!(nets[0].inuse && !nets[1].secure && nets[2].known);
}

#[test]
fn procesos_sumados_por_nombre() {
    // nombre con paréntesis y espacios; utime 30, stime 20, 10 páginas
    let line = "42 (a (b) c) S 1 1 1 0 -1 0 0 0 0 0 30 20 0 0 20 0 1 0 5 999 10 0";
    let parsed = parse_stat(line).unwrap();
    assert_eq!(parsed, ("a (b) c".to_string(), 50, 40960));
    let at = std::time::Instant::now();
    let raw = |secs, ticks: &[(u32, &str, u64)]| Raw {
        at: at + std::time::Duration::from_secs(secs),
        cpu: (0, 0),
        procs: ticks.iter().map(|(p, n, t)| (*p, (n.to_string(), *t, 10))).collect(),
        mem_total: 1,
        mem_free: 1,
        temp: None,
    };
    let a = raw(0, &[(1, "chrome", 100), (2, "chrome", 0), (3, "bash", 5)]);
    let b = raw(2, &[(1, "chrome", 200), (2, "chrome", 60), (3, "bash", 5), (4, "nuevo", 900)]);
    let t = top(&a, &b);
    assert_eq!(t[0], ("chrome".to_string(), 80.0, 20));
    assert_eq!(t.len(), 2, "un proceso recién nacido no tiene con qué compararse");
}

#[test]
fn avisos_del_sistema_sin_repetirse_en_diez_minutos() {
    let mut a = Alerts::default();
    let hog = vec![("ffmpeg".to_string(), 99.0, 1)];
    assert!(a.check(0.0, &hog, 50.0, None).is_empty());
    assert_eq!(a.check(45.0, &hog, 50.0, None).len(), 1);
    assert!(a.check(50.0, &hog, 50.0, None).is_empty());
    assert_eq!(a.check(700.0, &hog, 5.0, Some(95.0)).len(), 3);
    // si deja de acaparar, la cuenta vuelve a empezar
    a.check(1400.0, &[], 50.0, None);
    assert!(a.check(1403.0, &hog, 50.0, None).is_empty());
}

#[test]
fn descargas_terminadas_canceladas_y_detenidas() {
    use isla_dinamica::pages::data::{DownloadRow, DownloadsInfo};
    use isla_dinamica::services::downloads::update;
    let f = |name: &str, size, mtime| DownloadRow {
        name: name.into(),
        path: format!("/d/{name}"),
        size,
        mtime,
        ..Default::default()
    };
    let start = vec![f("a.iso.part", 100, 1000.0), f("b.zip.crdownload", 5, 1000.0)];
    let (one, ev) = update(&DownloadsInfo::default(), start, 1000.0, 1.0);
    assert!(ev.is_empty() && one.active.len() == 2);
    let (two, ev) = update(&one, vec![f("a.iso", 300, 1001.0)], 1001.0, 1.0);
    let kinds: Vec<_> = ev.iter().map(|(k, d)| (*k, d.name.as_str())).collect();
    assert_eq!(kinds, [("done", "a.iso"), ("cancelled", "b.zip")]);
    assert_eq!(two.recent.len(), 1);
    // quieta más de un minuto: detenida, no terminada
    let (three, ev) = update(&one, vec![f("a.iso.part", 100, 1000.0), f("b.zip.crdownload", 25, 1070.0)], 1070.0, 2.0);
    assert!(ev.is_empty());
    assert_eq!((three.stalled.len(), three.active[0].speed), (1, 6.0));
}

#[test]
fn weather_parse_open_meteo() {
    let v = serde_json::json!({
        "current": {"time": "2026-12-20T14:00", "temperature_2m": 21.4, "apparent_temperature": 22.0,
                    "relative_humidity_2m": 70, "weather_code": 3, "is_day": 1, "wind_speed_10m": 8.0,
                    "wind_direction_10m": 90.0, "cloud_cover": 80},
        "hourly": {"time": ["2026-12-20T14:00", "2026-12-20T15:00", "2026-12-20T16:00"],
                   "temperature_2m": [21.0, 20.0, 19.0], "weather_code": [3, 61, 61],
                   "is_day": [1, 1, 0], "precipitation_probability": [10, 60, 80]},
        "daily": {"time": ["2026-12-20", "2026-12-21", "2026-12-22"],
                  "weather_code": [3, 61, 0], "temperature_2m_max": [24.0, 23.0, 25.0],
                  "temperature_2m_min": [15.0, 14.0, 16.0], "precipitation_probability_max": [60, 80, 0],
                  "precipitation_sum": [2.5, 5.0, 0.0], "sunrise": ["2026-12-20T05:58"],
                  "sunset": ["2026-12-20T17:49"], "uv_index_max": [7.0]}
    });
    let d = isla_dinamica::services::weather::parse(&v, 1.0).unwrap();
    assert_eq!(d.temp, 21.4);
    assert_eq!(d.desc, "Nublado");
    assert_eq!(d.hours.len(), 2); // empieza en la hora siguiente
    assert_eq!(d.hours[0].hour, "15:00");
    assert_eq!(d.hours[0].pop, 60);
    let names: Vec<_> = d.days.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["Hoy", "Mañana", "Mar"]); // 22-dic-2026 es martes
    assert_eq!((d.sunrise.as_str(), d.sunset.as_str()), ("05:58", "17:49"));
    assert_eq!(d.rain_mm, Some(2.5));
}

mod tareas_del_dia {
    use isla_dinamica::dev::gitwatch::DayCommit;
    use isla_dinamica::services::daytasks::{fmt_dur, parse_meeting, summary, DayTasks};
    use std::path::PathBuf;

    // mediodía UTC: ninguna zona horaria habitual cambia de fecha en los minutos que se prueban
    const T0: f64 = 1_798_459_200.0;

    fn dir(name: &str) -> PathBuf {
        super::utc(); // todas pasan por aquí antes de usar fechas
        let d = std::env::temp_dir().join(format!("isla-tareas-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// Un tic por segundo durante `secs`; devuelve la hora final.
    fn pasa(d: &mut DayTasks, from: f64, secs: u32) -> f64 {
        for i in 0..=secs {
            d.tick(from + f64::from(i));
        }
        from + f64::from(secs)
    }

    fn total(d: &DayTasks, text: &str) -> f64 {
        d.items.iter().find(|t| t.text == text).unwrap().days.values().sum()
    }

    #[test]
    fn una_sola_en_marcha_y_el_tiempo_se_conserva() {
        let p = dir("una");
        let mut d = DayTasks::load(&p);
        assert!(!d.start("   ", None, T0));
        assert!(d.start(" A ", Some(("isla".into(), "rust".into())), T0));
        let t = pasa(&mut d, T0, 60);
        assert!(d.start("B", None, t));
        let t = pasa(&mut d, t, 30);
        assert_eq!((total(&d, "A"), total(&d, "B")), (60.0, 30.0));
        assert_eq!(d.current().unwrap().text, "B");
        d.pause(t);
        let t = pasa(&mut d, t, 10);
        assert_eq!(total(&d, "B"), 30.0);
        let a = d.items.iter().find(|t| t.text == "A").unwrap().id.clone();
        d.resume(&a, t);
        let t = pasa(&mut d, t, 5);
        assert_eq!(total(&d, "A"), 65.0);
        d.finish(t);
        assert!(d.current().is_none() && !d.running());
        assert!(d.items.iter().find(|t| t.text == "A").unwrap().done_at.is_some());
        d.remove(&a, t);
        assert_eq!(d.items.len(), 1);
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn una_tarea_de_clickup_se_enlaza_una_sola_vez() {
        let p = dir("enlace");
        let mut d = DayTasks::load(&p);
        let url = Some("https://app.clickup.com/t/abc1".to_string());
        assert!(d.start_from("clickup:abc1", url.clone(), "Portada", None, T0));
        let t = pasa(&mut d, T0, 20);
        d.finish(t);
        // cambió de nombre allí y se retoma: misma tarea, mismo tiempo
        assert!(d.start_from("clickup:abc1", url.clone(), "Portada nueva", None, t));
        assert_eq!(d.items.len(), 1);
        assert_eq!((total(&d, "Portada"), d.running()), (20.0, true));
        let d = DayTasks::load(&p);
        assert_eq!((d.items[0].source.as_deref(), &d.items[0].url), (Some("clickup:abc1"), &url));
        // los archivos de antes no traen esos campos
        std::fs::write(p.join("tasks.json"), r#"{"current":null,"tasks":[{"id":"1","text":"vieja"}]}"#).unwrap();
        assert_eq!(DayTasks::load(&p).items[0].source, None);
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn suspender_y_bloquear_no_suman() {
        let p = dir("saltos");
        let mut d = DayTasks::load(&p);
        d.start("A", None, T0);
        let t = pasa(&mut d, T0, 10);
        let t = pasa(&mut d, t + 3600.0, 10); // suspendido una hora
        d.set_locked(true);
        let t = pasa(&mut d, t, 60);
        d.set_locked(false);
        let t = pasa(&mut d, t, 10);
        d.tick(t - 500.0); // el reloj retrocede
        assert_eq!(total(&d, "A"), 30.0);
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn la_duracion_va_al_final_y_en_palabras() {
        let min = |t: &str| parse_meeting(t).map(|(n, s)| (n, (s / 60.0).round() as i64));
        for (text, name, m) in [
            ("Diseño 45 min", "Diseño", 45), ("Daily 1 h 30 min", "Daily", 90), ("Daily 1h30", "Daily", 90), ("Cliente 1,5 h", "Cliente", 90),
            ("Sprint 2 45 min", "Sprint 2", 45), ("Comité de 2 horas", "Comité", 120), ("Retro - 1 hora y 5 minutos", "Retro", 65), ("Uno a uno 20m", "Uno a uno", 20),
        ] {
            assert_eq!(min(text), Some((name.to_string(), m)), "{text}");
        }
        for bad in ["", "Diseño", "45 min", "Diseño 45", "Diseño 0 min", "Diseño 25 h", "Diseño 1 h 75 min", "Diseño 25 h 30 min", "Diseño 45 min tarde", "Diseño -5 min", "Diseño , h"] {
            assert_eq!(min(bad), None, "{bad}");
        }
    }

    #[test]
    fn registrar_corregir_y_sumar_reuniones() {
        let p = dir("reuniones");
        let mut d = DayTasks::load(&p);
        d.start("Login", None, T0);
        let t = pasa(&mut d, T0, 120);
        assert!(d.log_meeting(None, "Diseño", 2700.0, t));
        assert!(d.log_meeting(Some("ev1"), "Daily", 900.0, t));
        assert!(!d.log_meeting(Some("ev1"), "Daily", 900.0, t), "una sola vez");
        assert!(d.logged("ev1") && !d.logged("ev2"));
        assert_eq!(d.totals(t), (120.0, 3600.0));
        assert!(d.running() && d.current().unwrap().text == "Login", "registrar no toca la tarea en marcha");
        let id = d.items.iter().find(|x| x.text == "Daily").unwrap().id.clone();
        d.adjust(&id, 300.0, t);
        assert_eq!(d.totals(t).1, 3900.0);
        for _ in 0..9 {
            d.adjust(&id, -300.0, t);
        }
        assert_eq!(d.totals(t).1, 2700.0 + 60.0, "nunca menos de un minuto");
        let login = d.items[0].id.clone();
        d.adjust(&login, 300.0, t);
        assert_eq!(d.totals(t).0, 120.0, "solo se corrigen reuniones");
        let s = summary(t, &d.items, &[], &[], &[]).unwrap();
        assert!(s.ends_with("\nHoras: 48 min (tareas 2 min, reuniones 46 min)\nTareas\n- [en curso] Login · 2 min\nReuniones\n- Diseño · 45 min\n- Daily · 1 min"), "{s}");
        // sigue ahí al reiniciar y mañana no cuenta
        let mut d = DayTasks::load(&p);
        assert_eq!(d.totals(t).1, 2760.0);
        assert_eq!(d.totals(t + 86_400.0), (0.0, 0.0));
        d.remove(&id, t);
        assert!(!d.logged("ev1"), "borrada se puede volver a registrar");
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn tras_la_reunion_se_vuelve_a_la_tarea_pausada() {
        let p = dir("volver");
        let mut d = DayTasks::load(&p);
        d.hold(T0);
        assert!(d.held().is_none(), "sin tarea no hay a qué volver");
        d.start("Login", None, T0);
        d.hold(T0 + 1.0);
        assert!(!d.running() && d.held().unwrap().text == "Login");
        let login = d.held().unwrap().id.clone();
        // si entre tanto se siguió con ella, se pausó a mano, se empezó otra o se terminó, no se reanuda
        d.resume(&login, T0 + 2.0);
        d.pause(T0 + 3.0);
        assert!(d.held().is_none());
        d.resume(&login, T0 + 4.0);
        d.hold(T0 + 5.0);
        d.start("Otra", None, T0 + 6.0);
        d.pause(T0 + 7.0);
        assert!(d.held().is_none());
        d.resume(&login, T0 + 8.0);
        d.hold(T0 + 9.0);
        d.finish(T0 + 10.0);
        assert!(d.held().is_none());
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn la_medianoche_reparte_el_tiempo() {
        use gtk::glib::DateTime;
        let p = dir("medianoche");
        let mut d = DayTasks::load(&p);
        let noche = DateTime::from_local(2026, 12, 28, 23, 59, 50.0).unwrap().to_unix() as f64;
        d.start("A", None, noche);
        pasa(&mut d, noche, 30);
        let days = &d.items[0].days;
        assert_eq!(days.len(), 2);
        assert_eq!(days["2026-12-28"] + days["2026-12-29"], 30.0);
        assert!((days["2026-12-28"] - 10.0).abs() <= 1.0);
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn se_guarda_en_privado_y_vuelve_en_pausa() {
        use std::os::unix::fs::PermissionsExt;
        let p = dir("disco");
        let mut d = DayTasks::load(&p);
        d.start("A", None, T0);
        pasa(&mut d, T0, 61); // guarda sola cada minuto
        let file = p.join("tasks.json");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        let d = DayTasks::load(&p);
        assert_eq!(d.current().unwrap().text, "A");
        assert!(!d.running());
        assert!(total(&d, "A") >= 59.0);
        // un archivo dañado se aparta, no se pisa
        std::fs::write(&file, "{roto").unwrap();
        assert!(DayTasks::load(&p).items.is_empty());
        assert_eq!(std::fs::read_to_string(p.join("tasks.json.bad")).unwrap(), "{roto");
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn hoy_trae_lo_pendiente_y_lo_viejo_caduca() {
        let p = dir("hoy");
        let mut d = DayTasks::load(&p);
        d.start("pendiente", None, T0);
        d.start("hecha", None, T0 + 1.0);
        d.finish(T0 + 2.0);
        let names = |d: &DayTasks, now: f64| d.today(now).iter().map(|t| t.text.clone()).collect::<Vec<_>>();
        assert_eq!(names(&d, T0 + 3.0), ["hecha", "pendiente"]);
        let luego = T0 + 2.0 * 86_400.0;
        assert_eq!(names(&d, luego), ["pendiente"]);
        d.start("otra", None, T0 + 31.0 * 86_400.0);
        assert!(!d.items.iter().any(|t| t.text == "hecha"));
        assert!(d.items.iter().any(|t| t.text == "pendiente"));
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn resumen_sin_secciones_vacias() {
        assert_eq!(fmt_dur(20.0), "<1 min");
        assert_eq!(fmt_dur(2700.0), "45 min");
        assert_eq!(fmt_dur(4800.0), "1 h 20 min");
        assert_eq!(fmt_dur(7200.0), "2 h");
        let p = dir("resumen");
        let mut d = DayTasks::load(&p);
        assert_eq!(summary(T0, &d.items, &[], &[], &[]), None);
        d.start("Login", Some(("opengym".into(), "fix/login".into())), T0);
        let t = pasa(&mut d, T0, 120);
        d.finish(t);
        d.start("Isla", None, t);
        let t = pasa(&mut d, t, 60);
        let commits = [("isla".to_string(), DayCommit { sha: "a1b2c3d".into(), subject: "Rust: tarea".into() })];
        let pr = |num, title: &str| isla_dinamica::dev::github::Pr {
            id: String::new(), num, title: title.into(), url: String::new(), repo: "o/isla".into(), author: String::new(),
            draft: false, updated: 0, merged: None, review: None, ci: None, head: String::new(),
        };
        let s = summary(t, &d.items, &commits, &[pr(12, "Uno")], &[pr(13, "Dos")]).unwrap();
        let (head, rest) = s.split_once('\n').unwrap();
        assert!(head.starts_with("Resumen · ") && head.contains("2026"), "{head}");
        assert_eq!(
            rest,
            "Horas: 3 min (tareas 3 min)\nTareas\n- [hecha] Login · 2 min (opengym · fix/login)\n- [en curso] Isla · 1 min\n\
             Commits\n- isla: Rust: tarea (a1b2c3d)\nPR\n- fusionada: o/isla #12 Uno\n- abierta: o/isla #13 Dos"
        );
        // al día siguiente, lo que no se tocó no aparece
        assert_eq!(summary(t + 86_400.0, &d.items, &[], &[], &[]), None);
        let _ = std::fs::remove_dir_all(&p);
    }
}

#[test]
fn camara_libre_solo_si_el_kernel_lo_confirma() {
    use isla_dinamica::services::privacy::cameras_idle;
    let class = std::env::temp_dir().join(format!("isla-video-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&class);
    assert!(!cameras_idle(&class), "sin sysfs no se sabe");
    std::fs::create_dir_all(&class).unwrap();
    assert!(cameras_idle(&class), "sin cámaras no hay quien las use");
    let set = |dev: &str, n: &str| {
        let m = class.join(dev).join("device/driver/module");
        std::fs::create_dir_all(&m).unwrap();
        std::fs::write(m.join("refcnt"), n).unwrap();
    };
    set("video0", "0\n");
    assert!(cameras_idle(&class));
    set("video1", "1\n");
    assert!(!cameras_idle(&class));
    std::fs::remove_file(class.join("video1/device/driver/module/refcnt")).unwrap();
    assert!(!cameras_idle(&class), "sin contador hay que mirar los procesos");
    std::fs::remove_dir_all(&class).unwrap();
}

#[test]
fn los_puertos_se_miran_menos_con_la_isla_plegada() {
    use isla_dinamica::dev::servers::scan_due;
    use std::time::Duration;
    let s = Duration::from_secs;
    assert!(scan_due(s(4), true) && !scan_due(s(4), false) && scan_due(s(20), false) && !scan_due(s(1), true));
}

#[test]
fn los_procesos_atados_mueren_con_quien_los_lanzo() {
    use isla_dinamica::services::audiowatch::tied;
    use std::time::{Duration, Instant};
    if !std::path::Path::new("/usr/bin/setpriv").exists() {
        return;
    }
    // el aviso del kernel va por hilo: al acabar el que lo lanzó, el proceso recibe TERM
    let mut child = std::thread::spawn(|| {
        let child = tied(&["sleep", "30"]).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        child
    })
    .join()
    .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(5) {
            child.kill().unwrap();
            panic!("sigue vivo");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
