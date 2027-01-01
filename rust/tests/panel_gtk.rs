//! Vistas GTK del panel. Sin harness: GTK exige un único hilo, así que los casos van en secuencia.
//! Sin sesión gráfica se omite con mensaje (nunca pasa en falso: no imprime «ok»).

use gtk::prelude::*;
use isla_dinamica::pages::data::{Battery, Drive, LiveCtx, ReminderRow, WeatherData, WifiNet};
use isla_dinamica::pages::states::PowerAction;
use isla_dinamica::panel::Cmd;
use isla_dinamica::panel::ui::Panel;
use std::cell::Cell;
use std::rc::Rc;

fn ctx() -> LiveCtx {
    LiveCtx {
        now: 1_700_000_000.0,
        clock24: true,
        battery: Battery {
            present: true,
            percent: 73.0,
            charging: true,
            limit: None,
        },
        ..Default::default()
    }
}

fn navega_y_cae_en_inicio() {
    let p = Panel::new();
    // sin navegar, lo que se ve al abrir es Inicio (antes asomaba Wi-Fi, la primera página visible)
    assert_eq!(p.root.visible_child_name().as_deref(), Some("home"));
    assert!(
        p.root.child_by_name("home").is_some(),
        "falta la página home"
    );
    assert_eq!(p.go("home"), "home");
    assert_eq!(p.go("no-existe"), "home");
    assert_eq!(p.page(), "home");
    isla_dinamica::ui::skins::apply(isla_dinamica::ui::skins::skin_for("D", true));
    // ninguna página puede pedir más ancho que el panel, o lo de la derecha (interruptores) queda fuera
    use isla_dinamica::ui::{skins, style};
    for size in style::SIZES {
        for (theme, _) in skins::THEMES {
            let skin = skins::skin_for(theme, true);
            style::set_size(size.key, skin.floating);
            skins::apply(skin);
            let p = Panel::new(); // los widgets ya creados no releen el CSS hasta el siguiente cuadro
            for page in p.root.children() {
                let name = p.root.child_name(&page).unwrap_or_default();
                let w = page.preferred_width().0;
                assert!(w <= size.panel, "{name} pide {w} px de ancho en {} {theme}", size.key);
            }
        }
    }
    // con letra grande el panel crece lo que haga falta; la fuente del sistema cabe en la talla
    use isla_dinamica::ui::font;
    for percent in [90, 150] {
        for size in style::SIZES {
            font::set("", percent, 200);
            style::set_size(size.key, true);
            skins::apply(skins::skin_for("M", true));
            let p = Panel::new();
            for page in p.root.children() {
                let name = p.root.child_name(&page).unwrap_or_default();
                let w = page.preferred_width().0;
                assert!(w <= style::size().panel, "{name} pide {w} px al {percent} % en {}", size.key);
            }
        }
    }
    font::set("", 100, 0);
    style::set_size("actual", false);
    skins::apply(skins::skin_for("M", true));
}

/// El brillo solo aparece si la pantalla lo tiene, y pintarlo no lo cambia.
fn brillo_en_inicio() {
    use isla_dinamica::services::quick::Quick;
    let p = Panel::new();
    let got = Rc::new(std::cell::RefCell::new(Vec::new()));
    let g = got.clone();
    p.on_cmd(move |c| g.borrow_mut().push(c));
    let mut scales = Vec::new();
    barras(p.home.root.upcast_ref(), &mut scales);
    let bright = scales.iter().find(|s| s.tooltip_text().as_deref() == Some("Brillo de la pantalla")).expect("falta la barra de brillo");
    let row = bright.parent().unwrap();
    p.home.set_quick(&Quick::default());
    assert!(!row.get_visible(), "sin pantalla ajustable no hay fila");
    p.home.set_quick(&Quick { brightness: Some(0.4), ..Default::default() });
    assert!(row.get_visible() && bright.value() == 40.0);
    assert!(got.borrow().is_empty(), "leer el brillo no lo cambia");
    bright.set_value(70.0);
    assert!(*got.borrow() == [Cmd::Brightness(0.7)]);
}

/// Ratón simulado sobre la barra del reproductor.
fn raton(area: &gtk::DrawingArea, kind: gtk::gdk::EventType, x: f64) {
    use gtk::glib::translate::ToGlibPtr;
    let mut e = gtk::gdk::Event::new(kind);
    let win = area.window().expect("barra sin ventana");
    // los enlaces de GTK3 no dejan rellenar un evento sin esto
    unsafe {
        let raw: *mut gtk::gdk::ffi::GdkEvent = gtk::glib::translate::ToGlibPtrMut::to_glib_none_mut(&mut e).0;
        (*raw).any.window = win.to_glib_full();
        if kind == gtk::gdk::EventType::MotionNotify {
            (*raw).motion.x = x;
        } else {
            (*raw).button.x = x;
            (*raw).button.button = 1;
        }
    }
    area.event(&e);
}

fn reproductor_salta_y_elige() {
    use gtk::gdk::EventType::{ButtonPress, ButtonRelease, MotionNotify};
    use isla_dinamica::pages::data::Media;
    use isla_dinamica::services::audio_out::Output;
    let p = Panel::new();
    let got = Rc::new(std::cell::RefCell::new(Vec::new()));
    let g = got.clone();
    p.on_cmd(move |c| g.borrow_mut().push(c));
    let win = gtk::OffscreenWindow::new();
    win.set_default_size(460, 600);
    win.add(&p.root);
    win.show_all();
    let media = |can_seek, length| Media { title: "Tema".into(), position: 50.0, length, can_seek, player: "b".into(), ..Default::default() };
    let two = vec![("a".to_string(), "Elisa".to_string()), ("b".to_string(), "Chrome".to_string())];
    let mut c = ctx();
    (c.media, c.players) = (Some(media(true, 200.0)), two);
    p.render(&c);
    while gtk::events_pending() {
        gtk::main_iteration();
    }
    let mut areas = Vec::new();
    dibujos(p.home.root.upcast_ref(), &mut areas);
    let bar = areas.iter().find(|a| a.can_focus()).expect("la barra debe aceptar el foco");
    let w = bar.allocated_width() as f64;
    raton(bar, ButtonPress, w * 0.25);
    raton(bar, MotionNotify, w * 0.5);
    p.render(&c); // un refresco a mitad del arrastre no lo pisa
    let mut t = Vec::new();
    textos(p.home.root.upcast_ref(), &mut t);
    assert!(t.iter().any(|t| t == "1:40"), "debe verse el destino: {t:?}");
    assert!(got.borrow().is_empty(), "solo se salta al soltar");
    raton(bar, ButtonRelease, w * 2.0);
    assert!(*got.borrow() == [Cmd::Seek(200.0)]);
    got.borrow_mut().clear();

    let chip = |name: &str| {
        let mut all = Vec::new();
        botones(p.home.root.upcast_ref(), &mut all);
        all.into_iter().find(|b| b.tooltip_text().as_deref() == Some(name))
    };
    let (elisa, chrome) = (chip("Controlar Elisa").unwrap(), chip("Controlar Chrome").unwrap());
    assert!(chrome.style_context().has_class("on") && !elisa.style_context().has_class("on"));
    elisa.clicked();
    assert!(*got.borrow() == [Cmd::Player("a".into())]);
    got.borrow_mut().clear();

    // un directo o un reproductor que no deja saltar: la barra solo informa
    for m in [media(false, 200.0), media(true, 0.0)] {
        (c.media, c.players) = (Some(m), vec![]);
        p.render(&c);
        assert!(!bar.can_focus());
        raton(bar, ButtonPress, 9.0);
        raton(bar, ButtonRelease, 9.0);
    }
    assert!(got.borrow().is_empty() && chip("Controlar Elisa").is_none());

    let out = |name: &str, active| Output { sink: name.into(), name: name.into(), icon: "audio-speakers-symbolic", active, ..Default::default() };
    let tip = "Elegir la salida de audio";
    c.sinks = vec![out("Altavoces", true)];
    p.render(&c);
    assert!(!chip(tip).unwrap().get_visible(), "con una sola salida no hay nada que elegir");
    c.sinks.push(out("Audífonos", false));
    p.render(&c);
    let toggle = chip(tip).unwrap();
    assert!(toggle.get_visible());
    let fila = || {
        let mut all = Vec::new();
        botones(p.home.root.upcast_ref(), &mut all);
        all.into_iter().find(|b| {
            let mut t = Vec::new();
            textos(b.upcast_ref(), &mut t);
            t == ["Audífonos"]
        })
    };
    assert!(!fila().unwrap().is_mapped());
    toggle.clicked();
    fila().unwrap().clicked();
    assert!(*got.borrow() == [Cmd::Measure, Cmd::Output(out("Audífonos", false))]);
    c.sinks.truncate(1);
    p.render(&c);
    assert!(fila().is_none() && !toggle.get_visible());
}

fn dibujos(w: &gtk::Widget, out: &mut Vec<gtk::DrawingArea>) {
    if let Some(a) = w.downcast_ref::<gtk::DrawingArea>() {
        out.push(a.clone());
    } else if let Some(c) = w.downcast_ref::<gtk::Container>() {
        c.children().iter().for_each(|w| dibujos(w, out));
    }
}

fn barras(w: &gtk::Widget, out: &mut Vec<gtk::Scale>) {
    if let Some(s) = w.downcast_ref::<gtk::Scale>() {
        out.push(s.clone());
    } else if let Some(c) = w.downcast_ref::<gtk::Container>() {
        c.children().iter().for_each(|w| barras(w, out));
    }
}

/// El reloj de una barra vive solo mientras se ve y avanza: en reposo no gasta nada.
fn la_barra_solo_se_anima_a_la_vista() {
    use isla_dinamica::ui::bars::{set, Bar};
    let run = || (0..50).for_each(|_| { gtk::main_iteration_do(false); });
    gtk::Settings::default().unwrap().set_gtk_enable_animations(true);
    set("serpenteante", 4);
    let win = gtk::OffscreenWindow::new();
    let bar = Bar::new(true);
    win.add(bar.area());
    bar.set_value(Some(0.5));
    assert!(!bar.is_ticking(), "aún no se ve");
    win.show_all();
    run();
    assert!(bar.is_ticking(), "a la vista");
    let waits = |on: bool| {
        std::thread::sleep(std::time::Duration::from_millis(60));
        run();
        assert_eq!(bar.is_ticking(), on);
    };
    bar.set_moving(false);
    waits(false);
    bar.set_moving(true);
    assert!(bar.is_ticking());
    set("tradicional", 4);
    waits(false);
    set("serpenteante", 4);
    bar.set_value(Some(0.5));
    assert!(bar.is_ticking());
    win.hide();
    waits(false);
}

/// Cada opción de «Temas» manda su orden, y pintar la página no manda ninguna.
fn entradas(w: &gtk::Widget, out: &mut Vec<gtk::Entry>) {
    if let Some(e) = w.downcast_ref::<gtk::Entry>() {
        out.push(e.clone());
    } else if let Some(c) = w.downcast_ref::<gtk::Container>() {
        c.children().iter().for_each(|w| entradas(w, out));
    }
}

fn temas_manda_lo_elegido() {
    let p = Panel::new();
    let got = Rc::new(std::cell::RefCell::new(Vec::new()));
    let g = got.clone();
    p.on_cmd(move |c| g.borrow_mut().push(c));
    p.go("themes");
    p.render(&ctx());
    assert!(got.borrow().is_empty(), "pintar no cambia nada");
    let mut all = Vec::new();
    botones(&p.root.child_by_name("themes").unwrap(), &mut all);
    for tip in ["iOS", "Mini", "Puntos", "Turquesa", "Vino"] {
        let b = all.iter().find(|b| b.tooltip_text().as_deref() == Some(tip)).unwrap_or_else(|| panic!("falta {tip}"));
        b.clicked();
    }
    assert!(*got.borrow() == [Cmd::Style("I"), Cmd::Size("mini"), Cmd::Bar("puntos"), Cmd::Primary("#4fd8c4".into()), Cmd::Secondary("#3d1420".into())]);

    got.borrow_mut().clear();
    let mut campos = Vec::new();
    entradas(&p.root.child_by_name("themes").unwrap(), &mut campos);
    campos[0].set_text("nada");
    campos[0].emit_activate();
    assert!(got.borrow().is_empty(), "un color inválido no se guarda");
    campos[1].set_text("3366FF");
    campos[1].emit_activate();
    assert!(*got.borrow() == [Cmd::Secondary("#3366ff".into())]);

    got.borrow_mut().clear();
    for tip in ["Letra más grande", "Letra más pequeña"] {
        all.iter().find(|b| b.tooltip_text().as_deref() == Some(tip)).unwrap().clicked();
    }
    let gruesa = all.iter().find(|b| {
        let mut t = Vec::new();
        textos(b.upcast_ref(), &mut t);
        t == ["Gruesa"]
    });
    gruesa.expect("falta Gruesa").clicked();
    assert!(*got.borrow() == [Cmd::FontScale(110), Cmd::FontScale(90), Cmd::FontWeight(200)]);
}

fn inicio_pinta_reloj_fecha_y_bateria() {
    let p = Panel::new();
    p.render(&ctx());
    let c = ctx();
    assert_eq!(p.home.clock.text(), isla_dinamica::fmt::hm(c.now, true));
    assert!(!p.home.date.text().is_empty(), "fecha vacía");
    assert!(
        p.home.battery.text().contains("73%"),
        "batería: {}",
        p.home.battery.text()
    );
    let sin = LiveCtx {
        battery: Battery::default(),
        ..ctx()
    };
    p.render(&sin);
    assert!(p.home.battery.text().is_empty());
}

/// Todas las páginas de red y sistema se abren y se pintan, con datos y sin ellos.
fn paginas_de_red_y_sistema() {
    let mut c = ctx();
    c.wifi.enabled = true;
    c.wifi.nets = vec![WifiNet {
        ssid: "Casa".into(),
        signal: 80,
        secure: true,
        ..Default::default()
    }];
    c.drives = vec![Drive {
        name: "MEMORIA".into(),
        ..Default::default()
    }];
    c.sys.top = vec![("chrome".into(), 80.0, 1 << 30)];
    let p = Panel::new();
    for page in ["wifi", "bt", "network", "system", "usb", "power", "downloads", "more", "themes"] {
        assert_eq!(p.go(page), page);
        p.render(&ctx());
        p.render(&c);
        assert!(!p.waiting(), "{page}");
    }
}

fn botones(w: &gtk::Widget, out: &mut Vec<gtk::Button>) {
    if let Some(b) = w.downcast_ref::<gtk::Button>() {
        out.push(b.clone());
    }
    if let Some(c) = w.downcast_ref::<gtk::Container>() {
        c.children().iter().for_each(|x| botones(x, out));
    }
}

fn textos(w: &gtk::Widget, out: &mut Vec<String>) {
    if let Some(l) = w.downcast_ref::<gtk::Label>() {
        out.push(l.text().to_string());
    }
    if let Some(c) = w.downcast_ref::<gtk::Container>() {
        c.children().iter().for_each(|x| textos(x, out));
    }
}

/// «Mi día»: la actual se pausa o termina; las demás se pueden retomar.
fn mi_dia_tiene_sus_botones() {
    use isla_dinamica::pages::data::{DayInfo, DayRow};
    let mut c = ctx();
    let t = |id: &str, text: &str| DayRow { id: id.into(), text: text.into(), secs: 2700.0, ..Default::default() };
    let url = "https://app.clickup.com/t/a";
    let rows = vec![DayRow { current: true, ..t("1", "Login") }, DayRow { url: Some(url.into()), ..t("2", "Isla") }, DayRow { done: true, ..t("3", "Vieja") }];
    c.day = DayInfo { running: true, rows, ..Default::default() };
    let (p, sent) = pagina(&c, "day");
    for x in ["AHORA", "en marcha · 45:00 hoy", "DESPUÉS", "45 min hoy", "HECHO"] {
        assert!(dice(&p, x), "falta «{x}»: {:?}", a_la_vista(&p).0);
    }
    for x in ["Pausar", "Terminar", "Seguir con esta", "Isla", "Abrir", "Vieja", "Seguir"] {
        pulsa(&p, x);
    }
    assert_eq!(*sent.borrow(), ["pausa", "terminar", "seguir 2", &format!("abrir {url}"), "seguir 3"]);
    // borrar pide confirmación, cada fila la suya, y no sobrevive a cambiar de página
    sent.borrow_mut().clear();
    let papelera = |n: usize| {
        let b = a_la_vista(&p).1;
        b.iter().filter(|x| x.tooltip_text().is_some_and(|t| t == "Borrar (pide confirmación)")).nth(n).unwrap().clicked();
    };
    papelera(0);
    assert!(p.waiting() && dice(&p, "Pulsa otra vez para borrar «Login»"));
    p.render(&c);
    assert!(dice(&p, "Pulsa otra vez para borrar «Login»"), "el refresco no quita la pregunta");
    papelera(1);
    assert!(dice(&p, "Pulsa otra vez para borrar «Isla»"));
    p.go("home");
    p.go("day");
    p.render(&c);
    assert!(!a_la_vista(&p).0.iter().any(|x| x.starts_with("Pulsa otra vez")));
    papelera(1);
    assert!(sent.borrow().is_empty());
    papelera(1);
    assert_eq!(*sent.borrow(), ["borrar 2"]);
    // el segundero cambia el texto en su sitio: rehacer la fila perdería un clic a medias
    let antes = a_la_vista(&p).1;
    c.day.rows[0].secs += 1.0;
    p.render(&c);
    assert!(dice(&p, "en marcha · 45:01 hoy"));
    assert_eq!(antes, a_la_vista(&p).1);
}

fn visibles(w: &gtk::Widget, out: &mut Vec<String>) {
    match w.downcast_ref::<gtk::Container>() {
        _ if !w.is_visible() => {}
        Some(c) => c.children().iter().for_each(|x| visibles(x, out)),
        None => textos(w, out),
    }
}

/// GitHub no deja revisar una PR propia: ni «Aprobar» ni «Pedir cambios». En las ajenas, sí.
fn tu_pr_no_se_puede_revisar() {
    let mut c = ctx();
    let p = Panel::new();
    p.root.show_all(); // como hace la ventana
    p.go("pr");
    c.dev.gh.login = Some("Ana".into());
    for (author, propia) in [("ana", true), ("bob", false), ("ana", true)] {
        c.dev.gh.pr = Some(isla_dinamica::dev::github::PrDetail { repo: "o/r".into(), num: 7, author: author.into(), state: "OPEN".into(), ..Default::default() });
        p.render(&c);
        let mut l = Vec::new();
        visibles(&p.root.visible_child().unwrap(), &mut l);
        for t in ["Aprobar", "Pedir cambios"] {
            assert_eq!(l.iter().any(|x| x == t), !propia, "{t} en la de {author}: {l:?}");
        }
        assert!(l.iter().any(|x| x == "Cerrar"), "{l:?}");
    }
}

/// Lo que se ve y los botones visibles de la página abierta.
fn a_la_vista(p: &Panel) -> (Vec<String>, Vec<gtk::Button>) {
    fn botones_visibles(w: &gtk::Widget, out: &mut Vec<gtk::Button>) {
        if !w.is_visible() {
            return;
        }
        if let Some(b) = w.downcast_ref::<gtk::Button>() {
            out.push(b.clone());
        }
        if let Some(c) = w.downcast_ref::<gtk::Container>() {
            c.children().iter().for_each(|x| botones_visibles(x, out));
        }
    }
    let (mut l, mut b) = (Vec::new(), Vec::new());
    p.root.visible_child().iter().for_each(|w| {
        visibles(w, &mut l);
        botones_visibles(w, &mut b);
    });
    (l, b)
}

/// Pulsa el botón visible que dice `t`, lo lleva dentro o lo tiene de ayuda.
fn pulsa(p: &Panel, t: &str) {
    let b = a_la_vista(p).1;
    let es = |x: &&gtk::Button| {
        let mut l = Vec::new();
        textos(x.upcast_ref(), &mut l);
        l.iter().any(|x| x == t) || x.tooltip_text().is_some_and(|x| x == t)
    };
    b.iter().find(es).unwrap_or_else(|| panic!("no se ve el botón «{t}»: {:?}", a_la_vista(p).0)).clicked();
    assert!(b.iter().all(|x| x.can_focus()), "todo se alcanza con el teclado");
}

/// Abre la página y apunta las órdenes que manda.
fn pagina(c: &LiveCtx, page: &str) -> (Panel, Rc<std::cell::RefCell<Vec<String>>>) {
    let p = Panel::new();
    p.root.show_all(); // como hace la ventana
    p.go(page);
    p.render(c);
    let sent = Rc::new(std::cell::RefCell::new(Vec::new()));
    let n = sent.clone();
    p.on_cmd(move |c| {
        n.borrow_mut().push(match c {
            Cmd::ClickupStart(id) => format!("empezar {id}"),
            Cmd::ClickupSync => "sync clickup".into(),
            Cmd::MeetingsSync => "sync".into(),
            Cmd::MeetJoin(u) => format!("entrar {u}"),
            Cmd::MeetLogEvent(id) => format!("registrar {id}"),
            Cmd::MeetLog(t) => format!("reunión {t}"),
            Cmd::MeetAdjust(id, m) => format!("{id} {m}"),
            Cmd::DayStart(t) => format!("tarea {t}"),
            Cmd::DayResume(id) => format!("seguir {id}"),
            Cmd::DayToggle => "pausa".into(),
            Cmd::DayDone => "terminar".into(),
            Cmd::DayDel(id) => format!("borrar {id}"),
            Cmd::OpenWeb(u) => format!("abrir {u}"),
            Cmd::Go(x) => format!("ir {x}"),
            _ => "otra".into(),
        })
    });
    (p, sent)
}

fn dice(p: &Panel, t: &str) -> bool {
    a_la_vista(p).0.iter().any(|x| x == t)
}

/// ClickUp: una línea en «Mi día» que abre su página, donde se empiezan y se abren las tareas.
fn clickup_en_mi_dia() {
    use isla_dinamica::pages::data::{ClickRow, ClickupInfo};
    let mut c = ctx();
    let (p, sent) = pagina(&c, "day");
    assert!(!dice(&p, "Elegir de ClickUp"));
    let url = "https://app.clickup.com/t/abc1";
    let row = ClickRow { id: "abc1".into(), name: "Portada".into(), sub: "en curso · Web · vence hoy".into(), accent: Some("orange"), url: Some(url.into()) };
    c.day.clickup = Some(ClickupInfo { rows: vec![row], note: "hace 3 min".into(), ..Default::default() });
    p.render(&c);
    assert!(dice(&p, "1 tarea") && !dice(&p, "Portada"));
    pulsa(&p, "Elegir de ClickUp");
    assert_eq!(*sent.borrow(), ["ir clickup"]);
    let (p, sent) = pagina(&c, "clickup");
    for t in ["hace 3 min", "Portada", "en curso · Web · vence hoy"] {
        assert!(dice(&p, t), "falta «{t}»: {:?}", a_la_vista(&p).0);
    }
    for t in ["Empezar", "Sincronizar ClickUp", "Portada", "Volver"] {
        pulsa(&p, t);
    }
    assert_eq!(*sent.borrow(), ["empezar abc1", "sync clickup", &format!("abrir {url}"), "ir day"]);
    // el fallo se ve en las dos páginas
    c.day.clickup = Some(ClickupInfo { error: Some("Claude no respondió a tiempo".into()), ..Default::default() });
    p.render(&c);
    assert!(dice(&p, "Claude no respondió a tiempo"));
    assert!(dice(&pagina(&c, "day").0, "no se pudo leer"));
}

/// Eventos: los que faltan van en «Después» y los terminados en «Hecho», con su botón.
fn reuniones_en_mi_dia() {
    use isla_dinamica::pages::data::{MeetRow, MeetingsInfo};
    let mut c = ctx();
    let (p, sent) = pagina(&c, "day");
    assert!(dice(&p, "Aún no tienes nada hoy"));
    for t in ["AHORA", "DESPUÉS", "HECHO"] {
        assert!(!dice(&p, t), "{t} está vacío");
    }
    let meet = "https://meet.google.com/abc-defg-hij";
    let con = MeetRow { title: "Daily".into(), sub: "09:00 – 09:15 · en 5 min".into(), accent: Some("orange"), url: Some(meet.into()), log: None };
    let sin = MeetRow { title: "Presencial".into(), ..Default::default() };
    c.day.meetings = Some(MeetingsInfo { rows: vec![con, sin], note: "hace 3 min".into(), ..Default::default() });
    p.render(&c);
    for t in ["DESPUÉS", "hace 3 min", "Daily", "09:00 – 09:15 · en 5 min", "Presencial"] {
        assert!(dice(&p, t), "falta «{t}»: {:?}", a_la_vista(&p).0);
    }
    assert!(!dice(&p, "HECHO") && !dice(&p, "Aún no tienes nada hoy"));
    assert_eq!(a_la_vista(&p).0.iter().filter(|x| *x == "Entrar").count(), 1);
    pulsa(&p, "Entrar");
    pulsa(&p, "Sincronizar calendario");
    let over = MeetRow { title: "Cliente".into(), log: Some("ev2".into()), ..Default::default() };
    c.day.meetings = Some(MeetingsInfo { rows: vec![over], error: Some("Conecta Google Calendar".into()), empty: "No te quedan eventos hoy", ..Default::default() });
    p.render(&c);
    for t in ["HECHO", "Cliente", "Conecta Google Calendar", "No te quedan eventos hoy"] {
        assert!(dice(&p, t), "falta «{t}»: {:?}", a_la_vista(&p).0);
    }
    pulsa(&p, "Registrar");
    assert_eq!(*sent.borrow(), [&format!("entrar {meet}"), "sync", "registrar ev2"]);
}

/// Horas del día: el total, su desglose y corregir lo registrado.
fn horas_en_mi_dia() {
    use isla_dinamica::pages::data::{DayInfo, LoggedRow};
    let mut c = ctx();
    let (p, sent) = pagina(&c, "day");
    assert!(!a_la_vista(&p).0.iter().any(|x| x.ends_with(" hoy") && x.contains("min")), "sin horas no hay total");
    let fila = |id: &str, text: &str, secs: f64| LoggedRow { id: id.into(), text: text.into(), secs };
    c.day = DayInfo { logged: vec![fila("7", "Daily", 900.0), fila("8", "Diseño", 1800.0)], total: (14_400.0, 2700.0), ..Default::default() };
    p.render(&c);
    assert!(dice(&p, "4 h 45 min hoy") && !dice(&p, "tareas 4 h · reuniones 45 min"));
    pulsa(&p, "4 h 45 min hoy");
    assert!(dice(&p, "tareas 4 h · reuniones 45 min"));
    // las acciones salen al pulsar la fila, y solo las de una
    assert!(!dice(&p, "+ 5 min"));
    pulsa(&p, "Daily");
    pulsa(&p, "− 5 min");
    pulsa(&p, "+ 5 min");
    // el cambio rehace la lista y la fila sigue abierta
    c.day.logged[0].secs = 1200.0;
    p.render(&c);
    assert!(dice(&p, "+ 5 min"));
    pulsa(&p, "Diseño");
    assert_eq!(a_la_vista(&p).0.iter().filter(|x| *x == "+ 5 min").count(), 1);
    pulsa(&p, "+ 5 min");
    pulsa(&p, "Diseño");
    assert!(!dice(&p, "+ 5 min"), "otro clic la cierra");
    pulsa(&p, "Borrar (pide confirmación)");
    pulsa(&p, "Borrar (pide confirmación)");
    assert_eq!(*sent.borrow(), ["7 -5", "7 5", "8 5", "borrar 7"]);
}

/// Un solo campo: con duración es una reunión; sin ella, una tarea, y lo dice antes de Intro.
fn un_campo_para_todo() {
    let (p, sent) = pagina(&ctx(), "day");
    fn campo(w: &gtk::Widget) -> Option<gtk::Entry> {
        w.downcast_ref::<gtk::Entry>().cloned().or_else(|| w.downcast_ref::<gtk::Container>()?.children().iter().find_map(campo))
    }
    let e = campo(&p.root.visible_child().unwrap()).unwrap();
    e.set_text("Diseño 45 min");
    assert!(dice(&p, "Intro registra una reunión de 45 min"));
    e.emit_activate();
    assert_eq!(e.text(), "");
    e.set_text("Arreglar login");
    assert!(dice(&p, "Intro empieza la tarea"));
    e.emit_activate();
    e.set_text("  ");
    e.emit_activate();
    assert!(!dice(&p, "Intro empieza la tarea") && dice(&p, "Con duración, «Diseño 45 min», registra una reunión"));
    assert_eq!(*sent.borrow(), ["reunión Diseño 45 min", "tarea Arreglar login"]);
}

/// Agentes: un bloque por agente con sus límites y todos sus tokens, también los de Claude.
fn agentes_se_entienden() {
    use isla_dinamica::services::agents::{AgentsData, Limit, Usage};
    let mut c = ctx();
    let u = Usage { tokens: 1_201_000, input: 15_000, output: 286_000, cache: 900_000, week: 8_400_000, month: 31_000_000, ..Default::default() };
    let l = Limit { used_percent: 42.0, window_minutes: 300, resets_at: Some(c.now + 7800.0), ..Default::default() };
    c.agents = AgentsData { claude: Some(u), claude_limits: vec![l], updated: Some(c.now), ..Default::default() };
    c.agents_running = vec!["claude"];
    let p = Panel::new();
    p.go("agents");
    p.render(&c);
    let mut l = Vec::new();
    textos(p.root.upcast_ref(), &mut l);
    for t in [
        "Claude Code", "en marcha", "Sesión de 5 h", "usado 42 %",
        "Hoy 1,2 M · 7 días 8,4 M · 30 días 31,0 M",
        "De hoy: enviado 15 k · respuesta 286 k · caché 900 k",
    ] {
        assert!(l.iter().any(|x| x == t), "falta «{t}»: {l:?}");
    }
    assert!(!l.iter().any(|x| x == "Codex"), "sin datos ni en marcha no se muestra");
}

/// Apagar pide un segundo clic, y cambiar de página lo cancela.
fn apagar_pide_confirmacion() {
    let p = Panel::new();
    let sent = Rc::new(Cell::new(0));
    let n = sent.clone();
    p.on_cmd(move |c| {
        if matches!(c, Cmd::Power(PowerAction::Poweroff)) {
            n.set(n.get() + 1);
        }
    });
    p.go("power");
    let mut all = Vec::new();
    botones(&p.root.child_by_name("power").unwrap(), &mut all);
    let off = all.last().unwrap();
    off.emit_clicked();
    assert!(p.waiting() && sent.get() == 0);
    p.go("home");
    p.go("power");
    off.emit_clicked();
    assert_eq!(sent.get(), 0, "la confirmación no sobrevive a cambiar de página");
    off.emit_clicked();
    assert_eq!(sent.get(), 1);
}

fn paginas_de_herramientas() {
    let mut c = ctx();
    c.timer_left = Some(90.0);
    c.clipboard = vec!["hola\nmundo".into()];
    c.reminders = vec![ReminderRow {
        id: "1".into(),
        text: "llamar".into(),
        at: c.now + 60.0,
    }];
    c.fx.trm = Some(4000.0);
    c.fx.prev = Some(3990.0);
    c.fx.history = vec![("2026-12-19".into(), 3990.0), ("2026-12-20".into(), 4000.0)];
    c.weather.data = Some(WeatherData {
        temp: 20.0,
        hours: vec![Default::default(); 3],
        days: vec![Default::default(); 2],
        ..Default::default()
    });
    let p = Panel::new();
    c.agents_running = vec!["claude"];
    c.agents.claude = Some(Default::default());
    c.agents.claude_limits = vec![Default::default()];
    c.tasks = vec![Default::default()];
    c.dev.servers = vec![isla_dinamica::dev::servers::ServerItem { port: 5173, mine: true, launch: Some(vec!["npm".into()]), ..Default::default() }];
    c.dev.stopped = vec![(0, Default::default())];
    c.dev.repos = vec![Default::default()];
    c.dev.folders = vec![("~/x".into(), 1)];
    c.dev.ignored = vec!["/x".into()];
    c.notifs = vec![isla_dinamica::pages::data::NotifRow { app: "Outlook".into(), summary: "s".into(), body: "b".into(), ms: Some("outlook".into()), ..Default::default() }];
    c.presence = isla_dinamica::services::presence_rt::PresenceSnap { state: "confirm", enrolled: true, thumb: Some((2, 1, vec![0; 6])), ..Default::default() };
    c.features.push(("presence", true));
    c.record_since = Some(0.0);
    c.dev.gh.state = "ok";
    c.dev.gh.updated = Some(1.0);
    c.dev.gh.accounts = vec!["a".into(), "b".into()];
    c.dev.gh.review = vec![isla_dinamica::dev::github::Pr { id: "1".into(), num: 1, title: "t".into(), url: "https://github.com/o/r/pull/1".into(), repo: "o/r".into(), author: "x".into(), draft: false, updated: 0, merged: None, review: Some("APPROVED".into()), ci: Some("SUCCESS".into()), head: String::new() }];
    c.dev.gh.mine = c.dev.gh.review.clone();
    for page in ["timer", "pomo", "clip", "reminders", "day", "fx", "weather", "agents", "tasks", "servers", "projects", "ms", "presence", "notifs", "record"] {
        assert_eq!(p.go(page), page);
        p.render(&ctx());
        p.render(&c);
    }
    // Servidores: desplegables, botones grandes, Docker y el puerto que le tocaría al detenido
    c.dev.dockerd = Some(true);
    c.dev.ports = vec![isla_dinamica::dev::servers::Port { port: 631, comm: Some("cupsd".into()), pid: None, public: false }];
    c.dev.stopped = vec![(0, isla_dinamica::dev::servers::Recent { name: "web".into(), port: Some(5173), cwd: Some("/p/web".into()), argv: vec!["npm".into()], ..Default::default() })];
    p.go("servers");
    p.render(&c);
    let mut b = Vec::new();
    botones(p.root.upcast_ref(), &mut b);
    let tips: Vec<String> = b.iter().filter_map(|x| x.tooltip_text().map(|t| t.to_string())).collect();
    for t in ["Suspender", "Iniciar", "Detener", "Reiniciar", "Olvidar"] {
        assert!(tips.iter().any(|x| x == t), "falta el botón {t}: {tips:?}");
    }
    let mut l = Vec::new();
    textos(p.root.upcast_ref(), &mut l);
    assert!(l.iter().any(|t| t.contains("le tocaría el :5174")), "{l:?}");
    assert!(l.iter().any(|t| t.starts_with("SISTEMA · 1")), "{l:?}");

    // motor de proyectos: cambios con stage, ramas, historial y PR
    use isla_dinamica::dev::repo::{BranchRow, FileChange, LogRow, RepoDetail};
    c.dev.detail = Some(RepoDetail {
        path: "/p/isla".into(),
        name: "isla".into(),
        kind: Some("Rust".into()),
        slug: Some("o/isla".into()),
        branch: "rust".into(),
        upstream: Some("origin/rust".into()),
        ahead: 2,
        base: "main".into(),
        files: vec![FileChange { path: "src/a.rs".into(), x: ' ', y: 'M' }, FileChange { path: "b.rs".into(), x: 'M', y: ' ' }],
        branches: vec![BranchRow { name: "rust".into(), current: true, ..Default::default() }, BranchRow { name: "main".into(), ..Default::default() }],
        log: vec![LogRow { sha: "abc1234".into(), subject: "hola".into(), unpushed: true, ..Default::default() }],
        ..Default::default()
    });
    assert_eq!(p.go("repo"), "repo");
    p.render(&c);
    let mut b = Vec::new();
    botones(p.root.upcast_ref(), &mut b);
    let tips: Vec<String> = b.iter().filter_map(|x| x.tooltip_text().map(|t| t.to_string())).collect();
    for t in ["Añadir al stage", "Quitar del stage", "Push", "Crear PR", "Descartar cambios (pide confirmación)"] {
        assert!(tips.iter().any(|x| x == t), "falta {t}: {tips:?}");
    }
    let mut l = Vec::new();
    textos(p.root.upcast_ref(), &mut l);
    assert!(l.iter().any(|t| t.contains("↑2 por subir")), "{l:?}");
    assert!(l.iter().any(|t| t.starts_with("CAMBIOS · 2 · 1 en stage")), "{l:?}");
    assert!(l.iter().any(|t| t == "PULL REQUEST · rust → main"), "{l:?}");
    assert!(l.iter().any(|t| t.contains("Sube tus 2 commits primero")), "{l:?}");
    // stash y ramas remotas en la misma página
    if let Some(d) = c.dev.detail.as_mut() {
        d.stashes = vec![("stash@{0}".into(), "WIP on rust: prueba".into())];
        d.remote_only = vec!["origin/feat".into()];
    }
    p.render(&c);
    let mut l = Vec::new();
    textos(p.root.upcast_ref(), &mut l);
    assert!(l.iter().any(|t| t == "STASH · 1") && l.iter().any(|t| t == "RAMAS · 2 · 1 remotas"), "{l:?}");
    // detalle de una PR
    c.dev.gh.pr = Some(isla_dinamica::dev::github::PrDetail {
        repo: "o/isla".into(),
        num: 7,
        title: "Arreglo de PR".into(),
        state: "OPEN".into(),
        base: "main".into(),
        head: "feat".into(),
        url: "https://github.com/o/isla/pull/7".into(),
        checks: vec![("build".into(), "FAILURE".into())],
        ..Default::default()
    });
    assert_eq!(p.go("pr"), "pr");
    p.render(&c);
    let mut l = Vec::new();
    textos(p.root.upcast_ref(), &mut l);
    assert!(l.iter().any(|t| t.starts_with("feat  →  main")) && l.iter().any(|t| t == "CHECKS · 1 · 1 fallan"), "{l:?}");
    // mientras GitHub trabaja se ve la ruedita en vez de los botones
    c.dev.gh.busy = vec!["https://github.com/o/isla/pull/7".into()];
    p.render(&c);
    let mut l = Vec::new();
    textos(p.root.upcast_ref(), &mut l);
    assert!(l.iter().any(|t| t == "Enviando a GitHub…"), "{l:?}");
    c.dev.gh.busy.clear();

    // GitHub vive en Proyectos
    assert_eq!(p.go("github"), "projects");
    // con datos, Copias tiene la fila y su botón de quitar
    p.go("clip");
    p.render(&c);
    let mut b = Vec::new();
    botones(p.root.upcast_ref(), &mut b);
    assert!(b.iter().any(|x| x.tooltip_text().as_deref() == Some("Quitar")));
}

fn proyectos_ofrece_clonar_lo_que_no_esta_aqui() {
    use isla_dinamica::dev::github::Remote;
    let p = Panel::new();
    let mut c = ctx();
    c.features = vec![("github", true)];
    let repo = |slug: &str| Remote { slug: slug.into(), ..Default::default() };
    c.dev.gh.login = Some("ana".into());
    c.dev.gh.clone_dir = "~/repos".into();
    c.dev.gh.repos = vec![
        ("ana".into(), vec![repo("ana/web"), repo("ana/api"), repo("org/app")]),
        ("eva".into(), vec![repo("eva/cli"), repo("org/app")]),
    ];
    c.dev.gh.cloning = vec!["org/app".into()];
    c.dev.repos = vec![isla_dinamica::dev::gitwatch::RepoStatus { slug: Some("Ana/web".into()), ..Default::default() }];
    let pedido = Rc::new(std::cell::RefCell::new(Vec::new()));
    let v = pedido.clone();
    p.on_cmd(move |cmd| v.borrow_mut().push(cmd));
    p.go("projects");
    p.render(&c);
    fn plegables(w: &gtk::Widget, out: &mut Vec<(String, bool)>) {
        if let Some(e) = w.downcast_ref::<gtk::Expander>() {
            let title = e.label_widget().and_then(|l| l.downcast::<gtk::Label>().ok()).map(|l| l.text().to_string());
            out.push((title.unwrap_or_default(), e.is_expanded()));
        }
        if let Some(c) = w.downcast_ref::<gtk::Container>() {
            c.children().iter().for_each(|x| plegables(x, out));
        }
    }
    let mut f = Vec::new();
    plegables(p.root.upcast_ref(), &mut f);
    // escondido hasta que se pida, y dentro un desplegable por cuenta
    for t in ["TUS REPOS EN GITHUB · 3 sin clonar", "@ana · 2 · activa", "@eva · 2"] {
        assert!(f.contains(&(t.to_string(), false)), "falta plegado «{t}» en {f:?}");
    }
    let mut b = Vec::new();
    botones(p.root.upcast_ref(), &mut b);
    let b: Vec<_> = b.iter().filter(|x| x.tooltip_text().is_some_and(|t| t.starts_with("Clonar en ~/repos con @"))).collect();
    assert_eq!(b.len(), 2, "ana/api y eva/cli: web ya está aquí y app se está clonando");
    // en color solo lo de la cuenta activa
    assert!(b[0].style_context().has_class("on") && !b[1].style_context().has_class("on"));
    pedido.borrow_mut().clear();
    b[0].clicked();
    assert!(matches!(&pedido.borrow()[..], [Cmd::GhClone(a, s)] if a == "ana" && s == "ana/api"));
}

fn main() {
    if gtk::init().is_err() {
        eprintln!("panel_gtk: sin sesión gráfica, se omite");
        return;
    }
    let casos: &[(&str, fn())] = &[
        ("navega_y_cae_en_inicio", navega_y_cae_en_inicio),
        (
            "inicio_pinta_reloj_fecha_y_bateria",
            inicio_pinta_reloj_fecha_y_bateria,
        ),
        ("paginas_de_red_y_sistema", paginas_de_red_y_sistema),
        ("mi_dia_tiene_sus_botones", mi_dia_tiene_sus_botones),
        ("agentes_se_entienden", agentes_se_entienden),
        ("clickup_en_mi_dia", clickup_en_mi_dia),
        ("reuniones_en_mi_dia", reuniones_en_mi_dia),
        ("horas_en_mi_dia", horas_en_mi_dia),
        ("un_campo_para_todo", un_campo_para_todo),
        ("tu_pr_no_se_puede_revisar", tu_pr_no_se_puede_revisar),
        ("apagar_pide_confirmacion", apagar_pide_confirmacion),
        ("la_barra_solo_se_anima_a_la_vista", la_barra_solo_se_anima_a_la_vista),
        ("temas_manda_lo_elegido", temas_manda_lo_elegido),
        ("brillo_en_inicio", brillo_en_inicio),
        ("reproductor_salta_y_elige", reproductor_salta_y_elige),
        ("paginas_de_herramientas", paginas_de_herramientas),
        ("proyectos_ofrece_clonar_lo_que_no_esta_aqui", proyectos_ofrece_clonar_lo_que_no_esta_aqui),
    ];
    for (nombre, caso) in casos {
        caso();
        println!("test {nombre} ... ok");
    }
    println!("panel_gtk: {} ok", casos.len());
}
