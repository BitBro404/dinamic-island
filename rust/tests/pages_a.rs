//! Contratos puros de las páginas del grupo A (T7). Sin GTK, D-Bus, red ni escritorio.
//!
//! `lib.rs` aún no declara `pages` (el cableo lo hace el host). Por eso el módulo se carga
//! por ruta y los módulos que reutiliza se reexportan en la raíz del crate de pruebas.

pub use isla_dinamica::config;
pub use isla_dinamica::dev;
pub use isla_dinamica::fmt;
pub use isla_dinamica::services;
pub use isla_dinamica::ui;
pub use isla_dinamica::window;

#[path = "../src/pages/mod.rs"]
pub mod pages;

use pages::data::*;
use pages::format::*;
use pages::states::{PowerAction, PowerState};
use pages::{Feature, Page, PageDef, PageHost, Tool, FEATURES, PAGES, TOOLS};
use services::pomodoro::Phase;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;
use ui::bubbles::Activity;

const NOW: f64 = 1_795_532_400.0; // 2026-11-24 15:00 UTC
const LATE: f64 = 1_795_535_880.0; // 2026-11-24 15:58 UTC

fn utc() {
    static INIT: Once = Once::new();
    INIT.call_once(|| std::env::set_var("TZ", "UTC"));
}

fn weather_sample() -> WeatherData {
    WeatherData {
        temp: 18.4,
        desc: "Lluvia ligera".into(),
        kind: "rain".into(),
        max: 24.6,
        min: 12.2,
        feels: 17.6,
        humidity: 78,
        wind: 12.4,
        wind_dir: Some(90.0),
        gusts: Some(30.0),
        clouds: Some(60),
        rain: Some(40),
        rain_mm: Some(1.2),
        uv_max: Some(7.0),
        sunrise: "06:12".into(),
        sunset: "18:03".into(),
        hours: vec![
            WeatherHour {
                hour: "2026-11-24T15:00".into(),
                temp: 19.2,
                pop: 30,
                kind: "rain".into(),
            },
            WeatherHour {
                hour: "2026-11-24T16:00".into(),
                temp: 18.1,
                pop: 10,
                kind: "cloudy".into(),
            },
        ],
        days: vec![WeatherDay {
            name: "mar".into(),
            min: 12.0,
            max: 25.0,
            pop: 40,
            kind: "rain".into(),
        }],
        updated: NOW - 1800.0,
    }
}

fn fx_sample() -> FxInfo {
    FxInfo {
        trm: Some(3461.92),
        prev: Some(3400.0),
        day: "2026-11-21".into(),
        history: vec![("2026-11-20".into(), 3300.0), ("2026-11-21".into(), 3500.0)],
        source: "TRM · Banco de la República".into(),
        updated: NOW - 3600.0,
        error: None,
    }
}

#[test]
fn registro_de_16_paginas_y_29_features() {
    utc();
    let keys: Vec<&str> = PAGES.iter().map(|p| p.key).collect();
    assert_eq!(
        keys,
        [
            "home",
            "more",
            "notifs",
            "network",
            "wifi",
            "bt",
            "usb",
            "power",
            "system",
            "downloads",
            "timer",
            "pomodoro",
            "reminders",
            "tasks",
            "fx",
            "weather",
        ]
    );
    assert_eq!(PAGES.len(), 16);
    let por_clave: Vec<(&str, &str, &[&str])> =
        PAGES.iter().map(|p| (p.key, p.title, p.watch)).collect();
    assert!(por_clave.contains(&("network", "Red", &["netmon"][..])));
    assert!(por_clave.contains(&("pomodoro", "Pomodoro", &[][..])));
    let mut host = PageHost::new();
    assert!(host.open("pomo"));
    assert_eq!(host.current_key(), Some("pomodoro"));
    assert!(PAGES.iter().find(|p| p.key == "wifi").unwrap().has_open);

    let keys: Vec<&str> = FEATURES.iter().map(|f| f.key).collect();
    assert_eq!(
        keys,
        [
            "tab_hide",
            "clock24",
            "audio",
            "privacy",
            "bt_bubble",
            "weather",
            "github",
            "deploys",
            "ms",
            "servers",
            "sysmon",
            "mem_relief",
            "netmon",
            "downloads",
            "reminders",
            "day_tasks",
            "clickup",
            "meetings",
            "fx",
            "git",
            "presence",
            "agents",
            "agent_wait",
            "ports",
            "containers",
            "units",
            "disk",
            "hosts",
            "context",
            "devclip",
            "ci",
            "long_cmd",
            "dnd_auto",
            "bub_more",
        ]
    );
    assert_eq!(FEATURES.len(), 34);
    assert_eq!(FEATURES[1].title, "Hora en formato 24 h");
    assert_eq!(
        FEATURES[1].desc,
        "Apágalo para ver la hora en 12 h (3:58 pm)"
    );
    assert_eq!(FEATURES[12].title, "Red y VPN");
    let tools: Vec<&str> = TOOLS.iter().map(|t| t.page).collect();
    assert_eq!(tools, ["themes", "presence", "projects", "servers", "fx", "reminders", "downloads", "system", "network"]);
    assert!(TOOLS.iter().all(|t: &Tool| t.icon.ends_with("-symbolic")));
    assert!(FEATURES.iter().all(|f: &Feature| !f.desc.is_empty()));
}

#[test]
fn cabecera_y_textos_de_inicio_en_espanol() {
    utc();
    assert_eq!(fecha(NOW), "Martes 24 de noviembre");
    assert_eq!(
        battery_text(87.0, true, Some(80)),
        "87% · cargando · límite 80%"
    );
    assert_eq!(battery_text(12.0, false, None), "12%");
    assert_eq!(wifi_tile_text(true, "Casa", false), "Casa");
    assert_eq!(wifi_tile_text(true, "", true), "Cable");
    assert_eq!(wifi_tile_text(true, "", false), "Sin red");
    assert_eq!(wifi_tile_text(false, "Casa", true), "Apagado");
    assert_eq!(bt_tile_text(true, Some("Auric")), "Auric");
    assert_eq!(bt_tile_text(true, None), "Encendido");
    assert_eq!(bt_tile_text(false, Some("Auric")), "Apagado");
    assert_eq!(saver_tile_text("power-saver"), "Activado");
    assert_eq!(saver_tile_text("performance"), "Rendimiento");
    assert_eq!(saver_tile_text("balanced"), "");
    assert_eq!(charge_tile_text(Some(80)), "Hasta 80%");
    assert_eq!(charge_tile_text(None), "Hasta 100%");
    assert_eq!(volume_text(0.42, false), "42%");
    assert_eq!(volume_text(0.42, true), "—");
    assert_eq!(weather_link_text(None, true), "Cargando clima…");
    assert_eq!(weather_link_text(None, false), "Clima");
    let d = weather_sample();
    assert_eq!(weather_link_text(Some(&d), false), "18° · Lluvia ligera");
    let mut ctx = LiveCtx {
        now: LATE,
        ..Default::default()
    };
    ctx.clock24 = false;
    let host = PageHost::new();
    assert_eq!(host.header_time(&ctx), "3:58 pm");
    ctx.clock24 = true;
    assert_eq!(host.header_time(&ctx), "15:58");
}

#[test]
fn regresion_12h_usa_fmt_hm() {
    utc();
    // Nunca `%I:%M %p`: el oráculo imprime «3:58 pm» sin cero a la izquierda.
    assert_eq!(fmt::hm(LATE, false), "3:58 pm");
    assert_eq!(fmt::hm(LATE, true), "15:58");
    assert_eq!(ago(LATE - 7200.0, LATE, false), "1:58 pm");
    assert_eq!(ago(LATE - 7200.0, LATE, true), "13:58");
    assert_eq!(ago(NOW - 10.0, NOW, false), "ahora");
    assert_eq!(ago(NOW - 120.0, NOW, true), "hace 2 min");
    let info = WeatherInfo {
        data: Some(weather_sample()),
        loading: false,
        error: None,
        ..Default::default()
    };
    assert_eq!(
        weather_status(&info, false),
        "Actualizado a las 2:30 pm · Open-Meteo"
    );
    assert_eq!(
        weather_status(&info, true),
        "Actualizado a las 14:30 · Open-Meteo"
    );
    let loading = WeatherInfo {
        loading: true,
        error: Some("sin red".into()),
        ..Default::default()
    };
    assert_eq!(weather_status(&loading, true), "Actualizando…");
    let error = WeatherInfo {
        error: Some("sin red".into()),
        ..Default::default()
    };
    assert_eq!(weather_status(&error, true), "sin red");
}

#[test]
fn textos_del_temporizador_y_del_pomodoro() {
    assert_eq!(timer_text(None), "—");
    assert_eq!(timer_text(Some(65.0)), "1:05");
    assert_eq!(timer_text(Some(3661.0)), "1:01:01");
    assert_eq!(
        timer_chips(),
        [
            "1 min", "3 min", "5 min", "10 min", "15 min", "25 min", "30 min", "45 min", "60 min",
            "90 min"
        ]
    );
    assert_eq!(
        pomo_phase_text(Phase::Work, false, true),
        "Enfoque · en pausa"
    );
    assert_eq!(pomo_phase_text(Phase::Work, true, true), "Enfoque");
    assert_eq!(pomo_phase_text(Phase::Short, true, true), "Descanso");
    assert_eq!(pomo_phase_text(Phase::Long, false, false), "Descanso largo");
    assert_eq!(pomo_time_text(1500.0), "25:00");
    assert_eq!(
        pomo_config_labels(),
        [
            "Enfoque (min)",
            "Descanso corto (min)",
            "Descanso largo (min)",
            "Descanso largo cada (sesiones)"
        ]
    );
    assert_eq!(POMO_AUTO_LABEL, "Empezar la siguiente fase sola");
}

#[test]
fn textos_de_recordatorios() {
    utc();
    assert_eq!(
        REMINDER_PLACEHOLDER,
        "¿Qué te recuerdo? «llamar a Ana en 20 min»"
    );
    assert_eq!(
        QUICK_CHIPS,
        ["5 min", "15 min", "30 min", "1 h", "2 h", "Mañana"]
    );
    assert_eq!(
        reminder_hint("", None, NOW as i64, true),
        "Escribe la hora en la frase o elige una abajo"
    );
    assert_eq!(
        reminder_hint("sin hora", None, NOW as i64, true),
        "Sin hora: elige una abajo o Enter para dentro de 30 min"
    );
    assert_eq!(
        reminder_hint(
            "llamar a Ana en 20 min",
            Some(NOW as i64 + 1200),
            NOW as i64,
            false
        ),
        "Te aviso en 20 min · 3:20 pm"
    );
    assert_eq!(reminder_empty_hint(), "Primero escribe qué te recuerdo");
    assert_eq!(
        reminder_done_hint("pagar luz", NOW as i64 + 1200, NOW as i64, true),
        "Listo: «pagar luz» en 20 min · 15:20"
    );
    assert_eq!(reminder_header(3), "PENDIENTES · 3");
    assert_eq!(reminder_sub(NOW + 1200.0, NOW, true), "en 20 min · 15:20");
    assert_eq!(REMINDERS_EMPTY, "No tienes recordatorios");
}

#[test]
fn textos_de_dolar_trm() {
    utc();
    let fx = fx_sample();
    assert_eq!(fx_big(fx.trm), "$3.461,92");
    assert_eq!(fx_big(None), "—");
    assert_eq!(fx_change(&fx), "▲ 1,82 % · $61,92");
    assert_eq!(fx_day(&fx.day), "TRM vigente · 21 de noviembre");
    assert_eq!(fx_range(&fx.history), "mín $3.300 · máx $3.500");
    assert_eq!(
        fx_source(&fx, NOW),
        "TRM · Banco de la República · actualizado hace 1 h"
    );
    let sin_red = FxInfo {
        error: Some("sin red".into()),
        ..fx
    };
    assert_eq!(
        fx_source(&sin_red, NOW),
        "TRM · Banco de la República · actualizado hace 1 h · sin conexión ahora"
    );
    let sin_datos = FxInfo {
        trm: None,
        error: None,
        ..Default::default()
    };
    assert_eq!(fx_big(sin_datos.trm), "—");
    assert_eq!(fx_no_data(&sin_datos), "Consultando…");
}

#[test]
fn textos_del_clima() {
    utc();
    let d = weather_sample();
    let tiles = weather_tiles(&d);
    assert_eq!(tiles[0], ("feels", "18°".to_string()));
    assert_eq!(tiles[1], ("humidity", "78%".to_string()));
    assert_eq!(tiles[2], ("wind", "12 km/h E".to_string()));
    assert_eq!(tiles[3], ("clouds", "60%".to_string()));
    assert_eq!(tiles[4], ("rain", "40% · 1.2 mm".to_string()));
    assert_eq!(tiles[5], ("uv", "7 Alto".to_string()));
    assert_eq!(tiles[6], ("sunrise", "06:12".to_string()));
    assert_eq!(tiles[7], ("sunset", "18:03".to_string()));
    assert_eq!(wind_tooltip(&d), "12 km/h E · ráfagas de 30 km/h");
    assert_eq!(weather_hour_label(&d.hours[0].hour), "15 h");
    assert_eq!(weather_pop(d.hours[0].pop), "30%");
    assert_eq!(weather_pop(d.hours[1].pop), " ");
    assert_eq!(weather_range(&d), "Máx 25° · Mín 12°");
    assert_eq!(weather_days_range(&d.days), (12.0, 25.0));
}

#[test]
fn confirmacion_de_segundo_clic_y_reset_al_plegar() {
    let mut p = PowerState::new();
    assert_eq!(p.click("off", 100.0), None);
    assert_eq!(p.hint(), "Vuelve a pulsar para confirmar");
    assert_eq!(p.label("off"), "¿Seguro?");
    assert_eq!(p.label("lock"), "Bloquear");
    assert!(p.waiting());
    assert_eq!(p.click("off", 101.0), Some(PowerAction::Poweroff));
    assert!(!p.waiting());
    assert_eq!(p.label("off"), "Apagar");
    assert_eq!(p.hint(), "");

    assert_eq!(p.click("reboot", 200.0), None);
    p.on_collapse();
    assert!(!p.waiting());
    assert_eq!(p.hint(), "");
    assert_eq!(p.label("reboot"), "Reiniciar");
    assert_eq!(p.click("reboot", 201.0), None);
    assert_eq!(p.click("reboot", 202.0), Some(PowerAction::Reboot));

    assert_eq!(p.click("logout", 300.0), None);
    assert!(!p.expire("logout", 307.9));
    assert!(p.expire("logout", 308.0));
    assert!(!p.expire("logout", 309.0));
    assert_eq!(p.click("lock", 400.0), Some(PowerAction::Lock));
    assert_eq!(p.click("suspend", 401.0), Some(PowerAction::Suspend));
}

#[test]
fn typing_y_waiting_retrasan_el_cierre() {
    let mut host = PageHost::new();
    assert!(host.open("wifi"));
    assert_eq!(
        host.close_delay(10.0),
        window::leave_delay(10.0, false, false, "wifi")
    );
    assert_eq!(host.close_delay(10.0), 3000);
    {
        let wifi = host
            .current_mut()
            .unwrap()
            .as_any_mut()
            .downcast_mut::<pages::WifiState>()
            .unwrap();
        wifi.need_password("Casa");
    }
    assert!(host.typing());
    assert_eq!(
        host.close_delay(10.0),
        window::leave_delay(10.0, false, true, "wifi")
    );
    assert_eq!(host.close_delay(10.0), 8000);
    host.collapse();
    assert!(!host.typing());
    let wifi = host
        .cached("wifi")
        .unwrap()
        .as_any()
        .downcast_ref::<pages::WifiState>()
        .unwrap();
    assert_eq!(wifi.password_net(), None);

    assert!(host.open("weather"));
    host.current_mut()
        .unwrap()
        .as_any_mut()
        .downcast_mut::<pages::WeatherState>()
        .unwrap()
        .focus_city();
    assert!(host.typing());
    assert_eq!(host.close_delay(10.0), 8000);
    host.collapse();
    assert!(!host.typing());

    assert!(host.open("power"));
    host.current_mut()
        .unwrap()
        .as_any_mut()
        .downcast_mut::<PowerState>()
        .unwrap()
        .click("off", 1.0);
    assert!(host.waiting());
    assert_eq!(
        host.close_delay(10.0),
        window::leave_delay(10.0, true, false, "power")
    );
    assert_eq!(host.close_delay(10.0), 8000);
    host.collapse();
    assert!(!host.waiting());
    // Sin página abierta la ventana usa la píldora (`home`): 1000 ms.
    assert_eq!(host.close_delay(10.0), 1000);
}

static BUILDS: AtomicUsize = AtomicUsize::new(0);
fn build_contado() -> Box<dyn Page> {
    BUILDS.fetch_add(1, Ordering::SeqCst);
    Box::new(pages::HomeState::default())
}
static CUSTOM: &[PageDef] = &[PageDef {
    key: "home",
    title: "Inicio",
    watch: &[],
    has_open: false,
    build: build_contado,
}];

#[test]
fn las_paginas_no_se_construyen_hasta_abrirlas() {
    let real = PageHost::new();
    assert_eq!(real.built_count(), 0);
    assert_eq!(real.build_count(), 0);
    assert_eq!(real.current_key(), None);

    BUILDS.store(0, Ordering::SeqCst);
    let mut host = PageHost::with_defs(CUSTOM);
    assert_eq!(BUILDS.load(Ordering::SeqCst), 0);
    assert_eq!(host.built_count(), 0);
    assert!(host.open("home"));
    assert_eq!(BUILDS.load(Ordering::SeqCst), 1);
    assert_eq!(host.built_count(), 1);
    assert_eq!(host.current_key(), Some("home"));
    host.open("home");
    assert_eq!(BUILDS.load(Ordering::SeqCst), 1);
    host.collapse();
    assert_eq!(host.current_key(), None);
    assert_eq!(host.built_count(), 1);
    host.open("home");
    assert_eq!(BUILDS.load(Ordering::SeqCst), 1);
    assert!(!host.open("inexistente"));
    assert_eq!(BUILDS.load(Ordering::SeqCst), 1);
}

#[test]
fn textos_de_red_wifi_bluetooth_usb_y_notificaciones() {
    utc();
    let net = NetInfo {
        down: 1024.0,
        up: 500.0,
        iface: "wlp2s0".into(),
        ip: "192.168.1.10".into(),
        vpns: vec!["Tailscale".into()],
        online: Some(true),
        wifi_active: "Casa".into(),
        down_series: vec![1024.0],
        ..Default::default()
    };
    assert_eq!(net_rows(&net)[0], ("Internet", "Conectado".to_string()));
    assert_eq!(
        net_rows(&net)[1],
        ("Conexión", "Wi-Fi Casa · wlp2s0".to_string())
    );
    assert_eq!(net_rows(&net)[2], ("IP local", "192.168.1.10".to_string()));
    assert_eq!(net_rows(&net)[3], ("VPN", "Tailscale".to_string()));
    assert_eq!(rate_or_dash(&net.down_series, net.down), "1 KB/s");
    assert_eq!(rate_or_dash(&[], 0.0), "—");
    let sin_red = NetInfo {
        online: None,
        ..Default::default()
    };
    assert_eq!(net_rows(&sin_red)[0], ("Internet", "…".to_string()));
    assert_eq!(net_rows(&sin_red)[1], ("Conexión", "ninguna".to_string()));
    assert_eq!(net_rows(&sin_red)[3], ("VPN", "Sin VPN".to_string()));

    let wifi = WifiInfo {
        enabled: true,
        active: "Casa".into(),
        ..Default::default()
    };
    assert_eq!(wifi_status(&wifi), "Conectado a Casa");
    assert_eq!(
        wifi_status(&WifiInfo {
            wired: true,
            ..WifiInfo::default()
        }),
        "Conectado por cable"
    );
    assert_eq!(wifi_status(&WifiInfo::default()), "Wi-Fi desactivado");
    assert_eq!(
        wifi_status(&WifiInfo {
            busy: "Otra".into(),
            ..WifiInfo::default()
        }),
        "Conectando a Otra…"
    );
    assert_eq!(
        wifi_status(&WifiInfo {
            error: "No se pudo conectar".into(),
            ..WifiInfo::default()
        }),
        "No se pudo conectar"
    );
    let n = WifiNet {
        ssid: "Casa".into(),
        signal: 80,
        inuse: true,
        secure: true,
        known: true,
    };
    assert_eq!(wifi_quality(n.signal), "excellent");
    assert_eq!(wifi_quality(60), "good");
    assert_eq!(wifi_quality(30), "ok");
    assert_eq!(wifi_quality(10), "weak");
    assert_eq!(wifi_net_sub(&n), "Conectada");
    assert_eq!(
        wifi_net_sub(&WifiNet {
            inuse: false,
            ..n.clone()
        }),
        "Guardada"
    );
    assert_eq!(
        wifi_net_sub(&WifiNet {
            inuse: false,
            known: false,
            ..n.clone()
        }),
        "Protegida"
    );
    assert_eq!(
        wifi_net_sub(&WifiNet {
            inuse: false,
            known: false,
            secure: false,
            ..n
        }),
        "Abierta"
    );
    assert_eq!(WIFI_SEARCHING, "Buscando redes…");
    assert_eq!(WIFI_NOT_FOUND, "No se encontraron redes");

    let d = BtDevice {
        name: "Auric".into(),
        connected: true,
        battery: Some(85),
        ..Default::default()
    };
    assert_eq!(bt_device_sub(&d, false), "Conectado · 85%");
    assert_eq!(bt_device_sub(&d, true), "Conectando…");
    assert_eq!(
        bt_device_sub(
            &BtDevice {
                connected: false,
                ..d
            },
            false
        ),
        "Desconectado · clic para conectar"
    );
    assert_eq!(BT_NO_ADAPTER, "No hay adaptador Bluetooth");
    assert_eq!(BT_OFF, "Bluetooth desactivado");
    assert_eq!(BT_NONE, "No hay dispositivos vinculados");
    assert_eq!(usb_row_text(true), "Montado · clic para abrir");
    assert_eq!(usb_row_text(false), "Clic para montar y abrir");
    assert_eq!(USB_EMPTY, "No hay medios extraíbles conectados");
    assert_eq!(
        notif_sub("Chrome", NOW - 120.0, "Hola", NOW, true),
        "Chrome · hace 2 min — Hola"
    );
    assert_eq!(
        notif_sub("Chrome", NOW - 10.0, "", NOW, true),
        "Chrome · ahora"
    );
    assert_eq!(NOTIFS_EMPTY, "No hay notificaciones");
}

#[test]
fn textos_de_sistema_y_descargas_y_acciones_seguras() {
    utc();
    let sys = SysInfo {
        cpu_series: vec![42.6],
        ncpu: 8,
        mem_used: 2 * 1024_u64.pow(3),
        mem_total: 4 * 1024_u64.pow(3),
        temp_series: vec![],
        top: vec![("chrome".into(), 55.0, 1024_u64.pow(3))],
        ..Default::default()
    };
    assert_eq!(system_cpu(&sys), ("43%".into(), "8 núcleos".into()));
    assert_eq!(system_ram(&sys), ("50%".into(), "2.0 GB de 4.0 GB".into()));
    assert_eq!(system_temp(&sys), ("—".into(), "Sin sensor".into()));
    let caliente = SysInfo {
        temp_series: vec![92.0],
        ..sys
    };
    assert_eq!(system_temp(&caliente), ("92°".into(), "CPU".into()));
    assert_eq!(
        system_top_row(&caliente.top[0]),
        ("chrome".into(), "1.0 GB".into(), "55%".into())
    );
    assert_eq!(SYSTEM_SECTION, "LO QUE MÁS CONSUME");

    let bajando = DownloadRow {
        size: 2048,
        speed: 1024.0,
        ..Default::default()
    };
    assert_eq!(download_active_sub(&bajando), "2.0 KB · 1.0 KB/s");
    assert_eq!(
        download_active_sub(&DownloadRow {
            speed: 0.0,
            ..bajando
        }),
        "2.0 KB"
    );
    assert_eq!(
        download_stalled_sub(
            &DownloadRow {
                size: 500,
                mtime: NOW - 7200.0,
                ..Default::default()
            },
            NOW
        ),
        "500 B · sin avanzar desde hace 2 h"
    );
    assert_eq!(
        download_recent_sub(
            &DownloadRow {
                size: 1024 * 1024,
                mtime: NOW - 10.0,
                ..Default::default()
            },
            NOW
        ),
        "1.0 MB · ahora"
    );
    assert_eq!(download_header(2), "EN CURSO · 2");
    assert_eq!(DOWNLOADS_EMPTY, "La carpeta de descargas está vacía");
    assert_eq!(
        download_action("informe.PDF"),
        OpenAction::OpenFile("informe.PDF".into())
    );
    assert_eq!(
        download_action("virus.exe"),
        OpenAction::ShowFolder("virus.exe".into())
    );
    // La contraseña nunca va en argv: se envía por stdin.
    let (argv, stdin) = services::network::wifi_connect_command(
        &services::network::Net {
            ssid: "Casa",
            secure: true,
        },
        Some("secreto"),
        &[],
    );
    assert!(argv.iter().all(|a| a != "secreto"));
    assert_eq!(stdin, "secreto\n");
}

#[test]
fn tareas_en_curso_y_burbuja_mas() {
    let acts = vec![
        Activity {
            key: "music".into(),
            label: Some("Canción".into()),
            icon: None,
            page: "home".into(),
            tip: "Canción · Artista".into(),
            ..Default::default()
        },
        Activity {
            key: "bt".into(),
            tip: "Auric · 80%".into(),
            page: "bt".into(),
            icon: Some("bluetooth-symbolic".into()),
            ..Default::default()
        },
    ];
    let rows = task_rows(&acts);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].key, "music");
    assert_eq!(rows[0].icon, "audio-x-generic-symbolic");
    assert_eq!(rows[0].title, "Canción");
    assert_eq!(rows[0].sub, "Canción · Artista");
    assert_eq!(rows[1].title, "Auric");
    assert_eq!(rows[1].page, "bt");
    assert!(task_rows(&[]).is_empty());
    assert_eq!(TASKS_EMPTY, "No hay tareas en curso");

    let mut host = PageHost::new();
    assert!(host.open("tasks"));
    let ctx = LiveCtx {
        tasks: acts.clone(),
        ..Default::default()
    };
    host.live(&ctx);
    assert_eq!(
        host.current()
            .unwrap()
            .as_any()
            .downcast_ref::<pages::TasksState>()
            .unwrap()
            .rows
            .len(),
        2
    );
    let ctx2 = LiveCtx {
        tasks: acts,
        ..Default::default()
    };
    host.live(&ctx2);
    assert_eq!(
        host.current()
            .unwrap()
            .as_any()
            .downcast_ref::<pages::TasksState>()
            .unwrap()
            .rebuilds,
        1
    );
}

#[test]
fn barra_de_temperatura() {
    use isla_dinamica::panel::pages::bar_span;
    assert_eq!(bar_span(20.0, 30.0, 20.0, 30.0), (0.0, 1.0));
    let (a, b) = bar_span(24.0, 26.0, 20.0, 30.0);
    assert!((a - 0.4).abs() < 1e-9 && (b - 0.6).abs() < 1e-9);
    // un día sin variación aún se ve
    let (a, b) = bar_span(25.0, 25.0, 25.0, 25.0);
    assert!(b > a);
}
