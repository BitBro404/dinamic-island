use isla_dinamica::core::{ArtState, CoreState, Notification};
use isla_dinamica::events::{Action, Alert, Notice};
use std::time::{Duration, Instant, SystemTime};

fn notificacion(app: &str) -> Notification {
    Notification::new(app, "icono", "Título", "Cuerpo")
}

#[test]
fn tick_sin_cambios_no_publica() {
    let mut core = CoreState::new();
    let ahora = Instant::now();
    let tick = core.tick(ahora, SystemTime::now());
    assert!(!tick.publish, "el original refresca aunque no haya cambios");
    assert!(core.take_changes().is_empty());
}

#[test]
fn cambios_multiples_se_publican_una_sola_vez() {
    let mut core = CoreState::new();
    core.changed("wifi");
    core.changed("bt");
    core.changed("wifi");
    assert_eq!(core.version("wifi"), 2);
    assert_eq!(core.version("bt"), 1);
    assert_eq!(core.version("nunca"), 0);

    let tick = core.tick(Instant::now(), SystemTime::now());
    assert!(tick.publish);
    assert_eq!(core.take_changes(), vec!["wifi", "bt"]);
    assert!(!core.tick(Instant::now(), SystemTime::now()).publish);
}

#[test]
fn show_event_sustituye_y_caduca_una_sola_vez() {
    let mut core = CoreState::new();
    let t0 = Instant::now();
    core.show_event_at(t0, 1.8, Notice::pill("cup", "Aviso", None));
    assert!(core.tick(t0, SystemTime::now()).publish);
    assert!(core.event().is_some());

    assert!(
        !core
            .tick(t0 + Duration::from_millis(1800), SystemTime::now())
            .publish
    );
    assert!(
        core.tick(t0 + Duration::from_millis(1860), SystemTime::now())
            .publish
    );
    assert!(core.event().is_none());
    assert!(
        !core
            .tick(t0 + Duration::from_secs(3), SystemTime::now())
            .publish
    );
}

#[test]
fn el_temporizador_solo_dispara_una_vez_y_limita_avisos() {
    let mut core = CoreState::new();
    let t0 = Instant::now();
    core.start_timer(2.0, t0);
    let tick = core.tick(t0 + Duration::from_secs(2), SystemTime::now());
    assert!(tick.publish && tick.timer_finished);
    assert!(
        !core
            .tick(t0 + Duration::from_secs(3), SystemTime::now())
            .timer_finished
    );

    for i in 0..70 {
        core.notify(notificacion(&format!("app{i}")));
    }
    assert_eq!(core.notifications().len(), 60);
    assert_eq!(core.unread(), 70);
    assert_eq!(core.notifications()[0].app, "app69");
    assert_eq!(core.notifications()[59].app, "app10");
    assert_eq!(core.version("notifs"), 70);
}

#[test]
fn notificacion_propia_guarda_accion_y_tope() {
    let mut core = CoreState::new();
    core.alert(
        notificacion("GitHub"),
        Alert {
            app: "GitHub".into(),
            icon: "icono".into(),
            title: "Título".into(),
            body: "Cuerpo".into(),
            secs: 10.0,
            action: Action::OpenWeb("https://github.com".into()),
        },
    );
    assert_eq!(core.notifications().len(), 1);
    assert_eq!(
        core.event().unwrap().action,
        Action::OpenWeb("https://github.com".into())
    );
    assert_eq!(core.event().unwrap().secs, 10.0);
}

#[test]
fn arte_se_carga_una_sola_vez_por_url() {
    let mut core = CoreState::new();
    assert_eq!(core.load_art(None), ArtState::Clear);
    assert_eq!(
        core.load_art(Some("file:///a.png")),
        ArtState::NeedLoad("file:///a.png".into())
    );
    core.cache_art("file:///a.png", vec![1, 2, 3]);
    assert_eq!(
        core.load_art(Some("file:///a.png")),
        ArtState::Cached(vec![1, 2, 3])
    );
    assert_eq!(core.load_art(Some("file:///a.png")), ArtState::Unchanged);
    assert_eq!(
        core.load_art(Some("file:///b.png")),
        ArtState::NeedLoad("file:///b.png".into())
    );
    assert_eq!(core.load_art(None), ArtState::Clear);
}

#[test]
fn aviso_de_teams_se_clasifica() {
    let mut core = isla_dinamica::core::CoreState::new();
    let n = isla_dinamica::core::Notification::new("Google Chrome", "x", "Ana", "hola\nteams.microsoft.com");
    core.notify(n);
    let got = &core.notifications()[0];
    assert_eq!((got.ms.as_deref(), got.app.as_str(), got.body.as_str()), (Some("teams"), "Microsoft Teams", "hola"));
}

#[test]
fn los_datos_del_panel_no_repintan_la_isla_cerrada() {
    let mut core = CoreState::new();
    let mut tick = |f: fn(&mut CoreState)| {
        f(&mut core);
        let t = core.tick(Instant::now(), SystemTime::now());
        (t.publish, t.panel)
    };
    tick(|_| {});
    assert_eq!(tick(|_| {}), (false, false));
    assert_eq!(tick(|c| c.changed_in_panel("sys")), (false, true));
    assert_eq!(tick(|c| c.changed("media")), (true, true));
    // junto a otro cambio, en cualquier orden, sí se repinta
    assert_eq!(tick(|c| (c.changed_in_panel("sys"), c.changed("media")).1), (true, true));
    assert_eq!(tick(|c| (c.changed("media"), c.changed_in_panel("net")).1), (true, true));
    assert_eq!(tick(|_| {}), (false, false));
}
