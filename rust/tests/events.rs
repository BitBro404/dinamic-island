use isla_dinamica::events::{
    Action, Alert, DeployInfo, EventRouter, EventSink, GithubEvent, Notice, Reminder, Soon,
};
use isla_dinamica::fmt::{bat_icon, cop, fmt_size, hm};

#[derive(Default)]
struct FakeSink {
    shown: Vec<Notice>,
    alerts: Vec<Alert>,
    played: Vec<String>,
    opened: Vec<String>,
    dev: Vec<(String, String)>,
    snoozed: Vec<(String, u32)>,
    drives: Vec<String>,
    pomo_started: bool,
    feature_reminders: bool,
    charge_limit: Option<u32>,
    charge_target: u32,
    weather: Option<Soon>,
    fx: (Option<f64>, f64),
    pomo_minutes: u32,
    pomo_running: bool,
    clock24: bool,
}

impl EventSink for FakeSink {
    fn show(&mut self, secs: f64, notice: Notice) {
        let mut n = notice;
        n.secs = secs;
        self.shown.push(n);
    }
    fn alert(&mut self, alert: Alert) {
        self.alerts.push(alert);
    }
    fn play(&mut self, files: &[&str]) {
        self.played.extend(files.iter().map(|s| s.to_string()));
    }
    fn feature(&self, name: &str) -> bool {
        name != "reminders" || self.feature_reminders
    }
    fn dev_mark(&mut self, kind: &str, id: &str) {
        self.dev.push((kind.into(), id.into()));
    }
    fn snooze(&mut self, text: &str, mins: u32) {
        self.snoozed.push((text.into(), mins));
    }
    fn charge_limit_end(&self) -> Option<u32> {
        self.charge_limit
    }
    fn charge_target(&self) -> u32 {
        self.charge_target
    }
    fn weather_soon(&self) -> Option<Soon> {
        self.weather.clone()
    }
    fn fx(&self) -> (Option<f64>, f64) {
        self.fx
    }
    fn pomo(&self, _next: &str) -> (u32, bool) {
        (self.pomo_minutes, self.pomo_running)
    }
    fn open_drive(&mut self, vol: &str) {
        self.drives.push(vol.into());
    }
    fn start_pomo(&mut self) {
        self.pomo_started = true;
    }
    fn clock24(&self) -> bool {
        self.clock24
    }
    fn open_github(&mut self, url: Option<&str>) {
        self.opened
            .push(url.unwrap_or("https://github.com/notifications").into());
    }
    fn open_uri(&mut self, url: &str) {
        self.opened.push(url.into());
    }
    fn open_web(&mut self, url: &str) {
        self.opened.push(url.into());
    }
}

fn sink() -> FakeSink {
    FakeSink {
        feature_reminders: true,
        charge_target: 80,
        clock24: true,
        pomo_minutes: 5,
        ..Default::default()
    }
}

fn pr(num: u32) -> GithubEvent {
    GithubEvent {
        repo: "o/r".into(),
        num,
        title: "T".into(),
        author: "ana".into(),
        url: format!("https://github.com/o/r/pull/{num}"),
        ..Default::default()
    }
}

#[test]
fn formato_bateria_tamano_moneda_y_hora() {
    assert_eq!(bat_icon(80.0, true), "battery-good-charging-symbolic");
    assert_eq!(bat_icon(90.0, true), "battery-full-charging-symbolic");
    assert_eq!(bat_icon(40.0, false), "battery-low-symbolic");
    assert_eq!(fmt_size(1536), "1.5 KB");
    assert_eq!(cop(3461.92), "$3.461,92");
    assert_eq!(hm(0.0, true).len(), 5);
    assert!(hm(0.0, false).ends_with("pm") || hm(0.0, false).ends_with("am"));
}

#[test]
fn despliegue_inicia_naranja_y_falla_con_accion() {
    let mut s = sink();
    EventRouter::new(&mut s).deploy(
        "start",
        &DeployInfo {
            name: "api",
            env: "qa",
            state: "IN_PROGRESS",
            ..Default::default()
        },
    );
    let n = s.shown.last().unwrap();
    assert_eq!(
        (n.kind, n.accent.as_deref(), n.text.as_deref()),
        ("pill", Some("orange"), Some("Desplegando api · qa"))
    );

    EventRouter::new(&mut s).deploy(
        "done",
        &DeployInfo {
            name: "api",
            env: "qa",
            state: "FAILURE",
            commit: Some("fix"),
            repo: Some("o/api"),
            url: Some("https://x"),
        },
    );
    let n = s.shown.last().unwrap();
    assert_eq!(n.kind, "card");
    assert_eq!(n.app.as_deref(), Some("Despliegue fallido"));
    assert_eq!(n.icon.as_deref(), Some("dialog-error-symbolic"));
    assert_eq!(n.title.as_deref(), Some("api · qa"));
    assert_eq!(n.body.as_deref(), Some("fix"));
    assert_eq!(n.action, Action::OpenWeb("https://x".into()));

    EventRouter::new(&mut s).deploy(
        "done",
        &DeployInfo {
            name: "api",
            env: "qa",
            state: "SUCCESS",
            ..Default::default()
        },
    );
    assert_eq!(s.shown.last().unwrap().accent.as_deref(), Some("green"));
    assert_eq!(
        s.shown.last().unwrap().text.as_deref(),
        Some("Desplegado · api · qa")
    );
}

#[test]
fn bateria_respeta_tope_y_carga() {
    let mut s = sink();
    s.charge_limit = Some(80);
    EventRouter::new(&mut s).battery("charging", 50.0);
    assert_eq!(
        s.shown.last().unwrap().right.as_deref(),
        Some("50% · hasta 80%")
    );

    EventRouter::new(&mut s).battery("full", 80.0);
    let n = s.shown.last().unwrap();
    assert_eq!(
        n.title.as_deref(),
        Some("Batería al 80 % · tope de cuidado")
    );
    assert_eq!(s.played, vec!["complete.oga"]);

    s.charge_limit = None;
    s.charge_target = 100;
    EventRouter::new(&mut s).battery("full", 100.0);
    assert_eq!(
        s.shown.last().unwrap().title.as_deref(),
        Some("Carga completa · 100 %")
    );
}

#[test]
fn github_alertas_y_punto_de_desarrollo() {
    let mut s = sink();
    EventRouter::new(&mut s).github("review", &pr(3));
    assert_eq!(s.alerts.last().unwrap().app, "GitHub · Revisión pedida");
    assert_eq!(
        s.dev,
        vec![(
            "pr".to_string(),
            "https://github.com/o/r/pull/3".to_string()
        )]
    );
    let accion = s.alerts.last().unwrap().action.clone();
    accion.apply(&mut s);
    assert_eq!(s.opened, vec!["https://github.com/o/r/pull/3"]);

    EventRouter::new(&mut s).github("ci", &pr(4));
    assert_eq!(s.alerts.last().unwrap().title, "CI falló · o/r#4");
    assert_eq!(s.alerts.last().unwrap().secs, 10.0);

    EventRouter::new(&mut s).github(
        "inbox",
        &GithubEvent {
            kind: Some("PR".into()),
            title: "Nueva PR".into(),
            reason: Some("repo que sigues".into()),
            url: "https://github.com/o/r/pull/9".into(),
            ..pr(9)
        },
    );
    let a = s.alerts.last().unwrap();
    assert_eq!(
        (a.app.as_str(), a.title.as_str(), a.body.as_str()),
        ("GitHub · PR", "Nueva PR", "o/r · repo que sigues")
    );
    let accion = a.action.clone();
    accion.apply(&mut s);
    assert_eq!(s.opened.last().unwrap(), "https://github.com/o/r/pull/9");
}

#[test]
fn github_resumen_recorta_a_tres_repos() {
    let mut s = sink();
    let items: Vec<_> = ["a/1", "a/2", "a/3", "a/4", "a/1"]
        .iter()
        .map(|repo| GithubEvent {
            repo: (*repo).into(),
            ..Default::default()
        })
        .collect();
    EventRouter::new(&mut s).github_summary(5, &items);
    let a = s.alerts.last().unwrap();
    assert_eq!(a.title, "5 novedades sin leer");
    assert_eq!(a.body, "a/1, a/2, a/3 y 1 más");
}

#[test]
fn red_sistemas_y_servidores() {
    let mut s = sink();
    EventRouter::new(&mut s).net("offline", None);
    assert_eq!(
        s.shown.last().unwrap().text.as_deref(),
        Some("Sin Internet")
    );
    EventRouter::new(&mut s).sysmon("cpu", "chrome", 99.0);
    assert_eq!(
        s.shown.last().unwrap().text.as_deref(),
        Some("chrome usa mucha CPU")
    );
    EventRouter::new(&mut s).server("down", "vite", Some(5173));
    assert_eq!(
        s.shown.last().unwrap().text.as_deref(),
        Some("Se cayó · vite · :5173")
    );
    EventRouter::new(&mut s).server("up", "vite", None);
    assert_eq!(
        s.shown.last().unwrap().text.as_deref(),
        Some("Listo · vite")
    );
}

#[test]
fn privacidad_lluvia_y_git() {
    let mut s = sink();
    s.weather = Some(Soon {
        hour: "15:00".into(),
        kind: "rain".into(),
        pop: 80,
    });
    EventRouter::new(&mut s).privacy("mic", &["Chrome", "Zoom"]);
    assert_eq!(s.shown.last().unwrap().accent.as_deref(), Some("orange"));
    assert_eq!(
        s.shown.last().unwrap().text.as_deref(),
        Some("Chrome, Zoom está usando el micrófono")
    );

    {
        let mut r = EventRouter::new(&mut s);
        r.weather();
        r.weather();
    }
    assert_eq!(s.shown.len(), 2, "la lluvia no se repite en la misma hora");
    assert_eq!(
        s.shown.last().unwrap().text.as_deref(),
        Some("Lluvia hacia las 15:00")
    );

    EventRouter::new(&mut s).git("behind", "api", 1, "origin/main", "/r", "main");
    assert_eq!(
        s.alerts.last().unwrap().title,
        "1 commit nuevo en origin/main"
    );
    assert_eq!(s.dev, vec![("behind".to_string(), "/r".to_string())]);
    EventRouter::new(&mut s).git("behind", "api", 3, "origin/main", "/r", "main");
    assert_eq!(
        s.alerts.last().unwrap().title,
        "3 commits nuevos en origin/main"
    );
    EventRouter::new(&mut s).git("ahead", "api", 2, "origin/main", "/r", "main");
    assert_eq!(s.alerts.last().unwrap().title, "2 commits sin subir");
}

#[test]
fn recordatorio_pospone_y_descarga_segura() {
    let mut s = sink();
    let r = Reminder::new(0.0, "Llamar");
    EventRouter::new(&mut s).reminder(&r, false);
    assert_eq!(s.shown.last().unwrap().secs, 20.0);
    assert_eq!(s.played, vec!["alarm-clock-elapsed.oga", "complete.oga"]);
    let accion = s.shown.last().unwrap().action.clone();
    accion.apply(&mut s);
    assert_eq!(s.snoozed, vec![("Llamar".to_string(), 10)]);
    assert_eq!(
        s.shown.last().unwrap().text.as_deref(),
        Some("Pospuesto 10 min")
    );

    EventRouter::new(&mut s).download("done", "informe.pdf", "/tmp/informe.pdf", 2048);
    assert_eq!(
        s.shown.last().unwrap().body.as_deref(),
        Some("2.0 KB · clic para abrir")
    );
    assert_eq!(
        s.shown.last().unwrap().action,
        Action::OpenUri("file:///tmp/informe.pdf".into())
    );
    EventRouter::new(&mut s).download("done", "virus.exe", "/tmp/virus.exe", 2048);
    assert_eq!(
        s.shown.last().unwrap().action,
        Action::OpenUri("file:///tmp".into())
    );
}

#[test]
fn trm_pomodoro_bluetooth_y_unidades() {
    let mut s = sink();
    s.fx = (Some(2.5), 3461.92);
    EventRouter::new(&mut s).fx_day();
    let n = s.shown.last().unwrap();
    assert_eq!(n.text.as_deref(), Some("TRM hoy $3.461,92"));
    assert_eq!(n.right.as_deref(), Some("▲ 2,5%"));
    assert_eq!(n.right_accent.as_deref(), Some("red"));

    EventRouter::new(&mut s).pomo_end("work", "short");
    let n = s.shown.last().unwrap();
    assert_eq!(n.title.as_deref(), Some("¡Buen trabajo! Toca descansar"));
    assert_eq!(
        n.body.as_deref(),
        Some("Siguiente: descanso de 5 min · haz clic para empezar")
    );
    assert_eq!(n.action, Action::StartPomo);
    let accion = n.action.clone();
    accion.apply(&mut s);
    assert!(s.pomo_started);

    EventRouter::new(&mut s).bt_connect("Auriculares", true, "bluetooth-symbolic");
    let n = s.shown.last().unwrap();
    assert_eq!(n.right.as_deref(), Some("Conectado"));
    assert_eq!(n.accent.as_deref(), Some("blue"));

    EventRouter::new(&mut s).drive("usb", "USB 32 GB", "/dev/sdb1");
    assert_eq!(
        s.shown.last().unwrap().action,
        Action::OpenDrive("/dev/sdb1".into())
    );
    EventRouter::new(&mut s).drive("ejected", "USB 32 GB", "/dev/sdb1");
    assert_eq!(
        s.shown.last().unwrap().text.as_deref(),
        Some("Ya puedes retirar USB 32 GB")
    );

    EventRouter::new(&mut s).welcome(true, "Ana", Some(45.0));
    let n = s.shown.last().unwrap();
    assert_eq!(n.text.as_deref(), Some("Bienvenido de vuelta, Ana"));
    assert_eq!(n.right.as_deref(), Some("45%"));
}

#[test]
fn la_reunion_entra_con_un_clic_o_abre_mi_dia() {
    use isla_dinamica::services::meetings::Meeting;
    let mut s = sink();
    let url = "https://meet.google.com/abc-defg-hij".to_string();
    let m = Meeting { id: "a".into(), title: "Daily".into(), start: 1_799_071_200, end: 1_799_072_000, url: Some(url.clone()), ..Default::default() };
    EventRouter::new(&mut s).meeting(&m, 1_799_071_080.0);
    EventRouter::new(&mut s).meeting(&Meeting { url: None, ..m }, 1_799_071_080.0);
    let n = &s.shown[0];
    assert_eq!((n.title.as_deref(), n.body.as_deref()), (Some("Daily"), Some("en 2 min · clic para entrar")));
    assert_eq!((&n.action, n.cat), (&Action::JoinMeeting(url), Some("call")));
    assert!(n.app.as_deref().unwrap().starts_with("Reunión · ") && s.shown[1].app.as_deref().unwrap().starts_with("Evento · "));
    assert_eq!(s.shown[1].action, Action::OpenDay);
}

#[test]
fn al_terminar_la_reunion_un_clic_registra_y_sigue() {
    use isla_dinamica::services::meetings::Meeting;
    let mut s = sink();
    let m = Meeting { id: "a".into(), title: "Retro".into(), ..Default::default() };
    EventRouter::new(&mut s).meeting_over(&m, 1800.0, Some("Login"));
    EventRouter::new(&mut s).meeting_over(&m, 1800.0, None);
    assert_eq!(s.shown[0].body.as_deref(), Some("clic para registrar 30 min y seguir con «Login»"));
    assert_eq!(s.shown[1].body.as_deref(), Some("clic para registrar 30 min"));
    assert_eq!((&s.shown[0].action, s.shown[0].cat), (&Action::LogMeeting("a".into()), Some("call")));
}
