//! Contratos del lenguaje visual de T4, espejo de `legacy/tests/unit`.

use isla_dinamica::fmt::fmt_secs;
use isla_dinamica::ui::anim::Spring;
use isla_dinamica::ui::bubbles::{bubble_rects, bubble_slots, bubble_tip, Activity};
use isla_dinamica::ui::paint::{card_color, pad_for_edge, ring_color};
use isla_dinamica::ui::pill::{pick_pill, PillState};
use isla_dinamica::ui::style::{ACCENTS, BUB_GAP, BUB_MAX, CSS, BUB, DRAG_MIN, H, W_CARD, W_EXP};
use isla_dinamica::ui::tab::tab_shows;
use isla_dinamica::ui::view::{fit, frame_size};
use isla_dinamica::ui::widgets::{dots_centers, dots_size, resample, resolve_icon};
use std::collections::BTreeSet;

fn set(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|k| k.to_string()).collect()
}

fn acts(keys: &[&str]) -> Vec<Activity> {
    keys.iter().map(|k| Activity::new(k)).collect()
}

#[test]
fn constantes_del_original() {
    assert_eq!((H, BUB), (44, 34));
    assert_eq!(W_EXP, 460);
    assert_eq!(W_CARD, 420);
    assert_eq!(BUB_GAP, 14);
    assert_eq!(BUB_MAX, 3);
    assert_eq!(DRAG_MIN, 8.0);
    assert_eq!(ACCENTS, ["orange", "green", "red", "blue"]);
}

#[test]
fn css_transparente_tipos_y_botones() {
    for needle in [
        "window { background: transparent; }",
        "font-family: \"Inter\", \"Cantarell\", sans-serif;",
        ".c-time { font-weight: 600; font-size: 13px;",
        "button.ctrl { min-width: 36px; min-height: 36px;",
        "button.chip.on { background: #0a84ff; }",
        ".badge.new { background: #0a84ff; color: white;",
        "entry { background: rgba(255,255,255,0.10);",
        ".cmd { font-family: monospace;",
    ] {
        assert!(CSS.contains(needle), "falta en CSS: {needle}");
    }
}

#[test]
fn orden_completo_de_la_pildora() {
    let todo = PillState {
        alert: true,
        card_hold: true,
        hover: true,
        look: true,
        presence_warning: true,
        event: true,
        event_tab: true,
        peek: true,
        tab: true,
        ..Default::default()
    };
    let apagar: [(&str, fn(&mut PillState)); 8] = [
        ("alert", |s| s.alert = false),
        ("card_hold", |s| s.card_hold = false),
        ("expanded", |s| s.hover = false),
        ("look", |s| s.look = false),
        ("presence", |s| s.presence_warning = false),
        ("event", |s| s.event = false),
        ("media", |s| s.peek = false),
        ("tab", |s| s.tab = false),
    ];
    let mut st = todo;
    for (clave, f) in apagar {
        assert_eq!(pick_pill(&st), clave);
        f(&mut st);
    }
    assert_eq!(pick_pill(&st), "idle");
}

#[test]
fn escondida_solo_asoma_lo_importante() {
    let st = PillState {
        tab: true,
        event: true,
        ..Default::default()
    };
    assert_eq!(pick_pill(&st), "tab");
    assert_eq!(pick_pill(&PillState { event_tab: true, ..st.clone() }), "event");
    // con llamada o música la isla sale entera, con sus burbujas
    assert_eq!(pick_pill(&PillState { call: true, event: false, ..st.clone() }), "idle");
    assert_eq!(pick_pill(&PillState { playing: true, event: false, ..st }), "idle");
    assert!(tab_shows(Some("system")) && !tab_shows(Some("otra")) && !tab_shows(None));
}

#[test]
fn tercera_burbuja_muestra_cuantas_quedan() {
    let shown = BTreeSet::new();
    assert_eq!(
        bubble_slots(&acts(&["pomo", "bt"]), &shown, 2, true)
            .iter()
            .map(|a| a.key.as_str())
            .collect::<Vec<_>>(),
        ["pomo", "bt"]
    );
    let slots = bubble_slots(
        &acts(&["pomo", "bt", "rec", "download"]),
        &shown,
        2,
        true,
    );
    assert_eq!(
        slots.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(),
        ["pomo", "bt", "more"]
    );
    let more = slots.last().unwrap();
    assert_eq!(more.count, Some(2));
    assert_eq!(more.page, "tasks");
    assert_eq!(more.label.as_deref(), Some("Tareas en curso"));
    assert_eq!(bubble_tip(more), "Tareas en curso · 2 más");
    assert_eq!(more.progress, None);
    assert_eq!(
        bubble_slots(&acts(&["pomo", "bt", "rec"]), &shown, 2, false).len(),
        2
    );
    let shown_call = set(&["call"]);
    let slots = bubble_slots(
        &acts(&["call", "pomo", "bt", "rec"]),
        &shown_call,
        2,
        true,
    );
    assert_eq!(slots.last().unwrap().count, Some(1));
    assert!(bubble_slots(&[], &shown, 2, true).is_empty());
}

#[test]
fn burbujas_se_alinean_al_final() {
    let (size, gap) = (BUB as f64, BUB_GAP as f64);
    assert_eq!(
        bubble_rects(2, 300.0, 44.0, false, size, gap),
        [(300.0 - 82.0, 5.0), (300.0 - 34.0, 5.0)]
    );
    assert_eq!(
        bubble_rects(1, 60.0, 200.0, true, size, gap),
        [(13.0, 200.0 - 34.0)]
    );
}

#[test]
fn tooltip_de_burbuja() {
    assert_eq!(bubble_tip(&Activity::new("bt")), "");
    let mut bt = Activity::new("bt");
    bt.tip = "BT · 80%".into();
    assert_eq!(bubble_tip(&bt), "BT · 80%");
    let mut pomo = Activity::new("pomo");
    pomo.label = Some("Pomodoro".into());
    pomo.tip = "Enfoque · 12:30".into();
    assert_eq!(bubble_tip(&pomo), "Pomodoro · Enfoque · 12:30");
    pomo.tip.clear();
    assert_eq!(bubble_tip(&pomo), "Pomodoro");
}

#[test]
fn iconos_con_fallback() {
    assert_eq!(
        resolve_icon("timer-symbolic", |n| n == "alarm-symbolic"),
        "alarm-symbolic"
    );
    assert_eq!(
        resolve_icon("emblem-synchronizing-symbolic", |n| n
            == "view-refresh-symbolic"),
        "view-refresh-symbolic"
    );
    assert_eq!(
        resolve_icon("custom-symbolic", |_| false),
        "custom-symbolic"
    );
    assert_eq!(resolve_icon("", |_| true), "");
}

#[test]
fn remuestreo_de_niveles() {
    assert_eq!(resample(&[], 3), [0.0, 0.0, 0.0]);
    assert_eq!(resample(&[0.0, 1.0], 3), [0.0, 0.5, 1.0]);
    assert_eq!(resample(&[0.2, 0.4, 0.6], 3), [0.2, 0.4, 0.6]);
}

#[test]
fn puntos_de_privacidad() {
    assert_eq!(dots_size(0), (1, 8));
    assert_eq!(dots_size(2), (20, 8));
    assert_eq!(dots_size(3), (32, 8));
    assert_eq!(dots_centers(2, 20.0), [4.0, 16.0]);
}

#[test]
fn resorte_se_asienta_y_se_detiene() {
    let mut s = Spring::new(130, H);
    s.kick_to((W_EXP, 120));
    let mut pasos = 0;
    while s.step() {
        pasos += 1;
        assert!(pasos < 500, "el resorte no se asienta");
    }
    assert!((s.cur[0] - W_EXP as f64).abs() < 0.01);
    assert!((s.cur[1] - 120.0).abs() < 0.01);
    assert!(!s.step(), "asentado no debe seguir pidiendo frames");
}

#[test]
fn tamano_de_la_isla_segun_vista() {
    assert_eq!(frame_size("compact", (130, 44), false, 0), (130, 44));
    assert_eq!(frame_size("compact", (130, 44), false, 3), (274, 44));
    assert_eq!(frame_size("compact", (60, 120), true, 2), (60, 216));
    assert_eq!(frame_size("card", (420, 80), false, 3), (420, 80));
    // pestaña con la burbuja de un agente: crece a lo ancho y hasta el alto de la burbuja
    assert_eq!(frame_size("tab", (150, 8), false, 1), (198, 34));
    assert_eq!(frame_size("tab", (8, 150), true, 1), (34, 198));
    assert_eq!(frame_size("tab", (150, 8), false, 0), (150, 8));
    assert_eq!([fit(100, 200, 400), fit(300, 200, 400), fit(900, 200, 400)], [200, 304, 400]);
}

#[test]
fn colores_de_tarjeta_y_anillos() {
    assert_eq!(card_color("teams", None), (0.38, 0.39, 0.85));
    assert_eq!(card_color("Outlook", None), (0.06, 0.47, 0.85));
    assert_eq!(card_color("otra", Some("red")), (1.0, 0.27, 0.23));
    assert_eq!(card_color("otra", None), (0.35, 0.45, 0.95));
    assert_eq!(ring_color(Some("blue")), (0.04, 0.52, 1.0));
    assert_eq!(ring_color(None), (0.6, 0.6, 0.62));
}

#[test]
fn sombra_y_padding_segun_borde() {
    assert_eq!(pad_for_edge("top", false), (12, 0, 12, 0));
    assert_eq!(pad_for_edge("left", false), (0, 12, 0, 12));
    assert_eq!(pad_for_edge("top", true), (16, 0, 16, 24));
    assert_eq!(pad_for_edge("bottom", true), (16, 24, 16, 0));
    assert_eq!(pad_for_edge("left", true), (0, 16, 24, 16));
    assert_eq!(pad_for_edge("right", true), (24, 16, 0, 16));
}

#[test]
fn segundos_en_espanol() {
    assert_eq!(fmt_secs(-5.0), "0:00");
    assert_eq!(fmt_secs(65.2), "1:05");
    assert_eq!(fmt_secs(3661.0), "1:01:01");
}

#[test]
fn pestana_solo_con_agentes_que_tienen_cuota() {
    use isla_dinamica::ui::bubbles::{tab_bubbles, Activity};
    let a = |key: &str, p: Option<f64>| Activity { key: key.into(), progress: p, ..Default::default() };
    let t = tab_bubbles(&[a("media", Some(0.5)), a("agent-claude", Some(0.134)), a("agent-codex", None)]);
    assert_eq!(t.iter().map(|x| (x.key.as_str(), x.badge.as_deref())).collect::<Vec<_>>(), [("agent-claude", Some("13%"))]);
}
