//! Agentes: detección por procesos, tokens, cuota, aviso al 80 % y quién espera. Sin red.

use isla_dinamica::services::agents::*;
use serde_json::json;
use std::collections::HashMap;

fn argv(s: &[&str]) -> Vec<String> {
    s.iter().map(|x| x.to_string()).collect()
}

#[test]
fn detecta_agentes_por_su_orden() {
    assert_eq!(agent_of(&argv(&["/usr/bin/claude", "--resume"])), Some("claude"));
    assert_eq!(agent_of(&argv(&["node", "/x/bin/codex.js"])), Some("codex"));
    assert_eq!(agent_of(&argv(&["/opt/code/code", "--type=renderer"])), None);
    assert_eq!(agent_of(&argv(&["claude", "-p", "/usage"])), None);
    // la consulta de ClickUp de la propia isla
    assert_eq!(agent_of(&argv(&["claude", "-p", "--allowedTools", isla_dinamica::services::clickup::TOOL])), None);
    assert_eq!(agent_of(&argv(&["bash"])), None);
}

#[test]
fn tokens_legibles() {
    assert_eq!(fmt_tokens(950), "950");
    assert_eq!(fmt_tokens(12_300), "12 k");
    assert_eq!(fmt_tokens(1_250_000), "1,2 M");
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64()
}

fn iso(ts: f64) -> String {
    gtk::glib::DateTime::from_unix_utc(ts as i64).unwrap().format("%Y-%m-%dT%H:%M:%SZ").unwrap().to_string()
}

#[test]
fn claude_cuenta_cada_mensaje_una_vez_e_incremental() {
    let dir = std::env::temp_dir().join(format!("isla-agents-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("p")).unwrap();
    let t = iso(now() - 60.0);
    let msg = |id: &str| {
        json!({"type": "assistant", "timestamp": t, "message": {"id": id, "model": "opus",
            "usage": {"input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 100}}})
        .to_string()
    };
    let file = dir.join("p/s.jsonl");
    std::fs::write(&file, format!("{}\n{}\n{{\"type\":\"user\"}}\n", msg("a"), msg("a"))).unwrap();
    let mut r = Reader::new(dir.clone(), Kind::Claude);
    let u = r.today(now()).unwrap();
    assert_eq!((u.tokens, u.input, u.output, u.cache), (115, 10, 5, 100));
    assert_eq!(u.model.as_deref(), Some("opus"));
    assert_eq!((u.week, u.month), (115, 115));
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
    writeln!(f, "{}", msg("b")).unwrap();
    write!(f, "{}", msg("c")).unwrap(); // a medio escribir: no cuenta todavía
    assert_eq!(r.today(now()).unwrap().tokens, 230);
    assert!(Reader::new(dir.join("no"), Kind::Claude).today(now()).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cuotas_de_claude_codex_y_openrouter() {
    let c = parse_claude(&json!({"five_hour": {"utilization": 42, "resets_at": "2026-12-20T20:00:00Z"},
                                 "seven_day_opus": {"utilization": 10}}));
    assert_eq!(c.len(), 2);
    assert_eq!((c[0].used_percent, c[0].window_minutes), (42.0, 300));
    assert!(c[0].resets_at.is_some());
    assert_eq!(c[1].name.as_deref(), Some("Semanal Opus"));
    let x = parse_codex(&json!({"rate_limit": {"primary_window": {"used_percent": 81, "limit_window_seconds": 18000, "reset_at": 9e9}}}));
    assert_eq!((x[0].used_percent, x[0].window_minutes), (81.0, 300));
    let o = parse_openrouter(&json!({"data": {"free_model_daily_requests": {"used": 5, "limit": 50}, "limit": 10, "usage": 2.5}}), 0.0);
    assert_eq!(o[0].detail.as_deref(), Some("5 de 50 peticiones gratis"));
    assert_eq!(o[1].used_percent, 25.0);
    assert_eq!(openrouter_key("x\nexport OPENROUTER_API_KEY=\"sk-or-1\"\n").as_deref(), Some("sk-or-1"));
}

#[test]
fn queda_por_dia_y_ventanas_caducadas() {
    let l = Limit { used_percent: 40.0, window_minutes: 10080, resets_at: Some(4.0 * 86400.0 - 10.0), ..Default::default() };
    let (left, exp, per_day, days) = remaining(&l, 0.0);
    assert_eq!((left, exp, days), (60.0, false, Some(4)));
    assert_eq!(per_day, Some(15.0));
    assert!(remaining(&l, 5.0 * 86400.0).1);
}

#[test]
fn aviso_al_80_una_vez_por_ventana() {
    let mut d = AgentsData::default();
    let lim = |pct: f64, reset: f64| Limit { used_percent: pct, window_minutes: 300, resets_at: Some(reset), ..Default::default() };
    d.claude_limits = vec![lim(70.0, 1000.0), Limit { window_minutes: 10080, used_percent: 99.0, ..Default::default() }];
    let mut warned = HashMap::new();
    assert!(due_warnings(&d, &mut warned, 0.0).is_empty()); // la semanal no es sesión
    d.claude_limits[0] = lim(85.0, 1000.0);
    assert_eq!(due_warnings(&d, &mut warned, 0.0).len(), 1);
    assert!(due_warnings(&d, &mut warned, 0.0).is_empty());
    d.claude_limits[0] = lim(90.0, 1000.0 + 18000.0); // ventana nueva
    assert_eq!(due_warnings(&d, &mut warned, 0.0)[0].0, "claude");
}

#[test]
fn espera_al_terminar_y_al_preguntar() {
    let s = |state: &str| vec![("claude-1".to_string(), "claude", state.to_string(), "isla".to_string(), Some(1))];
    let mut w = Wait::default();
    assert!(w.step(s("idle"), 0.0).is_empty()); // ya estaba quieta: no terminó ahora
    assert!(w.step(s("busy"), 1.0).is_empty());
    let n = w.step(s("idle"), 2.0);
    assert_eq!((n.len(), n[0].ask), (1, false));
    w.seen();
    assert!(w.waiting.is_empty());
    let n = w.step(s("waiting"), 3.0);
    assert!(n[0].ask);
    w.seen();
    assert_eq!(w.waiting.len(), 1); // una pregunta sigue hasta responderla
    w.step(s("busy"), 4.0);
    assert!(w.waiting.is_empty());
    w.step(s("idle"), 5.0);
    assert_eq!(w.step(vec![], 6.0).len(), 0);
    assert!(w.waiting.is_empty()); // la sesión se cerró
}

#[test]
fn textos_de_la_pagina() {
    let u = Usage { input: 15_000, output: 286_000, cache: 146_000_000, model: Some("opus".into()), ..Default::default() };
    assert_eq!(usage_sub(&u), "enviado 15 k · respuesta 286 k · caché 146,0 M · opus");
    let l = Limit { used_percent: 40.0, window_minutes: 300, detail: Some("x".into()), ..Default::default() };
    assert_eq!(quota_lines(&l, 0.0, true), ("Sesión de 5 h".into(), Some("x".into()), Some(40.0)));
    let now = 1_800_000_000.0;
    let l = Limit { used_percent: 40.0, window_minutes: 300, resets_at: Some(now + 7800.0), ..Default::default() };
    let sub = quota_lines(&l, now, true).1.unwrap();
    assert!(sub.starts_with("Se reinicia ") && sub.ends_with(", en 2 h 10 min"), "{sub}");
    let l = Limit { window_minutes: 10080, resets_at: Some(now + 2.0 * 86400.0 - 1.0), ..l };
    let (t, sub, _) = quota_lines(&l, now, true);
    assert_eq!(t, "Semanal");
    assert!(sub.unwrap().ends_with("\nPara que te alcance: hasta 30 % al día"));
    let (_, sub, used) = quota_lines(&l, now + 3.0 * 86400.0, true);
    assert!(used.is_none() && sub.unwrap().starts_with("Se reinició "));
    assert_eq!(ago_text(0.0, 7200.0), "hace 2 h");
}

#[test]
fn cuota_de_la_app_de_escritorio() {
    let dir = std::env::temp_dir().join(format!("isla-desktop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("plan-usage-history.json");
    let t = 1_800_000_000.0;
    let body = json!({"version": 2, "samples": [
        {"t": (t - 900.0) as i64 * 1000, "org": "o", "u": {"fh": 6, "sd": 1}},
        {"t": t as i64 * 1000, "org": "o", "u": {"fh": 13, "sd": 2}}
    ]});
    std::fs::write(&f, body.to_string()).unwrap();
    let (l, at) = claude_desktop(&f, t + 60.0);
    assert_eq!(at, Some(t));
    assert_eq!(session_limit(&l, t + 60.0).map(|l| (l.used_percent, l.window_minutes)), Some((13.0, 300)));
    // muestra de hace más de 5 h: la sesión ya no vale, la semanal sí
    let (l, _) = claude_desktop(&f, t + 6.0 * 3600.0);
    assert_eq!(l.iter().map(|l| l.window_minutes).collect::<Vec<_>>(), [10080]);
    assert_eq!(claude_desktop(&dir.join("no"), t), (Vec::new(), None));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn las_consultas_de_la_isla_no_son_sesiones_tuyas() {
    let d = std::env::temp_dir().join(format!("isla-sesiones-{}", std::process::id()));
    let (root, proc) = (d.join("sessions"), d.join("proc"));
    std::fs::create_dir_all(&root).unwrap();
    for (pid, args) in [(11, "claude\0--resume\0".to_string()), (12, format!("claude\0-p\0{}\0", isla_dinamica::services::clickup::TOOL)), (13, format!("claude\0-p\0{}\0", isla_dinamica::services::meetings::TOOL))] {
        std::fs::create_dir_all(proc.join(pid.to_string())).unwrap();
        std::fs::write(proc.join(format!("{pid}/cmdline")), args).unwrap();
        std::fs::write(root.join(format!("{pid}.json")), format!(r#"{{"pid":{pid},"status":"busy","cwd":"/x/web"}}"#)).unwrap();
    }
    let ids: Vec<String> = isla_dinamica::services::agents::claude_sessions(&root, &proc).into_iter().map(|s| s.0).collect();
    assert_eq!(ids, ["claude-11"]);
    let _ = std::fs::remove_dir_all(&d);
}
