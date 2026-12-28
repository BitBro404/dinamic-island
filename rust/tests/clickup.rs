//! Consulta de ClickUp con Claude: ruta, orden y lectura, con respuestas inventadas y un `claude` falso.

use isla_dinamica::services::clickup::*;
use serde_json::json;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("isla-clickup-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn exe(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn init(tools: &[&str]) -> String {
    json!({"type": "system", "subtype": "init", "tools": tools}).to_string()
}

fn answer(text: &str, is_error: bool) -> String {
    json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "x", "content": text, "is_error": is_error}]}}).to_string()
}

fn tasks() -> String {
    json!({"tasks": [
        {"id": "abc1", "name": " Portada\nnueva ", "status": "en curso", "url": "https://app.clickup.com/t/abc1", "priority": "high",
         "due_date": "1797498000000", "date_updated": "1", "list": {"id": "9", "name": "Web"}},
        {"id": "abc2", "name": "Sin fecha", "status": "pendiente", "url": "https://malo.example/t/abc2", "priority": null, "due_date": null, "list": null},
        {"id": "../x", "name": "id raro", "status": "s", "url": ""},
        {"id": "abc3", "name": "  ", "status": "s", "url": ""}
    ], "count": 4, "page": 0, "has_more": true})
    .to_string()
}

#[test]
fn encuentra_claude_en_el_path_o_la_version_mas_nueva_de_la_app() {
    let home = dir("ruta");
    assert_eq!(find(None, &home), None);
    let app = home.join(".config/Claude/claude-code");
    exe(&app.join("2.1.99/aaa/claude"), "");
    exe(&app.join("2.1.358/bbb/claude"), "");
    fs::create_dir_all(app.join("3.0.0/ccc")).unwrap(); // descarga a medias: sin programa
    fs::write(app.join("3.0.0/ccc/claude"), "").unwrap(); // sin permiso de ejecución
    assert_eq!(find(None, &home), Some(app.join("2.1.358/bbb/claude")));
    assert_eq!(find(Some("/usr/bin/claude".into()), &home), Some("/usr/bin/claude".into()));
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn la_orden_solo_permite_leer_tareas() {
    let a = args(&["mcp__x__borrar".into(), "mcp__y__crear".into()]);
    let val = |k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].as_str());
    assert_eq!(val("--tools"), Some(""));
    assert_eq!(val("--allowedTools"), Some(TOOL));
    assert_eq!(val("--permission-mode"), Some("dontAsk"));
    assert_eq!(val("--setting-sources"), Some(""));
    assert_eq!(val("--disallowedTools"), Some("mcp__x__borrar,mcp__y__crear"));
    assert!(a.contains(&"--no-session-persistence".to_string()));
    assert!(!args(&[]).contains(&"--disallowedTools".to_string()));
}

#[test]
fn lee_las_tareas_literales_y_las_valida() {
    let out = [init(&[TOOL]), "no es json".into(), answer(&tasks(), false)].join("\n");
    let l = parse(&out).unwrap();
    assert!(l.more);
    assert_eq!(l.tasks.len(), 2, "sin id válido o sin nombre no entra");
    assert_eq!(
        l.tasks[0],
        Task {
            id: "abc1".into(),
            name: "Portada nueva".into(),
            status: "en curso".into(),
            priority: Some("high".into()),
            list: "Web".into(),
            url: Some("https://app.clickup.com/t/abc1".into()),
            due: Some(1_797_498_000),
        }
    );
    // un enlace de otro sitio no se abre; lo que falta queda vacío
    let t = &l.tasks[1];
    assert_eq!((t.url.as_ref(), t.priority.as_ref(), t.due, t.list.as_str()), (None, None, None, ""));
    // la respuesta también puede venir en bloques de texto
    let blocks = json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": [{"type": "text", "text": "{\"tasks\":[]}"}]}]}});
    assert_eq!(parse(&blocks.to_string()), Ok(List::default()));
}

#[test]
fn un_fallo_nunca_parece_cero_tareas() {
    let result = |text: &str, e: bool| json!({"type": "result", "is_error": e, "result": text}).to_string();
    assert_eq!(parse(&[init(&[]), result("ok", false)].join("\n")), Err(Error::NoConnector));
    assert_eq!(parse(&[init(&[]), result("Not logged in · Please run /login", true)].join("\n")), Err(Error::NoLogin));
    assert!(matches!(parse(&answer("Rate limit", true)), Err(Error::Failed(m)) if m.contains("Rate limit")));
    assert!(matches!(parse(&answer("{\"error\":\"x\"}", false)), Err(Error::Failed(_))));
    assert!(matches!(parse(&[init(&[TOOL]), result("Usage limit reached", true)].join("\n")), Err(Error::Failed(m)) if m.contains("Usage limit")));
    assert!(matches!(parse(""), Err(Error::Failed(_))));
    // Claude contesta sin llamar a la herramienta: su texto no se usa
    assert!(matches!(parse(&[init(&[TOOL]), result("No tienes tareas", false)].join("\n")), Err(Error::Failed(_))));
}

#[test]
fn corta_si_hay_herramientas_de_mas_y_repite_sin_ellas() {
    let _e = en_serie();
    let d = dir("freno");
    let (bin, log) = (d.join("claude"), d.join("log"));
    // sin exclusiones anuncia una de más y se queda esperando: solo termina si la isla lo corta
    exe(
        &bin,
        &format!(
            "#!/bin/sh\ncat >/dev/null\necho \"$*\" >> {log}\ncase \"$*\" in\n*--disallowedTools*) cat <<'F'\n{}\n{}\nF\n;;\n*) cat <<'F'\n{}\nF\nexec sleep 30;;\nesac\n",
            init(&[TOOL]),
            answer(&tasks(), false),
            init(&[TOOL, "mcp__otro__borrar"]),
            log = log.display()
        ),
    );
    let mut exclude = Vec::new();
    let t = Instant::now();
    assert_eq!(fetch(&bin, &d, &mut exclude, Duration::from_secs(10)).unwrap().tasks.len(), 2);
    assert!(t.elapsed() < Duration::from_secs(8));
    assert_eq!(exclude, ["mcp__otro__borrar"]);
    assert_eq!(fs::read_to_string(&log).unwrap().lines().count(), 2);
    // la siguiente ya sale limitada a la primera
    fetch(&bin, &d, &mut exclude, Duration::from_secs(10)).unwrap();
    assert_eq!(fs::read_to_string(&log).unwrap().lines().count(), 3);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn no_insiste_ni_espera_para_siempre() {
    let _e = en_serie();
    let d = dir("tope");
    let (terco, lento) = (d.join("terco"), d.join("lento"));
    exe(&terco, &format!("#!/bin/sh\ncat >/dev/null\necho x >> {}\ncat <<'F'\n{}\nF\nexec sleep 30\n", d.join("log").display(), init(&[TOOL, "otra"])));
    exe(&lento, "#!/bin/sh\nexec sleep 30\n");
    assert!(matches!(fetch(&terco, &d, &mut Vec::new(), Duration::from_secs(10)), Err(Error::Failed(_))));
    assert_eq!(fs::read_to_string(d.join("log")).unwrap().lines().count(), 2);
    let t = Instant::now();
    assert_eq!(fetch(&lento, &d, &mut Vec::new(), Duration::from_millis(300)), Err(Error::Timeout));
    assert!(t.elapsed() < Duration::from_secs(5));
    assert!(matches!(fetch(&d.join("no-existe"), &d, &mut Vec::new(), Duration::from_secs(1)), Err(Error::Failed(_))));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn la_lista_se_guarda_y_los_fallos_espacian_las_consultas() {
    let d = dir("lista");
    let mut f = Feed::load(&d);
    assert!(f.due(1000.0));
    f.busy = true;
    assert!(!f.due(1000.0), "una sola consulta a la vez");
    let list = parse(&answer(&tasks(), false)).unwrap();
    f.done(Ok(list.clone()), 1000.0);
    assert!(!f.busy && f.error.is_none());
    assert!(!f.due(1299.0) && f.due(1300.0));
    // un fallo conserva la lista y espera 5, 10, 20, 40 y 60 min
    let mut now = 1300.0;
    for wait in [300.0, 600.0, 1200.0, 2400.0, 3600.0, 3600.0] {
        f.done(Err(Error::Timeout), now);
        assert!(!f.due(now + wait - 1.0) && f.due(now + wait), "{wait}");
        now += wait;
    }
    assert_eq!((f.list.tasks.len(), f.at), (2, Some(1000.0)));
    let file = d.join("clickup.json");
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    let f = Feed::load(&d);
    assert_eq!((&f.list, f.at), (&list, Some(1000.0)));
    fs::write(&file, "{roto").unwrap();
    assert_eq!(Feed::load(&d).list, List::default());
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn el_vencimiento_se_dice_en_palabras() {
    let now = 1_798_459_200.0; // mediodía UTC
    let d = |days: i64| due_text(now as i64 + days * 86_400, now);
    assert_eq!(d(0), ("vence hoy".to_string(), Some("orange")));
    assert_eq!(d(1), ("vence mañana".to_string(), None));
    assert!(d(5).0.starts_with("vence el ") && d(5).1.is_none());
    assert!(d(-2).0.starts_with("venció el ") && d(-2).1 == Some("red"));
}

#[test]
fn si_el_conector_tarda_en_conectar_se_reintenta_una_vez() {
    let _e = en_serie();
    let d = dir("frio");
    let bin = d.join("claude");
    exe(
        &bin,
        &format!(
            "#!/bin/sh\ncat >/dev/null\necho x >> log\nif [ $(wc -l < log) = 1 ]; then cat <<'F'\n{}\nF\nelse cat <<'F'\n{}\n{}\nF\nfi\n",
            init(&[]),
            init(&[TOOL]),
            answer(&tasks(), false)
        ),
    );
    assert_eq!(fetch(&bin, &d, &mut Vec::new(), Duration::from_secs(10)).unwrap().tasks.len(), 2);
    let nunca = d.join("nunca");
    exe(&nunca, &format!("#!/bin/sh\ncat >/dev/null\necho x >> log2\ncat <<'F'\n{}\nF\n", init(&[])));
    assert_eq!(fetch(&nunca, &d, &mut Vec::new(), Duration::from_secs(10)), Err(Error::NoConnector));
    assert_eq!(fs::read_to_string(d.join("log2")).unwrap().lines().count(), 2);
    let _ = fs::remove_dir_all(&d);
}

/// Escribir un script mientras otra prueba lanza un proceso da «Text file busy»: las que ejecutan van en serie.
fn en_serie() -> std::sync::MutexGuard<'static, ()> {
    static UNA: std::sync::Mutex<()> = std::sync::Mutex::new(());
    UNA.lock().unwrap_or_else(|e| e.into_inner())
}
