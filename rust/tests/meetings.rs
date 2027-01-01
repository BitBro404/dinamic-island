//! Reuniones de Google Calendar: lectura, enlaces y cuándo avisar, con eventos inventados.

use isla_dinamica::services::claude_read::{parse, Error, Source};
use isla_dinamica::services::meetings::*;
use serde_json::{json, Value};

/// 2027-01-04 09:00 en Bogotá.
const T0: i64 = 1_799_071_200;

fn event(id: &str, extra: Value) -> Value {
    let mut e = json!({"id": id, "summary": id, "status": "confirmed", "eventType": "DEFAULT",
        "start": {"dateTime": "2027-01-04T09:00:00-05:00"}, "end": {"dateTime": "2027-01-04T09:30:00-05:00"}});
    e.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    e
}

fn read(events: Vec<Value>) -> Vec<Meeting> {
    Meetings::read(&json!({"timeZone": "America/Bogota", "events": events})).unwrap().items
}

fn meeting(id: &str, start: i64) -> Meeting {
    Meeting { id: id.into(), title: id.into(), start, end: start + 1800, ..Default::default() }
}

#[test]
fn lee_todos_los_eventos_menos_cancelados_y_rechazados() {
    let me = |r: &str| json!({"attendees": [{"email": "otra@example.com", "responseStatus": "declined"}, {"self": true, "responseStatus": r}]});
    let got = read(vec![
        event("tarde", json!({"start": {"dateTime": "2027-01-04T15:00:00Z"}, "end": {"dateTime": "2027-01-04T16:00:00Z"}})),
        event("daily", me("accepted")),
        event("sin responder", me("needsAction")),
        event("rechazada", me("declined")),
        event("cancelada", json!({"status": "cancelled"})),
        event("festivo", json!({"eventType": "BIRTHDAY", "start": {"date": "2027-01-04"}, "end": {"date": "2027-01-06"}})),
        event("concentración", json!({"eventType": "FOCUS_TIME"})),
        event("privada", json!({"summary": null})),
    ]);
    let seen: Vec<_> = got.iter().map(|m| (m.title.as_str(), m.start)).collect();
    assert_eq!(seen[1..], [("daily", T0), ("sin responder", T0), ("concentración", T0), ("Evento", T0), ("tarde", T0 + 3600)]);
    assert_eq!(got[1].end, T0 + 1800);
    // los de todo el día van primero y duran hasta la medianoche local del último
    assert_eq!((seen[0].0, got[0].all_day, got[1].all_day, got[0].end - got[0].start), ("festivo", true, false, 2 * 86_400));
    assert_eq!(isla_dinamica::services::daytasks::midnight(got[0].start as f64), got[0].start);
}

#[test]
fn un_dia_sin_eventos_no_es_un_fallo_y_un_fallo_no_es_un_dia_sin_eventos() {
    let answer = |text: &str, e: bool| json!({"message": {"content": [{"type": "tool_result", "content": text, "is_error": e}]}}).to_string();
    // Google omite «events» cuando no hay ninguno
    assert_eq!(parse::<Meetings>(&answer(r#"{"accessRole":"owner","timeZone":"America/Bogota"}"#, false)), Ok(Meetings::default()));
    assert!(matches!(parse::<Meetings>(&answer("{}", false)), Err(Error::Failed(m)) if m.contains("Google Calendar")));
    assert!(matches!(parse::<Meetings>(&answer("sin permiso", true)), Err(Error::Failed(_))));
    assert!(Error::NoConnector.text("Google Calendar").contains("Google Calendar"));
}

#[test]
fn solo_enlaces_de_videollamadas_conocidas() {
    let url = |x: Value| read(vec![event("a", x)])[0].url.clone();
    let meet = "https://meet.google.com/abc-defg-hij";
    assert_eq!(url(json!({"conferenceData": {"videoEntryPoint": {"uri": meet}}})).as_deref(), Some(meet));
    assert_eq!(url(json!({"conferenceUrl": meet})).as_deref(), Some(meet));
    assert_eq!(url(json!({"location": "Sala 2, https://empresa.zoom.us/j/123?pwd=x"})).as_deref(), Some("https://empresa.zoom.us/j/123?pwd=x"));
    let teams = r#"Ayuda: https://teams.microsoft.com/meetingOptions <a href="https://teams.microsoft.com/l/meetup-join/19%3a/0?context=a&amp;b=1">Unirse</a>"#;
    assert_eq!(url(json!({"description": teams})).as_deref(), Some("https://teams.microsoft.com/l/meetup-join/19%3a/0?context=a&b=1"));
    for bad in [
        "http://meet.google.com/abc", "https://meet.google.com", "https://meet.google.com.malo.example/abc", "https://meet.google.com@malo.example/abc",
        "https://malozoom.us/j/1", "https://zoom.us/download", "https://malo.example/?u=https://meet.google.com", "javascript:alert(1)",
    ] {
        assert_eq!(url(json!({"conferenceUrl": bad, "location": bad})), None, "{bad}");
    }
}

#[test]
fn la_burbuja_va_de_15_min_antes_a_5_despues() {
    let l = Meetings { items: vec![meeting("a", T0), meeting("b", T0 + 1200)] };
    let at = |d: i64| l.near((T0 + d) as f64).map(|m| m.id.as_str());
    assert_eq!((at(-901), at(-900), at(0), at(299)), (None, Some("a"), Some("a"), Some("a")));
    assert_eq!(at(300), Some("b"));
    assert_eq!(l.near(T0 as f64 + 1500.0), None);
}

#[test]
fn los_de_todo_el_dia_ni_cuentan_ni_avisan() {
    let l = Meetings { items: vec![Meeting { all_day: true, ..meeting("a", T0) }, meeting("b", T0 + 60)] };
    assert_eq!(l.near(T0 as f64).map(|m| m.id.as_str()), Some("b"));
    assert_eq!(l.due(T0 as f64, &mut Vec::new()).len(), 1);
}

#[test]
fn hoy_incluye_lo_que_ya_termino() {
    let day = |id: &str, from: i64, days: i64| Meeting { all_day: true, end: T0 + (from + days) * 86_400, ..meeting(id, T0 + from * 86_400) };
    let l = Meetings { items: vec![day("viaje", -1, 3), day("mañana", 1, 1), meeting("pasada", T0 - 7200), meeting("ahora", T0 - 600), meeting("luego", T0 + 600)] };
    let ids: Vec<_> = l.today(T0 as f64).map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["viaje", "pasada", "ahora", "luego"]);
}

#[test]
fn de_una_reunion_solo_cuenta_lo_de_hoy() {
    let night = isla_dinamica::services::daytasks::midnight(T0 as f64);
    let m = Meeting { end: night + 1800, ..meeting("a", night - 1800) };
    assert_eq!(m.secs_today(T0 as f64), 1800.0);
    assert_eq!(meeting("b", T0).secs_today(T0 as f64 + 7200.0), 1800.0);
}

#[test]
fn avisa_una_vez_dos_minutos_antes() {
    let mut l = Meetings { items: vec![meeting("a", T0)] };
    let mut told = Vec::new();
    let t = T0 as f64;
    assert!(l.due(t - 121.0, &mut told).is_empty());
    assert_eq!(l.due(t - 120.0, &mut told).len(), 1);
    assert!(l.due(t - 60.0, &mut told).is_empty());
    // si la mueven, avisa otra vez
    l.items[0].start += 3600;
    assert_eq!(l.due(t + 3500.0, &mut told).len(), 1);
    // al volver de una suspensión larga ya no viene a cuento
    assert!(l.due(t + 9000.0, &mut Vec::new()).is_empty());
}

#[test]
fn la_cuenta_atras_se_dice_en_palabras() {
    let t = T0 as f64;
    assert_eq!(when(T0, t - 721.0), "en 13 min");
    assert_eq!(when(T0, t - 60.0), "en 1 min");
    assert_eq!(when(T0, t - 0.5), "en 1 min");
    assert_eq!(when(T0, t + 30.0), "empieza ahora");
    assert_eq!(when(T0, t + 130.0), "empezó hace 2 min");
}

#[test]
fn la_consulta_pide_hoy_y_manana_sin_zona() {
    let p = Meetings::prompt();
    assert!(p.contains("T00:00:00\"") && !p.contains("00Z"), "{p}");
}

#[test]
fn la_burbuja_cuenta_y_se_puede_apagar() {
    use isla_dinamica::pages::data::{DayInfo, MeetingsInfo};
    use isla_dinamica::{core::CoreState, ui::bubbles::activities};
    let mut core = CoreState::new();
    core.services.tools.day = DayInfo { meetings: Some(MeetingsInfo { near: Some(Meeting { title: "Daily".into(), ..meeting("a", T0) }), ..Default::default() }), ..Default::default() };
    let now = T0 as f64 - 450.0;
    assert!(activities(&core, now, None).is_empty(), "apagada de fábrica");
    core.feature("meetings", true);
    let a = &activities(&core, now, None)[0];
    assert_eq!((a.label.as_deref(), a.page.as_str(), a.tip.as_str(), a.progress), (Some("Evento"), "day", "Daily · en 8 min", Some(0.5)));
}

#[test]
fn al_terminar_una_videollamada_se_dice_una_vez() {
    let call = Meeting { url: Some("https://meet.google.com/a".into()), ..meeting("a", T0) };
    let items = [call.clone(), meeting("sin enlace", T0), Meeting { all_day: true, ..call }];
    let (end, mut told) = (T0 as f64 + 1800.0, Vec::new());
    assert!(ended(&items, end - 1.0, &mut told).is_empty());
    assert_eq!(ended(&items, end, &mut told).iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a"]);
    assert!(ended(&items, end + 1.0, &mut told).is_empty());
    assert!(ended(&items, end + 300.0, &mut Vec::new()).is_empty(), "tarde ya no viene a cuento");
}
